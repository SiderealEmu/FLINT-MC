//! Natural spawning: the spawning half of vanilla `ServerChunkCache.tickChunks` and
//! `NaturalSpawner` (mob caps, spawn potentials, groups), and the animals a freshly
//! generated chunk starts with (`NaturalSpawner.spawnMobsForChunkGeneration`).

use super::{Env, Saved};
use crate::game::envattr::{self, Attr};
use crate::game::mob::spawn::{self, Entry, Group, Level, List, Rand};
use crate::game::mob::types::{self, Category, Heightmap, MobType};
use crate::game::mob::view::{self, BlockView, Region};
use crate::game::mob::{self, Cx, Difficulty, Mob, Rng, SpawnReason, own};
use crate::game::physics::Aabb;
use crate::game::sim::Sim;
use crate::game::sim::near::{ChunkSet, NearestFrom, Nearby};
use crate::world::ChunkPos;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::structure;

/// Chunks one player counts for in the caps (17 x 17).
const MAGIC_NUMBER: i32 = 289;
/// Vanilla `SPAWN_DISTANCE_CHUNK`.
const SPAWN_CHUNKS: i32 = 8;

/// `NaturalSpawner.SpawnState` plus `LocalMobCapCalculator`.
struct State<'a> {
    chunk_count: i32,
    counts: [i32; 8],
    /// `PotentialCalculator` point charges.
    charges: Vec<([i32; 3], f64)>,
    /// Non-spectator players (those that can make mobs spawn).
    players: &'a Nearby,
    /// Mob counts near each of `players`.
    local: Vec<[i32; 8]>,
    /// Chunks whose entities tick (within simulation distance of anyone).
    ticking: ChunkSet,
    /// What turns up in each biome here and now.
    biomes: spawn::Biomes,
}

