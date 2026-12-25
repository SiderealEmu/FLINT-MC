//! Spawner blocks at work: mob spawners (vanilla `BaseSpawner`, `SpawnerBlockEntity`,
//! `SpawnerBlock` and the spawner half of `SpawnEggItem.useOn`), and the bookkeeping shared
//! with trial spawners (`trial.rs`), vaults (`vault.rs`) and beehives (`hives.rs`).
//!
//! A spawner whose chunk ticks keeps a parsed working copy here (per level); the chunk's
//! block entity is written when what clients see changes (the mob inside) and at save
//! points (the countdown). Anything else that rewrites the block entity (`/data`,
//! `/setblock` with data, placing a spawner item) is noticed through the world's block
//! entity epoch, and the working copy is read again.

use super::gameevent::GameCtx;
use super::mobs::spawn_box;
use super::update::*;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::spawn::{self, Group};
use crate::game::mob::track::MobUpdate;
use crate::game::mob::view::{self, BlockView, Region};
use crate::game::mob::{self, Difficulty, SpawnReason, types};
use crate::game::spawner::{self, MobSpawner};
use crate::nbt::Tag;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// A level's working spawner blocks, by position (in position order, so nothing depends on
/// the order their chunks loaded in).
#[derive(Default)]
pub(in crate::game::sim) struct Spawners {
    mob: BTreeMap<P, Live<MobSpawner>>,
    pub(in crate::game::sim) trial: BTreeMap<P, super::trial::TrialLive>,
    pub(in crate::game::sim) vault: BTreeMap<P, super::vault::VaultLive>,
    pub(in crate::game::sim) hive: BTreeMap<P, super::hives::HiveLive>,
    /// Mobs made last tick, due their puff of smoke now that clients have been shown them.
    poofs: Vec<MobUpdate>,
    /// The world's block entity epoch when the working copies last agreed with it.
    epoch: u32,
}

/// A working copy and what the chunk holds for it.
struct Live<T> {
    now: T,
    written: T,
}

impl Spawners {
    /// Those on land that others have now go on there.
    pub(in crate::game::sim) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        deal.tree(&mut self.mob, to, |l| &mut l.eng.spawners.mob);
        deal.tree(&mut self.trial, to, |l| &mut l.eng.spawners.trial);
        deal.tree(&mut self.vault, to, |l| &mut l.eng.spawners.vault);
        deal.tree(&mut self.hive, to, |l| &mut l.eng.spawners.hive);
        let id = |u: &MobUpdate| if let MobUpdate::Event { id, .. } = u { *id } else { 0 };
        deal.ids(&mut self.poofs, id, to, |l| &mut l.eng.spawners.poofs);
        // (Each looks once whether something else has written to its own.)
        self.epoch = self.epoch.wrapping_sub(1);
        to.iter_mut().flatten().for_each(|l| l.eng.spawners.epoch = self.epoch);
    }

    pub(in crate::game::sim) fn is_empty(&self) -> bool {
        self.mob.is_empty() && self.trial.is_empty() && self.vault.is_empty() && self.hive.is_empty()
    }

    /// The countdown of the working mob spawner at `p`.
    #[cfg(test)]
    pub(in crate::game::sim) fn delay_at(&self, p: P) -> Option<i32> {
        self.mob.get(&p).map(|l| l.now.delay)
    }
}

pub(in crate::game::sim) struct Blocks {
    pub spawner: u16,
    pub trial: u16,
    pub vault: u16,
}

pub(in crate::game::sim) fn blocks() -> &'static Blocks {
    static B: OnceLock<Blocks> = OnceLock::new();
    B.get_or_init(|| {
        let id = |name: &str| registry().block(name).map_or(u16::MAX, |b| kind::block(b.default));
        Blocks { spawner: id("spawner"), trial: id("trial_spawner"), vault: id("vault") }
    })
}

/// Who holds a `BaseSpawner`: a spawner block (its block id) or a spawner minecart (its id).
/// Both spawn the same way around a block position; they differ in where the spawner's data
/// lives and in how clients hear of it.
#[derive(Clone, Copy)]
pub(in crate::game::sim) enum SpawnerAt {
    Block(u16),
    Cart(i32),
}

