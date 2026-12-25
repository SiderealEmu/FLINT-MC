//! Trial spawners at work: vanilla `TrialSpawner`, `TrialSpawnerState`,
//! `TrialSpawnerStateData`, `PlayerDetector` and the trial spawner half of
//! `SpawnEggItem.useOn`, plus the tick of the ominous item spawner entity
//! (`OminousItemSpawner`), which shoots through the dispenser's projectile code.
//!
//! Like mob spawners (`spawners.rs`) a ticking trial spawner keeps a parsed working copy.
//! The chunk's block entity is written whenever clients are told something (the mob shown
//! inside, a new state) and at save points.

use super::dispenser::shoot_config;
use super::gameevent::GameCtx;
use super::mobs::spawn_box;
use super::projectile::shoot_power;
use super::spawners::blocks;
use super::update::*;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::projectile as pj;
use crate::game::mob::spawn::{self, Group};
use crate::game::mob::view::{self, BlockView, Region};
use crate::game::mob::{self, ominous, types, SpawnReason};
use crate::game::spawner;
use crate::game::trial::{Config, State, TrialSpawner};
use crate::game::effect;
use crate::nbt::{Compound, Tag};
use std::sync::OnceLock;

/// `MAX_MOB_TRACKING_DISTANCE`: a trial's mob further than this is no longer its mob.
const MAX_MOB_TRACKING: i32 = 47;
/// `DETECT_PLAYER_SPAWN_BUFFER`: no mob comes sooner than this after a new player is seen.
const DETECT_SPAWN_BUFFER: i64 = 40;
/// `TIME_BETWEEN_EACH_EJECTION`.
const TICKS_BETWEEN_EJECTIONS: f32 = 30.0;
/// `TRIAL_OMEN_PER_BAD_OMEN_LEVEL`.
const TRIAL_OMEN_PER_BAD_OMEN_LEVEL: i32 = 18000;

/// A ticking trial spawner: its working copy and what vanilla keeps only in memory.
pub(in crate::game::sim) struct TrialLive {
    pub now: TrialSpawner,
    /// What the chunk's block entity holds, parsed and as it is (to notice rewrites).
    written: TrialSpawner,
    raw: Option<Compound>,
    /// The entity ids of `now.mobs`, in the same order (0: not looked up yet).
    mob_ids: Vec<i32>,
    /// `dispensing`: what an ominous trial drops on its players, with weights.
    dispensing: Option<Vec<(ItemStack, i32)>>,
    /// `displayEntity`: the mob shown inside has been made once.
    shown: bool,
    /// `markUpdated`: clients are due the block entity.
    updated: bool,
}

impl TrialLive {
    fn load(raw: Option<Compound>) -> TrialLive {
        let now = TrialSpawner::load(raw.as_ref());
        TrialLive { mob_ids: vec![0; now.mobs.len()], written: now.clone(), now, raw, dispensing: None, shown: false, updated: false }
    }

    /// The chunk's block entity is `raw` now: start over from it if something else wrote it.
    pub(in crate::game::sim) fn sync(&mut self, raw: Option<Compound>) {
        if raw != self.raw {
            let shown = self.shown;
            *self = TrialLive::load(raw);
            self.shown = shown;
        }
    }

    #[cfg(test)]
    pub(in crate::game::sim) fn mob_ids(&self) -> &[i32] {
        &self.mob_ids
    }
}

fn mid(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

fn floor(p: [f64; 3]) -> P {
    p.map(|v| v.floor() as i32)
}

/// `Vec3i.distSqr`.
fn dist2(a: P, b: P) -> i64 {
    let d = [0, 1, 2].map(|i| (a[i] - b[i]) as i64);
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

fn dist2f(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [0, 1, 2].map(|i| a[i] - b[i]);
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// `BlockPos.asLong`.
fn as_long(p: P) -> i64 {
    ((p[0] as i64 & 0x3FF_FFFF) << 38) | ((p[2] as i64 & 0x3FF_FFFF) << 12) | (p[1] as i64 & 0xFFF)
}

/// A view in which the blocks whose `getVisualShape` is empty (glass, panes, bars, copper
/// grates, powder snow) are air: clipping through it is `ClipContext.Block.VISUAL`.
struct Visual<'a, V: BlockView + ?Sized>(&'a V);

fn see_through(state: u16) -> bool {
    static T: OnceLock<Vec<bool>> = OnceLock::new();
    let t = T.get_or_init(|| {
        registry()
            .blocks
            .iter()
            .map(|b| {
                let n = b.name;
                n == "glass"
                    || n == "tinted_glass"
                    || n == "powder_snow"
                    || n == "iron_bars"
                    || n.ends_with("stained_glass")
                    || n.ends_with("glass_pane")
                    || n.ends_with("copper_grate")
                    || n.ends_with("copper_bars")
            })
            .collect()
    });
    t[kind::block(state) as usize]
}

impl<V: BlockView + ?Sized> BlockView for Visual<'_, V> {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        let s = self.0.block(x, y, z);
        if see_through(s) {
            0
        } else {
            s
        }
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        self.0.loaded(x, z)
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.0.light(x, y, z)
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        self.0.height(kind, x, z)
    }
    fn biome(&self, x: i32, y: i32, z: i32) -> u8 {
        self.0.biome(x, y, z)
    }
    fn border(&self) -> crate::world::border::Edges {
        self.0.border()
    }
}