impl State<'_> {
    fn euclid_sqr(c: (i32, i32), p: [f64; 3]) -> f64 {
        let (x, z) = ((c.0 * 16 + 8) as f64, (c.1 * 16 + 8) as f64);
        (x - p[0]) * (x - p[0]) + (z - p[2]) * (z - p[2])
    }
    /// `ChunkMap.getPlayersCloseForSpawning`: players within 128 blocks of the chunk's
    /// middle (their own chunk is then within 8 of it, so `by_chunk` has them all).
    fn players_near<'a>(players: &'a Nearby, c: (i32, i32)) -> impl Iterator<Item = usize> + 'a {
        players.by_chunk(c).filter(move |&i| Self::euclid_sqr(c, players.all[i]) < 16384.0)
    }
    fn add_local(&mut self, c: (i32, i32), cat: Category) {
        for i in Self::players_near(self.players, c) {
            self.local[i][cat.index()] += 1;
        }
    }
    /// `LocalMobCapCalculator.canSpawn`.
    fn local_ok(&self, cat: Category, c: (i32, i32)) -> bool {
        self.players.by_chunk(c).any(|i| self.local[i][cat.index()] < cat.max() && Self::euclid_sqr(c, self.players.all[i]) < 16384.0)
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
        Level { seed: self.world.seed(), sea_level: self.world.sea_level(), worldgen: false }
    }

    /// Chunks where mobs may be added: entities loaded and ticking (within simulation
    /// distance).
    fn can_spawn_in(&self, c: (i32, i32), ticking: &ChunkSet, region: &Region) -> bool {
        ticking.contains(c)
            && matches!(self.mobs.chunks.get(&c), Some(Saved::Loaded { .. }))
            && region.loaded(c.0 * 16, c.1 * 16)
            && region.border().contains_chunk(c.0, c.1)
    }

    /// The chunks around players count how long somebody has been near
    /// (`ServerChunkCache.tickSpawningChunk`): what makes monsters stronger where people live.
    /// Vanilla adds one each tick; 20 a second come to the same, for difficulty grows over 50 hours.
    pub(in crate::game::sim) fn count_inhabited(&mut self, tick: u64) {
        const EVERY: u64 = 20;
        if tick % EVERY != 0 {
            return;
        }
        let at: Vec<[f64; 3]> = self.players.values().filter(|p| p.gamemode != 3).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]).collect();
        let reach = SPAWN_CHUNKS.min(self.s.simulation_distance + 1);
        let chunk_of = |p: &[f64; 3]| ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
        for c in ChunkSet::around(at.iter().map(chunk_of), reach).iter() {
            if at.iter().any(|&p| State::euclid_sqr(c, p) < 16384.0) {
                self.world.inhabit(ChunkPos { x: c.0, z: c.1 }, EVERY);
            }
        }
    }

    /// One tick of natural spawning (before mobs tick, as in vanilla).
    pub(in crate::game::sim) fn tick_spawning(&mut self, env: &Env) {
        if !self.rules.bool("spawn_mobs") || self.players.is_empty() {
            return;
        }
        let gen_chunks = self.rules.bool("spectators_generate_chunks");
        let mut players = Vec::new();
        let mut centers = Vec::new();
        // Whose surroundings count (`naturalSpawnChunkCounter`).
        let mut counting = Vec::new();
        for p in self.players.values() {
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            let c = ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
            centers.push(c);
            let spectator = p.gamemode == 3;
            if !spectator {
                players.push(pos);
            }
            if !spectator || gen_chunks {
                counting.push(c);
            }
        }
        let n = players.len();
        let players = Nearby::new(players);
        let counted = ChunkSet::around(counting, SPAWN_CHUNKS);
        let view = self.s.simulation_distance;
        let mut st = State {
            chunk_count: counted.len() as i32,
            counts: [0; 8],
            charges: Vec::new(),
            players: &players,
            local: vec![[0; 8]; n],
            ticking: ChunkSet::around(centers.iter().copied(), view),
            biomes: spawn::biome_settings(self.dim(), Some(&self.now())),
        };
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
            if let Some(cost) = st.biomes[region.biome(p[0], p[1], p[2]) as usize].cost(m.ty) {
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
        let around = ChunkSet::around(centers, view + 1);
        let mut chunks: Vec<(i32, i32)> = counted
            .iter()
            .filter(|&c| around.contains(c) && State::players_near(st.players, c).next().is_some() && region.loaded(c.0 * 16, c.1 * 16))
            .collect();
        chunks.sort_unstable();
        let mut rng = std::mem::take(&mut self.mobs.rng);
        for i in (1..chunks.len()).rev() {
            chunks.swap(i, rng.int(i as i32 + 1) as usize);
        }
        let scene = self.scene_now();
        let lv = self.spawn_level();
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        let floor = self.dim().min_y();
        for c in chunks {
            if !self.can_spawn_in(c, &st.ticking, &region) {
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
                let y = rng.int(top - floor + 1) + floor;
                if y < floor + 1 {
                    continue;
                }
                self.spawn_at(env, &region, &scene, &lv, &mut st, &mut rng, &mut out, &mut fresh, cat, c, [x, y, z]);
            }
        }
        self.mobs.rng = rng;
        if !out.is_empty() {
            drop(scene);
            self.run_mob_actions(env, &region, out);
        }
    }

    /// The structure part of `NaturalSpawner.mobsAt` and `ChunkGenerator.getMobsAt`: what a
    /// structure at the spot has come, perhaps nothing at all. None where the biome decides.
    pub(in crate::game::sim) fn mobs_in_structure(&self, region: &Region, cat: Category, p: [i32; 3]) -> Option<&'static List> {
        self.world.with_sites(ChunkPos::of_block(p[0], p[2]), |sites| {
            if sites.is_empty() {
                return None;
            }
            // `isInNetherFortressBounds`.
            if cat == Category::Monster && region.block(p[0], p[1] - 1, p[2]) == crate::game::kind::default_state("nether_bricks") {
                let fortress = structure::registry().def("fortress");
                if sites.iter().any(|s| Some(s.def) == fortress && s.holds(p)) {
                    return Some(spawn::fortress_enemies());
                }
            }
            sites.iter().find_map(|s| {
                let own = spawn::in_structure(s.def, cat)?;
                (if own.pieces { s.piece_at(p) } else { s.holds(p) }).then_some(&own.mobs)
            })
        })?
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
        start: [i32; 3],
    ) {
        if crate::data::blocks::registry().info(region.block(start[0], start[1], start[2])).has(crate::data::blocks::flag::CONDUCTOR) {
            return;
        }
        let y0 = start[1];
        let spawn_point = {
            let s = self.world.spawn_point();
            // Another dimension's keeps nothing away here.
            if s.dim == self.dim() { [s.pos[0] as f64 + 0.5, s.pos[1] as f64 + 0.5, s.pos[2] as f64 + 0.5] } else { [f64::INFINITY; 3] }
        };
        // The nearest player to any spot tried below: they all lie close to the start.
        let near = NearestFrom::new(st.players, [start[0] as f64 + 0.5, y0 as f64, start[2] as f64 + 0.5]);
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
                let spot = [xx, y0 as f64, zz];
                // `isRightDistanceToPlayerAndSpawnPoint`.
                if near.nobody() || !near.beyond(spot, 24.0) {
                    continue;
                }
                let dsp = (spawn_point[0] - xx).powi(2) + (spawn_point[1] - y0 as f64).powi(2) + (spawn_point[2] - zz).powi(2);
                if dsp < 576.0 {
                    continue;
                }
                let pc = (x >> 4, z >> 4);
                if pc != chunk && !self.can_spawn_in(pc, &st.ticking, region) {
                    continue;
                }
                let biome = region.biome(x, y0, z);
                let mobs = self.mobs_in_structure(region, cat, p).unwrap_or_else(|| st.biomes[biome as usize].mobs(cat));
                if data.is_none() {
                    // `getRandomSpawnMobAt`.
                    let pick = if cat == Category::WaterAmbient && spawn::biome_in(biome, "reduced_water_ambient_spawns") && rng.float() < 0.98 {
                        None
                    } else {
                        mobs.random(rng)
                    };
                    let Some(e) = pick else { break };
                    data = Some(e);
                    max = e.count.sample(rng);
                }
                let e = data.unwrap();
                let t = types::get(e.ty);
                let mut cx = env.cx(region, scene, out);
                let too_far = near.beyond(spot, t.category.despawn_distance() as f64);
                if !valid_spawn_position(t, &cx, lv, rng, mobs, &e, p, xx, zz, too_far) {
                    continue;
                }
                let cost = st.biomes[biome as usize].cost(e.ty);
                if !st.potential_ok(cost, p) {
                    continue;
                }
                if !can_create(t, &cx) {
                    return;
                }
                let mut m = Mob::new_of(e.ty, e.own, 0, [xx, y0 as f64, zz], SpawnReason::Natural);
                let yaw = mob::wrap_degrees(rng.float() * 360.0);
                m.yaw = yaw;
                m.head_yaw = yaw;
                m.body_yaw = yaw;
                if too_far && m.b.remove_when_far_away(&m, near.exact_sqr(spot)) {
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
                own::finalize_spawn(&mut m, &mut cx, &mut group);
                cluster += 1;
                size += 1;
                let bp = m.block_pos();
                let max_cluster = spawn::max_cluster(&m);
                let full = spawn::group_full(&m, size);
                fresh.push(m.bb());
                // `SpawnState.afterSpawn`.
                st.add_charge(bp, if bp == p { cost.map_or(0.0, |c| c.charge) } else { st.biomes[region.biome(bp[0], bp[1], bp[2]) as usize].cost(m.ty).map_or(0.0, |c| c.charge) });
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
        let biome = region.biome(xo, self.dim().max_y() - 1, zo);
        let settings = spawn::biome_settings(self.dim(), None);
        let list = settings[biome as usize].mobs(Category::Creature);
        if list.is_empty() {
            return 0;
        }
        let scene = self.scene_now();
        let lv = Level { worldgen: true, ..self.spawn_level() };
        let mut r = Random::legacy(0);
        r.set_decoration_seed(world.seed(), xo, zo);
        let mut level_rng = Rng::new();
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        let mut added = 0;
        let probability = envattr::in_worldgen(self.dim(), Attr::CREATURE_WORLD_GEN_SPAWN_PROBABILITY, biome).as_f32();
        while r.float() < probability {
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
                        let mut m = Mob::new_of(e.ty, e.own, 0, [fx, p[1] as f64, fz], SpawnReason::ChunkGeneration);
                        let yaw = mob::wrap_degrees(r.float() * 360.0);
                        m.yaw = yaw;
                        m.head_yaw = yaw;
                        m.body_yaw = yaw;
                        if spawn::mob_spawn_rules(&m, &cx) && spawn::spawn_obstruction_ok(&m, &cx, &fresh) {
                            own::finalize_spawn(&mut m, &mut cx, &mut group);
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
            drop(scene);
            self.run_mob_actions(env, &region, out);
        }
        added
    }
}

/// `NaturalSpawner.isValidSpawnPostitionForType`.
#[allow(clippy::too_many_arguments)]
fn valid_spawn_position(t: &MobType, cx: &Cx, lv: &Level, rng: &mut Rng, list: &List, e: &Entry, p: [i32; 3], xx: f64, zz: f64, too_far: bool) -> bool {
    if t.category == Category::Misc {
        return false;
    }
    if !t.has(MobType::FAR) && too_far {
        return false;
    }
    if !t.has(MobType::SUMMON) || !list.contains(e) {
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
