//! Natural spawning: the spawning half of vanilla `ServerChunkCache.tickChunks` and
//! `NaturalSpawner` (mob caps, spawn potentials, groups), and the animals a freshly
//! generated chunk starts with (`NaturalSpawner.spawnMobsForChunkGeneration`).

use super::{Env, Saved};
use crate::game::mob::spawn::{self, Entry, Group, Level, List, Rand};
use crate::game::mob::types::{self, Category, Heightmap, MobType};
use crate::game::mob::view::{self, BlockView, Region};
use crate::game::mob::{self, Cx, Difficulty, Mob, Rng, SpawnReason};
use crate::game::physics::Aabb;
use crate::game::sim::Sim;
use crate::world::worldgen::rand::Random;
use crate::world::{ChunkPos, HEIGHT, MIN_Y};
use std::collections::{HashMap, HashSet};

/// Chunks one player counts for in the caps (17 x 17).
const MAGIC_NUMBER: i32 = 289;
/// Vanilla `SPAWN_DISTANCE_CHUNK`.
const SPAWN_CHUNKS: i32 = 8;

/// `NaturalSpawner.SpawnState` plus `LocalMobCapCalculator`.
struct State {
    chunk_count: i32,
    counts: [i32; 8],
    /// `PotentialCalculator` point charges.
    charges: Vec<([i32; 3], f64)>,
    /// Non-spectator player positions (those that can make mobs spawn).
    players: Vec<[f64; 3]>,
    /// Mob counts near each of `players`.
    local: Vec<[i32; 8]>,
    /// Chunks within 8 of a player (`naturalSpawnChunkCounter`).
    counted: HashSet<(i32, i32)>,
    near: HashMap<(i32, i32), Vec<usize>>,
}

impl State {
    fn euclid_sqr(c: (i32, i32), p: [f64; 3]) -> f64 {
        let (x, z) = ((c.0 * 16 + 8) as f64, (c.1 * 16 + 8) as f64);
        (x - p[0]) * (x - p[0]) + (z - p[2]) * (z - p[2])
    }
    /// `ChunkMap.getPlayersCloseForSpawning`.
    fn players_near(&mut self, c: (i32, i32)) -> &[usize] {
        let (players, counted) = (&self.players, &self.counted);
        self.near.entry(c).or_insert_with(|| {
            if !counted.contains(&c) {
                return Vec::new();
            }
            (0..players.len()).filter(|&i| Self::euclid_sqr(c, players[i]) < 16384.0).collect()
        })
    }
    fn add_local(&mut self, c: (i32, i32), cat: Category) {
        let near = self.players_near(c).to_vec();
        for i in near {
            self.local[i][cat.index()] += 1;
        }
    }
    /// `LocalMobCapCalculator.canSpawn`.
    fn local_ok(&mut self, cat: Category, c: (i32, i32)) -> bool {
        let near = self.players_near(c).to_vec();
        near.iter().any(|&i| self.local[i][cat.index()] < cat.max())
    }
    /// `SpawnState.canSpawn`: the spawn potential at the spot stays within the type's budget.
    fn potential_ok(&self, cost: Option<spawn::Cost>, p: [i32; 3]) -> bool {
        let Some(cost) = cost else { return true };
        if cost.charge == 0.0 {
            return 0.0 <= cost.budget;
        }
        let mut change = 0.0;
        for &(q, charge) in &self.charges {
            let d = [(q[0] - p[0]) as f64, (q[1] - p[1]) as f64, (q[2] - p[2]) as f64];
            let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            change += if dist == 0.0 { f64::INFINITY } else { charge / dist.sqrt() };
        }
        change * cost.charge <= cost.budget
    }
    fn add_charge(&mut self, p: [i32; 3], charge: f64) {
        if charge != 0.0 {
            self.charges.push((p, charge));
        }
    }
}

