//! Beehives and bee nests at work (vanilla `BeehiveBlock`, `BeehiveBlockEntity`): the bees
//! inside, the honey they make, and how they come out: one by one when done, or all at once
//! and angry when someone robs, breaks or burns their home. The bees themselves are in
//! `mob/kinds/bee.rs`.
//!
//! A hive whose chunk ticks keeps a working copy among the spawners (`spawners.rs`), which
//! writes it back at save points and whenever something reads the block entity.

use super::gameevent::GameCtx;
use super::interact::Use;
use super::update::*;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::kind;
use crate::game::mob::goals::may_attack;
use crate::game::mob::kinds::bee;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{self, Mob, view};
use crate::nbt::{Compound, Tag};

/// `MAX_OCCUPANTS`.
const MAX_BEES: usize = 3;
/// `MIN_OCCUPATION_TICKS_NECTAR` and `..._NECTARLESS`.
const STAY_WITH_NECTAR: i32 = 2400;
const STAY_WITHOUT: i32 = 600;

/// `IGNORED_BEE_TAGS`: what a hive does not remember of a bee.
const FORGOTTEN: [&str; 24] = [
    "Air",
    "drop_chances",
    "equipment",
    "Brain",
    "CanPickUpLoot",
    "DeathTime",
    "fall_distance",
    "FallFlying",
    "Fire",
    "HurtTime",
    "LeftHanded",
    "Motion",
    "NoGravity",
    "OnGround",
    "PortalCooldown",
    "Pos",
    "Rotation",
    "sleeping_pos",
    "CannotEnterHiveTicks",
    "TicksSincePollination",
    "CropsGrownSincePollination",
    "hive_pos",
    "Passengers",
    "leash",
];

/// `BeehiveBlockEntity.Occupant`.
#[derive(Clone, Debug, PartialEq)]
struct Occupant {
    entity: Compound,
    ticks: i32,
    min_ticks: i32,
}

impl Occupant {
    fn load(c: &Compound) -> Option<Occupant> {
        let int = |k: &str| c.get(k).and_then(|t| t.as_i64()).unwrap_or(0) as i32;
        Some(Occupant { entity: c.compound("entity_data")?.clone(), ticks: int("ticks_in_hive"), min_ticks: int("min_ticks_in_hive") })
    }
    fn save(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("entity_data", Tag::Compound(self.entity.clone()));
        c.insert("ticks_in_hive", Tag::Int(self.ticks));
        c.insert("min_ticks_in_hive", Tag::Int(self.min_ticks));
        Tag::Compound(c)
    }
    /// `Occupant.of`: a bee as the hive keeps it.
    fn of(m: &Mob, plugins: bool) -> Occupant {
        let mut entity = mob::save::save_known(m, plugins);
        for k in FORGOTTEN.iter().chain(&["UUID"]) {
            entity.remove(k);
        }
        Occupant { entity, ticks: 0, min_ticks: if bee::has_nectar(m) { STAY_WITH_NECTAR } else { STAY_WITHOUT } }
    }
    fn has_nectar(&self) -> bool {
        self.entity.get("HasNectar").and_then(|t| t.as_i64()).unwrap_or(0) != 0
    }
    /// `Occupant.createEntity`: the bee, older by the time it spent inside.
    fn bee(&self, hive: P) -> Option<Mob> {
        let mut c = self.entity.clone();
        for k in FORGOTTEN.iter().chain(&["UUID"]) {
            c.remove(k);
        }
        let mut m = mob::save::load(&c, 0)?;
        if !bee::lives_in_hives(m.ty) {
            return None;
        }
        m.uuid = crate::game::ids::new_uuid();
        m.no_gravity = true;
        if m.ty != ty::BEE {
            return Some(m); // let in by a data pack
        }
        bee::set_hive(&mut m, hive);
        if !m.data.bool(mob::types_gen::meta::AGEABLE_MOB_AGE_LOCKED) {
            let age = m.baby_age;
            m.set_baby_age(if age < 0 { (age + self.ticks).min(0) } else { (age - self.ticks).max(0) });
        }
        m.in_love = (m.in_love - self.ticks).max(0);
        Some(m)
    }
}

/// `BeehiveBlockEntity`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::game::sim) struct Hive {
    bees: Vec<Occupant>,
    flower: Option<P>,
}

