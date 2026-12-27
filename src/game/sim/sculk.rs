//! Sculk blocks of vanilla 26.4.1: sculk sensors and calibrated sensors (`SculkSensorBlock`,
//! `SculkSensorBlockEntity`), shriekers with the players' warden warnings
//! (`SculkShriekerBlockEntity`, `WardenSpawnTracker`), catalysts and the sculk they spread
//! (`SculkCatalystBlockEntity`, `SculkSpreader`, `SculkBlock`, `SculkVeinBlock`,
//! `MultifaceSpreader`).
//!
//! What they hear comes from `gameevent.rs`; this file is what they do about it.

use super::gameevent::{BlockListener, GameCtx};
use super::update::*;
use super::*;
use crate::data::reloaded::Reloaded;
use crate::game::gameevent::GameEvent;
use crate::game::vibration::{self, WardenTracker};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{self as wl, Dir, FLUID_WATER};
use std::sync::OnceLock;

/// What a block is to the sculk code (one table lookup per block state).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game) enum Role {
    None,
    Sensor,
    Calibrated,
    Shrieker,
    Catalyst,
    /// The sculk block.
    Sculk,
    /// Sculk veins.
    Vein,
    /// The other blocks of `MultifaceBlock` (glow lichen, resin clumps).
    Multiface,
}

pub(in crate::game) fn role(state: u16) -> Role {
    static T: OnceLock<Vec<Role>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let reg = registry();
        (0..reg.blocks.len() as u16)
            .map(|b| match block_extra(b).class {
                "SculkSensorBlock" => Role::Sensor,
                "CalibratedSculkSensorBlock" => Role::Calibrated,
                "SculkShriekerBlock" => Role::Shrieker,
                "SculkCatalystBlock" => Role::Catalyst,
                "SculkBlock" => Role::Sculk,
                "SculkVeinBlock" => Role::Vein,
                "GlowLichenBlock" | "MultifaceBlock" => Role::Multiface,
                _ => Role::None,
            })
            .collect()
    });
    t[registry().block_index(state) as usize]
}

impl Role {
    fn listener(self) -> Option<BlockListener> {
        Some(match self {
            Role::Sensor => BlockListener::Sensor,
            Role::Calibrated => BlockListener::Calibrated,
            Role::Shrieker => BlockListener::Shrieker,
            Role::Catalyst => BlockListener::Catalyst,
            _ => return None,
        })
    }
}

struct Ids {
    sculk: u16,
    vein: u16,
    sensor: u16,
    shrieker: u16,
    air: u16,
    water: u16,
    replaceable: &'static items::Bits,
    inhibitors: &'static items::Bits,
    fire: &'static items::Bits,
    resonators: &'static items::Bits,
    /// Blocks sculk veins never grow against.
    no_vein: [u16; 3],
}

fn ids() -> &'static Ids {
    static X: Reloaded<Ids> = Reloaded::new();
    X.get_or_init(|| Ids {
        sculk: wl::default_state("sculk"),
        vein: wl::default_state("sculk_vein"),
        sensor: wl::default_state("sculk_sensor"),
        shrieker: wl::default_state("sculk_shrieker"),
        air: wl::default_state("air"),
        water: wl::default_state("water"),
        replaceable: wl::tag("sculk_replaceable"),
        inhibitors: wl::tag("sculk_growth_inhibitors"),
        fire: wl::tag("fire"),
        resonators: wl::tag("vibration_resonators"),
        no_vein: [wl::block_index("sculk"), wl::block_index("sculk_catalyst"), wl::block_index("moving_piston")],
    })
}

#[inline]
fn has_face(state: u16, d: Dir) -> bool {
    kind::get_bool(state, d.name())
}

/// `MultifaceBlock.availableFaces`, packed as `MultifaceBlock.pack` does (bit = direction).
fn faces_of(state: u16) -> u8 {
    if !matches!(role(state), Role::Vein | Role::Multiface) {
        return 0;
    }
    Dir::ALL.iter().filter(|&&d| has_face(state, d)).fold(0, |m, &d| m | 1 << d as u8)
}

#[inline]
fn dir_of(d: Dir) -> u8 {
    d as u8
}

// ====================================================================== sensors

/// `SculkSensorBlock.RESONANCE_PITCH_BEND`: the note an amethyst block answers with, by
/// vibration frequency.
fn resonance_pitch(frequency: i32) -> f32 {
    const TONES: [i32; 16] = [0, 0, 2, 4, 6, 7, 9, 10, 12, 14, 15, 18, 19, 21, 22, 24];
    2f64.powf((TONES[frequency.clamp(0, 15) as usize] - 12) as f64 / 12.0) as f32
}

#[inline]
fn phase(state: u16) -> &'static str {
    kind::value(state, "sculk_sensor_phase").unwrap_or("inactive")
}

impl Sim {
    /// `SculkSensorBlock.updateNeighbours`.
    fn sensor_update_neighbours(&mut self, p: P, state: u16) {
        let b = kind::block(state);
        self.update_neighbors_at(p, b);
        self.update_neighbors_at(rel(p, DOWN), b);
    }

    /// `User.canReceiveVibration` of the listening blocks.
    pub(super) fn block_can_receive(&self, p: P, kind: BlockListener, origin: P, ev: GameEvent, ctx: GameCtx) -> bool {
        let state = self.bs(p);
        if role(state).listener() != Some(kind) {
            return false;
        }
        match kind {
            BlockListener::Sensor | BlockListener::Calibrated => {
                if kind == BlockListener::Calibrated {
                    // The comparison signal comes in at the back.
                    let Some(facing) = kind::value(state, "facing").and_then(place::dir_by_name) else { return false };
                    let d = opposite(facing);
                    let back = self.get_signal(rel(p, d), d);
                    if back != 0 && ev.frequency() as i32 != back {
                        return false;
                    }
                }
                if origin == p && matches!(ev, GameEvent::BlockDestroy | GameEvent::BlockPlace) {
                    return false;
                }
                ev.frequency() != 0 && phase(state) == "inactive"
            }
            BlockListener::Shrieker => !kind::get_bool(state, "shrieking") && self.player_behind(ctx.source).is_some(),
            BlockListener::Catalyst => false,
        }
    }