fn heightmap_index(h: Heightmap) -> usize {
    match h {
        Heightmap::WorldSurfaceWg | Heightmap::WorldSurface => view::HM_WORLD_SURFACE,
        Heightmap::MotionBlocking => view::HM_MOTION_BLOCKING,
        Heightmap::MotionBlockingNoLeaves => view::HM_MOTION_BLOCKING_NO_LEAVES,
        Heightmap::OceanFloorWg | Heightmap::OceanFloor => view::HM_OCEAN_FLOOR,
    }
}

/// `EntityType.getSpawnAABB`.
pub(in crate::game::sim) fn spawn_box(t: &MobType, x: f64, y: f64, z: f64) -> Aabb {
    let scale = match t.name {
        "slime" | "magma_cube" => 4.0f32,
        "sulfur_cube" => 2.0,
        _ => 1.0,
    };
    let half = (scale * t.width / 2.0) as f64;
    let h = (scale * t.height) as f64;
    Aabb { min: [x - half, y, z - half], max: [x + half, y + h, z + half] }
}

/// Whether the type may be created at all (`EntityType.canSpawn`: monsters not in peaceful).
fn can_create(t: &MobType, cx: &Cx) -> bool {
    t.has(MobType::PEACEFUL) || cx.difficulty != Difficulty::Peaceful
}

impl Sim {
    pub(in crate::game::sim) fn spawn_level(&self) -> Level {
        Level { seed: self.world.seed(), sea_level: if self.world.is_flat() { -63 } else { 63 }, worldgen: false }
    }

    /// Chunks where mobs may be added: entities loaded and ticking (within simulation
    /// distance).
    fn can_spawn_in(&self, c: (i32, i32), centers: &[(i32, i32)]) -> bool {
        let view = self.s.simulation_distance;
        self.mobs.chunks.get(&c).is_some_and(|s| matches!(s, Saved::Loaded { .. }))
            && centers.iter().any(|&(x, z)| (c.0 - x).abs() <= view && (c.1 - z).abs() <= view)
            && self.world.is_loaded(ChunkPos { x: c.0, z: c.1 })
    }

    /// One tick of natural spawning (before mobs tick, as in vanilla).
    pub(in crate::game::sim) fn tick_spawning(&mut self, env: &Env) {
        if !self.rules.bool("spawn_mobs") || self.players.is_empty() {
            return;
        }
        let gen_chunks = self.rules.bool("spectators_generate_chunks");
        let mut counted = HashSet::new();
        let mut players = Vec::new();
        let mut centers = Vec::new();
        for p in self.players.values() {
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            let c = ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
            centers.push(c);
            let spectator = p.gamemode == 3;
            if !spectator {
                players.push(pos);
            }
            if !spectator || gen_chunks {
                for dz in -SPAWN_CHUNKS..=SPAWN_CHUNKS {
                    for dx in -SPAWN_CHUNKS..=SPAWN_CHUNKS {
                        counted.insert((c.0 + dx, c.1 + dz));
                    }
                }
            }
        }
        let n = players.len();
        let mut st =
            State { chunk_count: counted.len() as i32, counts: [0; 8], charges: Vec::new(), players, local: vec![[0; 8]; n], counted, near: HashMap::new() };
        let world = self.world.clone();
        let region = Region::new(&world);
        for m in self.mobs.list.values() {
            if m.removed || m.persistent || m.b.requires_persistence(m) {
                continue;
            }
            let cat = m.t.category;
            if cat == Category::Misc {
                continue;
            }
            let p = m.block_pos();
            if !region.loaded(p[0], p[2]) {
                continue;
            }
            if let Some(cost) = spawn::biome_settings(region.biome(p[0], p[1], p[2])).cost(m.ty) {
                st.add_charge(p, cost.charge);
            }
            st.add_local((p[0] >> 4, p[2] >> 4), cat);
            st.counts[cat.index()] += 1;
        }
        let persistent_tick = env.tick % 400 == 0;
        let monsters = self.rules.bool("spawn_monsters");
        let cats: Vec<Category> = Category::SPAWNING
            .into_iter()
            .filter(|c| (monsters || c.friendly()) && (persistent_tick || !c.persistent()) && st.counts[c.index()] < c.max() * st.chunk_count / MAGIC_NUMBER)
            .collect();
        if cats.is_empty() {
            return;
        }
        // `collectSpawningChunks`: ticking chunks a player is close enough to, shuffled.
        let view = self.s.simulation_distance;
        let mut chunks: Vec<(i32, i32)> = st
            .counted
            .iter()
            .copied()
            .filter(|&c| {
                centers.iter().any(|&(x, z)| (c.0 - x).abs() <= view + 1 && (c.1 - z).abs() <= view + 1)
                    && st.players.iter().any(|&p| State::euclid_sqr(c, p) < 16384.0)
                    && region.loaded(c.0 * 16, c.1 * 16)
            })
            .collect();
        chunks.sort_unstable();
        let mut rng = std::mem::take(&mut self.mobs.rng);
        for i in (1..chunks.len()).rev() {
            chunks.swap(i, rng.int(i as i32 + 1) as usize);
        }
        let scene = self.mob_scene();
        let lv = self.spawn_level();
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        for c in chunks {
            if !self.can_spawn_in(c, &centers) {
                continue;
            }
            for &cat in &cats {
                if !st.local_ok(cat, c) {
                    continue;
                }
                // `getRandomPosWithin`.
                let x = c.0 * 16 + rng.int(16);
                let z = c.1 * 16 + rng.int(16);
                let top = region.height(view::HM_WORLD_SURFACE, x, z);
                let y = rng.int(top - MIN_Y + 1) + MIN_Y;
                if y < MIN_Y + 1 {
                    continue;
                }
                self.spawn_at(env, &region, &scene, &lv, &mut st, &mut rng, &mut out, &mut fresh, cat, c, &centers, [x, y, z]);
            }
        }
        self.mobs.rng = rng;
        if !out.is_empty() {
            self.run_mob_actions(env, &scene, &region, out);
        }
    }