/// `inLineOfSight(level, origin, dest)`: nothing that blocks sight between `dest` and the
/// middle of the block at `origin`, bar that block itself.
fn in_sight<V: BlockView + ?Sized>(v: &V, origin: P, dest: [f64; 3]) -> bool {
    match view::clip(&Visual(v), dest, mid(origin), false) {
        None => true,
        Some((_, hit)) => hit == origin,
    }
}

/// The block a `VISUAL` clip from `from` to `to` ends in: the one it hits, or `to`'s.
fn visual_end<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3]) -> P {
    match view::clip(&Visual(v), from, to, false) {
        Some((_, hit)) => hit,
        None => floor(to),
    }
}

impl Sim {
    fn take_trial(&mut self, p: P) -> TrialLive {
        match self.eng.spawners.trial.remove(&p) {
            Some(l) => l,
            None => TrialLive::load(self.world.block_entity(p[0], p[1], p[2])),
        }
    }

    /// `TrialSpawner.tickServer`.
    pub(super) fn tick_trial_spawner(&mut self, p: P, state: u16) {
        // Out of the table while it works: nothing it does looks itself up there.
        let mut l = self.take_trial(p);
        let now = self.world.game_time() as i64;
        let mut ominous = kind::get_bool(state, "ominous");
        let cur = State::by_name(kind::value(state, "trial_spawner_state").unwrap_or(""));
        if self.trial_untrack(p, &mut l) {
            l.now.next_mob_spawns_at = now + l.now.active(ominous).ticks_between_spawn as i64;
        }
        let next = self.trial_step(p, cur, &mut ominous, now, &mut l);
        if next != cur {
            self.trial_set_state(p, next);
            l.updated = true;
        }
        if l.updated {
            self.trial_show(p, &mut l);
        }
        self.eng.spawners.trial.insert(p, l);
    }

    /// `setState`: the block's `trial_spawner_state` (read again: it may have turned
    /// ominous this tick). The block entity follows the block change to clients.
    fn trial_set_state(&mut self, p: P, next: State) {
        let s = self.bs(p);
        if kind::block(s) == blocks().trial {
            self.set_block(p[0], p[1], p[2], kind::set_str(s, "trial_spawner_state", next.name()), true);
        }
    }

    /// `markUpdated` and what follows a block change (`ChunkHolder.broadcastBlockEntity`):
    /// the chunk gets the data and the clients watching it the block entity
    /// (`TrialSpawnerStateData.getUpdateTag`: when the next mob comes only while active).
    fn trial_show(&mut self, p: P, l: &mut TrialLive) {
        l.updated = false;
        let [x, y, z] = p;
        let state = self.bs(p);
        if kind::block(state) != blocks().trial {
            return;
        }
        let mut data = l.now.save();
        if l.now != l.written || l.raw.is_none() {
            self.world.set_block_entity(x, y, z, "trial_spawner", data.clone());
            l.written = l.now.clone();
            l.raw = self.world.block_entity(x, y, z);
        }
        self.send_block_changes();
        if kind::value(state, "trial_spawner_state") == Some(State::Active.name()) {
            data.insert("next_mob_spawns_at", Tag::Long(l.now.next_mob_spawns_at));
        } else {
            data.remove("next_mob_spawns_at");
        }
        self.broadcast(Event::BlockEntityData { x, y, z, state, ty: "trial_spawner", data: Arc::new(data) });
    }

