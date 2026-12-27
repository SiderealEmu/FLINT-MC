//! Leads in the world: what players do with them, and what a lead needs from the
//! simulation (the entities themselves are in `mob::leash`, the knot in
//! `mob::decor::knot`).
//!
//! Who is tied to whom is kept only on the leashed entity, so "everything tied to X" is a
//! walk over the level's mobs. That walk happens only when a player clicks with leads in
//! play or a lead comes off, never in a tick.

use super::plugin_creatures::LeadTo;
use super::sections::turn;
use super::update::P;
use super::*;
use crate::game::mob::leash::{self, Note};
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::{Leash, Mob, decor, kinds::Interact};

fn box_center(b: &Aabb) -> [f64; 3] {
    [b.min[0] + (b.max[0] - b.min[0]) * 0.5, b.min[1] + (b.max[1] - b.min[1]) * 0.5, b.min[2] + (b.max[2] - b.min[2]) * 0.5]
}

/// `Vec3.atCenterOf`.
fn block_center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

/// The middle of a knot's box on a fence block.
fn knot_center(p: P) -> [f64; 3] {
    let at = leash::knot_pos(p);
    [at[0], at[1] + leash::KNOT_HEIGHT / 2.0, at[2]]
}

/// `isAlive`: there, and for the living not dead.
fn is_alive(m: &Mob) -> bool {
    if m.t.has(mob::MobType::LIVING) { m.alive() } else { !m.removed }
}

impl Sim {
    /// The middle of an entity's box (a player's or a mob's).
    fn leash_center(&self, id: i32) -> Option<[f64; 3]> {
        if let Some(p) = self.players.get(&id) {
            return Some([p.snap.pos.x, p.snap.pos.y + p.height() / 2.0, p.snap.pos.z]);
        }
        self.mobs.list.get(&id).filter(|m| !m.removed).map(|m| box_center(&m.bb()))
    }

    /// `Leashable.leashableInArea` for "held by `holder`": the entities tied to it whose
    /// boxes touch the 32-block cube around a point, in the order vanilla finds them.
    pub(super) fn leashed_to(&self, holder: i32, around: [f64; 3]) -> Vec<i32> {
        let area = Aabb { min: [around[0] - 16.0, around[1] - 16.0, around[2] - 16.0], max: [around[0] + 16.0, around[1] + 16.0, around[2] + 16.0] };
        self.mobs.list.near(&area).into_iter().filter(|m| m.leash.and_then(|l| l.holder()) == Some(holder)).map(|m| m.id).collect()
    }

    /// `canHaveALeashAttachedTo`: not itself, within the lead's length of the holder's
    /// middle, and of a kind that takes a lead.
    fn can_leash_at(&self, mob: i32, holder: i32, holder_center: [f64; 3]) -> bool {
        if mob == holder {
            return false;
        }
        let Some(m) = self.mobs.list.get(&mob) else { return false };
        let c = box_center(&m.bb());
        let d = ((c[0] - holder_center[0]).powi(2) + (c[1] - holder_center[1]).powi(2) + (c[2] - holder_center[2]).powi(2)).sqrt();
        d <= leash::distances(m.ty).0 && leash::can_be_leashed(m)
    }

    pub(super) fn can_leash_to(&self, mob: i32, holder: i32) -> bool {
        self.leash_center(holder).is_some_and(|c| self.can_leash_at(mob, holder, c))
    }

    /// `setLeashedTo(holder, true)`: tie an entity to a player, a mob or a knot.
    pub(super) fn leash_to(&mut self, mob: i32, holder: i32) {
        if mob == holder {
            return;
        }
        let to = if let Some(p) = self.players.get(&holder) {
            Leash::Entity(holder, p.snap.uuid)
        } else if let Some(h) = self.mobs.list.get(&holder) {
            match decor::hang(h) {
                Some(k) if h.ty == ty::LEASH_KNOT => Leash::Tied(holder, k.pos),
                _ => Leash::Entity(holder, h.uuid),
            }
        } else {
            return;
        };
        let Some(m) = self.mobs.list.get_mut(&mob) else { return };
        let (old, riding) = leash::attach(m, to);
        if riding {
            self.stop_riding(mob);
        }
        if let Some(old) = old {
            self.leash_freed(old);
        }
    }