    /// `NaturalSpawner.spawnCategoryForPosition`: up to three groups around a spot.
    #[allow(clippy::too_many_arguments)]
    fn spawn_at(
        &mut self,
        env: &Env,
        region: &Region,
        scene: &mob::scene::Scene,
        lv: &Level,
        st: &mut State,
        rng: &mut Rng,
        out: &mut Vec<mob::Action>,
        fresh: &mut Vec<Aabb>,
        cat: Category,
        chunk: (i32, i32),
        centers: &[(i32, i32)],
        start: [i32; 3],
    ) {
        if crate::data::blocks::registry().info(region.block(start[0], start[1], start[2])).has(crate::data::blocks::flag::CONDUCTOR) {
            return;
        }
        let y0 = start[1];
        let spawn_point = {
            let s = self.world.spawn();
            [s.0.floor() + 0.5, s.1.floor() + 0.5, s.2.floor() + 0.5]
        };
        let mut cluster = 0;
        for _ in 0..3 {
            let (mut x, mut z) = (start[0], start[2]);
            let mut data: Option<Entry> = None;
            let mut group = Group::default();
            let mut max = (rng.float() * 4.0).ceil() as i32;
            let mut size = 0;
            let mut ll = 0;
            while ll < max {
                ll += 1;
                x += rng.int(6) - rng.int(6);
                z += rng.int(6) - rng.int(6);
                let p = [x, y0, z];
                let (xx, zz) = (x as f64 + 0.5, z as f64 + 0.5);
                let Some(d2) = st.players.iter().map(|q| (q[0] - xx).powi(2) + (q[1] - y0 as f64).powi(2) + (q[2] - zz).powi(2)).min_by(|a, b| a.total_cmp(b))
                else {
                    continue;
                };
                // `isRightDistanceToPlayerAndSpawnPoint`.
                if d2 <= 576.0 {
                    continue;
                }
                let dsp = (spawn_point[0] - xx).powi(2) + (spawn_point[1] - y0 as f64).powi(2) + (spawn_point[2] - zz).powi(2);
                if dsp < 576.0 {
                    continue;
                }
                let pc = (x >> 4, z >> 4);
                if pc != chunk && !self.can_spawn_in(pc, centers) {
                    continue;
                }
                let biome = region.biome(x, y0, z);
                if data.is_none() {
                    // `getRandomSpawnMobAt`.
                    let pick = if cat == Category::WaterAmbient && spawn_biome_in(biome, "reduced_water_ambient_spawns") && rng.float() < 0.98 {
                        None
                    } else {
                        mobs_at(biome, cat).random(rng)
                    };
                    let Some(e) = pick else { break };
                    data = Some(e);
                    max = e.count.sample(rng);
                }
                let e = data.unwrap();
                let t = types::get(e.ty);
                let mut cx = env.cx(region, scene, out);
                if !valid_spawn_position(t, &cx, lv, rng, cat, &e, biome, p, xx, zz, d2) {
                    continue;
                }
                let cost = spawn::biome_settings(biome).cost(e.ty);
                if !st.potential_ok(cost, p) {
                    continue;
                }
                if !can_create(t, &cx) {
                    return;
                }
                let mut m = Mob::new(e.ty, 0, [xx, y0 as f64, zz], SpawnReason::Natural);
                let yaw = mob::wrap_degrees(rng.float() * 360.0);
                m.yaw = yaw;
                m.head_yaw = yaw;
                m.body_yaw = yaw;
                let despawn = t.category.despawn_distance() as f64;
                if d2 > despawn * despawn && m.b.remove_when_far_away(&m, d2) {
                    continue;
                }
                if !spawn::mob_spawn_rules(&m, &cx) || !spawn::spawn_obstruction_ok(&m, &cx, fresh) {
                    continue;
                }
                // A school of fish follows its first one, so it needs its id now.
                if m.t.is_a(mob::types_gen::base::ABSTRACTSCHOOLINGFISH) {
                    drop(cx);
                    m.id = self.alloc_id();
                    cx = env.cx(region, scene, out);
                }
                let b = m.b;
                b.finalize_spawn(&mut m, &mut cx, &mut group);
                cluster += 1;
                size += 1;
                let bp = m.block_pos();
                let max_cluster = spawn::max_cluster(&m);
                let full = spawn::group_full(&m, size);
                fresh.push(m.bb());
                // `SpawnState.afterSpawn`.
                st.add_charge(bp, if bp == p { cost.map_or(0.0, |c| c.charge) } else { mob_charge(region, &m) });
                st.counts[t.category.index()] += 1;
                st.add_local((bp[0] >> 4, bp[2] >> 4), t.category);
                drop(cx);
                self.add_mob(m);
                if cluster >= max_cluster {
                    return;
                }
                if full {
                    break;
                }
            }
        }
    }