    /// Whatever changed back into the chunk; clients are not told.
    pub(super) fn store_trial(&mut self, p: P) {
        let Some(l) = self.eng.spawners.trial.get_mut(&p) else { return };
        if l.now == l.written {
            return;
        }
        l.written = l.now.clone();
        let data = l.now.save();
        if kind::block(self.world.get_block(p[0], p[1], p[2])) == blocks().trial {
            self.world.set_block_entity_quiet(p[0], p[1], p[2], "trial_spawner", data);
            let raw = self.world.block_entity(p[0], p[1], p[2]);
            if let Some(l) = self.eng.spawners.trial.get_mut(&p) {
                l.raw = raw;
            }
        }
    }

    /// A spawn egg used on a trial spawner (`TrialSpawner.overrideEntityToSpawn`): both
    /// trials make only that mob, and it starts over from inactive.
    pub(super) fn trial_override(&mut self, p: P, entity: &str, data: Option<&Compound>) {
        let mut l = self.take_trial(p);
        l.now.override_entity(entity, data);
        l.mob_ids.clear();
        self.trial_set_state(p, State::Inactive);
        self.trial_show(p, &mut l);
        self.eng.spawners.trial.insert(p, l);
    }

    /// The trial's mob number `i`, found by its entity id or, failing that, its UUID (a
    /// mob that left and came back has a new id).
    fn trial_mob(&self, l: &mut TrialLive, i: usize) -> Option<&mob::Mob> {
        let uuid = l.now.mobs[i];
        if let Some(m) = self.mobs.list.get(&l.mob_ids[i]).filter(|m| m.uuid == uuid) {
            return Some(m);
        }
        let m = self.mobs.list.get(&self.mobs.list.by_uuid(uuid)?)?;
        l.mob_ids[i] = m.id;
        Some(m)
    }

    /// `shouldMobBeUntracked` over the trial's mobs: the dead, the gone and the strayed are
    /// forgotten. True if any were.
    fn trial_untrack(&self, p: P, l: &mut TrialLive) -> bool {
        let mut any = false;
        let mut i = 0;
        while i < l.now.mobs.len() {
            let keep = self.trial_mob(l, i).is_some_and(|m| {
                let alive = if m.t.has(mob::MobType::LIVING) { m.alive() } else { !m.removed };
                alive && dist2(m.block_pos(), p) <= (MAX_MOB_TRACKING * MAX_MOB_TRACKING) as i64
            });
            if keep {
                i += 1;
            } else {
                l.now.mobs.remove(i);
                l.mob_ids.remove(i);
                any = true;
            }
        }
        any
    }

    /// `canSpawnInLevel`.
    fn trial_can_spawn(&self) -> bool {
        self.rules.bool("spawner_blocks_work") && self.s.difficulty != 0 && self.rules.bool("spawn_mobs")
    }

    /// `getOrCreateNextSpawnData`: choose what comes next if nothing is chosen.
    fn trial_ensure_next(&mut self, l: &mut TrialLive, ominous: bool) {
        if l.now.next.is_some() {
            return;
        }
        let total = spawner::total_weight(&l.now.active(ominous).potentials);
        let roll = if total > 0 { fastrand::i32(0..total) } else { 0 };
        if l.now.ensure_next(ominous, roll) {
            l.updated = true;
        }
    }

