//! Game events in the simulation, ported from vanilla 26.4.1 (`GameEventDispatcher`,
//! `EuclideanGameEventListenerRegistry`, `VibrationSystem.Listener` and
//! `VibrationSystem.Ticker`).
//!
//! `Sim::game_event` is `Level.gameEvent`: anything that makes a noise calls it, and the
//! listeners near enough hear it: sculk sensors, calibrated sensors and shriekers (through
//! the vibration system), sculk catalysts (directly), and mobs that listen (wardens, allays;
//! see "Mobs that listen" below for what the mob code implements).
//!
//! Cost: a level without listeners pays one `is_empty` check per event. Listening blocks are
//! indexed by chunk, and only listeners that heard something tick.

use super::update::P;
use super::*;
use crate::game::combat::Footing;
use crate::game::gameevent::{GameEvent, Tag as EvTag};
use crate::game::collide::Who;
use crate::game::mob::view::Region;
use crate::game::mob::{Mob, motion};
use crate::game::physics::Aabb;
use crate::game::particle::VibrationDest;
use crate::game::command_out::CmdEvent;
use crate::game::mob::decor::stand;
use crate::game::vibration::{Data, Info, Source, UseSeen, User};
use crate::nbt::{Compound, Tag};
use rustc_hash::FxHashMap;

/// `GameEvent.Context`: who caused the event and which block state it is about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameCtx {
    /// The entity that caused it (a player, mob or other entity id).
    pub source: Option<i32>,
    /// The block state it is about (the block stepped on, placed, broken...).
    pub state: Option<u16>,
}

impl GameCtx {
    pub const NONE: GameCtx = GameCtx { source: None, state: None };
    /// `Context.of(entity)`.
    #[inline]
    pub fn by(id: i32) -> GameCtx {
        GameCtx { source: Some(id), state: None }
    }
    /// `Context.of(state)`.
    #[inline]
    pub fn block(state: u16) -> GameCtx {
        GameCtx { source: None, state: Some(state) }
    }
    /// `Context.of(entity, state)`.
    #[inline]
    pub fn by_block(id: Option<i32>, state: u16) -> GameCtx {
        GameCtx { source: id, state: Some(state) }
    }
    /// `Context.of(entity)` with an entity that may be absent.
    #[inline]
    pub fn maybe(id: Option<i32>) -> GameCtx {
        GameCtx { source: id, state: None }
    }
}

/// What a listening block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockListener {
    Sensor,
    Calibrated,
    Shrieker,
    Catalyst,
}

impl BlockListener {
    pub(super) fn of_name(block: &str) -> Option<BlockListener> {
        Some(match block {
            "sculk_sensor" => BlockListener::Sensor,
            "calibrated_sculk_sensor" => BlockListener::Calibrated,
            "sculk_shrieker" => BlockListener::Shrieker,
            "sculk_catalyst" => BlockListener::Catalyst,
            _ => return None,
        })
    }

    /// The block entity type.
    pub(super) fn id(self) -> &'static str {
        match self {
            BlockListener::Sensor => "sculk_sensor",
            BlockListener::Calibrated => "calibrated_sculk_sensor",
            BlockListener::Shrieker => "sculk_shrieker",
            BlockListener::Catalyst => "sculk_catalyst",
        }
    }

    fn user(self) -> Option<User> {
        Some(match self {
            BlockListener::Sensor => User::SculkSensor,
            BlockListener::Calibrated => User::CalibratedSculkSensor,
            BlockListener::Shrieker => User::SculkShrieker,
            BlockListener::Catalyst => return None,
        })
    }

    /// `getListenerRadius`.
    pub(super) fn radius(self) -> i32 {
        match self {
            BlockListener::Calibrated => 16,
            _ => 8,
        }
    }
}

/// A listening block entity while its chunk ticks.
pub struct Listener {
    pub kind: BlockListener,
    /// The vibration system's data (sensors and shriekers).
    pub data: Data,
    /// A sensor's `last_vibration_frequency` (what a comparator reads).
    pub last_frequency: i32,
    /// A shrieker's `warning_level`.
    pub warning_level: i32,
    /// A catalyst's sculk charges.
    pub cursors: Vec<super::sculk::Cursor>,
    /// Changed since it was last written to its chunk.
    pub dirty: bool,
    /// Listed in `Listeners::active`.
    queued: bool,
    /// Its place in the ticker list: who was there first goes first (`World::turn_at`).
    turn: u64,
    /// Just put down: what it is given as it is placed (an item's or a command's data) is read
    /// again when it starts to tick.
    pub placed: bool,
}

impl Listener {
    /// Nothing to do in the block entity tick.
    fn idle(&self) -> bool {
        self.data.idle() && self.cursors.is_empty()
    }
}

/// A level's game event listeners.
#[derive(Default)]
pub struct Listeners {
    /// All that happened, while a test asks for it.
    #[cfg(test)]
    pub told: Option<Vec<&'static str>>,
    /// Listening block entities in ticking chunks.
    pub blocks: FxHashMap<P, Listener>,
    /// Their positions by chunk, for the dispatcher.
    by_chunk: FxHashMap<(i32, i32), Vec<P>>,
    /// The ones with work to do each tick: a vibration heard or travelling, sculk charges.
    active: Vec<P>,
    /// Mobs with a vibration system (`Behavior::vibration_user`), by id.
    pub mobs: Vec<i32>,
    /// A mob that is out of the mob list while it ticks (projectiles, lightning bolts) and
    /// is behind the event being posted (`Sim::game_event_from`).
    guest: Option<Guest>,
}

/// What the listeners ask about an entity that is not in the mob list right now.
#[derive(Clone, Copy)]
struct Guest {
    id: i32,
    uuid: Uuid,
    /// A projectile's owner, and whether that is a player.
    owner: Option<Source>,
    owner_player: bool,
}