impl Hive {
    fn load(be: Option<&Compound>) -> Hive {
        let Some(be) = be else { return Hive::default() };
        let bees = be.list("bees").unwrap_or(&[]).iter().filter_map(|t| Occupant::load(t.as_compound()?)).collect();
        let flower = match be.get("flower_pos") {
            Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        };
        Hive { bees, flower }
    }
    fn save_into(&self, be: &mut Compound) {
        be.insert("bees", Tag::List(10, self.bees.iter().map(Occupant::save).collect()));
        be.remove("flower_pos");
        if let Some(p) = self.flower {
            be.insert("flower_pos", Tag::IntArray(p.to_vec()));
        }
    }
}

/// A working hive, what the chunk holds for it, and what that said.
pub(in crate::game::sim) struct HiveLive {
    now: Hive,
    written: Hive,
    raw: Option<Compound>,
}

impl HiveLive {
    fn load(raw: Option<Compound>) -> HiveLive {
        let now = Hive::load(raw.as_ref());
        HiveLive { written: now.clone(), now, raw }
    }
    /// The chunk's block entity is `raw` now: start over from it if something else wrote it.
    pub(in crate::game::sim) fn sync(&mut self, raw: Option<Compound>) {
        if raw != self.raw {
            *self = HiveLive::load(raw);
        }
    }
    pub(in crate::game::sim) fn full(&self) -> bool {
        self.now.bees.len() >= MAX_BEES
    }
}

/// `BeeReleaseStatus`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::game::sim) enum Release {
    HoneyDelivered,
    Released,
    Emergency,
}

fn center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

#[inline]
pub(in crate::game::sim) fn is_hive(state: u16) -> bool {
    use std::sync::OnceLock;
    static B: OnceLock<[u16; 2]> = OnceLock::new();
    let b = B.get_or_init(|| ["beehive", "bee_nest"].map(|n| registry().block(n).map_or(u16::MAX, |b| kind::block(b.default))));
    b.contains(&kind::block(state))
}

impl Sim {
    fn hive_mut(&mut self, p: P) -> &mut HiveLive {
        if !self.eng.spawners.hive.contains_key(&p) {
            let live = HiveLive::load(self.world.block_entity(p[0], p[1], p[2]));
            self.eng.spawners.hive.insert(p, live);
        }
        self.eng.spawners.hive.get_mut(&p).unwrap()
    }

    /// The bees in the hive at `p`.
    pub(in crate::game::sim) fn hive_count(&mut self, p: P) -> usize {
        self.sync_spawners();
        self.hive_mut(p).now.bees.len()
    }

    /// The same for somebody who only looks: the hive's block entity stays as it is.
    pub(in crate::game::sim) fn bees_in(&self, p: P) -> usize {
        match self.eng.spawners.hive.get(&p) {
            Some(live) => live.now.bees.len(),
            None => self.world.block_entity(p[0], p[1], p[2]).as_ref().and_then(|be| be.list("bees")).map_or(0, |l| l.len()),
        }
    }

    /// `BeehiveBlockEntity.serverTick`.
    pub(super) fn tick_hive(&mut self, p: P, state: u16) {
        let hive = &mut self.hive_mut(p).now;
        if hive.bees.is_empty() {
            return;
        }
        let mut due = Vec::new();
        for (i, b) in hive.bees.iter_mut().enumerate() {
            if b.ticks > b.min_ticks {
                due.push(i);
            }
            b.ticks += 1;
        }
        if !due.is_empty() && !self.bees_stay_in_hive(p) {
            let mut hive = std::mem::take(&mut self.hive_mut(p).now);
            let mut left = Vec::with_capacity(hive.bees.len());
            for (i, b) in std::mem::take(&mut hive.bees).into_iter().enumerate() {
                let how = if b.has_nectar() { Release::HoneyDelivered } else { Release::Released };
                if !due.contains(&i) || self.release_bee(p, state, &b, hive.flower, how).is_none() {
                    left.push(b);
                }
            }
            hive.bees = left;
            self.hive_mut(p).now = hive;
        }
        if !self.hive_mut(p).now.bees.is_empty() && fastrand::f64() < 0.005 {
            self.sound_at([p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], "block.beehive.work", "block.beehive.work", 1.0, 1.0);
        }
    }

    /// The `gameplay/bees_stay_in_hive` environment attribute.
    fn bees_stay_in_hive(&self, p: P) -> bool {
        self.env(Attr::BEES_STAY_IN_HIVE, p).as_bool()
    }