    /// `TrialSpawnerState.tickAndGetNext`.
    fn trial_step(&mut self, p: P, cur: State, ominous: &mut bool, now: i64, l: &mut TrialLive) -> State {
        // `config`: the trial as the tick began, even if it turns ominous on the way.
        let began_ominous = *ominous;
        let cooldown_length = l.now.config.target_cooldown_length as i64;
        match cur {
            State::Inactive => {
                // `getOrCreateDisplayEntity`: once the mob to show could be made, it waits
                // for players.
                if !l.shown {
                    self.trial_ensure_next(l, *ominous);
                    l.shown = l.now.next.as_ref().and_then(|n| n.entity_name()).and_then(mob::own::type_named).is_some();
                }
                if l.shown {
                    State::WaitingForPlayers
                } else {
                    cur
                }
            }
            State::WaitingForPlayers => {
                if !self.trial_can_spawn() {
                    l.now.reset_statistics();
                    return cur;
                }
                self.trial_ensure_next(l, *ominous);
                if !l.now.has_mob_to_spawn(*ominous) {
                    return State::Inactive;
                }
                self.trial_detect(p, cur, ominous, now, l);
                if l.now.players.is_empty() {
                    cur
                } else {
                    State::Active
                }
            }
            State::Active => {
                if !self.trial_can_spawn() {
                    l.now.reset_statistics();
                    return State::WaitingForPlayers;
                }
                self.trial_ensure_next(l, *ominous);
                if !l.now.has_mob_to_spawn(*ominous) {
                    return State::Inactive;
                }
                let additional = l.now.additional_players();
                self.trial_detect(p, cur, ominous, now, l);
                if *ominous {
                    self.trial_item_spawner(p, now, l);
                }
                let cfg = l.now.active(began_ominous);
                if l.now.total_mobs_spawned >= cfg.target_total_mobs(additional) {
                    if l.now.mobs.is_empty() {
                        l.now.cooldown_ends_at = now + cooldown_length;
                        l.now.total_mobs_spawned = 0;
                        l.now.next_mob_spawns_at = 0;
                        return State::WaitingForRewardEjection;
                    }
                } else if now >= l.now.next_mob_spawns_at && (l.now.mobs.len() as i32) < cfg.target_simultaneous_mobs(additional) {
                    let between = cfg.ticks_between_spawn as i64;
                    if let Some((uuid, id)) = self.trial_spawn_mob(p, *ominous, l) {
                        l.now.mobs.push(uuid);
                        l.mob_ids.push(id);
                        l.now.total_mobs_spawned += 1;
                        l.now.next_mob_spawns_at = now + between;
                        let potentials = &l.now.active(began_ominous).potentials;
                        let total = spawner::total_weight(potentials);
                        if total > 0 {
                            if let Some(next) = spawner::pick(potentials, fastrand::i32(0..total)).cloned() {
                                l.now.next = Some(next);
                                l.updated = true;
                            }
                        }
                    }
                }
                cur
            }
            State::WaitingForRewardEjection => {
                // `isReadyToOpenShutter`, in floats as vanilla compares them.
                let started = l.now.cooldown_ends_at - cooldown_length;
                if now as f32 >= started as f32 + 40.0 {
                    self.sound_at(mid(p), "block.trial_spawner.open_shutter", "trial_spawner.open_shutter", 1.0, 1.0);
                    State::EjectingReward
                } else {
                    cur
                }
            }
            State::EjectingReward => {
                // `isReadyToEjectItems`: one player's reward every 30 ticks.
                let started = l.now.cooldown_ends_at - cooldown_length;
                if (now - started) as f32 % TICKS_BETWEEN_EJECTIONS != 0.0 {
                    return cur;
                }
                if l.now.players.is_empty() {
                    self.sound_at(mid(p), "block.trial_spawner.close_shutter", "trial_spawner.close_shutter", 1.0, 1.0);
                    l.now.ejecting = None;
                    return State::Cooldown;
                }
                if l.now.ejecting.is_none() {
                    let tables = &l.now.active(began_ominous).loot_tables;
                    let total = spawner::total_weight(tables);
                    if total > 0 {
                        l.now.ejecting = spawner::pick(tables, fastrand::i32(0..total)).cloned();
                    }
                }
                if let Some(table) = l.now.ejecting.clone() {
                    self.trial_eject_reward(p, &table);
                }
                l.now.players.remove(0);
                cur
            }
            State::Cooldown => {
                self.trial_detect(p, cur, ominous, now, l);
                if !l.now.players.is_empty() {
                    l.now.total_mobs_spawned = 0;
                    l.now.next_mob_spawns_at = 0;
                    State::Active
                } else if now >= l.now.cooldown_ends_at {
                    // `removeOminous`, and the trial is as new.
                    let s = self.bs(p);
                    if kind::block(s) == blocks().trial {
                        self.set_block(p[0], p[1], p[2], kind::set_bool(s, "ominous", false), true);
                    }
                    *ominous = false;
                    l.now.reset();
                    l.mob_ids.clear();
                    State::WaitingForPlayers
                } else {
                    cur
                }
            }
        }
    }

    /// `PlayerDetector.NO_CREATIVE_PLAYERS`: the players whose block is within `range`
    /// blocks who are neither in creative nor spectators, in the order they joined; with
    /// `sight`, only those who can see the spawner.
    fn trial_players(&self, p: P, range: i32, sight: bool) -> Vec<(i32, Uuid)> {
        let r2 = range as i64 * range as i64;
        let mut near: Vec<(i32, Uuid, [f64; 3])> = self
            .players
            .values()
            .filter(|q| q.gamemode != 1 && q.draws_mobs() && dist2(floor([q.snap.pos.x, q.snap.pos.y, q.snap.pos.z]), p) < r2)
            .map(|q| (q.snap.id, q.snap.uuid, q.eye()))
            .collect();
        if near.is_empty() {
            return Vec::new();
        }
        near.sort_unstable_by_key(|e| e.0);
        if sight {
            let world = self.world.clone();
            let region = Region::new(&world);
            near.retain(|e| in_sight(&region, p, e.2));
        }
        near.into_iter().map(|e| (e.0, e.1)).collect()
    }