    /// `dropLeash` (the lead falls as an item) or `removeLeash` (it is just gone).
    pub(super) fn leash_drop(&mut self, mob: i32, drop_lead: bool) {
        let Some(m) = self.mobs.list.get_mut(&mob) else { return };
        let Some(holder) = leash::release(m) else { return };
        let pos = m.pos;
        if drop_lead {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(pos, vel, Body::Item { stack: leash::lead(), pickup_delay: 10 });
        }
        self.leash_freed(holder);
    }

    /// `notifyLeasheeRemoved`: a knot with nothing tied to it any more goes away.
    pub(super) fn leash_freed(&mut self, holder: i32) {
        let Some(k) = self.mobs.list.get(&holder).filter(|m| m.ty == ty::LEASH_KNOT && !m.removed) else { return };
        let c = box_center(&k.bb());
        if self.leashed_to(holder, c).is_empty()
            && let Some(k) = self.mobs.list.get_mut(&holder)
        {
            k.removed = true;
        }
    }

    /// `LeashFenceKnotEntity.getKnot`: the knot on a fence block.
    pub(super) fn knot_at(&self, pos: P) -> Option<i32> {
        self.mobs.list.of_kind(ty::LEASH_KNOT).find(|m| decor::hang(m).is_some_and(|h| h.pos == pos)).map(|m| m.id)
    }

    /// `LeashFenceKnotEntity.getOrCreateKnot`.
    pub(super) fn knot_on(&mut self, pos: P) -> i32 {
        if let Some(k) = self.knot_at(pos) {
            return k;
        }
        let id = self.alloc_id();
        let m = Mob::new(ty::LEASH_KNOT, id, leash::knot_pos(pos), mob::SpawnReason::Triggered);
        self.add_mob(m)
    }

    /// The knot on the fence at `pos` that a plugin ties `mob` to.
    pub(super) fn knot_for(&mut self, mob: i32, pos: P) -> Result<i32, String> {
        if !decor::knot::is_fence(self.bs(pos)) {
            return Err(format!("there is no fence at {} {} {}", pos[0], pos[1], pos[2]));
        }
        if !self.can_leash_at(mob, 0, knot_center(pos)) {
            return Err("too far away for a lead".into());
        }
        Ok(self.knot_on(pos))
    }

