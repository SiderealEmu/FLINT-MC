//! Three of the overworld's custom spawners (the others are in patrols.rs and traders.rs):
//!
//! - Phantoms (`PhantomSpawner`): every one to two minutes, at night or in a storm, one to four
//!   of them come 20 to 34 blocks above a player under the open sky who has not slept for more
//!   than three days, more likely the longer it has been and the harder the place is.
//! - Cats (`CatSpawner`): once a minute 8 to 31 blocks from a random player, in a village with
//!   more than four claimed beds and fewer than five cats, or in a swamp hut without one.
//! - Zombie sieges (`VillageSiege`): one night in ten, 20 zombies come to a village around a
//!   player, one every third tick, wherever it is dark, walls or not.

use super::Env;
use crate::game::envattr;
use crate::game::mob::poi::{Kind, Occupancy};
use crate::game::mob::spawn::{self, Group};
use crate::game::mob::types;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::view::{BlockView, HM_WORLD_SURFACE, Region};
use crate::game::mob::{self, Cx, Difficulty, Jockey, Mob, Rng, SpawnReason, difficulty};
use crate::game::physics::Aabb;
use super::Mobs;
use crate::game::sim::Sim;
use crate::game::stats::{Stat, custom};
use crate::world::dim::Dim;
use crate::world::worldgen::structure;

/// How far each spawner is. None of it is saved, as in vanilla.
#[derive(Default)]
pub(in crate::game::sim) struct Customs {
    /// `PhantomSpawner.nextTick`.
    phantoms: i32,
    /// `CatSpawner.nextTick`.
    cats: i32,
    pub(in crate::game::sim) siege: Siege,
}

impl Customs {
    pub(in crate::game::sim) fn goes_beside(&mut self, of: &Customs) {
        self.phantoms = of.phantoms;
    }
}

impl Mobs {
    /// Whatever comes to a level's players from time to time comes to those of an area next
    /// (areas.rs): traders, patrols, cats, zombies to a village. (Phantoms come to each player by
    /// themselves.)
    pub(in crate::game::sim) fn lend_visitors(&mut self, to: &mut Mobs) {
        use std::mem::swap;
        swap(&mut self.traders, &mut to.traders);
        swap(&mut self.patrols, &mut to.patrols);
        swap(&mut self.customs.cats, &mut to.customs.cats);
        swap(&mut self.customs.siege, &mut to.customs.siege);
        (self.no_visitors, to.no_visitors) = (true, false);
    }

    /// Where a siege goes on.
    pub(in crate::game::sim) fn besieged(&self) -> Option<(i32, i32)> {
        let s = &self.customs.siege;
        s.set_up.then_some((s.around[0] >> 4, s.around[2] >> 4))
    }
}

/// `VillageSiege`.
#[derive(Default)]
pub(in crate::game::sim) struct Siege {
    /// `SIEGE_TONIGHT` (else `SIEGE_DONE`).
    pub tonight: bool,
    /// A village was found, though perhaps no spot near it. Holds until the morning.
    set_up: bool,
    pub zombies: i32,
    next: i32,
    around: [i32; 3],
}

/// The bottom middle of a block.
fn middle(p: [i32; 3]) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5]
}

/// `Entity.snapTo`.
fn snap_to(m: &mut Mob, pos: [f64; 3], yaw: f32) {
    (m.pos, m.old_pos, m.yaw) = (pos, pos, yaw);
}