impl Listeners {
    /// Those on land that others have now, and the mobs that went there, listen there.
    pub(super) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        deal.map(&mut self.blocks, to, |l| &mut l.eng.listeners.blocks);
        for (&c, list) in &mut self.by_chunk {
            if let Some(a) = (deal.land)(c) {
                to[a].as_mut().expect("it is here").eng.listeners.by_chunk.insert(c, std::mem::take(list));
            }
        }
        self.by_chunk.retain(|_, l| !l.is_empty());
        deal.list(&mut self.active, |p| *p, to, |l| &mut l.eng.listeners.active);
        deal.ids(&mut self.mobs, |id| *id, to, |l| &mut l.eng.listeners.mobs);
    }

    pub(super) fn queue(&mut self, p: P) {
        if let Some(l) = self.blocks.get_mut(&p) {
            if !l.queued {
                l.queued = true;
                self.active.push(p);
            }
        }
    }

    /// Whether nothing in this level listens (the fast path of `game_event`).
    #[inline]
    pub fn is_empty(&self) -> bool {
        #[cfg(test)]
        if self.told.is_some() {
            return false;
        }
        self.by_chunk.is_empty() && self.mobs.is_empty()
    }
}

#[inline]
fn center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

#[inline]
fn block_of_pos(v: [f64; 3]) -> P {
    [v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32]
}

#[inline]
fn dist_sq(a: P, b: P) -> i64 {
    let (dx, dy, dz) = ((a[0] - b[0]) as i64, (a[1] - b[1]) as i64, (a[2] - b[2]) as i64);
    dx * dx + dy * dy + dz * dz
}

/// What the vibration system asks about the entity behind an event.
struct SourceInfo {
    spectator: bool,
    /// `isSteppingCarefully` (sneaking).
    careful: bool,
    /// `dampensVibrations`: wardens, and wool lying on the ground.
    dampens: bool,
}

