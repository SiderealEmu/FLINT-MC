//! Pillager patrols (vanilla `PatrolSpawner`, one of the overworld's custom spawners).
//! Every ten to eleven minutes of game time, by day, one time in five, a patrol may come
//! near a random player who is not close to a village: 24 to 47 blocks off along each
//! axis, in a biome that allows patrols (not mushroom fields), once the world has run five
//! days (the `early_game` timeline). Its size is the local difficulty rounded up, plus
//! one: a leader with the ominous banner and a target up to 500 blocks off, then the
//! others a few blocks apart. Each pillager needs a spawnable spot with block light 8 or
//! less; without a spot for the leader there is no patrol.

use super::Env;
use crate::game::mob::kinds::raider;
use crate::game::mob::spawn;
use crate::game::mob::types;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::view::{BlockView, HM_MOTION_BLOCKING_NO_LEAVES, Region};
use crate::game::mob::{Cx, Mob, Rng, SpawnReason, difficulty};
use crate::game::sim::Sim;
use crate::world::dim::Dim;

/// `PatrolSpawner.nextTick` (not saved: a restarted server tries at once).
#[derive(Default)]
pub(in crate::game::sim) struct PatrolSpawner {
    next_tick: i32,
}

/// The `early_game` timeline: patrols only after the overworld clock passes 120000.
const EARLY_GAME_ENDS: i64 = 120_000;

/// Biomes whose `gameplay/can_pillager_patrol_spawn` attribute is not false, by Flint
/// biome id (mushroom fields say no).
fn patrols_allowed_in(biome: u8) -> bool {
    static FLAGS: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    FLAGS
        .get_or_init(|| {
            crate::data::blocks::registry()
                .biomes
                .iter()
                .map(|(name, _)| {
                    crate::data::items::datapack_json(&format!("worldgen/biome/{name}"))
                        .and_then(|j| j.get("attributes")?.get("minecraft:gameplay/can_pillager_patrol_spawn")?.as_bool())
                        .unwrap_or(true)
                })
                .collect()
        })
        .get(biome as usize)
        .copied()
        .unwrap_or(true)
}

/// `CAN_PILLAGER_PATROL_SPAWN` at a block: the biome's value, and not in the first five
/// days of the overworld clock.
pub(in crate::game::sim) fn can_patrol_spawn(cx: &Cx, p: [i32; 3]) -> bool {
    cx.day_time >= EARLY_GAME_ENDS && patrols_allowed_in(cx.view.biome(p[0], p[1], p[2]))
}

impl Sim {
    /// `PatrolSpawner.tick`: in the overworld, every tick that monsters may spawn and the
    /// `spawn_patrols` rule is on.
    pub(in crate::game::sim) fn tick_patrol_spawner(&mut self, env: &Env) {
        if self.dim() != Dim::Overworld || !self.rules.bool("spawn_mobs") || !self.rules.bool("spawn_monsters") || !self.rules.bool("spawn_patrols") {
            return;
        }
        let mut rng = std::mem::take(&mut self.mobs.rng);
        self.mobs.patrols.next_tick -= 1;
        if self.mobs.patrols.next_tick <= 0 {
            self.mobs.patrols.next_tick += 12000 + rng.int(1200);
            self.try_patrol(env, &mut rng);
        }
        self.mobs.rng = rng;
    }

    fn try_patrol(&mut self, env: &Env, rng: &mut Rng) {
        if !(env.dim.day_cycle && env.sky_darken < 4) || rng.int(5) != 0 {
            return;
        }
        // `level.players()`, in the order they joined.
        let mut ids: Vec<i32> = self.players.keys().copied().collect();
        ids.sort_unstable();
        if ids.is_empty() {
            return;
        }
        let p = &self.players[&ids[rng.int(ids.len() as i32) as usize]];
        if p.gamemode == 3 {
            return;
        }
        let at = [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32];
        if self.mobs.poi.is_close_to_village(at, 2) {
            return;
        }
        let x = (24 + rng.int(24)) * if rng.bool() { -1 } else { 1 };
        let z = (24 + rng.int(24)) * if rng.bool() { -1 } else { 1 };
        self.patrol_at([at[0] + x, at[1], at[2] + z], env, rng);
    }

    /// The patrol itself, from its first spot on: the ids of the pillagers that came (the
    /// leader first).
    pub(in crate::game::sim) fn patrol_at(&mut self, mut pos: [i32; 3], env: &Env, rng: &mut Rng) -> Vec<i32> {
        let world = self.world.clone();
        let region = Region::new(&world);
        // `hasChunksAt` ten blocks round.
        let (c0, c1) = ((pos[0] - 10) >> 4, (pos[0] + 10) >> 4);
        let (d0, d1) = ((pos[2] - 10) >> 4, (pos[2] + 10) >> 4);
        if !(c0..=c1).all(|cx| (d0..=d1).all(|cz| region.loaded(cx * 16, cz * 16))) {
            return Vec::new();
        }
        let scene = self.mob_scene();
        let lv = self.spawn_level();
        let mut out = Vec::new();
        let mut spawned = Vec::new();
        {
            let cx = env.cx(&region, &scene, &mut out);
            if !can_patrol_spawn(&cx, pos) {
                return Vec::new();
            }
        }
        let size = {
            let cx = env.cx(&region, &scene, &mut out);
            difficulty::at(&cx, pos).effective.ceil() as i32 + 1
        };
        for i in 0..size {
            pos[1] = region.height(HM_MOTION_BLOCKING_NO_LEAVES, pos[0], pos[2]);
            let leader = i == 0;
            let mut cx = env.cx(&region, &scene, &mut out);
            match patrol_member(&mut cx, &lv, &region, pos, rng, leader) {
                Some(m) => spawned.push(m),
                None if leader => break,
                None => {}
            }
            pos[0] += rng.int(5) - rng.int(5);
            pos[2] += rng.int(5) - rng.int(5);
        }
        let ids = spawned
            .into_iter()
            .map(|mut m| {
                m.id = self.alloc_id();
                self.add_mob(m)
            })
            .collect();
        self.run_mob_actions(env, &scene, &region, out);
        ids
    }
}

/// `spawnPatrolMember`: a pillager on a free spot that passes the patrol spawn rule; the
/// leader carries the banner and picks the patrol's target.
fn patrol_member(cx: &mut Cx, lv: &spawn::Level, v: &Region, p: [i32; 3], rng: &mut Rng, leader: bool) -> Option<Mob> {
    let t = types::get(ty::PILLAGER);
    if !spawn::valid_empty(t, v.block(p[0], p[1], p[2]), false) || !spawn::check_rules(t, cx, lv, SpawnReason::Patrol, p, rng) {
        return None;
    }
    let mut m = Mob::new(ty::PILLAGER, 0, [p[0] as f64, p[1] as f64, p[2] as f64], SpawnReason::Patrol);
    if leader {
        raider::set_leader(&mut m, true);
        raider::find_patrol_target(&mut m);
    }
    let b = m.b;
    b.finalize_spawn(&mut m, cx, &mut spawn::Group::default());
    Some(m)
}