    /// `TrialSpawnerStateData.tryDetectPlayers`: once a second, who has come near. A player
    /// with Bad Omen or Trial Omen in sight turns the trial ominous.
    fn trial_detect(&mut self, p: P, cur: State, ominous: &mut bool, now: i64, l: &mut TrialLive) {
        if as_long(p).wrapping_add(now) % 20 != 0 {
            return;
        }
        if cur == State::Cooldown && *ominous {
            return;
        }
        let range = l.now.config.required_player_range;
        let in_sight = self.trial_players(p, range, true);
        let mut became_ominous = false;
        if !*ominous && !in_sight.is_empty() {
            // `findPlayerWithOminousEffect`: the first with Trial Omen, else the last with
            // Bad Omen.
            let mut with_omen = None;
            for &(id, _) in &in_sight {
                let Some(pl) = self.players.get(&id) else { continue };
                if pl.effect(effect::TRIAL_OMEN).is_some() {
                    with_omen = Some((id, None));
                    break;
                }
                if let Some(e) = pl.effect(effect::BAD_OMEN) {
                    with_omen = Some((id, Some(e.amplifier)));
                }
            }
            if let Some((id, bad_omen)) = with_omen {
                if let Some(amplifier) = bad_omen {
                    // `transformBadOmenIntoTrialOmen`.
                    self.remove_effect(id, effect::BAD_OMEN);
                    self.add_effect(id, effect::Effect::new(effect::TRIAL_OMEN, TRIAL_OMEN_PER_BAD_OMEN_LEVEL * (amplifier as i32 + 1), 0));
                }
                if let Some(eye) = self.players.get(&id).map(|pl| pl.eye()) {
                    self.trial_event(floor(eye), 3020, 0);
                }
                self.trial_apply_ominous(p, now, l);
                *ominous = true;
                became_ominous = true;
            }
        }
        if cur != State::Cooldown || became_ominous {
            let found = if l.now.players.is_empty() { in_sight } else { self.trial_players(p, range, false) };
            let mut added = false;
            for (_, uuid) in found {
                if !l.now.players.contains(&uuid) {
                    l.now.players.push(uuid);
                    added = true;
                }
            }
            if added {
                l.now.next_mob_spawns_at = (now + DETECT_SPAWN_BUFFER).max(l.now.next_mob_spawns_at);
                if !became_ominous {
                    self.trial_event(p, if *ominous { 3019 } else { 3013 }, l.now.players.len() as i32);
                }
            }
        }
    }

    /// `applyOminous` and `resetAfterBecomingOminous`: the block turns ominous, the mobs of
    /// the ordinary trial go (leaving what they picked up), and the ominous trial starts.
    fn trial_apply_ominous(&mut self, p: P, now: i64, l: &mut TrialLive) {
        let s = self.bs(p);
        if kind::block(s) == blocks().trial {
            self.set_block(p[0], p[1], p[2], kind::set_bool(s, "ominous", true), true);
        }
        self.trial_event(p, 3020, 1);
        for i in 0..l.now.mobs.len() {
            let Some(id) = self.trial_mob(l, i).map(|m| m.id) else { continue };
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
            let (at, pos) = (m.block_pos(), m.pos);
            // `dropPreservedEquipment`: what it was given or picked up for keeps.
            let mut drops = Vec::new();
            for slot in 0..mob::slot::COUNT {
                if !m.equipment[slot].is_empty() && m.drop_chances[slot] > 1.0 {
                    drops.push(std::mem::replace(&mut m.equipment[slot], ItemStack::EMPTY));
                    m.equipment_dirty = true;
                }
            }
            m.removed = true;
            self.trial_event_at(at, 3012, 0, pos);
            for stack in drops {
                let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
                self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
            }
        }
        if !l.now.config.ominous.config.potentials.is_empty() {
            l.now.next = None;
        }
        l.now.total_mobs_spawned = 0;
        l.now.mobs.clear();
        l.mob_ids.clear();
        l.now.next_mob_spawns_at = now + l.now.config.ominous.config.ticks_between_spawn as i64;
        l.updated = true;
        l.now.cooldown_ends_at = now + Config::TICKS_BETWEEN_ITEM_SPAWNERS;
    }