impl Sim {
    /// `level.players()` with the blocks they stand in, in the order they joined.
    fn who_is_here(&self) -> Vec<(i32, [i32; 3])> {
        let mut all: Vec<_> = self.players.iter().map(|(&id, p)| (id, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z].map(|v| v.floor() as i32))).collect();
        all.sort_unstable();
        all
    }

    /// `PhantomSpawner.tick`.
    pub(in crate::game::sim) fn tick_phantom_spawner(&mut self, env: &Env) {
        if !self.custom_spawns() || !self.rules.monsters_come() || !self.rules.bool("spawn_phantoms") {
            return;
        }
        self.mobs.customs.phantoms -= 1;
        if self.mobs.customs.phantoms > 0 {
            return;
        }
        let mut rng = std::mem::take(&mut self.mobs.rng);
        self.mobs.customs.phantoms += (60 + rng.int(60)) * 20;
        if env.sky_darken >= 5 || !self.dim().has_skylight() {
            for (id, at) in self.who_is_here() {
                if self.players[&id].draws_mobs() {
                    self.phantoms_over(id, at, env, &mut rng);
                }
            }
        }
        self.mobs.rng = rng;
    }

    /// The phantoms a player gets now: their ids.
    pub(in crate::game::sim) fn phantoms_over(&mut self, id: i32, at: [i32; 3], env: &Env, rng: &mut Rng) -> Vec<i32> {
        let world = self.world.clone();
        let region = Region::new(&world);
        let open = at[1] >= self.world.sea_level() && region.light(at[0], at[1], at[2]).0 >= 15;
        if self.dim().has_skylight() && !open {
            return Vec::new();
        }
        let scene = self.scene_now();
        let mut out = Vec::new();
        let mut cx = env.cx(&region, &scene, &mut out);
        let here = difficulty::at(&cx, at);
        if here.effective <= rng.float() * 3.0 {
            return Vec::new();
        }
        let awake = self.stat_value(id, Stat::custom(custom::TIME_SINCE_REST)).max(1);
        if rng.int(awake) < 72000 {
            return Vec::new();
        }
        let y = at[1] + 20 + rng.int(15);
        let x = at[0] - 10 + rng.int(21);
        let spot = [x, y, at[2] - 10 + rng.int(21)];
        if !spawn::valid_empty(types::get(ty::PHANTOM), region.block(spot[0], spot[1], spot[2]), false) {
            return Vec::new();
        }
        let most = match here.base {
            Difficulty::Peaceful => 1,
            Difficulty::Easy => 2,
            Difficulty::Normal => 3,
            Difficulty::Hard => 4,
        };
        let mut group = Group::default();
        let mut come = Vec::new();
        for _ in 0..1 + rng.int(most) {
            let mut m = Mob::new(ty::PHANTOM, 0, middle(spot), SpawnReason::Natural);
            m.yaw = 0.0;
            let b = m.b;
            b.finalize_spawn(&mut m, &mut cx, &mut group);
            come.push(m);
        }
        drop(cx);
        drop(scene);
        let ids = come.into_iter().map(|m| self.add_visitor(m)).collect();
        self.run_mob_actions(env, &region, out);
        ids
    }

    fn add_visitor(&mut self, mut m: Mob) -> i32 {
        m.id = self.alloc_id();
        self.add_mob(m)
    }

    /// Where vanilla's custom spawners run at all.
    fn custom_spawns(&self) -> bool {
        self.dim() == Dim::Overworld && self.rules.bool("spawn_mobs")
    }

    /// `CatSpawner.tick`.
    pub(in crate::game::sim) fn tick_cat_spawner(&mut self, env: &Env) {
        if !self.custom_spawns() {
            return;
        }
        self.mobs.customs.cats -= 1;
        if self.mobs.customs.cats > 0 {
            return;
        }
        self.mobs.customs.cats = 1200;
        // `getRandomPlayer`: anyone alive.
        let mut players = self.who_is_here();
        players.retain(|(id, _)| self.players[id].alive());
        if players.is_empty() {
            return;
        }
        let mut rng = std::mem::take(&mut self.mobs.rng);
        let (_, at) = players[rng.int(players.len() as i32) as usize];
        let x = (8 + rng.int(24)) * if rng.bool() { -1 } else { 1 };
        let z = (8 + rng.int(24)) * if rng.bool() { -1 } else { 1 };
        self.mobs.rng = rng;
        self.cat_at([at[0] + x, at[1], at[2] + z], env);
    }

    /// A cat on this spot, if it is one for cats: its id.
    pub(in crate::game::sim) fn cat_at(&mut self, spot: [i32; 3], env: &Env) -> Option<i32> {
        let world = self.world.clone();
        let region = Region::new(&world);
        // `hasChunksAt` ten blocks round.
        let chunks = |v: i32| (v - 10) >> 4..=(v + 10) >> 4;
        if !chunks(spot[0]).all(|cx| chunks(spot[2]).all(|cz| region.loaded(cx * 16, cz * 16))) {
            return None;
        }
        if !spawn::placement_ok(types::get(ty::CAT), &region, spot) {
            return None;
        }
        let near = |sideways: f64| {
            let p = spot.map(|v| v as f64);
            let area = Aabb { min: p, max: p.map(|v| v + 1.0) }.inflate(sideways, 8.0, sideways);
            self.mobs.list.values().filter(|m| m.ty == ty::CAT && !m.removed && m.bb().intersects(&area)).count()
        };
        let stays = if self.mobs.poi.is_close_to_village(spot, 2) {
            if self.mobs.poi.count_in_range(|k| k == Kind::Home, spot, 48, Occupancy::IsOccupied) <= 4 || near(48.0) >= 5 {
                return None;
            }
            false
        } else {
            if !region.structure_piece_at(spot, &structure::named(&serde_json::json!("#cats_spawn_in"))) || near(16.0) > 0 {
                return None;
            }
            true
        };
        let scene = self.scene_now();
        let mut out = Vec::new();
        // Vanilla makes the cat ready before it puts it in its place: what it looks like goes by
        // the middle of the world, so a hut's cat is black only by chance or under a full moon.
        let mut m = Mob::new(ty::CAT, 0, [0.0; 3], SpawnReason::Natural);
        let b = m.b;
        b.finalize_spawn(&mut m, &mut env.cx(&region, &scene, &mut out), &mut Group::default());
        drop(scene);
        m.persistent |= stays;
        snap_to(&mut m, middle(spot), 0.0);
        let id = self.add_visitor(m);
        self.run_mob_actions(env, &region, out);
        Some(id)
    }

    /// `VillageSiege.tick`.
    pub(in crate::game::sim) fn tick_village_siege(&mut self, env: &Env) {
        if !self.custom_spawns() {
            return;
        }
        let bright = !env.dim.fixed_time && env.sky_darken < 4;
        if bright || !self.rules.monsters_come() {
            let s = &mut self.mobs.customs.siege;
            (s.tonight, s.set_up) = (false, false);
            return;
        }
        let mut rng = std::mem::take(&mut self.mobs.rng);
        let marker = crate::world::dimtype::get(self.dim()).clock.and_then(|c| envattr::marker(c, "roll_village_siege"));
        if marker.is_some_and(|m| env.now.is_at(m)) {
            self.mobs.customs.siege.tonight = rng.int(10) == 0;
        }
        if self.mobs.customs.siege.tonight {
            self.go_on_with_siege(env, &mut rng);
        }
        self.mobs.rng = rng;
    }

    fn go_on_with_siege(&mut self, env: &Env, rng: &mut Rng) {
        let world = self.world.clone();
        let region = Region::new(&world);
        let scene = self.scene_now();
        let mut out = Vec::new();
        if !self.mobs.customs.siege.set_up {
            if !self.set_up_siege(&env.cx(&region, &scene, &mut out), rng) {
                return;
            }
            self.mobs.customs.siege.set_up = true;
        }
        let s = &mut self.mobs.customs.siege;
        if s.next > 0 {
            s.next -= 1;
            return;
        }
        s.next = 2;
        if s.zombies <= 0 {
            s.tonight = false;
            return;
        }
        s.zombies -= 1;
        let around = s.around;
        let mut cx = env.cx(&region, &scene, &mut out);
        let Some(spot) = self.siege_spot(&cx, around, rng) else { return };
        // (Made ready in the middle of the world, as the cats are.)
        let mut m = Mob::new(ty::ZOMBIE, 0, [0.0; 3], SpawnReason::Event);
        let b = m.b;
        b.finalize_spawn(&mut m, &mut cx, &mut Group::default());
        drop(cx);
        drop(scene);
        snap_to(&mut m, middle(spot), rng.float() * 360.0);
        // Vanilla leaves the chicken of a small rider in the middle of the world, and the rider
        // goes there with it. Here both come to the village.
        let yaw = m.yaw;
        if m.jockey.is_some() && let Some(Jockey::RideNew(chicken)) = &mut m.jockey {
            snap_to(chicken, middle(spot), yaw);
        }
        self.add_visitor(m);
        self.run_mob_actions(env, &region, out);
    }

    /// `VillageSiege.tryToSetupSiege`: the first player in a village decides, also when no spot
    /// near them will do.
    fn set_up_siege(&mut self, cx: &Cx, rng: &mut Rng) -> bool {
        for (id, at) in self.who_is_here() {
            let peaceful_land = || spawn::biome_in(cx.view.biome(at[0], at[1], at[2]), "without_zombie_sieges");
            if !self.players[&id].draws_mobs() || !self.mobs.poi.is_village(at) || peaceful_land() {
                continue;
            }
            for _ in 0..10 {
                let angle = rng.float() * (std::f64::consts::PI * 2.0) as f32;
                let (x, z) = ((mob::cos(angle) * 32.0).floor() as i32, (mob::sin(angle) * 32.0).floor() as i32);
                let around = [at[0] + x, at[1], at[2] + z];
                self.mobs.customs.siege.around = around;
                if self.siege_spot(cx, around, rng).is_some() {
                    let s = &mut self.mobs.customs.siege;
                    (s.next, s.zombies) = (0, 20);
                    break;
                }
            }
            return true;
        }
        false
    }

    /// `VillageSiege.findRandomSpawnPos`.
    fn siege_spot(&self, cx: &Cx, around: [i32; 3], rng: &mut Rng) -> Option<[i32; 3]> {
        let lv = self.spawn_level();
        for _ in 0..10 {
            let x = around[0] + rng.int(16) - 8;
            let z = around[2] + rng.int(16) - 8;
            let p = [x, cx.view.height(HM_WORLD_SURFACE, x, z), z];
            if self.mobs.poi.is_village(p) && spawn::check_rules(types::get(ty::ZOMBIE), cx, &lv, SpawnReason::Event, p, rng) {
                return Some(p);
            }
        }
        None
    }
}