/// `Level.hasNearbyAlivePlayer`: a living player who is not a spectator within `range` of
/// the middle of the block (any distance when the range is negative).
fn player_near(players: &Players, p: P, range: i32) -> bool {
    let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
    let r2 = (range as f64) * (range as f64);
    players.values().any(|q| {
        if !q.draws_mobs() || !q.alive() {
            return false;
        }
        let (dx, dy, dz) = (q.snap.pos.x - c[0], q.snap.pos.y - c[1], q.snap.pos.z - c[2]);
        range < 0 || dx * dx + dy * dy + dz * dz < r2
    })
}

impl Sim {
    /// One tick of the block entity at `p` if it is a spawner block. False if it is not.
    pub(super) fn tick_spawner_block(&mut self, p: P, state: u16) -> bool {
        let b = kind::block(state);
        let bl = blocks();
        if b == bl.spawner {
            self.sync_spawners();
            self.tick_mob_spawner(p, b);
        } else if b == bl.trial {
            self.sync_spawners();
            self.tick_trial_spawner(p, state);
        } else if b == bl.vault {
            self.sync_spawners();
            self.tick_vault(p, state);
        } else if super::hives::is_hive(state) {
            self.sync_spawners();
            self.tick_hive(p, state);
        } else {
            return false;
        }
        true
    }

    /// The creaking a heart sent out appears in a puff of its own (entity event 60; Bedrock
    /// has a level event for it).
    pub(super) fn mob_appears(&mut self, id: i32) {
        self.eng.spawners.poofs.push(MobUpdate::JavaEvent { id, event: 60 });
    }

    /// Start of a tick, before block entities work: last tick's new mobs puff.
    pub(super) fn spawners_tick_start(&mut self) {
        if self.eng.spawners.poofs.is_empty() {
            return;
        }
        // `Mob.spawnAnim`: entity event 20, the smoke around a mob a spawner made. Vanilla
        // sends it right behind the mob's spawn packet; here players are shown new mobs at
        // the end of the tick, so it follows a tick later.
        let ids = std::mem::take(&mut self.eng.spawners.poofs);
        let updates: Vec<MobUpdate> = ids.into_iter().filter(|u| self.mobs.list.contains_key(&u.id())).collect();
        if !updates.is_empty() {
            self.broadcast(Event::MobUpdates(updates.into()));
        }
    }

    /// Working copies whose block entity something else rewrote are read again.
    pub(super) fn sync_spawners(&mut self) {
        let epoch = self.world.block_entity_epoch();
        if epoch == self.eng.spawners.epoch {
            return;
        }
        self.eng.spawners.epoch = epoch;
        let world = self.world.clone();
        for (p, l) in self.eng.spawners.mob.iter_mut() {
            let fresh = MobSpawner::load(world.block_entity(p[0], p[1], p[2]).as_ref());
            if fresh != l.written {
                l.now = fresh.clone();
                l.written = fresh;
            }
        }
        for (p, l) in self.eng.spawners.trial.iter_mut() {
            l.sync(world.block_entity(p[0], p[1], p[2]));
        }
        for (p, l) in self.eng.spawners.vault.iter_mut() {
            l.sync(world.block_entity(p[0], p[1], p[2]));
        }
        for (p, l) in self.eng.spawners.hive.iter_mut() {
            l.sync(world.block_entity(p[0], p[1], p[2]));
        }
    }

    fn mob_spawner(&mut self, p: P) -> &mut Live<MobSpawner> {
        if !self.eng.spawners.mob.contains_key(&p) {
            let s = MobSpawner::load(self.world.block_entity(p[0], p[1], p[2]).as_ref());
            self.eng.spawners.mob.insert(p, Live { now: s.clone(), written: s });
        }
        self.eng.spawners.mob.get_mut(&p).unwrap()
    }

    fn tick_mob_spawner(&mut self, p: P, block: u16) {
        self.base_spawner_tick(SpawnerAt::Block(block), p);
    }