    /// Vanilla `NaturalSpawner.spawnMobsForChunkGeneration`: the animals a freshly generated
    /// chunk starts with, from the decoration-seeded random so they match vanilla's.
    pub(in crate::game::sim) fn spawn_for_chunk_generation(&mut self, env: &Env, cx_: i32, cz_: i32) -> usize {
        // Superflat worlds start without animals (`FlatLevelSource.spawnOriginalMobs`).
        if self.world.is_flat() || !self.rules.bool("spawn_mobs") {
            return 0;
        }
        let world = self.world.clone();
        let region = Region::new(&world);
        let (xo, zo) = (cx_ * 16, cz_ * 16);
        let settings = spawn::biome_settings(region.biome(xo, MIN_Y + HEIGHT - 1, zo));
        let list = settings.mobs(Category::Creature);
        if list.is_empty() {
            return 0;
        }
        let scene = self.mob_scene();
        let lv = Level { worldgen: true, ..self.spawn_level() };
        let mut r = Random::legacy(0);
        r.set_decoration_seed(world.seed(), xo, zo);
        let mut level_rng = Rng::new();
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        let mut added = 0;
        while r.float() < settings.creature_probability {
            let Some(e) = list.random(&mut r) else { continue };
            let t = types::get(e.ty);
            let count = e.count.sample(&mut r);
            let mut group = Group::default();
            let mut x = xo + r.int(16);
            let mut z = zo + r.int(16);
            let (sx, sz) = (x, z);
            for _ in 0..count {
                let mut success = false;
                let mut attempts = 0;
                while !success && attempts < 4 {
                    attempts += 1;
                    let p = top_non_colliding(t, &region, x, z);
                    if t.has(MobType::SUMMON) && spawn::placement_ok(t, &region, p) {
                        let w = t.width as f64;
                        let fx = (x as f64).clamp(xo as f64 + w, xo as f64 + 16.0 - w);
                        let fz = (z as f64).clamp(zo as f64 + w, zo as f64 + 16.0 - w);
                        let mut cx = env.cx(&region, &scene, &mut out);
                        let rule_pos = [fx.floor() as i32, p[1], fz.floor() as i32];
                        if view::has_collision(&region, &spawn_box(t, fx, p[1] as f64, fz))
                            || !spawn::check_rules(t, &cx, &lv, SpawnReason::ChunkGeneration, rule_pos, &mut level_rng)
                            || !can_create(t, &cx)
                        {
                            continue; // vanilla retries the same spot
                        }
                        let mut m = Mob::new(e.ty, 0, [fx, p[1] as f64, fz], SpawnReason::ChunkGeneration);
                        let yaw = mob::wrap_degrees(r.float() * 360.0);
                        m.yaw = yaw;
                        m.head_yaw = yaw;
                        m.body_yaw = yaw;
                        if spawn::mob_spawn_rules(&m, &cx) && spawn::spawn_obstruction_ok(&m, &cx, &fresh) {
                            let b = m.b;
                            b.finalize_spawn(&mut m, &mut cx, &mut group);
                            log::debug!("chunk generation spawn: {} at {fx} {} {fz} in {cx_} {cz_}", t.name, p[1]);
                            fresh.push(m.bb());
                            drop(cx);
                            self.add_mob(m);
                            added += 1;
                            success = true;
                        }
                    }
                    x += r.int(5) - r.int(5);
                    z += r.int(5) - r.int(5);
                    while x < xo || x >= xo + 16 || z < zo || z >= zo + 16 {
                        x = sx + r.int(5) - r.int(5);
                        z = sz + r.int(5) - r.int(5);
                    }
                }
            }
        }
        if !out.is_empty() {
            self.run_mob_actions(env, &scene, &region, out);
        }
        added
    }
}