fn block_in_tag(tag: &'static str, state: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

impl Sim {
    // ---------- posting ----------

    /// `Level.gameEvent(event, position, context)`.
    pub(super) fn game_event(&mut self, ev: GameEvent, pos: [f64; 3], ctx: GameCtx) {
        #[cfg(test)]
        if let Some(told) = &mut self.eng.listeners.told {
            told.push(ev.name());
        }
        if self.eng.listeners.is_empty() {
            return;
        }
        let r = ev.radius();
        let c = block_of_pos(pos);
        let sec = |v: i32| v >> 4;
        let (x0, x1) = (sec(c[0] - r), sec(c[0] + r));
        let (y0, y1) = (sec(c[1] - r), sec(c[1] + r));
        let (z0, z1) = (sec(c[2] - r), sec(c[2] + r));
        // Listeners are visited chunk by chunk; catalysts (`DeliveryMode.BY_DISTANCE`) are
        // handled afterwards, nearest first.
        let mut heard: Vec<P> = Vec::new();
        let mut by_distance: Vec<(f64, P)> = Vec::new();
        let l = &self.eng.listeners;
        if !l.by_chunk.is_empty() {
            for cx in x0..=x1 {
                for cz in z0..=z1 {
                    let Some(list) = l.by_chunk.get(&(cx, cz)) else { continue };
                    for &p in list {
                        if sec(p[1]) < y0 || sec(p[1]) > y1 {
                            continue;
                        }
                        let Some(b) = l.blocks.get(&p) else { continue };
                        let lr = b.kind.radius() as i64;
                        if dist_sq(p, c) > lr * lr {
                            continue;
                        }
                        if b.kind == BlockListener::Catalyst {
                            let d = center(p);
                            by_distance.push(((pos[0] - d[0]).powi(2) + (pos[1] - d[1]).powi(2) + (pos[2] - d[2]).powi(2), p));
                        } else {
                            heard.push(p);
                        }
                    }
                }
            }
        }
        let mut mobs: Vec<i32> = Vec::new();
        if !l.mobs.is_empty() {
            for &id in &l.mobs {
                let Some(m) = self.mobs.list.get(&id) else { continue };
                if m.removed {
                    continue;
                }
                let Some(user) = m.b.vibration_user() else { continue };
                // Mobs sit in the listener registry of the section they are in.
                let s = block_of_pos(m.pos);
                if sec(s[0]) < x0 || sec(s[0]) > x1 || sec(s[1]) < y0 || sec(s[1]) > y1 || sec(s[2]) < z0 || sec(s[2]) > z1 {
                    continue;
                }
                let ears = block_of_pos([m.pos[0], m.pos[1] + m.eye_height(), m.pos[2]]);
                let lr = user.radius() as i64;
                if dist_sq(ears, c) <= lr * lr {
                    mobs.push(id);
                }
            }
        }
        let told = self.debug.wants(debug_views::GAME_EVENTS) && !(heard.is_empty() && mobs.is_empty() && by_distance.is_empty());
        for p in heard {
            self.block_hears(p, ev, ctx, pos);
        }
        for id in mobs {
            if matches!(ev, GameEvent::JukeboxPlay | GameEvent::JukeboxStopPlay) {
                self.mob_hears_music(id, ev == GameEvent::JukeboxPlay, c);
            }
            self.mob_hears(id, ev, ctx, pos);
        }
        if !by_distance.is_empty() {
            by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, p) in by_distance {
                self.catalyst_hears(p, ev, ctx, pos);
            }
        }
        if told {
            self.tell_game_event(ev, pos);
        }
    }

    /// `Level.gameEvent(event, blockPos, context)`: at the centre of a block.
    #[inline]
    pub(super) fn game_event_at(&mut self, ev: GameEvent, p: P, ctx: GameCtx) {
        if self.beyond_thought() || self.eng.listeners.is_empty() {
            return;
        }
        self.game_event(ev, center(p), ctx);
    }

    /// `Level.gameEvent(event, position, Context.of(mob, state))` for a mob that is out of the
    /// mob list while it ticks: a projectile that lands, a lightning bolt.
    pub(super) fn game_event_from(&mut self, ev: GameEvent, pos: [f64; 3], m: &Mob, state: Option<u16>) {
        if self.eng.listeners.is_empty() {
            return;
        }
        let pr = crate::game::mob::projectile::proj(m);
        let owner = pr.and_then(|p| p.owner.map(|uuid| Source { id: p.owner_id, uuid }));
        self.eng.listeners.guest = Some(Guest { id: m.id, uuid: m.uuid, owner, owner_player: pr.is_some_and(|p| p.owner_player) });
        self.game_event(ev, pos, GameCtx { source: Some(m.id), state });
        self.eng.listeners.guest = None;
    }

    /// `Entity.gameEvent(event)`: at an entity's feet, caused by itself.
    pub(super) fn entity_game_event(&mut self, ev: GameEvent, id: i32) {
        if self.eng.listeners.is_empty() {
            return;
        }
        if let Some(pos) = self.entity_position(id) {
            self.game_event(ev, pos, GameCtx::by(id));
        }
    }

    /// `Entity.gameEvent(event, sourceEntity)`: at entity `at`'s feet, caused by `source`.
    #[allow(dead_code)] // the mobs and entities threads call it
    pub(super) fn entity_game_event_by(&mut self, ev: GameEvent, at: i32, source: Option<i32>) {
        if self.eng.listeners.is_empty() {
            return;
        }
        if let Some(pos) = self.entity_position(at) {
            self.game_event(ev, pos, GameCtx::maybe(source));
        }
    }

    // ---------- what players post ----------

    /// The block a player's feet rest on (`mainSupportingBlockPos`): of those that touch the
    /// bottom of the box, the one whose middle is nearest, or of those it has just stepped off.
    /// In the air, or on nothing, it is whatever is right under the feet at `pos` (`getOnPos`).
    pub(super) fn player_support(&self, pos: [f64; 3], width: f64, footing: Option<Footing>) -> (P, u16) {
        let mid = [pos[0].floor() as i32, (pos[1] - 1.0e-5_f32 as f64).floor() as i32, pos[2].floor() as i32];
        let half = width / 2.0;
        let found = footing.and_then(|Footing { at, came }| {
            let region = Region::new(&self.world);
            let below = |x: f64, z: f64| {
                let sole = Aabb { min: [x - half, at[1] - 1.0e-6, z - half], max: [x + half, at[1], z + half] };
                motion::find_support(&region, &Who::thing_at(at), at, &sole)
            };
            below(at[0], at[2]).or_else(|| (came[0] != 0.0 || came[2] != 0.0).then(|| below(at[0] - came[0], at[2] - came[2])).flatten())
        });
        let at = found.unwrap_or(mid);
        (at, self.bs(at))
    }

    /// Once a tick for each player: shrieker warnings cool down (`ServerPlayer.tick`), and
    /// what changed since the last tick is heard: an item no longer in use
    /// (`stopUsingItem`), armour put on or taken off (`onEquipItem`), ten more ticks of
    /// gliding (`updateFallFlying`). A use that ends and starts again within one tick goes
    /// unheard.
    pub(super) fn player_event_tick(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.warden.tick();
        let using = p.using.as_ref().map(|u| {
            let slot = if u.hand == 0 { p.inv.selected } else { crate::game::inventory::OFFHAND };
            // Another hotbar slot was selected since: the use began in the one it knows.
            let slot = p.emit.using.filter(|w| w.start == u.start && w.item == u.item).map_or(slot, |w| w.slot);
            UseSeen { slot, item: u.item, start: u.start, loud: p.inv.slots[slot].vibrates() }
        });
        let was = std::mem::replace(&mut p.emit.using, using);
        // What was used up is not heard any more (`ItemStack.causeUseVibration` of nothing).
        let left = std::mem::take(&mut p.emit.put_away) || was.is_some_and(|w| p.inv.slots[w.slot].id == w.item && !p.inv.slots[w.slot].is_empty());
        let made_to_wear = super::equip::WORN.map(|s| stand::made_for(p.inv.at(s)).is_some());
        let armor = super::equip::WORN.map(|s| p.inv.at(s).id);
        let replaced = std::mem::take(&mut p.inv.replaced);
        if replaced != 0 {
            for slot in super::equip::WORN.into_iter().filter(|s| *s < 64 && replaced >> s & 1 != 0) {
                p.forget_worn(slot);
            }
        }
        let before = p.emit.armor.replace(armor);
        let glide = p.fall_flying && p.fall_fly_ticks > 0 && p.fall_fly_ticks % 10 == 0;
        if p.laid_to_rest() || !p.stirs_blocks() {
            return;
        }
        if before.is_some_and(|b| b != armor) {
            self.worn_changed(id, before.unwrap_or(armor), armor);
        }
        if self.eng.listeners.is_empty() {
            return;
        }
        if was.map(|u| (u.item, u.start)) != using.map(|u| (u.item, u.start)) {
            if left && was.is_some_and(|u| u.loud) {
                self.entity_game_event(GameEvent::ItemInteractFinish, id);
            }
            if using.is_some_and(|u| u.loud) {
                self.entity_game_event(GameEvent::ItemInteractStart, id);
            }
        }
        if let Some(before) = before {
            // What the other hand holds is not worn (`Player.doesEmitEquipEvent`).
            for ((old, new), fits) in before.into_iter().zip(armor).zip(made_to_wear).take(4) {
                if old != new {
                    self.entity_game_event(if fits { GameEvent::Equip } else { GameEvent::Unequip }, id);
                }
            }
        }
        if glide {
            self.entity_game_event(GameEvent::ElytraGlide, id);
        }
    }

    /// `ItemStack.causeUseVibration` for what is left in a player's inventory slot.
    pub(super) fn use_vibration(&mut self, ev: GameEvent, id: i32, slot: usize) {
        if self.players.get(&id).is_some_and(|p| p.inv.slots[slot].vibrates()) {
            self.entity_game_event(ev, id);
        }
    }

    /// `startUsingItem` for an item whose use lasts no time at all: heard now, and at the end
    /// of the player's next tick once more.
    pub(super) fn start_vibration(&mut self, id: i32, slot: usize) {
        self.use_vibration(GameEvent::ItemInteractStart, id, slot);
        let start = self.tick;
        if let Some(p) = self.players.get_mut(&id) {
            let s = &p.inv.slots[slot];
            p.emit.using = Some(UseSeen { slot, item: s.id, start, loud: s.vibrates() });
        }
    }

    /// `LivingEntity.die`: the death is heard (`GameEvent.ENTITY_DIE`). A sculk catalyst in
    /// range takes the experience (`xp`); else it drops as orbs when `drop` is set.
    pub(super) fn entity_died(&mut self, id: i32, pos: [f64; 3], xp: i32, drop: bool) {
        let hurt = self.mobs.list.get(&id).map(|m| (m.ty, m.last_hurt_by_player, m.last_hurt_by_mob, m.last_damage.and_then(|d| d.attacker)));
        if let Some((_, player, mob, by)) = hurt {
            if let Some((_, u)) = player {
                self.reach_player(u);
            }
            self.reach_doer(mob);
            self.reach_doer(by);
        }
        self.mob_death_message(id); // a pet's owner is told, a named mob's death logged
        // `LivingEntity.die`: the statistics and scores of the player who gets the kill, then
        // those of whoever struck the last blow.
        if let Some((ty, _, _, by)) = hurt {
            let credit = self.mobs.list.get(&id).and_then(|m| self.mob_kill_credit(m)).filter(|k| self.players.contains_key(k));
            if let Some(killer) = credit {
                self.kill_stats(killer, false);
                self.kill_scores(killer, id);
                self.adv_mob_died(id, killer);
            }
            if let Some(by) = by {
                self.killed_stat(by, ty as i32);
            }
            if self.log.is_some() {
                self.died_noted(id, credit);
            }
        }
        if !self.eng.listeners.is_empty() {
            self.eng.dying = Some((id, xp));
            self.game_event(GameEvent::EntityDie, pos, GameCtx::by(id));
            if self.eng.dying.take().is_none() {
                return;
            }
        }
        if drop && xp > 0 {
            self.award_xp(pos, xp);
        }
    }

    /// The experience of the entity whose death is being heard, for the first catalyst that
    /// asks (`wasExperienceConsumed`, `getExperienceReward`, `skipDropExperience`).
    pub(super) fn take_death_experience(&mut self, id: i32) -> Option<i32> {
        match self.eng.dying {
            Some((dying, xp)) if dying == id => {
                self.eng.dying = None;
                if xp > 0 {
                    self.adv_catalyst_kill(id);
                }
                Some(xp)
            }
            _ => None,
        }
    }

    // ---------- entities ----------

    /// Where an entity is (players, mobs, items and the other simple entities).
    pub(super) fn entity_position(&self, id: i32) -> Option<[f64; 3]> {
        if let Some(p) = self.players.get(&id) {
            return Some([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(m.pos);
        }
        self.entities.get(&id).map(|e| e.pos)
    }

    fn entity_uuid(&self, id: i32) -> Option<Uuid> {
        if let Some((uuid, _)) = self.uuid_and_name(id) {
            return Some(uuid);
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(m.uuid);
        }
        if let Some(g) = self.eng.listeners.guest.filter(|g| g.id == id) {
            return Some(g.uuid);
        }
        self.entities.get(&id).map(|e| e.uuid)
    }

    fn source_of(&self, id: Option<i32>) -> Option<Source> {
        let id = id?;
        Some(Source { id, uuid: self.entity_uuid(id)? })
    }

    /// `VibrationInfo.getProjectileOwner`: who shot the projectile behind an event.
    fn projectile_owner(&self, id: Option<i32>) -> Option<Source> {
        let id = id?;
        if let Some(g) = self.eng.listeners.guest.filter(|g| g.id == id) {
            return g.owner;
        }
        let m = self.mobs.list.get(&id)?;
        let pr = crate::game::mob::projectile::proj(m)?;
        let uuid = pr.owner?;
        Some(Source { id: pr.owner_id, uuid })
    }

    /// The id of a vibration's entity now (it may have been loaded from disk, or be gone).
    fn resolve_source(&self, s: Option<Source>) -> Option<i32> {
        let s = s?;
        if s.id != 0 && self.entity_uuid(s.id) == Some(s.uuid) {
            return Some(s.id);
        }
        self.ent_by_uuid(s.uuid)
    }

    fn source_info(&self, id: i32) -> Option<SourceInfo> {
        // (A noise takes a while: by then they may be in another level, where nobody finds them.)
        if let Some(p) = self.players.get_near(&id) {
            if p.snap.dim != self.dim() {
                return None;
            }
            return Some(SourceInfo { spectator: !p.stirs_blocks(), careful: p.env.sneaking, dampens: false });
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(SourceInfo { spectator: false, careful: m.crouching, dampens: m.ty == crate::game::mob::types_gen::id::WARDEN });
        }
        let e = self.entities.get(&id)?;
        let dampens = match &e.body {
            Body::Item { stack, .. } => tags().item("dampens_vibrations").is_some_and(|t| t.contains(stack.id)),
            _ => false,
        };
        Some(SourceInfo { spectator: false, careful: false, dampens })
    }

    /// `SculkShriekerBlockEntity.tryGetPlayer`: the player behind an entity: itself, the
    /// player steering it, or the player who shot it, wherever they are by now.
    pub(super) fn player_behind(&self, id: Option<i32>) -> Option<i32> {
        let id = id?;
        if self.is_online(id) {
            return Some(id);
        }
        if let Some(g) = self.eng.listeners.guest.filter(|g| g.id == id) {
            return g.owner.filter(|o| g.owner_player && self.is_online(o.id)).map(|o| o.id);
        }
        let m = self.mobs.list.get(&id)?;
        if let Some(&rider) = m.passengers.first() {
            // `getControllingPassenger`: the first passenger, when it is a player.
            if self.players.contains_key(&rider) {
                return Some(rider);
            }
        }
        let pr = crate::game::mob::projectile::proj(m)?;
        (pr.owner_player && self.is_online(pr.owner_id)).then_some(pr.owner_id)
    }

    /// `SculkShriekerBlockEntity.getLastDamagingEntity`: who last hit an armor stand, a
    /// painting, an item frame or a leash knot; the entity itself otherwise. (Vanilla asks
    /// when the vibration arrives; by then a broken one is gone here.)
    fn last_damaging(&self, id: i32) -> i32 {
        use crate::game::mob::types_gen::{base, id as ty};
        let Some(m) = self.mobs.list.get(&id) else { return id };
        let blames = m.ty == ty::ARMOR_STAND || m.t.is_a(base::BLOCKATTACHEDENTITY);
        m.last_damage.filter(|_| blames).and_then(|d| d.attacker).unwrap_or(id)
    }

    // ---------- hearing (VibrationSystem.Listener.handleGameEvent) ----------

    /// `VibrationSystem.User.isValidVibration`.
    fn valid_vibration(&self, user: User, ev: GameEvent, ctx: GameCtx) -> bool {
        if !ev.is(user.listens()) {
            return false;
        }
        if let Some(info) = ctx.source.and_then(|id| self.source_info(id)) {
            if info.spectator {
                return false;
            }
            if info.careful && ev.is(EvTag::IgnoreVibrationsSneaking) {
                // The `avoid_vibration` advancement trigger: see `avoided_vibration`.
                return false;
            }
            if info.dampens {
                return false;
            }
        }
        match ctx.state {
            Some(s) => !block_in_tag("dampens_vibrations", s),
            None => true,
        }
    }

    /// `VibrationSystem.Listener.isOccluded`: wool between the two block centres, whichever
    /// side the vibration starts from.
    fn vibration_occluded(&self, origin: [f64; 3], dest: [f64; 3]) -> bool {
        let Some(wool) = tags().block("occludes_vibration_signals") else { return false };
        let from = [origin[0].floor() + 0.5, origin[1].floor() + 0.5, origin[2].floor() + 0.5];
        let to = [dest[0].floor() + 0.5, dest[1].floor() + 0.5, dest[2].floor() + 0.5];
        const NUDGE: f64 = 1.0e-5_f32 as f64;
        for (dx, dy, dz) in place::DIRS {
            let nudged = [from[0] + dx as f64 * NUDGE, from[1] + dy as f64 * NUDGE, from[2] + dz as f64 * NUDGE];
            let blocked = traverse_blocks(nudged, to, |p| wool.contains(registry().block_index(self.bs(p))));
            if !blocked {
                return false;
            }
        }
        true
    }

    /// The sneaking player `isValidVibration` turned away, when the listener counts for the
    /// `avoid_vibration` advancement trigger (`canTriggerAvoidVibration`).
    fn avoided_vibration(&self, user: User, ev: GameEvent, ctx: GameCtx) -> Option<i32> {
        let id = ctx.source.filter(|id| self.players.get_near(id).is_some())?;
        let info = self.source_info(id)?;
        (user.triggers_avoid_vibration() && ev.is(user.listens()) && !info.spectator && info.careful && ev.is(EvTag::IgnoreVibrationsSneaking)).then_some(id)
    }

    fn block_hears(&mut self, p: P, ev: GameEvent, ctx: GameCtx, pos: [f64; 3]) {
        let Some(l) = self.eng.listeners.blocks.get(&p) else { return };
        let Some(user) = l.kind.user() else { return };
        let kind = l.kind;
        if l.data.current.is_some() {
            return;
        }
        if !self.valid_vibration(user, ev, ctx) {
            if let Some(id) = self.avoided_vibration(user, ev, ctx) {
                self.adv_player(id, super::commands::triggers::kind::AVOID_VIBRATION);
            }
            return;
        }
        let dest = center(p);
        if !self.block_can_receive(p, kind, block_of_pos(pos), ev, ctx) || self.vibration_occluded(pos, dest) {
            return;
        }
        self.schedule_block_vibration(p, ev, ctx, pos);
    }

    /// `VibrationSystem.Listener.scheduleVibration` (also `forceScheduleVibration`, which
    /// skips the checks above: a mob standing on a sensor).
    pub(super) fn schedule_block_vibration(&mut self, p: P, ev: GameEvent, ctx: GameCtx, origin: [f64; 3]) {
        let dest = center(p);
        let distance = ((origin[0] - dest[0]).powi(2) + (origin[1] - dest[1]).powi(2) + (origin[2] - dest[2]).powi(2)).sqrt() as f32;
        let info = Info { event: ev, distance, pos: origin, source: self.source_of(ctx.source), projectile_owner: self.projectile_owner(ctx.source) };
        let now = self.game_time() as i64;
        let ls = &mut self.eng.listeners;
        if let Some(l) = ls.blocks.get_mut(&p) {
            l.data.selector.add_candidate(info, now);
            l.dirty = true;
            ls.queue(p);
        }
    }

    /// `Allay.JukeboxListener`: straight away, through walls.
    fn mob_hears_music(&mut self, id: i32, playing: bool, p: P) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let ears = block_of_pos([m.pos[0], m.pos[1] + m.eye_height(), m.pos[2]]);
        let r = GameEvent::JukeboxPlay.radius() as i64;
        if dist_sq(ears, p) <= r * r {
            let b = m.b;
            b.on_jukebox(m, p, playing);
        }
    }

    fn mob_hears(&mut self, id: i32, ev: GameEvent, ctx: GameCtx, pos: [f64; 3]) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        let Some(user) = m.b.vibration_user() else { return };
        if m.vibration.as_ref().is_some_and(|d| d.current.is_some()) {
            return;
        }
        if !self.valid_vibration(user, ev, ctx) {
            if let Some(id) = self.avoided_vibration(user, ev, ctx) {
                self.adv_player(id, super::commands::triggers::kind::AVOID_VIBRATION);
            }
            return;
        }
        let dest = [m.pos[0], m.pos[1] + m.eye_height(), m.pos[2]];
        let src = block_of_pos(pos);
        // The entity behind the event, as mobs see entities (no scene is built for this: it
        // runs for every event in a listening mob's range).
        let source = ctx.source.and_then(|s| match self.players.get(&s) {
            Some(p) => Some(super::mobs::player_ent(p, self.world.game_time())),
            None => self.mobs.list.get(&s).map(|m| super::mobs::mob_ent(m)),
        });
        let heard = crate::game::vibration::Heard { event: ev, pos: src, source: source.as_ref(), in_border: self.border_contains(self.dim(), src) };
        if !m.b.can_receive_vibration(m, &heard) || self.vibration_occluded(pos, dest) {
            return;
        }
        let behind = ctx.source.map(|s| self.last_damaging(s));
        let distance = ((pos[0] - dest[0]).powi(2) + (pos[1] - dest[1]).powi(2) + (pos[2] - dest[2]).powi(2)).sqrt() as f32;
        let info = Info { event: ev, distance, pos, source: self.source_of(behind), projectile_owner: self.projectile_owner(ctx.source) };
        let now = self.game_time() as i64;
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.vibration.get_or_insert_with(Default::default).selector.add_candidate(info, now);
        }
    }

    // ---------- the block entity tick (VibrationSystem.Ticker) ----------

    /// The vibration particle from `origin` towards a listener (`ServerLevel.sendParticles`
    /// with count 1): how many players got it.
    fn send_vibration_particle(&self, dest: VibrationDest, arrival: i32, origin: [f64; 3], dest_pos: [f64; 3]) -> usize {
        let mut java: Option<Arc<CmdEvent>> = None;
        let mut bedrock: Option<Arc<[u8]>> = None;
        let mut n = 0;
        for p in self.players.values() {
            let (dx, dy, dz) = (p.snap.pos.x - origin[0], p.snap.pos.y - origin[1], p.snap.pos.z - origin[2]);
            if dx * dx + dy * dy + dz * dz >= 32.0 * 32.0 {
                continue;
            }
            n += 1;
            if p.snap.edition == Edition::Java {
                let ev = java.get_or_insert_with(|| {
                    let particle = crate::game::particle::vibration(dest, arrival);
                    Arc::new(CmdEvent::Particle { particle, force: false, pos: origin, delta: [0.0; 3], speed: 0.0, count: 1 })
                });
                p.send(Event::Cmd(ev.clone()));
            } else {
                // Bedrock's vibration signal: from, to, and how long it flies (Geyser's
                // mapping of the Java particle).
                let body = bedrock.get_or_insert_with(|| {
                    let vec3 = |v: [f64; 3]| {
                        let mut c = Compound::new();
                        c.insert("type", Tag::String("vec3".into()));
                        c.insert("x", Tag::Float(v[0] as f32));
                        c.insert("y", Tag::Float(v[1] as f32));
                        c.insert("z", Tag::Float(v[2] as f32));
                        Tag::Compound(c)
                    };
                    let mut tag = Compound::new();
                    tag.insert("origin", vec3(origin));
                    tag.insert(
                        "target",
                        match dest {
                            // BDS 1.26.71: the signal follows the listener.
                            VibrationDest::Entity { id, .. } => {
                                let mut c = Compound::new();
                                c.insert("type", Tag::String("actor".into()));
                                c.insert("uniqueID", Tag::Long(id as i64));
                                c.insert("attachPos", Tag::Int(3));
                                Tag::Compound(c)
                            }
                            _ => vec3(dest_pos),
                        },
                    );
                    tag.insert("speed", Tag::Float(20.0));
                    tag.insert("timeToLive", Tag::Float(arrival as f32 / 20.0));
                    bedrock_nbt_body(&tag)
                });
                p.send(Event::BedrockLevelEventNbt { pos: origin, id: BEDROCK_VIBRATION_SIGNAL, body: body.clone() });
            }
        }
        n
    }

    /// A Bedrock `LevelEventGeneric` for the Bedrock players within `range` of `at`.
    pub(super) fn bedrock_event_nbt(&self, at: [f64; 3], range: f64, id: i32, tag: impl FnOnce() -> Compound) {
        let mut body: Option<Arc<[u8]>> = None;
        let mut tag = Some(tag);
        for p in self.players.values() {
            let (dx, dy, dz) = (p.snap.pos.x - at[0], p.snap.pos.y - at[1], p.snap.pos.z - at[2]);
            if p.snap.edition == Edition::Bedrock && dx * dx + dy * dy + dz * dz <= range * range {
                let body = body.get_or_insert_with(|| bedrock_nbt_body(&(tag.take().unwrap())()));
                p.send(Event::BedrockLevelEventNbt { pos: at, id, body: body.clone() });
            }
        }
    }

    /// `VibrationSystem.Ticker.tick` up to the arrival: picks the vibration heard last tick,
    /// sends its particle and counts down. Returns the vibration that arrives now (the
    /// caller hands it to the listener and clears `current` when it was taken), and whether
    /// the data changed.
    fn vibration_step(&mut self, data: &mut Data, user: User, dest: VibrationDest, dest_pos: [f64; 3]) -> (Option<Info>, bool) {
        let now = self.game_time() as i64;
        let mut changed = false;
        if data.current.is_none() {
            if let Some(v) = data.selector.chosen(now).cloned() {
                data.travel_time = user.travel_time(v.distance);
                self.send_vibration_particle(dest, data.travel_time, v.pos, dest_pos);
                data.current = Some(v);
                data.selector.start_over();
                changed = true;
            }
        }
        let Some(cur) = data.current.clone() else { return (None, changed) };
        changed |= data.travel_time > 0;
        if data.reload_particle {
            // `tryReloadVibrationParticle`: loaded mid-flight, the particle starts from as
            // far along as the vibration is.
            let initial = user.travel_time(cur.distance);
            let alpha = if initial > 0 { 1.0 - data.travel_time as f64 / initial as f64 } else { 1.0 };
            let at = [0, 1, 2].map(|i| cur.pos[i] + alpha * (dest_pos[i] - cur.pos[i]));
            if self.send_vibration_particle(dest, data.travel_time, at, dest_pos) > 0 {
                data.reload_particle = false;
            }
        }
        data.travel_time = (data.travel_time - 1).max(0);
        if data.travel_time <= 0 { (Some(cur), changed) } else { (None, changed) }
    }

    /// `areAdjacentChunksTicking`.
    fn adjacent_chunks_ticking(&self, p: P) -> bool {
        let c = ChunkPos::of_block(p[0], p[2]);
        (-1..=1).all(|dx| (-1..=1).all(|dz| self.chunk_ticks(ChunkPos { x: c.x + dx, z: c.z + dz })))
    }

    fn tick_block_vibration(&mut self, p: P) {
        let Some(l) = self.eng.listeners.blocks.get_mut(&p) else { return };
        let Some(user) = l.kind.user() else { return };
        let kind = l.kind;
        let mut data = std::mem::take(&mut l.data);
        let (arrived, mut changed) = self.vibration_step(&mut data, user, VibrationDest::Block(p), center(p));
        // Back in place before the listener reacts: while it does, its vibration still counts
        // as on its way, so it does not hear its own reaction (vanilla clears
        // `currentVibration` after `onReceiveVibration`).
        match self.eng.listeners.blocks.get_mut(&p) {
            Some(l) => l.data = data,
            None => return,
        }
        if let Some(v) = arrived {
            // `receiveVibration`.
            if user.needs_adjacent_chunks() && !self.adjacent_chunks_ticking(p) {
                // Not now: it waits at the listener for the neighbours to tick.
                changed = false;
            } else {
                let origin = block_of_pos(v.pos);
                let distance = (dist_sq(origin, p) as f64).sqrt() as f32;
                let source = self.resolve_source(v.source);
                let owner = self.resolve_source(v.projectile_owner);
                self.block_receives(p, kind, origin, v.event, source, owner, distance);
                if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
                    l.data.current = None;
                }
                changed = true;
            }
        }
        if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
            l.dirty |= changed;
        }
    }

    fn tick_mob_vibration(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let Some(user) = m.b.vibration_user() else { return };
        if m.removed || m.vibration.as_ref().is_none_or(|d| d.idle()) {
            return;
        }
        let y_offset = m.eye_height();
        let dest_pos = [m.pos[0], m.pos[1] + y_offset, m.pos[2]];
        let mut data = m.vibration.take().unwrap();
        let (arrived, _) = self.vibration_step(&mut data, user, VibrationDest::Entity { id, y_offset: y_offset as f32 }, dest_pos);
        match self.mobs.list.get_mut(&id) {
            Some(m) => m.vibration = Some(data),
            None => return,
        }
        if let Some(v) = arrived {
            let origin = block_of_pos(v.pos);
            let distance = (dist_sq(origin, block_of_pos(dest_pos)) as f64).sqrt() as f32;
            let source = self.resolve_source(v.source);
            let owner = self.resolve_source(v.projectile_owner);
            self.with_mob(id, |m, cx| {
                let b = m.b;
                b.on_vibration(m, cx, origin, v.event, source, owner, distance);
                if let Some(d) = m.vibration.as_mut() {
                    d.current = None;
                }
            });
        }
    }

    /// One tick of every listener with work to do (vanilla ticks them as block entities and
    /// in the mobs' own ticks).
    pub(super) fn tick_listeners(&mut self) {
        if !self.eng.listeners.active.is_empty() {
            let mut active = std::mem::take(&mut self.eng.listeners.active);
            active.sort_by_cached_key(|p| self.eng.listeners.blocks.get(p).map(|l| (l.turn, *p)));
            let mut keep = Vec::with_capacity(active.len());
            let border = self.world.border();
            for p in active {
                let Some(l) = self.eng.listeners.blocks.get(&p) else { continue };
                // `LevelChunk.isTicking`: they wait while they are outside the world border.
                if !border.contains_block(p) {
                    keep.push(p);
                    continue;
                }
                let kind = l.kind;
                self.turn_of_block(p);
                if kind == BlockListener::Catalyst {
                    self.catalyst_tick(p);
                } else {
                    self.tick_block_vibration(p);
                }
                match self.eng.listeners.blocks.get_mut(&p) {
                    Some(l) if !l.idle() => keep.push(p),
                    Some(l) => l.queued = false,
                    None => {}
                }
            }
            // Listeners that heard something during this pass queued themselves meanwhile.
            keep.append(&mut self.eng.listeners.active);
            self.eng.listeners.active = keep;
        }
        if !self.eng.listeners.mobs.is_empty() {
            let mobs = self.eng.listeners.mobs.clone();
            let mut gone = false;
            for id in mobs {
                if self.mobs.list.get(&id).is_none_or(|m| m.removed) {
                    gone = true;
                } else {
                    self.tick_mob_vibration(id);
                }
            }
            if gone {
                let list = &self.mobs.list;
                self.eng.listeners.mobs.retain(|id| list.get(id).is_some_and(|m| !m.removed));
            }
        }
        if self.tick % 20 == 0 {
            self.store_listeners();
        }
    }

    /// A mob with a vibration system joined the level (`add_mob` calls this).
    pub(super) fn register_listening_mob(&mut self, id: i32) {
        if !self.eng.listeners.mobs.contains(&id) {
            self.eng.listeners.mobs.push(id);
        }
    }

    // ---------- block entities coming and going ----------

    /// Block entities that started ticking (their chunk came into a player's range, or the
    /// block was placed): the listening ones are read from their chunk and kept here; the
    /// rest (machines) is returned.
    pub(super) fn listeners_arrived(&mut self, fresh: Vec<P>) -> Vec<P> {
        let mut rest = Vec::with_capacity(fresh.len());
        for p in fresh {
            let state = self.bs(p);
            let Some(kind) = BlockListener::of_name(registry().block_of(state).name) else {
                rest.push(p);
                continue;
            };
            if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
                if !std::mem::take(&mut l.placed) || l.dirty || !l.idle() {
                    continue;
                }
                self.forget_listener(p);
            }
            let be = self.world.block_entity(p[0], p[1], p[2]);
            let be = be.as_ref();
            let mut l = Listener { kind, data: Data::default(), last_frequency: 0, warning_level: 0, cursors: Vec::new(), dirty: false, queued: false, turn: self.world.turn_at(p).unwrap_or(u64::MAX), placed: false };
            match kind {
                BlockListener::Sensor | BlockListener::Calibrated => {
                    l.last_frequency = be.and_then(|c| c.int("last_vibration_frequency")).unwrap_or(0) as i32;
                    l.data = Data::load(be.and_then(|c| c.get("listener")));
                }
                BlockListener::Shrieker => {
                    l.warning_level = be.and_then(|c| c.int("warning_level")).unwrap_or(0) as i32;
                    l.data = Data::load(be.and_then(|c| c.get("listener")));
                }
                BlockListener::Catalyst => l.cursors = super::sculk::load_cursors(be),
            }
            if l.data.idle() {
                l.data.reload_particle = false;
            }
            let idle = l.idle();
            let ls = &mut self.eng.listeners;
            ls.blocks.insert(p, l);
            // Kept in position order, so who hears an event first never depends on the
            // order the chunks were loaded in.
            let list = ls.by_chunk.entry((p[0] >> 4, p[2] >> 4)).or_default();
            let at = list.partition_point(|q| *q < p);
            list.insert(at, p);
            if !idle {
                ls.queue(p);
            }
        }
        rest
    }

    /// The listeners that are not among the ticking block entities any more.
    pub(super) fn listeners_outside(&self, active: &rustc_hash::FxHashSet<P>) -> Vec<P> {
        if self.eng.listeners.blocks.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<P> = self.eng.listeners.blocks.keys().filter(|p| !active.contains(*p)).copied().collect();
        out.sort_unstable();
        out
    }

    /// A block entity stopped ticking (out of every player's range, or its block is gone):
    /// a listener is written back to its chunk and forgotten.
    pub(super) fn listener_left(&mut self, p: P) {
        if !self.eng.listeners.blocks.contains_key(&p) {
            return;
        }
        self.store_listener(p);
        self.forget_listener(p);
    }

    /// Drop a listener without saving it (its block was replaced).
    pub(super) fn forget_listener(&mut self, p: P) {
        let ls = &mut self.eng.listeners;
        if ls.blocks.remove(&p).is_none() {
            return;
        }
        let key = (p[0] >> 4, p[2] >> 4);
        if let Some(list) = ls.by_chunk.get_mut(&key) {
            list.retain(|q| *q != p);
            if list.is_empty() {
                ls.by_chunk.remove(&key);
            }
        }
        ls.active.retain(|q| *q != p);
        // Whatever stands there next is a new block entity to the ticker list.
        if self.ticking.remove(&p) {
            self.tickers_seen = u32::MAX;
        }
    }

    /// The block at `p` has read data (a command's, a template's): one that listens goes by them, and what it
    /// heard until then is forgotten.
    pub(super) fn listener_loaded(&mut self, p: P) {
        if self.eng.listeners.blocks.contains_key(&p) {
            self.forget_listener(p);
            self.listeners_arrived(vec![p]);
        }
        self.gateway_read(p);
    }

    /// Write a changed listener into its chunk, if its block is still there.
    pub(super) fn store_listener(&mut self, p: P) {
        let Some(l) = self.eng.listeners.blocks.get_mut(&p) else { return };
        if !l.dirty {
            return;
        }
        l.dirty = false;
        let kind = l.kind;
        if BlockListener::of_name(registry().block_of(self.world.get_block(p[0], p[1], p[2])).name) != Some(kind) {
            return;
        }
        let l = &self.eng.listeners.blocks[&p];
        // Keep what else the block entity holds (components from the item it was placed with).
        let mut c = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
        match kind {
            BlockListener::Sensor | BlockListener::Calibrated => {
                c.insert("last_vibration_frequency", Tag::Int(l.last_frequency));
                c.insert("listener", Tag::Compound(l.data.save()));
            }
            BlockListener::Shrieker => {
                c.insert("warning_level", Tag::Int(l.warning_level));
                c.insert("listener", Tag::Compound(l.data.save()));
            }
            BlockListener::Catalyst => c.insert("cursors", super::sculk::save_cursors(&l.cursors)),
        }
        self.world.set_block_entity_quiet(p[0], p[1], p[2], kind.id(), c);
    }

    /// Write every changed listener of the active level into its chunk (autosave, shutdown).
    pub(super) fn store_listeners(&mut self) {
        let mut dirty: Vec<P> = self.eng.listeners.blocks.iter().filter(|(_, l)| l.dirty).map(|(p, _)| *p).collect();
        dirty.sort_unstable();
        for p in dirty {
            self.store_listener(p);
        }
    }
}