    /// The working spawner of a spawner block at `p`, or of a spawner minecart.
    fn spawner_mut(&mut self, at: SpawnerAt, p: P) -> Option<&mut MobSpawner> {
        match at {
            SpawnerAt::Block(_) => Some(&mut self.mob_spawner(p).now),
            SpawnerAt::Cart(id) => self.mobs.list.get_mut(&id).and_then(|m| mob::vehicle::minecart::spawner_mut(m)),
        }
    }

    /// `BaseSpawner.serverTick` at block position `p` (a spawner block's own, or the block a
    /// spawner minecart is in).
    pub(in crate::game::sim) fn base_spawner_tick(&mut self, at: SpawnerAt, p: P) {
        let Some(range) = self.spawner_mut(at, p).map(|s| s.player_range) else { return };
        if !player_near(&self.players, p, range) || !self.rules.bool("spawner_blocks_work") {
            return;
        }
        if self.spawner_mut(at, p).is_some_and(|s| s.delay == -1) {
            self.spawner_delay(at, p);
        }
        let Some(s) = self.spawner_mut(at, p) else { return };
        if s.delay > 0 {
            s.delay -= 1;
            return;
        }
        self.spawner_spawn(at, p);
    }

    /// `BaseSpawner.delay`: wait a random time, choose what comes next, and tell clients to
    /// start their own countdown (block event 1 for a block, entity event 1 for a cart).
    fn spawner_delay(&mut self, at: SpawnerAt, p: P) {
        let Some(s) = self.spawner_mut(at, p) else { return };
        let (min, max, total) = (s.min_delay, s.max_delay, spawner::total_weight(&s.potentials));
        // (Numbers so far apart that vanilla's server ends of them just wait the least.)
        let wait = if max <= min || max.checked_sub(min).is_none() { min } else { min + fastrand::i32(0..max - min) };
        let roll = if total > 0 { fastrand::i32(0..total) } else { 0 };
        let Some(s) = self.spawner_mut(at, p) else { return };
        s.delay = wait;
        if total > 0
            && let Some(next) = spawner::pick(&s.potentials, roll).cloned()
        {
            s.next = Some(next);
            self.spawner_show_at(at, p);
        }
        match at {
            SpawnerAt::Block(block) => self.block_event(p, block, 1, 0),
            // `MinecartSpawner.broadcastEvent` (Bedrock has no spawner minecarts to tell).
            SpawnerAt::Cart(id) => self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id, event: 1 }].into())),
        }
    }

    /// The next mob changed: a block shows it to clients; a cart's spawner is never sent.
    fn spawner_show_at(&mut self, at: SpawnerAt, p: P) {
        if let SpawnerAt::Block(_) = at {
            self.spawner_show(p);
        }
    }

    /// `SpawnerBlockEntity.setNextSpawnData` (`sendBlockUpdated`): the chunk gets the new
    /// data and the clients watching it the block entity.
    fn spawner_show(&mut self, p: P) {
        let Some(l) = self.eng.spawners.mob.get_mut(&p) else { return };
        let data = l.now.save();
        l.written = l.now.clone();
        let [x, y, z] = p;
        self.world.set_block_entity(x, y, z, "mob_spawner", data.clone());
        self.eng.spawners.epoch = self.world.block_entity_epoch();
        let state = self.bs(p);
        self.send_block_changes();
        self.broadcast(Event::BlockEntityData { x, y, z, state, ty: "mob_spawner", data: Arc::new(data) });
    }

    /// The spawning half of `BaseSpawner.serverTick`: up to `SpawnCount` mobs around the
    /// spawner, each where there is room and its spawn rules hold.
    fn spawner_spawn(&mut self, at: SpawnerAt, p: P) {
        let Some(s) = self.spawner_mut(at, p) else { return };
        let total = spawner::total_weight(&s.potentials);
        let roll = if total > 0 { fastrand::i32(0..total) } else { 0 };
        if self.spawner_mut(at, p).is_some_and(|s| s.ensure_next(roll)) {
            self.spawner_show_at(at, p);
        }
        let Some(s) = self.spawner_mut(at, p) else { return };
        let data = s.next.clone().unwrap_or_default();
        let (count, spawn_range, max_nearby) = (s.count, s.spawn_range, s.max_nearby);
        let env = self.mob_env();
        let world = self.world.clone();
        let region = Region::new(&world);
        let lv = self.spawn_level();
        let mut rng = mob::Rng::seeded(fastrand::u64(..));
        // Mobs made in this round, for the next one's "is the spot taken" check.
        let mut fresh: Vec<Aabb> = Vec::new();
        let mut made = false;
        let mut give_up = false;
        for _ in 0..count {
            let Some(ty) = data.entity_name().and_then(mob::own::type_named) else {
                give_up = true;
                break;
            };
            let t = types::get(ty);
            let pos = match data.entity.list("Pos") {
                Some(l) if l.len() == 3 && l.iter().all(|v| v.as_f64().is_some()) => [0, 1, 2].map(|i| l[i].as_f64().unwrap()),
                _ => [
                    p[0] as f64 + (rng.double() - rng.double()) * spawn_range as f64 + 0.5,
                    (p[1] + rng.int(3) - 1) as f64,
                    p[2] as f64 + (rng.double() - rng.double()) * spawn_range as f64 + 0.5,
                ],
            };
            if view::has_collision(&region, &spawn_box(t, pos[0], pos[1], pos[2])) {
                continue;
            }
            let bp = pos.map(|v| v.floor() as i32);
            let mut out = Vec::new();
            let scene = self.scene_now();
            {
                let cx = env.cx(&region, &scene, &mut out);
                if let Some(rules) = &data.rules {
                    if t.category == types::Category::Monster && cx.difficulty == Difficulty::Peaceful {
                        continue;
                    }
                    // `getBrightness(BLOCK)` and `getEffectiveSkyBrightness`.
                    let (sky, block_light) = region.light(bp[0], bp[1], bp[2]);
                    if !rules.allows(block_light as i32, sky as i32 - cx.sky_darken) {
                        continue;
                    }
                } else if !spawn::check_rules(t, &cx, &lv, SpawnReason::Spawner, bp, &mut rng) {
                    continue;
                }
            }
            // `EntityType.loadEntityRecursive`, snapped to the spawn position.
            let mut saved = data.entity.clone();
            saved.remove("Passengers");
            let Some(mut m) = mob::save::load(&saved, 0) else {
                give_up = true;
                break;
            };
            if saved.get("UUID").is_none() {
                m.uuid = crate::game::ids::new_uuid();
            }
            m.spawn_reason = SpawnReason::Spawner;
            m.pos = pos;
            m.old_pos = pos;
            // Its own kind already crowds the spawner (`getEntities` of the exact class).
            let area = Aabb { min: p.map(|v| v as f64), max: p.map(|v| v as f64 + 1.0) }.inflate(spawn_range as f64, spawn_range as f64, spawn_range as f64);
            let near = self.mobs.list.near(&area).into_iter().filter(|o| o.t.class == t.class).count();
            if near as i32 >= max_nearby {
                give_up = true;
                break;
            }
            let yaw = mob::wrap_degrees(rng.float() * 360.0);
            (m.yaw, m.head_yaw, m.body_yaw, m.old_yaw, m.pitch) = (yaw, yaw, yaw, yaw, 0.0);
            if t.is_a(mob::types_gen::base::MOB) {
                let mut cx = env.cx(&region, &scene, &mut out);
                if (data.rules.is_none() && !spawn::mob_spawn_rules(&m, &cx)) || !spawn::spawn_obstruction_ok(&m, &cx, Some(&fresh)) {
                    continue;
                }
                if data.only_id() {
                    mob::own::finalize_spawn(&mut m, &mut cx, &mut Group::default());
                }
                if let Some(table) = &data.equipment {
                    let origin = m.pos;
                    self.equip_from_table(&mut m, table, origin);
                }
            }
            // `tryAddFreshEntityWithPassengers` refuses an entity that is already here.
            if self.mobs.list.by_uuid(m.uuid).is_some() {
                give_up = true;
                break;
            }
            fresh.push(m.bb());
            // (How big it is tells Bedrock how much smoke there is.)
            let smoke = m.width().ceil() as i32 | (m.height().ceil() as i32) << 8;
            let is_mob = t.is_a(mob::types_gen::base::MOB);
            let id = self.add_mob(m);
            for rider in data.entity.list("Passengers").unwrap_or(&[]).to_vec() {
                let Some(rc) = rider.as_compound() else { continue };
                let r = self.load_tree(rc, 1, Some(pos), &mut |m, saved| {
                    m.pos = pos;
                    m.old_pos = pos;
                    m.spawn_reason = SpawnReason::Spawner;
                    if saved.get("UUID").is_none() {
                        m.uuid = crate::game::ids::new_uuid();
                    }
                });
                if let Some(r) = r {
                    self.seat_or_drop(r, id);
                }
            }
            drop(scene);
            self.run_mob_actions(&env, &region, out);
            self.broadcast(Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 2004, bedrock: 0, data: 0 });
            self.broadcast_near(pos_f(p), 64.0, Event::BedrockLevelEvent { pos: p.map(|c| c as f32), id: BEDROCK_MOB_BLOCK_SPAWN, data: smoke });
            self.game_event_at(GameEvent::EntityPlace, bp, GameCtx::by(id));
            if is_mob {
                self.eng.spawners.poofs.push(MobUpdate::Event { id, event: 20 });
            }
            made = true;
        }
        if made || give_up {
            self.spawner_delay(at, p);
        }
    }

    /// A spawn egg used on a spawner (`SpawnEggItem.useOn`): the spawner makes that mob
    /// from now on. An operator's egg with entity data sets the data as well.
    pub(super) fn egg_on_spawner(&mut self, id: i32, slot: usize, p: P, state: u16) -> bool {
        let trial = kind::block(state) == blocks().trial;
        if kind::block(state) != blocks().spawner && !trial {
            return false;
        }
        let Some(pl) = self.players.get(&id) else { return true };
        let stack = pl.inv.slots[slot].clone();
        let Some((ty, own)) = mob::own::hatched_by(&stack) else { return true };
        if !self.rules.bool("spawner_blocks_work") {
            pl.send(Event::Message { text: Arc::new(crate::text::Text::key("advMode.notEnabled.spawner")), overlay: false });
            return true;
        }
        let data = match stack.component("entity_data") {
            Some(Tag::Compound(c)) if self.cmd.admin.is_op(pl.snap.uuid, &pl.snap.name) => {
                let mut c = c.clone();
                c.remove("id");
                Some(c)
            }
            // One of a plugin's own, next to the type it is made like, which clients show.
            _ => own.map(|o| crate::nbt::Compound::of(vec![(mob::own::KEY.into(), Tag::String(o.id.clone()))])),
        };
        self.sync_spawners();
        if trial {
            self.trial_override(p, types::get(ty).name, data.as_ref());
        } else {
            let total = spawner::total_weight(&self.mob_spawner(p).now.potentials);
            let roll = if total > 0 { fastrand::i32(0..total) } else { 0 };
            self.mob_spawner(p).now.set_entity(types::get(ty).name, data.as_ref(), roll);
            self.spawner_show(p);
        }
        self.used_stat(id, slot);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::by(id));
        if let Some(pl) = self.players.get_mut(&id) {
            if pl.gamemode != 1 {
                let mut s = pl.inv.slots[slot].clone();
                s.shrink(1);
                pl.inv.set(slot, s);
            }
        }
        self.swing(id);
        true
    }

    /// A spawner's chunk stopped ticking: write it back and let the working copy go.
    pub(super) fn spawner_left(&mut self, p: P) {
        if self.eng.spawners.mob.contains_key(&p) {
            self.sync_spawners();
            self.store_spawner(p);
            self.eng.spawners.mob.remove(&p);
        }
        if self.eng.spawners.hive.contains_key(&p) {
            self.flush_spawner(p);
            self.eng.spawners.hive.remove(&p);
        }
        if self.eng.spawners.trial.contains_key(&p) || self.eng.spawners.vault.contains_key(&p) {
            self.flush_spawner(p);
            self.eng.spawners.trial.remove(&p);
            self.eng.spawners.vault.remove(&p);
        }
    }

    /// The block at `p` became another block: its working copy is gone with it.
    pub(super) fn spawner_replaced(&mut self, p: P) {
        self.eng.spawners.mob.remove(&p);
        self.eng.spawners.trial.remove(&p);
        self.eng.spawners.vault.remove(&p);
        self.eng.spawners.hive.remove(&p);
    }

    /// The working copy at `p`, if there is one, back into the chunk (before something
    /// reads the block entity: `/data get`, a clone, a save).
    pub(in crate::game::sim) fn flush_spawner(&mut self, p: P) {
        if self.eng.spawners.is_empty() {
            return;
        }
        self.sync_spawners();
        self.store_spawner(p);
        self.store_trial(p);
        self.store_vault(p);
        self.store_hive(p);
    }

    /// The countdown (and whatever else changed) back into the chunk. Clients are not
    /// told: they count down themselves.
    fn store_spawner(&mut self, p: P) {
        let Some(l) = self.eng.spawners.mob.get_mut(&p) else { return };
        if l.now == l.written {
            return;
        }
        l.written = l.now.clone();
        let data = l.now.save();
        if kind::block(self.bs(p)) == blocks().spawner {
            self.world.set_block_entity_quiet(p[0], p[1], p[2], "mob_spawner", data);
        }
    }

    /// Save point: every working spawner of the active level back into its chunk.
    pub(super) fn store_spawners(&mut self) {
        if self.eng.spawners.is_empty() {
            return;
        }
        self.sync_spawners();
        let all: Vec<P> = self.eng.spawners.mob.keys().copied().collect();
        for p in all {
            self.store_spawner(p);
        }
        let all: Vec<P> = self.eng.spawners.trial.keys().copied().collect();
        for p in all {
            self.store_trial(p);
        }
        let all: Vec<P> = self.eng.spawners.vault.keys().copied().collect();
        for p in all {
            self.store_vault(p);
        }
        let all: Vec<P> = self.eng.spawners.hive.keys().copied().collect();
        for p in all {
            self.store_hive(p);
        }
    }
}