/// `NaturalSpawner.mobsAt` (structure spawn overrides are not available yet).
fn mobs_at(biome: u8, cat: Category) -> &'static List {
    spawn::biome_settings(biome).mobs(cat)
}

fn spawn_biome_in(biome: u8, tag: &str) -> bool {
    let mut out = Vec::new();
    crate::world::worldgen::feature::predicate::biome_tag(tag, &mut out);
    out.contains(&biome)
}

fn mob_charge(region: &Region, m: &Mob) -> f64 {
    let p = m.block_pos();
    spawn::biome_settings(region.biome(p[0], p[1], p[2])).cost(m.ty).map_or(0.0, |c| c.charge)
}

/// `NaturalSpawner.isValidSpawnPostitionForType`.
#[allow(clippy::too_many_arguments)]
fn valid_spawn_position(t: &MobType, cx: &Cx, lv: &Level, rng: &mut Rng, cat: Category, e: &Entry, biome: u8, p: [i32; 3], xx: f64, zz: f64, d2: f64) -> bool {
    if t.category == Category::Misc {
        return false;
    }
    let despawn = t.category.despawn_distance() as f64;
    if !t.has(MobType::FAR) && d2 > despawn * despawn {
        return false;
    }
    if !t.has(MobType::SUMMON) || !mobs_at(biome, cat).contains(e) {
        return false;
    }
    if !spawn::placement_ok(t, cx.view, p) {
        return false;
    }
    if !spawn::check_rules(t, cx, lv, SpawnReason::Natural, p, rng) {
        return false;
    }
    !view::has_collision(cx.view, &spawn_box(t, xx, p[1] as f64, zz))
}

/// `NaturalSpawner.getTopNonCollidingPos`.
fn top_non_colliding(t: &MobType, v: &dyn BlockView, x: i32, z: i32) -> [i32; 3] {
    let y = v.height(heightmap_index(t.heightmap), x, z);
    spawn::adjust_position(t, v, [x, y, z])
}