/// `BlockGetter.traverseBlocks`: walk the blocks a line passes through, in order, until
/// `hit` says stop. True if it did.
pub(super) fn traverse_blocks(from: [f64; 3], to: [f64; 3], mut hit: impl FnMut(P) -> bool) -> bool {
    if from == to {
        return false;
    }
    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
    let t = [lerp(-1.0e-7, to[0], from[0]), lerp(-1.0e-7, to[1], from[1]), lerp(-1.0e-7, to[2], from[2])];
    let f = [lerp(-1.0e-7, from[0], to[0]), lerp(-1.0e-7, from[1], to[1]), lerp(-1.0e-7, from[2], to[2])];
    let mut cur = [f[0].floor() as i32, f[1].floor() as i32, f[2].floor() as i32];
    if hit(cur) {
        return true;
    }
    let d = [t[0] - f[0], t[1] - f[1], t[2] - f[2]];
    let sign = d.map(|v| if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 });
    let step = [0, 1, 2].map(|i| if sign[i] == 0 { f64::MAX } else { sign[i] as f64 / d[i] });
    let frac = |v: f64| v - v.floor();
    let mut tm = [0, 1, 2].map(|i| step[i] * if sign[i] > 0 { 1.0 - frac(f[i]) } else { frac(f[i]) });
    while tm[0] <= 1.0 || tm[1] <= 1.0 || tm[2] <= 1.0 {
        let axis = if tm[0] < tm[1] {
            if tm[0] < tm[2] { 0 } else { 2 }
        } else if tm[1] < tm[2] {
            1
        } else {
            2
        };
        cur[axis] += sign[axis];
        tm[axis] += step[axis];
        if hit(cur) {
            return true;
        }
    }
    false
}

/// Bedrock level event 2027: a vibration signal flying to its listener.
const BEDROCK_VIBRATION_SIGNAL: i32 = 2027;

/// The data of a Bedrock `LevelEventGeneric`: the compound's tags without the root's type
/// and name.
pub(super) fn bedrock_nbt_body(tag: &Compound) -> Arc<[u8]> {
    let mut nbt = Vec::new();
    crate::nbt::write_bedrock_network(tag, &mut nbt);
    nbt[2..].into()
}