    /// `TrialSpawner.spawnMob`: one mob of the next kind near the spawner, where there is
    /// room, the spawner is in sight and the mob's spawn rules hold. Its UUID and id.
    fn trial_spawn_mob(&mut self, p: P, ominous: bool, l: &mut TrialLive) -> Option<(Uuid, i32)> {
        self.trial_ensure_next(l, ominous);
        let data = l.now.next.clone()?;
        let ty = data.entity_name().and_then(mob::own::type_named)?;
        let t = types::get(ty);
        let spawn_range = l.now.active(ominous).spawn_range as f64;
        let mut rng = mob::Rng::seeded(fastrand::u64(..));
        let pos = match data.entity.list("Pos") {
            Some(l) if l.len() == 3 && l.iter().all(|v| v.as_f64().is_some()) => [0, 1, 2].map(|i| l[i].as_f64().unwrap()),
            _ => [
                p[0] as f64 + (rng.double() - rng.double()) * spawn_range + 0.5,
                (p[1] + rng.int(3) - 1) as f64,
                p[2] as f64 + (rng.double() - rng.double()) * spawn_range + 0.5,
            ],
        };
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let lv = self.spawn_level();
        if view::has_collision(&region, &spawn_box(t, pos[0], pos[1], pos[2])) || !in_sight(&region, p, pos) {
            return None;
        }
        let bp = floor(pos);
        let mut out = Vec::new();
        {
            let cx = env.cx(&region, &scene, &mut out);
            if !spawn::check_rules(t, &cx, &lv, SpawnReason::TrialSpawner, bp, &mut rng) {
                return None;
            }
            if let Some(rules) = &data.rules {
                // `getBrightness(BLOCK)` and `getEffectiveSkyBrightness`.
                let (sky, block_light) = region.light(bp[0], bp[1], bp[2]);
                if !rules.allows(block_light as i32, sky as i32 - cx.sky_darken) {
                    return None;
                }
            }
        }
        // `EntityType.loadEntityRecursive`, snapped to the spawn position.
        let mut saved = data.entity.clone();
        saved.remove("Passengers");
        let mut m = mob::save::load(&saved, 0)?;
        if saved.get("UUID").is_none() {
            m.uuid = crate::game::ids::new_uuid();
        }
        m.spawn_reason = SpawnReason::TrialSpawner;
        m.pos = pos;
        m.old_pos = pos;
        let yaw = mob::wrap_degrees(rng.float() * 360.0);
        (m.yaw, m.head_yaw, m.body_yaw, m.old_yaw, m.pitch) = (yaw, yaw, yaw, yaw, 0.0);
        if t.is_a(mob::types_gen::base::MOB) {
            let mut cx = env.cx(&region, &scene, &mut out);
            if !spawn::spawn_obstruction_ok(&m, &cx, Some(&[])) {
                return None;
            }
            if data.only_id() {
                mob::own::finalize_spawn(&mut m, &mut cx, &mut Group::default());
            }
            m.persistent = true;
            if let Some(table) = &data.equipment {
                let origin = m.pos;
                self.equip_from_table(&mut m, table, origin);
            }
        }
        // `tryAddFreshEntityWithPassengers` refuses an entity that is already here.
        if self.mobs.list.by_uuid(m.uuid).is_some() {
            return None;
        }
        let uuid = m.uuid;
        let id = self.add_mob(m);
        for rider in data.entity.list("Passengers").unwrap_or(&[]).to_vec() {
            let Some(rc) = rider.as_compound() else { continue };
            let r = self.load_tree(rc, 1, Some(pos), &mut |m, saved| {
                m.pos = pos;
                m.old_pos = pos;
                m.spawn_reason = SpawnReason::TrialSpawner;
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
        // `FlameParticle.encode`: ordinary flames or soul fire.
        self.trial_event(p, 3011, ominous as i32);
        self.trial_event_at(bp, 3012, ominous as i32, pos);
        self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "trial_spawner.spawn_mob", extra: -1, state: 0, entity: "" });
        self.game_event_at(GameEvent::EntityPlace, bp, GameCtx::by(id));
        Some((uuid, id))
    }

    /// `TrialSpawner.ejectReward`: what the table gives pops out of the top.
    fn trial_eject_reward(&mut self, p: P, table: &str) {
        let drops = self.roll_loot(table, LootCtx { random: self.sequences.dice(), ..Default::default() });
        if drops.is_empty() {
            return;
        }
        for stack in drops {
            self.eject_up(p, stack);
        }
        self.trial_event(p, 3014, 0);
    }

    /// `DropItemDispenseBehavior.spawnItem` upwards with accuracy 2 from 1.2 blocks above
    /// the bottom of the block (trial spawner rewards, vault loot).
    pub(super) fn eject_up(&mut self, p: P, stack: ItemStack) {
        let pos = [p[0] as f64 + 0.5, p[1] as f64 + 1.2 - 0.125, p[2] as f64 + 0.5];
        let dev = 0.0172275 * 2.0;
        let tri = |mode: f64| mode + dev * (fastrand::f64() - fastrand::f64());
        let vel = [tri(0.0), tri(0.2), tri(0.0)];
        self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 0 });
    }

    /// A level event of the trial blocks for both editions (Java ids; Bedrock has its own
    /// particle events at the block's corner, and plays two of the sounds apart).
    pub(super) fn trial_event(&self, at: P, java: i32, data: i32) {
        self.trial_event_at(at, java, data, at.map(f64::from));
    }

    /// The same where a Bedrock client is to show it elsewhere than at the block's corner: the
    /// flames around a mob are at its feet.
    fn trial_event_at(&self, at: P, java: i32, data: i32, shown: [f64; 3]) {
        let [x, y, z] = at;
        let c = mid(at);
        self.broadcast_near(c, 64.0, Event::LevelEvent { x, y, z, java, bedrock: 0, data });
        let (bedrock, sound): (&[(i32, i32)], _) = match java {
            3011 | 3012 => (&[(3612, data)], ""),
            3013 => (&[(3611, data)], ""),
            3014 => (&[(3613, 0)], "trial_spawner.eject_item"),
            3015 => (&[(9811, data)], ""),
            3016 => (&[(9812, data)], ""),
            3017 => (&[(9813, data)], ""),
            3019 => (&[(3615, data)], ""),
            // Java shows it at the eyes of who brought the omen too (data 0), Bedrock only at
            // the spawner, together with the player it found.
            3020 if data != 0 => (&[(3616, 0), (3615, 1)], ""),
            3021 => (&[], "ominous_item_spawner.spawn_item"),
            _ => (&[], ""),
        };
        for &(id, data) in bedrock {
            self.broadcast_near(c, 64.0, Event::BedrockLevelEvent { pos: shown.map(|v| v as f32), id, data });
        }
        if !sound.is_empty() {
            self.broadcast_near(c, 16.0, Event::LevelSound { pos: c, name: sound, extra: -1, state: 0, entity: "" });
        }
    }

    /// `getDispensingItems`: what an ominous trial around here drops, rolled once from the
    /// config's table. Spawners in the same 30 by 20 by 30 blocks roll the same.
    fn trial_dispensing(&mut self, p: P, l: &mut TrialLive) {
        if l.dispensing.is_some() {
            return;
        }
        let table = l.now.active(true).ominous_items.clone();
        let low = [(p[0] as f32 / 30.0).floor() as i32, (p[1] as f32 / 20.0).floor() as i32, (p[2] as f32 / 30.0).floor() as i32];
        let seed = self.world.seed().wrapping_add(as_long(low));
        let drops = self.roll_loot(&table, LootCtx { random: self.sequences.seeded(seed), ..Default::default() });
        if !drops.is_empty() {
            l.dispensing = Some(drops.into_iter().map(|d| (d.with_count(1), d.count as i32)).collect());
        }
    }

    /// `spawnOminousOminousItemSpawner`: every 8 seconds an ominous trial hangs an item
    /// above one of its players or mobs.
    fn trial_item_spawner(&mut self, p: P, now: i64, l: &mut TrialLive) {
        self.trial_dispensing(p, l);
        let Some(list) = &l.dispensing else { return };
        let total = spawner::total_weight(list);
        if total <= 0 {
            return;
        }
        let Some(item) = spawner::pick(list, fastrand::i32(0..total)).cloned() else { return };
        if item.is_empty() || now < l.now.cooldown_ends_at {
            return;
        }
        let Some(pos) = self.trial_item_spawner_pos(p, l) else { return };
        let after = fastrand::i64(60..=120);
        self.add_mob(ominous::create(pos, item, after));
        let pitch = (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0;
        self.sound_at(mid(floor(pos)), "block.trial_spawner.spawn_item_begin", "ominous_item_spawner.spawn_item_begin", 1.0, pitch);
        self.broadcast_near(mid(p), 64.0, Event::BedrockLevelEvent { pos: p.map(|v| v as f32), id: 3612, data: 1 });
        l.now.cooldown_ends_at = now + Config::TICKS_BETWEEN_ITEM_SPAWNERS;
    }

    /// `calculatePositionToSpawnSpawner`: a few blocks above one of the trial's players or
    /// mobs near the spawner, below whatever is over its head.
    fn trial_item_spawner_pos(&self, p: P, l: &mut TrialLive) -> Option<[f64; 3]> {
        let c = mid(p);
        let r2 = (l.now.config.required_player_range as f64).powi(2);
        // (feet, height), players in the order the trial found them.
        let players: Vec<([f64; 3], f64)> = l
            .now
            .players
            .iter()
            .filter_map(|u| self.players.values().find(|q| q.snap.uuid == *u))
            .filter(|q| q.gamemode != 1 && q.draws_mobs() && q.alive())
            .map(|q| ([q.snap.pos.x, q.snap.pos.y, q.snap.pos.z], q.height()))
            .filter(|e| dist2f(e.0, c) <= r2)
            .collect();
        if players.is_empty() {
            return None;
        }
        // `selectEntityToSpawnItemAbove`: a coin decides between the mobs and the players.
        let targets = if fastrand::bool() {
            let mut mobs = Vec::new();
            for i in 0..l.now.mobs.len() {
                if let Some(m) = self.trial_mob(l, i).filter(|m| m.alive() && dist2f(m.pos, c) <= r2) {
                    mobs.push((m.pos, m.height()));
                }
            }
            mobs
        } else {
            players
        };
        let (feet, height) = match targets.len() {
            0 => return None,
            1 => targets[0],
            n => targets[fastrand::usize(0..n)],
        };
        // `calculatePositionAbove`.
        let up = (height as f32 + 2.0 + fastrand::i32(0..4) as f32) as f64;
        let world = self.world.clone();
        let region = Region::new(&world);
        let end = visual_end(&region, feet, [feet[0], feet[1] + up, feet[2]]);
        let down = [end[0] as f64 + 0.5, end[1] as f64 + 0.5 - 1.0, end[2] as f64 + 0.5];
        let b = floor(down);
        let reg = registry();
        let solid = !reg.shapes[reg.info(region.block(b[0], b[1], b[2])).shape as usize].is_empty();
        (!solid).then_some(down)
    }

    /// `OminousItemSpawner.tickServer`: a warning sound 36 ticks before its time, then the
    /// item goes (shot down if it is a projectile, dropped otherwise) and it is gone.
    pub(super) fn item_spawner_tick(&mut self, m: &mut mob::Mob) {
        self.projectile_base_tick(m);
        if m.removed {
            return;
        }
        let after = ominous::after(m);
        let age = m.age as i64;
        if age == after - ominous::WARNING_TICKS {
            self.sound_at(mid(m.block_pos()), "block.trial_spawner.about_to_spawn_item", "ominous_item_spawner.about_to_spawn_item", 1.0, 1.0);
        }
        if age < after {
            return;
        }
        let item = ominous::item(m);
        if !item.is_empty() {
            let pos = m.pos;
            // `spawnProjectile`: the item's own dispenser settings, straight down.
            let cfg = shoot_config(&item);
            let (power, uncertainty) = cfg.as_deref().map_or((1.1, 6.0), shoot_power);
            let spawned = match self.shoot_item(pos, [0.0, -1.0, 0.0], &item, power, uncertainty) {
                Some(shot) => {
                    if let Some(cfg) = &cfg {
                        self.shoot_sound(cfg, pos, pos, false);
                    }
                    if let Some(pr) = shot.and_then(|id| self.mobs.list.get_mut(&id)) {
                        pj::set_owner(pr, Some((m.id, m.uuid, false)));
                    }
                    shot
                }
                None => {
                    let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
                    Some(self.spawn_entity(pos, vel, Body::Item { stack: item, pickup_delay: 0 }))
                }
            };
            self.trial_event(m.block_pos(), 3021, 1);
            self.game_event(GameEvent::EntityPlace, pos, GameCtx::maybe(spawned));
            ominous::set_item(m, ItemStack::EMPTY);
        }
        // `kill`.
        m.removed = true;
        self.game_event_from(GameEvent::EntityDie, m.pos, m, None);
    }
}