    /// `BeehiveBlockEntity.releaseOccupant`: the bee it let out, None when it stays in.
    fn release_bee(&mut self, p: P, state: u16, b: &Occupant, flower: Option<P>, how: Release) -> Option<i32> {
        if how != Release::Emergency && self.bees_stay_in_hive(p) {
            return None;
        }
        let facing = kind::get_dir(state, "facing").unwrap_or(NORTH);
        let blocked = view::has_shape(self.bs(rel(p, facing)));
        if blocked && how != Release::Emergency {
            return None;
        }
        let mut m = b.bee(p)?;
        if m.ty != ty::BEE {
            // (Vanilla gives only bees a place in front of the hive; this comes to be at 0 0 0.)
            self.sound_at(center(p), "block.beehive.exit", "block.beehive.exit", 1.0, 1.0);
            let id = self.add_mob(m);
            self.game_event_at(GameEvent::BlockChange, p, GameCtx { source: Some(id), state: Some(self.bs(p)) });
            return Some(id);
        }
        if let Some(f) = flower
            && bee::state(&m).is_some_and(|s| s.flower.is_none())
            && fastrand::f32() < 0.9
        {
            bee::set_flower(&mut m, f);
        }
        if how == Release::HoneyDelivered {
            bee::drop_off_nectar(&mut m);
            let honey = kind::get_int(state, "honey_level");
            if honey < 5 {
                let more = if fastrand::i32(0..100) == 0 { 2 } else { 1 };
                self.set_block_flags(p, kind::set_int(state, "honey_level", (honey + more).min(5)), fl::ALL);
            }
        }
        let d = if blocked { 0.0 } else { 0.55 + m.width() / 2.0 };
        let step = rel([0; 3], facing);
        let at = center(p);
        m.pos = [at[0] + d * step[0] as f64, at[1] - m.height() / 2.0, at[2] + d * step[2] as f64];
        m.old_pos = m.pos;
        self.sound_at(at, "block.beehive.exit", "block.beehive.exit", 1.0, 1.0);
        let id = self.add_mob(m);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx { source: Some(id), state: Some(self.bs(p)) });
        Some(id)
    }

    /// `emptyAllLivingFromHive` for a hive that stands: everyone out. Bees near `player` go
    /// for them, or keep away from the hive for a while when smoke calmed them.
    pub(in crate::game::sim) fn empty_hive_of_bees(&mut self, p: P, state: u16, player: Option<i32>, how: Release) {
        self.sync_spawners();
        if self.hive_mut(p).now.bees.is_empty() {
            return;
        }
        let mut hive = std::mem::take(&mut self.hive_mut(p).now);
        self.release_all(p, state, &mut hive, player, how);
        self.hive_mut(p).now = hive;
        self.flush_spawner(p);
    }

    /// The same for a hive that is already gone, from its block entity: the number still in it.
    pub(in crate::game::sim) fn empty_broken_hive(&mut self, p: P, state: u16, be: &Compound, player: Option<i32>) -> usize {
        let mut hive = Hive::load(Some(be));
        self.release_all(p, state, &mut hive, player, Release::Emergency);
        hive.bees.len()
    }

    fn release_all(&mut self, p: P, state: u16, hive: &mut Hive, player: Option<i32>, how: Release) {
        let mut out = Vec::new();
        for b in std::mem::take(&mut hive.bees) {
            match self.release_bee(p, state, &b, hive.flower, how) {
                Some(id) => out.push(id),
                None => hive.bees.push(b),
            }
        }
        let now = self.world.game_time();
        let Some(by) = player.and_then(|id| self.players.get(&id)).map(|pl| super::mobs::player_ent(pl, now)) else { return };
        let difficulty = self.mob_env().difficulty;
        let sedated = self.smokey_pos(p);
        for id in out {
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
            if m.ty == ty::BEE && m.dist_sqr(by.pos) <= 16.0 {
                if sedated {
                    bee::stay_out(m, 400);
                } else {
                    m.set_target(Some(by.id).filter(|_| may_attack(m, difficulty, &by)));
                }
            }
        }
    }

    /// `angerNearbyBees`: every bee around that has no target yet picks one of the players
    /// around.
    pub(in crate::game::sim) fn anger_nearby_bees(&mut self, p: P) {
        let area = Aabb { min: p.map(|v| v as f64), max: p.map(|v| v as f64 + 1.0) }.inflate(8.0, 6.0, 8.0);
        let now = self.world.game_time();
        let difficulty = self.mob_env().difficulty;
        let mut near: Vec<_> = self.players.values().filter(|q| q.gamemode != 3 && !q.dead).map(|q| super::mobs::player_ent(q, now)).collect();
        near.retain(|q| q.bb.intersects(&area));
        if near.is_empty() {
            return;
        }
        near.sort_unstable_by_key(|q| q.id);
        for m in self.mobs.list.still_mut() {
            if m.ty == ty::BEE && !m.removed && m.target.is_none() && m.bb().intersects(&area) {
                let by = &near[fastrand::usize(0..near.len())];
                m.set_target(Some(by.id).filter(|_| may_attack(m, difficulty, by)));
            }
        }
    }

    /// `BeehiveBlockEntity.addOccupant`: a bee goes in (`Action::EnterHive`).
    pub(super) fn bee_enters_hive(&mut self, id: i32, p: P) {
        let state = self.bs(p);
        if !is_hive(state) || self.mobs.list.get(&id).is_none_or(|m| m.removed || m.dead) {
            return;
        }
        self.sync_spawners();
        if self.hive_mut(p).full() {
            // Another bee was quicker.
            if let Some(m) = self.mobs.list.get_mut(&id) {
                bee::leave_hive(m);
            }
            return;
        }
        self.stop_riding(id);
        self.eject_passengers(id);
        self.leash_drop(id, true);
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let b = Occupant::of(m, self.plugins.running());
        let flower = bee::state(m).and_then(|s| s.flower);
        m.removed = true;
        let hive = &mut self.hive_mut(p).now;
        hive.bees.push(b);
        if flower.is_some() && (hive.flower.is_none() || fastrand::bool()) {
            hive.flower = flower;
        }
        self.flush_spawner(p);
        self.sound_at(p.map(|v| v as f64), "block.beehive.enter", "block.beehive.enter", 1.0, 1.0);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx { source: Some(id), state: Some(state) });
    }

    /// `BeehiveBlock.useItemOn`: shears and glass bottles take the honey of a full hive.
    pub(super) fn hive_use(&mut self, id: i32, slot: usize, p: P, state: u16) -> Use {
        if kind::get_int(state, "honey_level") < 5 {
            return Use::Pass;
        }
        let Some(pl) = self.players.get(&id) else { return Use::Pass };
        let stack = pl.inv.slots[slot].clone();
        let at = [pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z];
        match stack.info().name {
            "shears" => {
                self.drop_honeycomb(p, state, &stack, Some(id));
                self.sound_at(at, "block.beehive.shear", "block.beehive.shear", 1.0, 1.0);
                self.used_stat(id, slot);
                if let Some(pl) = self.players.get_mut(&id).filter(|pl| pl.survival_like()) {
                    damage_item(pl, slot, 1);
                }
                self.game_event_at(GameEvent::Shear, p, GameCtx::by(id));
            }
            "glass_bottle" => {
                self.used_stat(id, slot);
                self.broadcast_near_except(Some(id), at, 16.0, Event::Sound { java: "item.bottle.fill", bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
                self.sound_at(at, "", "bottle.fill", 1.0, 1.0);
                // (In creative mode too.)
                if let Some(pl) = self.players.get_mut(&id) {
                    let mut left = stack.clone();
                    left.shrink(1);
                    pl.inv.set(slot, left);
                }
                self.hand_or_give(id, slot, ItemStack::new(items::item_id("honey_bottle").unwrap_or(0), 1));
                self.game_event_at(GameEvent::FluidPickup, p, GameCtx::by(id));
            }
            _ => return Use::Pass,
        }
        if self.smokey_pos(p) {
            self.set_honey(p, state);
        } else {
            if self.hive_count(p) > 0 {
                self.anger_nearby_bees(p);
            }
            self.set_honey(p, state);
            self.empty_hive_of_bees(p, state, Some(id), Release::Emergency);
        }
        self.adv_used_on_block(p, &stack);
        self.swing(id);
        Use::Done
    }

    /// `resetHoneyLevel`.
    fn set_honey(&mut self, p: P, state: u16) {
        self.set_block_flags(p, kind::set_int(state, "honey_level", 0), fl::ALL);
    }

    /// `BeehiveBlock.dropHoneycomb`.
    pub(super) fn drop_honeycomb(&mut self, p: P, state: u16, tool: &ItemStack, by: Option<i32>) {
        for drop in self.harvest_loot("harvest/beehive", state, p, Some(tool), by) {
            self.pop_resource(p[0], p[1], p[2], drop);
        }
    }

    /// `BeehiveBlock.releaseBeesAndResetHoneyLevel` for a dispenser's shears or bottle.
    pub(super) fn dispenser_robs_hive(&mut self, p: P, state: u16) {
        self.set_honey(p, state);
        self.empty_hive_of_bees(p, state, None, Release::Released);
    }

    /// `BeehiveBlock.playerDestroy`, after its drops: the bees come out for whoever broke
    /// their home, unless silk touch kept them in. The number of bees still inside.
    pub(super) fn hive_player_destroyed(&mut self, id: i32, p: P, state: u16, tool: &ItemStack, be: Option<&Compound>) -> i32 {
        let Some(be) = be else { return 0 };
        if tool.enchanted_with("prevents_bee_spawns_when_mining") {
            return be.list("bees").map_or(0, |l| l.len() as i32);
        }
        let left = self.empty_broken_hive(p, state, be, Some(id));
        self.anger_nearby_bees(p);
        left as i32
    }

    /// `BeehiveBlock.playerWillDestroy`: a creative player who breaks a hive with bees or
    /// honey in it gets it as an item.
    pub(super) fn hive_creative_drop(&mut self, p: P, state: u16, be: &Compound) {
        let honey = kind::get_int(state, "honey_level");
        let bees = be.list("bees").unwrap_or(&[]);
        if (bees.is_empty() && honey == 0) || !self.rules.bool("block_drops") {
            return;
        }
        let Some(item) = items::item_id(registry().block_of(state).name) else { return };
        let mut stack = ItemStack::new(item, 1);
        stack.set_component("bees", Tag::List(10, bees.to_vec()));
        let mut props = Compound::new();
        props.insert("honey_level", Tag::String(honey.to_string()));
        stack.set_component("block_state", Tag::Compound(props));
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        self.spawn_entity(p.map(|v| v as f64), vel, Body::Item { stack, pickup_delay: 10 });
    }

    /// `BeehiveBlock.updateShape`: a fire next to the hive drives the bees out.
    pub(super) fn hive_neighbour_changed(&mut self, state: u16, p: P, neighbour: u16) {
        if is_hive(state) && kind::block(neighbour) == kind::block(kind::default_state("fire")) {
            self.empty_hive_of_bees(p, state, None, Release::Emergency);
        }
    }

    /// `BeeGrowCropGoal`: pollen fell on the block at `p` (`Action::BeeGrow`).
    pub(super) fn bee_grows(&mut self, bee: i32, p: P) {
        let state = self.bs(p);
        let Some(new) = self.bee_grown(state, p) else { return };
        self.broadcast(Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 2011, bedrock: 2005, data: 15 });
        self.set_block_flags(p, new, fl::ALL);
        if let Some(m) = self.mobs.list.get_mut(&bee) {
            bee::crop_grown(m);
        }
    }

    /// `setStingerCount(getStingerCount() + 1)`: a bee's stinger stays in what it stung.
    pub(super) fn add_stinger(&mut self, target: i32) {
        if let Some(p) = self.players.get_mut(&target) {
            p.env.stingers += 1;
        } else if let Some(m) = self.mobs.list.get_mut(&target).filter(|m| m.t.has(mob::MobType::LIVING)) {
            let n = m.data.int(mob::types_gen::meta::LIVING_ENTITY_STINGER_COUNT);
            m.data.set_int(mob::types_gen::meta::LIVING_ENTITY_STINGER_COUNT, n + 1);
        }
    }

    /// The working hive at `p`, if it changed, back into the chunk.
    pub(super) fn store_hive(&mut self, p: P) {
        let Some(l) = self.eng.spawners.hive.get_mut(&p) else { return };
        if l.now == l.written {
            return;
        }
        let mut be = l.raw.clone().unwrap_or_default();
        l.now.save_into(&mut be);
        l.written = l.now.clone();
        l.raw = Some(be.clone());
        if is_hive(self.bs(p)) {
            self.world.set_block_entity_quiet(p[0], p[1], p[2], "beehive", be);
        }
    }
}