    /// `User.onReceiveVibration` of the listening blocks.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn block_receives(&mut self, p: P, kind: BlockListener, _origin: P, ev: GameEvent, source: Option<i32>, owner: Option<i32>, distance: f32) {
        let state = self.bs(p);
        if role(state).listener() != Some(kind) {
            return;
        }
        match kind {
            BlockListener::Sensor | BlockListener::Calibrated => {
                if phase(state) != "inactive" {
                    return;
                }
                let frequency = ev.frequency() as i32;
                if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
                    l.last_frequency = frequency;
                    l.dirty = true;
                }
                let radius = if kind == BlockListener::Calibrated { 16 } else { 8 };
                let power = vibration::redstone_strength(distance, radius);
                self.sensor_activate(source, p, state, power, frequency);
            }
            BlockListener::Shrieker => {
                let player = self.player_behind(owner.or(source));
                self.reach_doer(player);
                self.try_shriek(p, player);
            }
            BlockListener::Catalyst => {}
        }
    }

    /// `SculkSensorBlock.activate`.
    fn sensor_activate(&mut self, source: Option<i32>, p: P, state: u16, power: i32, frequency: i32) {
        let active_ticks = if role(state) == Role::Calibrated { 10 } else { 30 };
        self.set_and_update(p, kind::set_int(kind::set_str(state, "sculk_sensor_phase", "active"), "power", power));
        self.schedule_block(p, kind::block(state), active_ticks, 0);
        self.sensor_update_neighbours(p, state);
        self.try_resonate(source, p, frequency);
        self.game_event_at(GameEvent::SculkSensorTendrilsClicking, p, GameCtx::maybe(source));
        if !kind::get_bool(state, "waterlogged") {
            self.sound_at(pos_f(p), "block.sculk_sensor.clicking", "power.on.sculk_sensor", 1.0, fastrand::f32() * 0.2 + 0.8);
        }
    }

    /// `SculkSensorBlock.tryResonateVibration`: amethyst blocks next to the sensor pass the
    /// vibration on.
    fn try_resonate(&mut self, source: Option<i32>, p: P, frequency: i32) {
        for d in ALL_DIRS {
            let q = rel(p, d);
            let s = self.bs(q);
            if wl::in_tag(s, ids().resonators) {
                self.game_event_at(GameEvent::resonate(frequency.clamp(1, 15) as u8), q, GameCtx::by_block(source, s));
                let pitch = resonance_pitch(frequency);
                self.sound_at(pos_f(q), "block.amethyst_block.resonate", "", 1.0, pitch);
                let event = Event::BedrockLevelEvent { pos: q.map(|v| v as f32), id: BEDROCK_AMETHYST_RESONATE, data: (pitch * 1000.0) as i32 };
                self.broadcast_near(pos_f(q), 16.0, event);
            }
        }
    }

    /// `SculkSensorBlock.tick`: the scheduled tick that ends the active phase, then the
    /// cooldown.
    pub(super) fn sensor_tick(&mut self, state: u16, p: P) {
        match phase(state) {
            "active" => {
                // `deactivate`.
                self.set_and_update(p, kind::set_int(kind::set_str(state, "sculk_sensor_phase", "cooldown"), "power", 0));
                self.schedule_block(p, kind::block(state), 10, 0);
                self.sensor_update_neighbours(p, state);
            }
            "cooldown" => {
                self.set_and_update(p, kind::set_str(state, "sculk_sensor_phase", "inactive"));
                if !kind::get_bool(state, "waterlogged") {
                    self.sound_at(pos_f(p), "block.sculk_sensor.clicking_stop", "power.off.sculk_sensor", 1.0, fastrand::f32() * 0.2 + 0.8);
                }
            }
            _ => {}
        }
    }

    /// `SculkSensorBlock.onPlace`: a powered sensor put down without its tick goes quiet.
    pub(super) fn sensor_on_place(&mut self, state: u16, p: P, old: u16) {
        if kind::block(state) != kind::block(old) && kind::get_int(state, "power") > 0 && !self.has_block_tick(p, kind::block(state)) {
            self.set_block_flags(p, kind::set_int(state, "power", 0), fl::CLIENTS | fl::KNOWN_SHAPE);
        }
    }

    /// `SculkSensorBlock.affectNeighborsAfterRemoval`.
    pub(super) fn sensor_after_removal(&mut self, old: u16, p: P) {
        if phase(old) == "active" {
            self.sensor_update_neighbours(p, old);
        }
    }

    /// `getAnalogOutputSignal`: a comparator reads the frequency of the vibration an active
    /// sensor heard.
    pub(super) fn sensor_analog_signal(&self, state: u16, p: P) -> i32 {
        if phase(state) != "active" {
            return 0;
        }
        match self.eng.listeners.blocks.get(&p) {
            Some(l) => l.last_frequency,
            None => self.world.block_entity(p[0], p[1], p[2]).and_then(|c| c.int("last_vibration_frequency")).unwrap_or(0) as i32,
        }
    }

    /// `Block.stepOn` of sensors and shriekers: entity `by` stands on the block at `p`.
    pub(super) fn sculk_step_on(&mut self, p: P, state: u16, by: i32) {
        match role(state) {
            r @ (Role::Sensor | Role::Calibrated) => {
                if phase(state) != "inactive" || self.mobs.list.get(&by).is_some_and(|m| m.ty == crate::game::mob::types_gen::id::WARDEN) {
                    return;
                }
                let Some(kind) = r.listener() else { return };
                if !self.eng.listeners.blocks.contains_key(&p) || !self.block_can_receive(p, kind, p, GameEvent::Step, GameCtx::block(state)) {
                    return;
                }
                let Some(at) = self.entity_position(by) else { return };
                self.schedule_block_vibration(p, GameEvent::Step, GameCtx::by(by), at);
            }
            Role::Shrieker => {
                let player = self.player_behind(Some(by));
                self.reach_doer(player);
                self.try_shriek(p, player);
            }
            _ => {}
        }
    }

    // ================================================================== shriekers

    fn shrieker_warning(&self, p: P) -> i32 {
        match self.eng.listeners.blocks.get(&p) {
            Some(l) => l.warning_level,
            None => self.world.block_entity(p[0], p[1], p[2]).and_then(|c| c.int("warning_level")).unwrap_or(0) as i32,
        }
    }

    fn set_shrieker_warning(&mut self, p: P, level: i32) {
        if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
            if l.warning_level != level {
                l.warning_level = level;
                l.dirty = true;
            }
        } else if let Some(mut c) = self.world.block_entity(p[0], p[1], p[2]) {
            c.insert("warning_level", Tag::Int(level));
            self.world.set_block_entity_quiet(p[0], p[1], p[2], "sculk_shrieker", c);
        }
    }

    /// `SculkShriekerBlockEntity.canRespond`.
    fn shrieker_can_respond(&self, state: u16) -> bool {
        kind::get_bool(state, "can_summon") && self.s.difficulty != 0 && self.rules.bool("spawn_wardens")
    }

    /// `SculkShriekerBlockEntity.tryShriek`.
    pub(super) fn try_shriek(&mut self, p: P, player: Option<i32>) {
        let Some(player) = player else { return };
        let state = self.bs(p);
        if role(state) != Role::Shrieker || kind::get_bool(state, "shrieking") {
            return;
        }
        self.set_shrieker_warning(p, 0);
        let warned = !self.shrieker_can_respond(state) || {
            // `tryToWarn`.
            let level = self.warden_try_warn(p, player);
            if let Some(l) = level {
                self.set_shrieker_warning(p, l);
            }
            level.is_some()
        };
        if warned {
            // `shriek`.
            self.set_block_flags(p, kind::set_bool(state, "shrieking", true), fl::CLIENTS);
            self.schedule_block(p, kind::block(state), 90, 0);
            // Level event 3007 is the shriek's particles and sound on Java; Bedrock gets the
            // particles as a generic level event and the sound on its own.
            self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 3007, bedrock: 0, data: 0 });
            self.bedrock_event_nbt(pos_f(p), 64.0, BEDROCK_SCULK_SHRIEK, || {
                let mut c = Compound::new();
                for (k, v) in ["originX", "originY", "originZ"].into_iter().zip(p) {
                    c.insert(k, Tag::Int(v));
                }
                c
            });
            self.sound_at(pos_f(p), "", "block.sculk_shrieker.shriek", 2.0, 1.0);
            self.game_event_at(GameEvent::Shriek, p, GameCtx::by(player));
        }
    }

    /// `SculkShriekerBlock.tick`: the shriek ends, and the warden answers.
    pub(super) fn shrieker_tick(&mut self, state: u16, p: P) {
        if kind::get_bool(state, "shrieking") {
            let quiet = kind::set_bool(state, "shrieking", false);
            self.set_and_update(p, quiet);
            let level = self.shrieker_warning(p);
            self.shrieker_respond(p, quiet, level);
        }
    }

    /// `SculkShriekerBlockEntity.tryRespond`: a warden comes out of the ground at the fourth
    /// warning; before that it is only heard. Either way it gets dark.
    fn shrieker_respond(&mut self, p: P, state: u16, level: i32) {
        if !self.shrieker_can_respond(state) || level <= 0 {
            return;
        }
        let warden = crate::game::mob::types_gen::id::WARDEN;
        let summoned = level >= 4 && self.spawn_on_collider(warden, crate::game::mob::SpawnReason::Triggered, p, 20, [5, 6], false).is_some();
        if !summoned {
            let sound = match level {
                1 => "entity.warden.nearby_close",
                2 => "entity.warden.nearby_closer",
                3 => "entity.warden.nearby_closest",
                _ => "entity.warden.listening_angry",
            };
            let bedrock = match level {
                1 => "nearby_close",
                2 => "nearby_closer",
                3 => "nearby_closest",
                _ => "listening_angry",
            };
            let r = || fastrand::i32(-10..=10);
            let at = [(p[0] + r()) as f64, (p[1] + r()) as f64, (p[2] + r()) as f64];
            self.broadcast_near(at, 80.0, Event::Sound { java: sound, bedrock: "", pos: at, volume: 5.0, pitch: 1.0 });
            self.broadcast_near(at, 80.0, Event::LevelSound { pos: at, name: bedrock, extra: -1, state: 0, entity: "minecraft:warden" });
        }
        self.darkness_around(pos_f(p), 40.0, None);
    }

    /// `Warden.applyDarknessAround` (`MobEffectUtil.addEffectToPlayersAround`): Darkness
    /// for 13 seconds for the survival-mode players nearby whose own is about to end, but for
    /// those on the team `friends`.
    pub(super) fn darkness_around(&mut self, at: [f64; 3], radius: f64, friends: Option<&str>) {
        use crate::game::effect::{DARKNESS, Effect};
        let ids: Vec<i32> = self
            .players
            .values()
            .filter(|p| matches!(p.gamemode, 0 | 2))
            .filter(|p| friends.is_none() || self.teams().team_of(&p.snap.name).map(|t| t.name.as_str()) != friends)
            .filter(|p| {
                let (dx, dy, dz) = (p.snap.pos.x - at[0], p.snap.pos.y - at[1], p.snap.pos.z - at[2]);
                dx * dx + dy * dy + dz * dz < radius * radius
            })
            .filter(|p| p.effects.iter().find(|e| e.id == DARKNESS).is_none_or(|e| !e.infinite() && e.duration <= 199))
            .map(|p| p.snap.id)
            .collect();
        for id in ids {
            let mut e = Effect::new(DARKNESS, 260, 0);
            e.particles = false;
            e.icon = false;
            self.add_effect(id, e);
        }
    }

    /// `WardenSpawnTracker.tryWarn`: a shriek warns the players around the shrieker, unless a
    /// warden is already about or one of them was warned in the last ten seconds. Returns
    /// their new warning level.
    fn warden_try_warn(&mut self, p: P, trigger: i32) -> Option<i32> {
        let c = pos_f(p);
        let area = Aabb { min: c.map(|v| v - 24.0), max: c.map(|v| v + 24.0) };
        let warden = crate::game::mob::types_gen::id::WARDEN;
        if self.mobs.list.of_kind(warden).any(|m| m.bb().intersects(&area)) {
            return None;
        }
        let mut players: Vec<i32> = self
            .players
            .values()
            .filter(|pl| pl.draws_mobs() && pl.alive())
            .filter(|pl| {
                let (dx, dy, dz) = (pl.snap.pos.x - c[0], pl.snap.pos.y - c[1], pl.snap.pos.z - c[2]);
                dx * dx + dy * dy + dz * dz < 16.0 * 16.0
            })
            .map(|pl| pl.snap.id)
            .collect();
        if !players.contains(&trigger) {
            players.push(trigger);
        }
        let trackers: Vec<WardenTracker> = players.iter().filter_map(|id| self.players.get(id)).map(|pl| pl.warden).collect();
        if trackers.iter().any(|t| t.cooldown_ticks > 0) {
            return None;
        }
        // The highest warning level among them goes up and becomes everyone's.
        let mut top = *trackers.iter().reduce(|a, b| if a.warning_level >= b.warning_level { a } else { b })?;
        top.increase();
        for id in players {
            if let Some(pl) = self.players.get_mut(&id) {
                pl.warden = top;
            }
        }
        Some(top.warning_level)
    }

    /// `SpawnUtil.trySpawnMob`: a mob on solid ground near a block, as far to the sides and
    /// up or down as `range` says. Wardens are put there by shriekers wherever it is
    /// (`Strategy.ON_TOP_OF_COLLIDER`); the creakings of creaking hearts (`picky`) need room
    /// and don't stand on leaves (`ON_TOP_OF_COLLIDER_NO_LEAVES`, `checkCollisions`).
    pub(super) fn spawn_on_collider(
        &mut self,
        ty: u16,
        reason: crate::game::mob::SpawnReason,
        start: P,
        attempts: i32,
        [range_xz, range_y]: [i32; 2],
        picky: bool,
    ) -> Option<i32> {
        use crate::game::mob::{Mob, spawn};
        let f = wl::facts();
        let leaves = |s: u16| picky && tags().block("leaves").is_some_and(|t| t.contains(registry().block_index(s)));
        for _ in 0..attempts {
            let dx = fastrand::i32(-range_xz..=range_xz);
            let dz = fastrand::i32(-range_xz..=range_xz);
            let mut q = [start[0] + dx, start[1] + range_y, start[2] + dz];
            if !self.border_contains(self.dim(), q) {
                continue;
            }
            // `moveToPossibleSpawnPosition`: down to the first block with a full top and
            // nothing to bump into above it.
            let mut above = self.bs(q);
            let mut found = false;
            for _ in -range_y..=range_y {
                q[1] -= 1;
                let cur = self.bs(q);
                if !crate::game::mob::view::has_shape(above) && !leaves(cur) && f.collision_face_full(cur, Dir::Up) {
                    q[1] += 1;
                    found = true;
                    break;
                }
                above = cur;
            }
            if !found {
                continue;
            }
            let pos = [q[0] as f64 + 0.5, q[1] as f64, q[2] as f64 + 0.5];
            let mut m = Mob::new(ty, 0, pos, reason);
            let yaw = crate::game::mob::wrap_degrees(fastrand::f32() * 360.0);
            m.yaw = yaw;
            m.head_yaw = yaw;
            m.body_yaw = yaw;
            let env = self.mob_env();
            let scene = self.scene_now();
            let world = self.world.clone();
            let region = crate::game::mob::view::Region::new(&world);
            let mut out = Vec::new();
            let ok = {
                let mut cx = env.cx(&region, &scene, &mut out);
                let fits = !picky || !crate::game::mob::view::has_collision(&region, &m.bb());
                if fits && spawn::mob_spawn_rules(&m, &cx) && spawn::spawn_obstruction_ok(&m, &cx, Some(&[])) {
                    let b = m.b;
                    b.finalize_spawn(&mut m, &mut cx, &mut spawn::Group::default());
                    crate::game::mob::tick::play_ambient_sound(&mut m, &mut cx);
                    true
                } else {
                    false
                }
            };
            if ok {
                let id = self.add_mob(m);
                drop(scene);
                self.run_mob_actions(&env, &region, out);
                return Some(id);
            }
        }
        None
    }

    // ================================================================== catalysts

    /// `CatalystListener.handleGameEvent`: something died near a catalyst. The nearest one
    /// takes its experience and turns it into sculk charges.
    pub(super) fn catalyst_hears(&mut self, p: P, ev: GameEvent, ctx: GameCtx, pos: [f64; 3]) {
        if ev != GameEvent::EntityDie {
            return;
        }
        let Some(dead) = ctx.source else { return };
        let state = self.bs(p);
        if role(state) != Role::Catalyst {
            return;
        }
        // `wasExperienceConsumed`, `getExperienceReward` and `skipDropExperience`.
        let Some(xp) = self.take_death_experience(dead) else { return };
        if xp > 0 {
            let at = [pos[0].floor() as i32, (pos[1] + 0.5).floor() as i32, pos[2].floor() as i32];
            if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
                add_cursors(&mut l.cursors, at, xp);
                l.dirty = true;
            }
            self.eng.listeners.queue(p);
        }
        // `bloom`.
        self.set_and_update(p, kind::set_bool(state, "bloom", true));
        self.schedule_block(p, kind::block(state), 8, 0);
        self.java_specks("minecraft:sculk_soul", [p[0] as f64 + 0.5, p[1] as f64 + 1.15, p[2] as f64 + 0.5], 2, [0.2, 0.0, 0.2], 0.0);
        self.sound_at(pos_f(p), "block.sculk_catalyst.bloom", "", 2.0, 0.6 + fastrand::f32() * 0.4);
        // A Bedrock client makes both of one event.
        self.bedrock_event_nbt(pos_f(p), 64.0, BEDROCK_SCULK_BLOOM, || {
            let mut c = Compound::new();
            for (k, v) in ["originX", "originY", "originZ"].into_iter().zip(p) {
                c.insert(k, Tag::Int(v));
            }
            c
        });
    }

    /// `SculkCatalystBlock.tick`: the bloom ends.
    pub(super) fn catalyst_block_tick(&mut self, state: u16, p: P) {
        if kind::get_bool(state, "bloom") {
            self.set_and_update(p, kind::set_bool(state, "bloom", false));
        }
    }

    /// The scheduled ticks of shriekers and catalysts (sensors have their own block kind).
    pub(super) fn sculk_tick(&mut self, state: u16, p: P) -> bool {
        match role(state) {
            Role::Shrieker => self.shrieker_tick(state, p),
            Role::Catalyst => self.catalyst_block_tick(state, p),
            _ => return false,
        }
        true
    }

    /// `SculkSpreader.updateCursors` for a catalyst's charges (its block entity tick).
    pub(super) fn catalyst_tick(&mut self, origin: P) {
        let Some(l) = self.eng.listeners.blocks.get_mut(&origin) else { return };
        if l.cursors.is_empty() {
            return;
        }
        let cursors = std::mem::take(&mut l.cursors);
        l.dirty = true;
        let mut processed: Vec<Cursor> = Vec::with_capacity(cursors.len());
        // The cursor others at its position merge into, as an index into `processed`.
        let mut mergeable: HashMap<P, usize> = HashMap::new();
        let mut charges: Vec<(P, i32)> = Vec::new();
        for mut c in cursors {
            // `isPosUnreasonable`.
            if (0..3).map(|i| (c.pos[i] - origin[i]).abs()).max().unwrap_or(0) > 1024 {
                continue;
            }
            self.cursor_update(&mut c, origin);
            if c.charge <= 0 {
                self.sculk_charge_event(c.pos, 0);
                continue;
            }
            match charges.iter_mut().find(|(p, _)| *p == c.pos) {
                Some((_, n)) => *n += c.charge,
                None => charges.push((c.pos, c.charge)),
            }
            match mergeable.get(&c.pos).copied() {
                None => {
                    mergeable.insert(c.pos, processed.len());
                    processed.push(c);
                }
                Some(i) if c.charge + processed[i].charge <= MAX_CHARGE => {
                    // `mergeWith`.
                    processed[i].charge += c.charge;
                    processed[i].update_delay = processed[i].update_delay.min(c.update_delay);
                }
                Some(i) => {
                    if c.charge < processed[i].charge {
                        mergeable.insert(c.pos, processed.len());
                    }
                    processed.push(c);
                }
            }
        }
        for (pos, charge) in charges {
            let faces = mergeable.get(&pos).and_then(|&i| processed[i].facings);
            if charge > 0 {
                let particles = ((charge as f64).ln_1p() / 2.3f32 as f64) as i32 + 1;
                match faces {
                    Some(faces) => self.sculk_charge_event(pos, (particles << 6) + faces as i32),
                    // It has not been in sculk yet: Java shows nothing, Bedrock does.
                    None => self.bedrock_charge(pos, particles, -1),
                }
            }
        }
        if let Some(l) = self.eng.listeners.blocks.get_mut(&origin) {
            // Charges that arrived meanwhile (a death caused by the spread) stay.
            processed.append(&mut l.cursors);
            l.cursors = processed;
        }
    }

    /// Level event 3006: the charge particles on sculk, or its pop when `data` is 0.
    fn sculk_charge_event(&self, p: P, data: i32) {
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 3006, bedrock: 0, data });
        let java = data & 63;
        let bit = |from: i32, to: i32| ((java >> from) & 1) << to;
        self.bedrock_charge(p, data >> 6, bit(0, 0) | bit(1, 1) | bit(3, 2) | bit(4, 3) | bit(2, 4) | bit(5, 5));
    }

    /// The same for Bedrock: a generic level event with the block, the particle count and the
    /// faces (down, up, south, west, north, east bits; Geyser's mapping; -1 for none).
    fn bedrock_charge(&self, p: P, particles: i32, facing: i32) {
        let id = if particles == 0 { BEDROCK_SCULK_CHARGE_POP } else { BEDROCK_SCULK_CHARGE };
        self.bedrock_event_nbt(pos_f(p), 64.0, id, || {
            let mut c = Compound::new();
            for (k, v) in ["x", "y", "z"].into_iter().zip(p) {
                c.insert(k, Tag::Int(v));
            }
            if particles != 0 {
                c.insert("charge", Tag::Short(particles as i16));
                c.insert("facing", Tag::Short(facing as i16));
            }
            c
        });
    }

    // ================================================================== the spreader

    /// `ChargeCursor.update`.
    fn cursor_update(&mut self, c: &mut Cursor, origin: P) {
        if c.charge <= 0 {
            return;
        }
        if c.update_delay > 0 {
            c.update_delay -= 1;
            return;
        }
        let mut st = self.bs(c.pos);
        let mut b = role(st);
        if self.attempt_spread_vein(c.pos, st, c.facings, b) {
            if b != Role::Sculk {
                st = self.bs(c.pos);
                b = role(st);
            }
            self.sound_at(pos_f(c.pos), "block.sculk.spread", "block.sculk.spread", 1.0, 1.0);
        }
        c.charge = self.use_charge(b, c, origin);
        if c.charge <= 0 {
            self.vein_discharged(st, c.pos);
            return;
        }
        if let Some(t) = self.cursor_move_pos(c.pos) {
            self.vein_discharged(st, c.pos);
            c.pos = t;
            st = self.bs(t);
        }
        if matches!(role(st), Role::Sculk | Role::Vein) {
            c.facings = Some(faces_of(st));
        }
        c.decay_delay = if matches!(b, Role::Sculk | Role::Vein) { 1 } else { (c.decay_delay - 1).max(0) };
        c.update_delay = 1;
    }

    /// `SculkBehaviour.attemptSpreadVein` of the block a charge is in.
    fn attempt_spread_vein(&mut self, p: P, st: u16, facings: Option<u8>, b: Role) -> bool {
        match (b, facings) {
            (Role::Sculk | Role::Vein, _) => self.vein_spread_all(st, p, false) > 0,
            // A charge that never sat in sculk: veins on the faces of the block it is in.
            (_, None) => {
                let cur = self.bs(p);
                self.vein_spread_all(cur, p, true) > 0
            }
            // It left sculk for a hole: the veins it remembers grow back.
            (_, Some(f)) if f != 0 => {
                if !wl::is_air(st) && !wl::facts().fluid(st).is_source_of(FLUID_WATER) {
                    false
                } else {
                    self.vein_regrow(p, st, f)
                }
            }
            _ => self.vein_spread_all(st, p, false) > 0,
        }
    }

    /// `SculkBehaviour.attemptUseCharge`.
    fn use_charge(&mut self, b: Role, c: &Cursor, origin: P) -> i32 {
        match b {
            Role::Sculk => self.sculk_use_charge(c, origin),
            Role::Vein => {
                if self.vein_place_sculk(c.pos) {
                    c.charge - 1
                } else if fastrand::i32(0..CHARGE_DECAY) == 0 {
                    (c.charge as f32 * 0.5).floor() as i32
                } else {
                    c.charge
                }
            }
            _ => {
                if c.decay_delay > 0 {
                    c.charge
                } else {
                    0
                }
            }
        }
    }

    /// `SculkBlock.attemptUseCharge`: charges in sculk grow sensors and shriekers away from
    /// the catalyst, and fade the farther they are.
    fn sculk_use_charge(&mut self, c: &Cursor, origin: P) -> i32 {
        let charge = c.charge;
        if charge == 0 || fastrand::i32(0..CHARGE_DECAY) != 0 {
            return charge;
        }
        let p = c.pos;
        let dist_sq = (0..3).map(|i| ((p[i] - origin[i]) as f64).powi(2)).sum::<f64>();
        let close = dist_sq < (NO_GROWTH_RADIUS * NO_GROWTH_RADIUS) as f64;
        if !close && self.can_place_growth(p) {
            if fastrand::i32(0..GROWTH_COST) < charge {
                let at = rel(p, UP);
                // Shriekers that grow this way never summon wardens.
                let mut growth = if fastrand::i32(0..11) == 0 { ids().shrieker } else { ids().sensor };
                if !wl::facts().fluid(self.bs(at)).is_empty() {
                    growth = kind::set_bool(growth, "waterlogged", true);
                }
                self.set_and_update(at, growth);
                if let Some(s) = crate::data::sounds::block_sounds(growth) {
                    let bedrock = if role(growth) == Role::Shrieker { "block.sculk_shrieker.place" } else { "block.sculk_sensor.place" };
                    self.block_sound(None, pos_f(p), s.place, 1.0, 1.0);
                    self.sound_at(pos_f(p), "", bedrock, 1.0, 1.0);
                }
            }
            return (charge - GROWTH_COST).max(0);
        }
        if fastrand::i32(0..ADDITIONAL_DECAY) != 0 {
            return charge;
        }
        let penalty = if close {
            1
        } else {
            // `getDecayPenalty`.
            let d = dist_sq.sqrt() as f32 - NO_GROWTH_RADIUS as f32;
            let reach = ((24 - NO_GROWTH_RADIUS) * (24 - NO_GROWTH_RADIUS)) as f32;
            ((charge as f32 * (d * d / reach).min(1.0) * 0.5) as i32).max(1)
        };
        charge - penalty
    }

    /// `SculkBlock.canPlaceGrowth`: open above, and at most two sensors or shriekers around.
    fn can_place_growth(&self, p: P) -> bool {
        let above = self.bs(rel(p, UP));
        if !(wl::is_air(above) || above == ids().water) {
            return false;
        }
        let mut n = 0;
        for x in -4..=4 {
            for y in 0..=2 {
                for z in -4..=4 {
                    if wl::in_tag(self.bs([p[0] + x, p[1] + y, p[2] + z]), ids().inhibitors) {
                        n += 1;
                        if n > 2 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// `ChargeCursor.getValidMovementPos`: where a charge goes next: sculk or a vein beside
    /// it, a vein on something sculk can replace first.
    fn cursor_move_pos(&self, p: P) -> Option<P> {
        static NEIGHBOURS: OnceLock<[P; 18]> = OnceLock::new();
        let offsets = *NEIGHBOURS.get_or_init(|| {
            let mut v = Vec::with_capacity(18);
            // `BlockPos.betweenClosedStream` order: x fastest, then y, then z.
            for z in -1..=1 {
                for y in -1..=1 {
                    for x in -1..=1 {
                        if (x == 0 || y == 0 || z == 0) && (x, y, z) != (0, 0, 0) {
                            v.push([x, y, z]);
                        }
                    }
                }
            }
            v.try_into().unwrap()
        });
        let mut target = p;
        for o in Self::shuffled(offsets) {
            let n = [p[0] + o[0], p[1] + o[1], p[2] + o[2]];
            let st = self.bs(n);
            if matches!(role(st), Role::Sculk | Role::Vein) && self.cursor_unobstructed(p, o) {
                target = n;
                if self.vein_has_substrate(st, n) {
                    break;
                }
            }
        }
        (target != p).then_some(target)
    }

    /// `ChargeCursor.isMovementUnobstructed`: a diagonal step needs an open side.
    fn cursor_unobstructed(&self, from: P, delta: P) -> bool {
        if delta[0].abs() + delta[1].abs() + delta[2].abs() == 1 {
            return true;
        }
        let open = |d: Dir| !wl::facts().sturdy(self.bs(rel(from, dir_of(d))), d.opposite());
        let dx = if delta[0] < 0 { Dir::West } else { Dir::East };
        let dy = if delta[1] < 0 { Dir::Down } else { Dir::Up };
        let dz = if delta[2] < 0 { Dir::North } else { Dir::South };
        if delta[0] == 0 {
            open(dy) || open(dz)
        } else if delta[1] == 0 {
            open(dx) || open(dz)
        } else {
            open(dx) || open(dy)
        }
    }

    /// A shuffled copy (vanilla `Util.shuffledCopy`, `Direction.allShuffled`).
    fn shuffled<T: Copy, const N: usize>(mut v: [T; N]) -> [T; N] {
        fastrand::shuffle(&mut v);
        v
    }

    // ================================================================== sculk veins

    /// `MultifaceBlock.canAttachTo`: a face of `p` holds on to the block in direction `d`.
    pub(super) fn multiface_can_attach(&self, p: P, d: Dir) -> bool {
        let n = self.bs(rel(p, dir_of(d)));
        let o = d.opposite();
        let f = wl::facts();
        f.sturdy(n, o) || f.collision_face_full(n, o)
    }

    /// `MultifaceBlock.isValidStateForPlacement` for sculk veins.
    fn vein_valid_at(&self, old: u16, p: P, d: Dir) -> bool {
        !(role(old) == Role::Vein && has_face(old, d)) && self.multiface_can_attach(p, d)
    }

    /// `MultifaceBlock.getStateForPlacement(oldState, level, pos, direction)`.
    fn vein_state_at(&self, old: u16, p: P, d: Dir) -> Option<u16> {
        if !self.vein_valid_at(old, p, d) {
            return None;
        }
        let s = if role(old) == Role::Vein {
            old
        } else if wl::facts().fluid(old).is_source_of(FLUID_WATER) {
            kind::set_bool(ids().vein, "waterlogged", true)
        } else {
            ids().vein
        };
        Some(kind::set_bool(s, d.name(), true))
    }

    /// `SculkVeinSpreaderConfig.canSpreadInto`.
    fn vein_can_spread_into(&self, source: P, at: P, face: Dir) -> bool {
        let existing = self.bs(at);
        let x = ids();
        let against = kind::block(self.bs(rel(at, dir_of(face))));
        if x.no_vein.contains(&against) {
            return false;
        }
        if (0..3).map(|i| (source[i] - at[i]).abs()).sum::<i32>() == 2 {
            let n = rel(source, dir_of(face.opposite()));
            if wl::facts().sturdy(self.bs(n), face) {
                return false;
            }
        }
        let f = wl::facts().fluid(existing);
        if !f.is_empty() && !f.is_source_of(FLUID_WATER) {
            return false;
        }
        if wl::in_tag(existing, x.fire) {
            return false;
        }
        (wl::replaceable(existing) || wl::is_air(existing) || role(existing) == Role::Vein || existing == x.water) && self.vein_valid_at(existing, at, face)
    }

    /// `MultifaceSpreader.spreadAll` for sculk veins: veins grow from every face of the block
    /// at `p` towards every side. `same_only` keeps them in `p` itself. Returns how many grew.
    fn vein_spread_all(&mut self, state: u16, p: P, same_only: bool) -> u32 {
        let other = role(state) != Role::Vein;
        let mut n = 0;
        for from in Dir::ALL {
            if !(other || has_face(state, from)) {
                continue;
            }
            for toward in Dir::ALL {
                if toward.axis() == from.axis() || !(other || !has_face(state, toward)) {
                    continue;
                }
                let side = rel(p, dir_of(toward));
                let candidates = [(p, toward), (side, from), (rel(side, dir_of(from)), toward.opposite())];
                let count = if same_only { 1 } else { 3 };
                let Some(&(q, face)) = candidates[..count].iter().find(|&&(q, face)| self.vein_can_spread_into(p, q, face)) else { continue };
                let old = self.bs(q);
                if let Some(ns) = self.vein_state_at(old, q, face) {
                    if self.set_block_flags(q, ns, fl::CLIENTS) {
                        n += 1;
                    }
                }
            }
        }
        n
    }

    /// `SculkVeinBlock.regrow`.
    fn vein_regrow(&mut self, p: P, existing: u16, faces: u8) -> bool {
        let mut ns = ids().vein;
        let mut any = false;
        for d in Dir::ALL {
            if faces >> d as u8 & 1 != 0 && self.multiface_can_attach(p, d) {
                ns = kind::set_bool(ns, d.name(), true);
                any = true;
            }
        }
        if !any {
            return false;
        }
        if !wl::facts().fluid(existing).is_empty() {
            ns = kind::set_bool(ns, "waterlogged", true);
        }
        self.set_and_update(p, ns);
        true
    }

    /// `SculkVeinBlock.onDischarged`: a vein lets go of the faces that now lie on sculk.
    fn vein_discharged(&mut self, mut st: u16, p: P) {
        if role(st) != Role::Vein {
            return;
        }
        for d in Dir::ALL {
            if has_face(st, d) && self.bs(rel(p, dir_of(d))) == ids().sculk {
                st = kind::set_bool(st, d.name(), false);
            }
        }
        if faces_of(st) == 0 {
            st = if wl::facts().fluid(self.bs(p)).is_empty() { ids().air } else { ids().water };
        }
        self.set_and_update(p, st);
    }

    /// `SculkVeinBlock.attemptPlaceSculk`: the block a vein lies on turns into sculk.
    fn vein_place_sculk(&mut self, p: P) -> bool {
        let st = self.bs(p);
        let x = ids();
        for support in Self::shuffled(Dir::ALL) {
            if !has_face(st, support) {
                continue;
            }
            let sp = rel(p, dir_of(support));
            let was = self.bs(sp);
            if !wl::in_tag(was, x.replaceable) {
                continue;
            }
            self.set_and_update(sp, x.sculk);
            self.push_entities_up(sp, was, x.sculk);
            self.sound_at(pos_f(sp), "block.sculk.spread", "block.sculk.spread", 1.0, 1.0);
            self.vein_spread_all(x.sculk, sp, false);
            let skip = support.opposite();
            for d in Dir::ALL {
                if d != skip {
                    let vp = rel(sp, dir_of(d));
                    let vs = self.bs(vp);
                    if role(vs) == Role::Vein {
                        self.vein_discharged(vs, vp);
                    }
                }
            }
            return true;
        }
        false
    }

    /// `SculkVeinBlock.hasSubstrateAccess`.
    fn vein_has_substrate(&self, st: u16, p: P) -> bool {
        role(st) == Role::Vein && Dir::ALL.iter().any(|&d| has_face(st, d) && wl::in_tag(self.bs(rel(p, dir_of(d))), ids().replaceable))
    }

    /// `MultifaceBlock.updateShape` (sculk veins, glow lichen, resin clumps): a face lets go
    /// when what it held on to is gone. None for other blocks.
    pub(super) fn multiface_update_shape(&mut self, state: u16, p: P, dir: u8) -> Option<u16> {
        if !matches!(role(state), Role::Vein | Role::Multiface) {
            return None;
        }
        if kind::get_bool(state, "waterlogged") {
            self.schedule_fluid(p, crate::data::behavior::WATER, 5);
        }
        let d = Dir::ALL[dir as usize];
        if faces_of(state) == 0 {
            return Some(ids().air);
        }
        if has_face(state, d) && !self.multiface_can_attach(p, d) {
            let s = kind::set_bool(state, d.name(), false);
            return Some(if faces_of(s) == 0 { ids().air } else { s });
        }
        Some(state)
    }

    // ================================================================== block entities

    /// A block with a listener was replaced (`preRemoveSideEffects`, then the block entity
    /// goes): a shrieker cut off mid-shriek still gets its answer.
    pub(super) fn listener_replaced(&mut self, p: P, old: u16, flags: u32) {
        let Some(l) = self.eng.listeners.blocks.get(&p) else { return };
        if l.kind == BlockListener::Shrieker && role(old) == Role::Shrieker && kind::get_bool(old, "shrieking") && flags & fl::SKIP_BE_SIDE_EFFECTS == 0 {
            let level = l.warning_level;
            self.shrieker_respond(p, old, level);
        }
        self.forget_listener(p);
    }
}

// Bedrock level events (gophertunnel `packet.LevelEvent*`).
const BEDROCK_AMETHYST_RESONATE: i32 = 1067;
const BEDROCK_SCULK_SHRIEK: i32 = 2035;
const BEDROCK_SCULK_BLOOM: i32 = 2036;
const BEDROCK_SCULK_CHARGE: i32 = 2037;
const BEDROCK_SCULK_CHARGE_POP: i32 = 2038;

// ====================================================================== charges

/// `SculkSpreader.createLevelSpreader`.
const GROWTH_COST: i32 = 10;
const NO_GROWTH_RADIUS: i32 = 4;
const CHARGE_DECAY: i32 = 10;
const ADDITIONAL_DECAY: i32 = 5;
const MAX_CHARGE: i32 = 1000;
const MAX_CURSORS: usize = 32;

/// `SculkSpreader.ChargeCursor`: experience travelling through sculk.
#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    pub pos: P,
    pub charge: i32,
    pub update_delay: i32,
    pub decay_delay: i32,
    /// The vein faces of the sculk it was last in (`MultifaceBlock.pack`); None until it
    /// has been in sculk.
    pub facings: Option<u8>,
}

/// `SculkSpreader.addCursors`: at most 1000 charge in each, at most 32 of them.
pub(super) fn add_cursors(list: &mut Vec<Cursor>, pos: P, mut charge: i32) {
    while charge > 0 {
        let c = charge.min(MAX_CHARGE);
        if list.len() < MAX_CURSORS {
            list.push(Cursor { pos, charge: c, update_delay: 0, decay_delay: 1, facings: None });
        }
        charge -= c;
    }
}

/// A catalyst's `cursors` (`SculkSpreader.load`).
pub(super) fn load_cursors(be: Option<&Compound>) -> Vec<Cursor> {
    let Some(list) = be.and_then(|c| c.list("cursors")) else { return Vec::new() };
    if list.len() > MAX_CURSORS {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(list.len());
    for t in list {
        let Some(c) = t.as_compound() else { return Vec::new() };
        let Some(Tag::IntArray(pos)) = c.get("pos") else { return Vec::new() };
        if pos.len() != 3 {
            return Vec::new();
        }
        let facings = c.list("facings").and_then(|l| {
            let mut m = 0u8;
            for f in l {
                m |= 1 << place::dir_by_name(f.as_str()?)?;
            }
            Some(m)
        });
        out.push(Cursor {
            pos: [pos[0], pos[1], pos[2]],
            charge: (c.int("charge").unwrap_or(0) as i32).clamp(0, MAX_CHARGE),
            decay_delay: (c.int("decay_delay").unwrap_or(1) as i32).clamp(0, 1),
            update_delay: (c.int("update_delay").unwrap_or(0) as i32).max(0),
            facings,
        });
    }
    out
}

/// `SculkSpreader.save`.
pub(super) fn save_cursors(cursors: &[Cursor]) -> Tag {
    let list: Vec<Tag> = cursors
        .iter()
        .map(|c| {
            let mut t = Compound::new();
            t.insert("pos", Tag::IntArray(c.pos.to_vec()));
            // (What reads as the same without being there is left out.)
            if c.charge != 0 {
                t.insert("charge", Tag::Int(c.charge));
            }
            if c.decay_delay != 1 {
                t.insert("decay_delay", Tag::Int(c.decay_delay));
            }
            if c.update_delay != 0 {
                t.insert("update_delay", Tag::Int(c.update_delay));
            }
            if let Some(f) = c.facings {
                let names: Vec<Tag> = (0..6u8).filter(|d| f >> d & 1 != 0).map(|d| Tag::String(place::DIR_NAMES[d as usize].to_string())).collect();
                t.insert("facings", Tag::List(if names.is_empty() { 0 } else { 8 }, names));
            }
            Tag::Compound(t)
        })
        .collect();
    Tag::List(if list.is_empty() { 0 } else { 10 }, list)
}