    /// A sound where an entity is, in its own sound category (`Entity.playSound`). Bedrock's
    /// comes from the entity's middle.
    fn leash_sound(&mut self, java: &'static str, bedrock: &'static str, at: i32) {
        let Some(m) = self.mobs.list.get(&at) else { return };
        let (pos, source, entity, c) = (m.pos, m.b.sound_source(m), m.t.bedrock, box_center(&m.bb()));
        if !m.silent {
            self.broadcast(Event::MobSound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0, source, entity, baby: false, block: 0 });
        }
        if !bedrock.is_empty() {
            self.bedrock_leash_sound(bedrock, c);
        }
    }

    /// What Bedrock hears of a lead: a sound of no entity (BDS 1.26.71).
    fn bedrock_leash_sound(&mut self, name: &'static str, pos: [f64; 3]) {
        self.broadcast_near(pos, 64.0, Event::LevelSound { pos, name, extra: -1, state: 0, entity: "" });
    }

    /// `LeadItem.bindPlayerMobs`: a click on a fence ties everything the player holds
    /// (within reach of the fence) to a knot on it. False when nothing was tied.
    pub(super) fn bind_player_mobs(&mut self, player: i32, pos: P) -> bool {
        let held = self.leashed_to(player, block_center(pos));
        if held.is_empty() {
            return false;
        }
        // The knot is made only if something can be tied to it (vanilla makes it and
        // throws it away again otherwise).
        let existing = self.knot_at(pos);
        let c = knot_center(pos);
        let fit: Vec<i32> = held.into_iter().filter(|&id| self.can_leash_at(id, existing.unwrap_or(0), c)).collect();
        if fit.is_empty() {
            return false;
        }
        let fit: Vec<i32> = fit.into_iter().filter(|&id| self.plugin_lead(player, id, Some(LeadTo::Fence(pos)))).collect();
        if fit.is_empty() {
            // (A plugin keeps them in hand: the click does nothing else either.)
            return true;
        }
        let knot = self.knot_on(pos);
        for id in fit {
            self.leash_to(id, knot);
        }
        self.leash_sound("item.lead.tied", "", knot);
        self.bedrock_leash_sound("leashknot.place", block_center(pos));
        self.game_event_at(GameEvent::BlockAttach, pos, GameCtx::by(player));
        true
    }

    /// `dropAllLeashConnections`: every lead on an entity comes off, the one it is held
    /// by and the ones it holds. False when it had none.
    pub(super) fn drop_all_leash_connections(&mut self, entity: i32, by: Option<i32>) -> bool {
        let Some(c) = self.leash_center(entity) else { return false };
        let mut may = |s: &mut Sim, id: i32| by.is_none_or(|p| s.plugin_lead(p, id, None));
        let held: Vec<i32> = self.leashed_to(entity, c).into_iter().filter(|&id| may(self, id)).collect();
        let mut dropped = !held.is_empty();
        if self.mobs.list.get(&entity).is_some_and(|m| m.leash.is_some_and(|l| l.holder().is_some())) && may(self, entity) {
            self.leash_drop(entity, true);
            dropped = true;
        }
        for id in held {
            self.leash_drop(id, true);
        }
        if dropped {
            self.entity_game_event_by(GameEvent::Shear, entity, by);
        }
        dropped
    }

    /// `shearOffAllLeashConnections`: the same with the snip of shears.
    pub(super) fn shear_off_leashes(&mut self, entity: i32, by: Option<i32>) -> bool {
        let Some(at) = self.entity_position(entity) else { return false };
        let source = match self.mobs.list.get(&entity) {
            Some(m) if by.is_none() => m.b.sound_source(m),
            _ => 7,
        };
        if !self.drop_all_leash_connections(entity, by) {
            return false;
        }
        let pos = block_center([at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32]);
        self.broadcast(Event::MobSound { java: "item.shears.snip", bedrock: "shear", pos, volume: 1.0, pitch: 1.0, source, entity: "", baby: false, block: 0 });
        true
    }

    /// `Entity.interact` on another player: players wear no lead, but shears cut the ones
    /// they hold (`shearOffAllLeashConnections`), and the shears wear by one.
    pub(super) fn interact_player(&mut self, id: i32, target: i32, hand: u8) {
        let (Some(p), Some(t)) = (self.players.get(&id), self.players.get(&target)) else { return };
        if id == target || p.dead || p.gamemode == 3 || t.gamemode == 3 {
            return;
        }
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let item = &p.inv.slots[slot];
        if !p.reaches_entity(&t.bb(), 3.0) || item.is_empty() {
            return;
        }
        if item.info().name != "shears" {
            if self.equip_other(id, target, hand) {
                self.swing(id);
            }
            return;
        }
        let creative = p.gamemode == 1;
        if !self.shear_off_leashes(target, Some(id)) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        if !creative {
            super::damage_item(p, slot, 1);
        }
        self.swing(id);
    }

    /// `ShearDispenseBehavior.tryShearEntity`, the leads part: shears from a dispenser cut
    /// the leads of the first entity in the block in front that has any.
    pub(super) fn dispenser_cuts_leads(&mut self, block: P) -> bool {
        let area =
            Aabb { min: [block[0] as f64, block[1] as f64, block[2] as f64], max: [block[0] as f64 + 1.0, block[1] as f64 + 1.0, block[2] as f64 + 1.0] };
        let mobs = self.mobs.list.near(&area).into_iter().map(|m| (turn(&m.listed, m.pos), m.id));
        let players = self.players.values().filter(|p| p.gamemode != 3 && p.bb().intersects(&area)).map(|p| (turn(&p.listed, p.feet()), p.snap.id));
        let mut there: Vec<_> = mobs.chain(players).collect();
        there.sort_unstable();
        there.into_iter().map(|t| t.1).any(|id| self.shear_off_leashes(id, None))
    }

    /// A click on an entity, as far as leads go: on a knot, on a mob (alive: a dead one
    /// takes no clicks) or on a boat. None when the click is about something else.
    pub(super) fn leash_click(&mut self, player: i32, target: i32, item: &ItemStack) -> Option<Interact> {
        let m = self.mobs.list.get(&target).filter(|m| !m.removed)?;
        if m.ty == ty::LEASH_KNOT {
            return self.knot_interact(player, target, item);
        }
        if !m.t.is_a(base::LEASHABLE) || (m.t.is_a(base::MOB) && !m.alive()) {
            return None;
        }
        self.leash_interact(player, target, item)
    }

    /// The part of `Entity.interact` that is about leads: tie what the player holds to
    /// the entity (sneaking), cut its leads (shears), take its lead off, or put one on.
    fn leash_interact(&mut self, player: i32, target: i32, item: &ItemStack) -> Option<Interact> {
        let p = self.players.get(&player)?;
        let (sneaking, creative) = (p.env.sneaking, p.gamemode == 1);
        let m = self.mobs.list.get(&target).filter(|m| !m.removed)?;
        let leashable = m.t.is_a(base::LEASHABLE);
        let alive = is_alive(m);
        let name = item.info().name;
        if sneaking && leashable && leash::can_be_leashed(m) && alive && !(m.t.has(mob::MobType::LIVING) && m.is_baby()) {
            let c = box_center(&m.bb());
            let mut any = false;
            for id in self.leashed_to(player, c) {
                if self.can_leash_to(id, target) && self.plugin_lead(player, id, Some(LeadTo::Entity(target))) {
                    self.leash_to(id, target);
                    any = true;
                }
            }
            if any {
                let at = self.mobs.list.get(&target).map(|m| m.block_pos())?;
                self.game_event_at(GameEvent::EntityAction, at, GameCtx::by(player));
                self.leash_sound("item.lead.tied", "lead.leash", target);
                return Some(Interact::Success);
            }
        }
        if !item.is_empty() && name == "shears" && self.shear_off_leashes(target, Some(player)) {
            return Some(Interact::Damage(1));
        }
        if !alive || !leashable {
            return None;
        }
        let holder = self.mobs.list.get(&target)?.leash.and_then(|l| l.holder());
        if holder == Some(player) {
            if !self.plugin_lead(player, target, None) {
                return Some(Interact::Success);
            }
            // Creative players get no lead back.
            self.leash_drop(target, !creative);
            self.entity_game_event_by(GameEvent::EntityInteract, target, Some(player));
            self.leash_sound("item.lead.untied", "lead.unleash", target);
            return Some(Interact::Success);
        }
        let held_by_player = holder.is_some_and(|h| self.players.contains_key(&h));
        if !item.is_empty() && name == "lead" && !held_by_player && self.can_leash_to(target, player) {
            if !self.plugin_lead(player, target, Some(LeadTo::Entity(player))) {
                // (Its game has taken the lead out of the hand already.)
                self.resync(player);
                return Some(Interact::Success);
            }
            if holder.is_some() {
                self.leash_drop(target, true);
            }
            self.leash_to(target, player);
            self.leash_sound("item.lead.tied", "lead.leash", target);
            let mut left = item.clone();
            left.shrink(1);
            return Some(Interact::Consume(left));
        }
        None
    }

    /// `LeashFenceKnotEntity.interact`: shears cut everything off the knot; otherwise what
    /// the player holds goes onto the knot, or (not sneaking) what is on the knot goes into
    /// the player's hand.
    fn knot_interact(&mut self, player: i32, knot: i32, item: &ItemStack) -> Option<Interact> {
        let sneaking = self.players.get(&player)?.env.sneaking;
        if !item.is_empty() && item.info().name == "shears" && self.shear_off_leashes(knot, Some(player)) {
            return Some(Interact::Damage(1));
        }
        let mut attached = false;
        for id in self.leashed_to(player, self.leash_center(player)?) {
            if self.can_leash_to(id, knot) && self.plugin_lead(player, id, Some(LeadTo::Entity(knot))) {
                self.leash_to(id, knot);
                attached = true;
            }
        }
        let mut taken = false;
        if !attached && !sneaking {
            let c = self.leash_center(knot)?;
            for id in self.leashed_to(knot, c) {
                if self.can_leash_to(id, player) && self.plugin_lead(player, id, Some(LeadTo::Entity(player))) {
                    self.leash_to(id, player);
                    taken = true;
                }
            }
        }
        if !attached && !taken {
            return None;
        }
        // The knot is gone once the last lead left it; the sound and the event are still
        // where it was.
        if let Some(k) = self.mobs.list.get(&knot) {
            let (pos, entity, gone, fence) = (k.pos, k.t.bedrock, k.removed, decor::hang(k).map(|h| h.pos));
            // Bedrock hears the knot, or the leads taken where the player is.
            if attached && let Some(f) = fence {
                self.bedrock_leash_sound("leashknot.place", block_center(f));
            } else if let Some(c) = self.leash_center(player) {
                self.bedrock_leash_sound("lead.leash", c);
            }
            if gone && let Some(f) = fence {
                self.bedrock_leash_sound("leashknot.break", decor::knot::bedrock_pos(f));
            }
            self.game_event(GameEvent::BlockAttach, pos, GameCtx::by(player));
            self.broadcast(Event::MobSound {
                java: "item.lead.tied",
                bedrock: "",
                pos,
                volume: 1.0,
                pitch: 1.0,
                source: 6,
                entity,
                baby: false,
                block: 0,
            });
        }
        Some(Interact::Success)
    }

    /// What a lead asked for during the turns.
    pub(super) fn leash_note(&mut self, note: Note) {
        match note {
            Note::Tie { mob, pos } => {
                // Still waiting for this knot (not dead or re-tied since).
                if self.mobs.list.get(&mob).is_some_and(|m| !m.removed && m.leash == Some(Leash::Knot(pos))) {
                    let knot = self.knot_on(pos);
                    self.leash_to(mob, knot);
                }
            }
            Note::Freed { holder } => self.leash_freed(holder),
            Note::Carried { holder } => {
                if let Some(m) = self.mobs.list.get_mut(&holder) {
                    mob::kinds::happy_ghast::carries(m);
                }
            }
            Note::Dismount { mob } => self.tied_gets_off(mob),
            Note::Snapped { mob } => {
                self.tied_gets_off(mob);
                if let Some(pos) = self.mobs.list.get(&mob).map(|m| m.pos) {
                    self.mob_drops(pos, mob::leash::lead(), None);
                }
            }
        }
    }

    /// `setLeashedTo` ends with `stopRiding`: one that has turned into another since steps down, too
    /// (the other stands there).
    fn tied_gets_off(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let gone = std::mem::take(&mut m.removed);
        self.stop_riding(id);
        if gone && let Some(m) = self.mobs.list.get_mut(&id) {
            m.removed = true;
        }
    }
}