/// Bedrock `LevelEventParticlesMobBlockSpawn`: the smoke and flames at a spawner.
const BEDROCK_MOB_BLOCK_SPAWN: i32 = 2004;

impl Sim {
    /// `Mob.equip(EquipmentTable)`: a mob that is about to enter the world wears what the loot
    /// table gives, one item per slot (an item that is no equipment goes to the main hand), with
    /// the table's drop chances.
    pub(super) fn equip_from_table(&mut self, m: &mut mob::Mob, table: &crate::nbt::Compound, origin: [f64; 3]) {
        let Some(name) = table.str("loot_table") else { return };
        let at = LootCtx { this: Some(m.id), origin: Some(origin), random: self.sequences.dice(), ..Default::default() };
        let mut taken = [false; mob::slot::COUNT];
        for mut stack in self.lend(m, |s| s.roll_loot(name, at)) {
            if stack.is_empty() {
                continue;
            }
            let slot = mob::decor::stand::made_for(&stack).unwrap_or(mob::slot::MAINHAND);
            if std::mem::replace(&mut taken[slot], true) {
                continue;
            }
            // `EquipmentSlot.limit`: armour slots hold one item.
            if slot >= mob::slot::FEET && stack.count > 1 {
                stack.count = 1;
            }
            m.equipment[slot] = stack;
            m.equipment_dirty = true;
            if let Some(chance) = drop_chance(table, slot) {
                m.drop_chances[slot] = chance;
            }
        }
    }
}

/// `EquipmentTable.DROP_CHANCES_CODEC`: one chance for every slot, or a map by slot name.
fn drop_chance(table: &crate::nbt::Compound, slot: usize) -> Option<f32> {
    match table.get("slot_drop_chances")? {
        Tag::Compound(c) => c.float(mob::slot::NAMES[slot]).map(|v| v as f32),
        t => t.as_f64().map(|v| v as f32),
    }
}
