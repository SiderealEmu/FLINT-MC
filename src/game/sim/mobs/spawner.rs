//! Natural spawning: the spawning half of vanilla `ServerChunkCache.tickChunks` and
//! `NaturalSpawner` (mob caps, spawn potentials, groups), and the animals a freshly
//! generated chunk starts with (`NaturalSpawner.spawnMobsForChunkGeneration`).
//!
//! Around many players that is a search in thousands of chunks every tick, and nearly all of
//! them find no place. So with several cores they all look first (`Places::maybe`), and then only
//! the chunks where one of them came upon a place have their turn, in the same order as ever
//! and with the same dice: a chunk's dice are its own.
//!
//! Most of that look is done a tick early (`Early`), while the game's thread is at the turns of
//! that tick which come one after another and the other cores would wait. It goes by the land
//! alone, and leaves open whatever players may still change by a step.

use crate::game::sim::areas::Census;
use super::{Env, Saved};
use crate::game::envattr::{self, Attr};
use crate::game::mob::spawn::{self, Entry, Group, Level, List, Rand};
use crate::game::mob::types::{self, Category, Heightmap, MobType};
use crate::game::mob::view::{self, BlockView, Region};
use crate::game::crew::{Crew, Later, crew};
use crate::game::mob::{self, Cx, Difficulty, Mob, Rng, SpawnReason, own};
use crate::game::physics::Aabb;
use crate::game::rules::Spawning;
use crate::game::sim::Sim;
use crate::game::sim::near::{ChunkSet, NearestFrom, Nearby, dist_sqr};
use crate::world::border::Edges;
use crate::world::{ChunkPos, Ear, LiveChunk, World, dim::Dim};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::structure;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

/// Chunks one player counts for in the caps (17 x 17).
const MAGIC_NUMBER: i32 = 289;
/// Vanilla `SPAWN_DISTANCE_CHUNK`.
const SPAWN_CHUNKS: i32 = 8;

/// `NaturalSpawner.SpawnState` plus `LocalMobCapCalculator`.
struct State<'a> {
    chunk_count: i32,
    counts: [i32; 8],
    /// How many of each category there may be for a player.
    most: [i32; 8],
    /// `PotentialCalculator` point charges.
    charges: Vec<([i32; 3], f64)>,
    /// Non-spectator players (those that can make mobs spawn).
    players: &'a Nearby,
    /// Mob counts near each of `players`.
    local: Locals,
}

/// How many mobs of each kind are near each player (`LocalMobCapCalculator`). They are only counted
/// for whom somebody asks: nearly always one player with room for more is enough to know, and
/// where many stand together that is the first one.
#[derive(Clone)]
struct Locals {
    /// The chunks with such mobs, by the 8x8 chunk tile they are in (its z before its x).
    there: Vec<((i32, i32), [i32; 8])>,
    of: Vec<OnceLock<[i32; 8]>>,
}

impl Locals {
    fn new(mut there: Vec<((i32, i32), [i32; 8])>, players: usize) -> Locals {
        there.sort_unstable_by_key(|t| Self::place(t.0));
        Locals { there, of: vec![OnceLock::new(); players] }
    }

    fn place(c: (i32, i32)) -> (i32, i32, (i32, i32)) {
        (c.1 >> 3, c.0 >> 3, c)
    }

    /// Those near player `i`, who is at `p`.
    #[inline]
    fn near(&self, i: usize, p: [f64; 3]) -> &[i32; 8] {
        self.of[i].get_or_init(|| {
            let (x, z) = ((p[0].floor() as i32) >> 7, (p[2].floor() as i32) >> 7);
            let mut n = [0; 8];
            // (A chunk whose middle is within 128 blocks is in the same tile or in one beside it.)
            for z in z - 1..=z + 1 {
                let from = self.there.partition_point(|t| (t.0.1 >> 3, t.0.0 >> 3) < (z, x - 1));
                for (_, there) in self.there[from..].iter().take_while(|t| (t.0.1 >> 3, t.0.0 >> 3) <= (z, x + 1)).filter(|t| State::euclid_sqr(t.0, p) < 16384.0) {
                    n.iter_mut().zip(there).for_each(|(n, more)| *n += more);
                }
            }
            n
        })
    }

    /// One more is in chunk `c`.
    fn add(&mut self, players: &Nearby, c: (i32, i32), cat: Category) {
        match self.there.binary_search_by_key(&Self::place(c), |t| Self::place(t.0)) {
            Ok(at) => self.there[at].1[cat.index()] += 1,
            Err(at) => {
                let mut one = [0; 8];
                one[cat.index()] = 1;
                self.there.insert(at, (c, one));
            }
        }
        for i in players.by_chunk(c).filter(|&i| State::euclid_sqr(c, players.all[i]) < 16384.0) {
            if let Some(n) = self.of[i].get_mut() {
                n[cat.index()] += 1;
            }
        }
    }
}

/// Where mobs may turn up at all: nothing of it changes while a tick's mobs are added.
struct Places<'a> {
    env: &'a Env,
    world: &'a World,
    scene: &'a mob::scene::Scene,
    lv: Level,
    /// Non-spectator players.
    players: &'a Nearby,
    /// Chunks whose entities are loaded and tick (within simulation distance of anyone).
    open: &'a ChunkSet,
    /// What turns up in each biome here and now.
    biomes: &'a spawn::Biomes,
    /// The world's spawn point, which keeps mobs away.
    spawn_point: [f64; 3],
    /// The tick's dice: each chunk's are made of them.
    dice: u64,
}

/// A place where a mob of a type may stand, but for the others.
struct Place<'a> {
    entry: Entry,
    at: [i32; 3],
    spot: [f64; 3],
    biome: u8,
    too_far: bool,
    /// How many of the group are there already.
    size: i32,
    near: &'a NearestFrom<'a>,
}

/// What came of a place that was found.
enum Then {
    /// Nothing: on with the group.
    Not,
    /// A mob is there: how many of them may come of one search, and whether its group is full.
    Placed { most: i32, full: bool },
    /// Enough looked for here.
    Stop,
}

/// From this many chunks on the cores look side by side.
const MANY: usize = if cfg!(test) { 2 } else { 320 };
/// How many a core takes at a time.
const PIECE: usize = 16;

impl State<'_> {
    fn euclid_sqr(c: (i32, i32), p: [f64; 3]) -> f64 {
        let (x, z) = ((c.0 * 16 + 8) as f64, (c.1 * 16 + 8) as f64);
        (x - p[0]) * (x - p[0]) + (z - p[2]) * (z - p[2])
    }
    /// The level has fewer of them than its chunks allow (`SpawnState.canSpawnForCategoryGlobal`).
    fn room_for(&self, cat: Category) -> bool {
        (self.counts[cat.index()] as i64) < self.most[cat.index()] as i64 * self.chunk_count as i64 / MAGIC_NUMBER as i64
    }
    /// `LocalMobCapCalculator.canSpawn`: a player within 128 blocks of the chunk's middle
    /// (`ChunkMap.getPlayersCloseForSpawning`; their own chunk is then within 8 of it, so
    /// `by_chunk` has them all) has room for one more.
    fn local_ok(&self, cat: Category, c: (i32, i32)) -> bool {
        self.players.by_chunk(c).any(|i| Self::euclid_sqr(c, self.players.all[i]) < 16384.0 && self.local.near(i, self.players.all[i])[cat.index()] < self.most[cat.index()])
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

    /// How far out mobs may come: `canSpawnEntitiesInChunk` asks whether a chunk is held for ticking, which goes by
    /// the view distance. Past a shorter simulation distance they come too, and stand still.
    fn spawn_reach(&self) -> i32 {
        self.s.simulation_distance.max(self.view_in(&self.world))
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
        let reach = SPAWN_CHUNKS.min(self.spawn_reach() + 1);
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
        for p in self.players.values().filter(|p| !p.unseeing()) {
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            let c = ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
            centers.push(c);
            let spectator = !p.draws_mobs();
            if !spectator {
                players.push(pos);
            }
            if !spectator || gen_chunks {
                counting.push(c);
            }
        }
        let n = players.len();
        let players = Arc::new(Nearby::new(players));
        let counted = ChunkSet::around(counting, SPAWN_CHUNKS);
        let view = self.spawn_reach();
        let mut spawning = [Spawning::plain(Category::Misc); 8];
        for c in Category::SPAWNING {
            spawning[c.index()] = self.rules.spawning(self.dim(), c);
        }
        let mut st = State {
            chunk_count: counted.len() as i32,
            counts: [0; 8],
            most: spawning.map(|s| s.most),
            charges: Vec::new(),
            players: &players,
            local: Locals::new(Vec::new(), 0),
        };
        let biomes = spawn::biome_settings(self.dim(), Some(&self.now()));
        let world = self.world.clone();
        let region = Region::new(&world);
        // (Only these are asked in which biome they are.)
        let mut costly: Vec<u16> = biomes.iter().flat_map(|b| b.costly()).collect();
        costly.sort_unstable();
        costly.dedup();
        let counted_mobs = self.mobs.list.seen_of_busy(|_, m, counted| {
            if m.removed || m.persistent || m.t.category == Category::Misc || m.b.requires_persistence(m) {
                return;
            }
            let p = m.block_pos();
            let cp = ChunkPos::of_block(p[0], p[2]);
            let charge = if costly.contains(&m.ty) {
                let Some(biome) = world.with_loaded_chunk(cp, |c| c.biome(p[0], p[1], p[2])) else { return };
                biomes[biome as usize].cost(m.ty).map(|c| c.charge)
            } else if world.is_loaded(cp) {
                None
            } else {
                return;
            };
            counted.push((m.t.category, p, charge));
        });
        let mut by_chunk: FxHashMap<(i32, i32), [i32; 8]> = FxHashMap::default();
        for (cat, p, charge) in counted_mobs {
            if let Some(charge) = charge {
                st.add_charge(p, charge);
            }
            by_chunk.entry((p[0] >> 4, p[2] >> 4)).or_default()[cat.index()] += 1;
            st.counts[cat.index()] += 1;
        }
        st.local = Locals::new(by_chunk.into_iter().collect(), n);
        // The whole level has one limit, whichever area they are in (areas.rs).
        self.mobs.counted = Census { mobs: st.counts, chunks: st.chunk_count };
        let others = self.mobs.census;
        st.chunk_count += others.chunks;
        st.counts.iter_mut().zip(others.mobs).for_each(|(n, more)| *n += more);
        let monsters = self.rules.monsters_come();
        let cats: Vec<Category> = Category::SPAWNING
            .into_iter()
            .filter(|c| (monsters || c.friendly()) && spawning[c.index()].now(env.tick) && st.room_for(*c))
            .collect();
        if cats.is_empty() {
            return;
        }
        let ticking = ChunkSet::around(centers.iter().copied(), view);
        // `collectSpawningChunks`: ticking chunks, shuffled. (Whether a player is close enough and
        // whether it is loaded is seen when its turn comes.)
        let around = ChunkSet::around(centers, view + 1);
        let mut chunks: Vec<(i32, i32)> = counted.iter().filter(|&c| around.contains(c)).collect();
        chunks.sort_unstable();
        // (Shuffled by their numbers: the cores look through them side by side, neighbours one
        // after another.)
        let mut rng = std::mem::take(&mut self.mobs.rng);
        let mut order: Vec<u32> = (0..chunks.len() as u32).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.int(i as i32 + 1) as usize);
        }
        // (Thrown a tick ahead, whether anybody looks what comes of them or not.)
        let dice = self.mobs.next_dice.take().unwrap_or_else(|| rng.u64());
        let next = rng.u64();
        self.mobs.next_dice = Some(next);
        self.mobs.rng = rng;
        let scene = self.scene_now();
        self.think_on();
        let spawn_point = {
            let s = self.world.spawn_point();
            // Another dimension's keeps nothing away here.
            if s.dim == self.dim() { [s.pos[0] as f64 + 0.5, s.pos[1] as f64 + 0.5, s.pos[2] as f64 + 0.5] } else { [f64::INFINITY; 3] }
        };
        let open = self.mobs.chunks.iter().filter(|(c, saved)| matches!(saved, Saved::Loaded { .. }) && ticking.contains(**c)).map(|(&c, _)| c).collect();
        let open = Arc::new(open);
        let places = Places { env, world: &world, scene: &scene, lv: self.spawn_level(), players: &players, open: &open, biomes: &biomes, spawn_point, dice };
        // Every core looks: which kinds may find a place in which chunk.
        let crew = (chunks.len() >= MANY && !self.mobs.luck.never).then(crew).filter(|c| c.helpers() > 0);
        let early = self.mobs.early_spawns.take();
        let maybe = crew.map(|crew| {
            let early = early.and_then(|e| e.finish(crew, &places, &chunks));
            #[cfg(test)]
            if let Some(early) = &early {
                // Nobody finds a place where none was found early.
                let all = places.maybe(crew, &chunks, &cats, &st, None);
                for (i, all) in all.iter().enumerate() {
                    let missed = all.load(Ordering::Relaxed) & !early[i];
                    assert_eq!(missed, 0, "{:?} has a place that was not found early ({:b})", chunks[i], early[i]);
                }
            }
            places.maybe(crew, &chunks, &cats, &st, early.as_deref())
        });
        let edits = world.edits();
        let mut out = Vec::new();
        let mut fresh = Vec::new();
        for i in order {
            let (i, c) = (i as usize, chunks[i as usize]);
            // (A plugin that hears of a new mob may change blocks. The rest is asked anew then.)
            let known = maybe.as_ref().filter(|_| world.edits() == edits).map(|m| m[i].load(Ordering::Relaxed));
            if known == Some(0) && !cfg!(test) {
                continue;
            }
            let Some(live) = world.look_in(ChunkPos { x: c.0, z: c.1 }) else { continue };
            let begins = Begin::new(dice, c);
            for &cat in &cats {
                let none = known.is_some_and(|k| k >> cat.index() & 1 == 0);
                if none && !cfg!(test) {
                    continue;
                }
                let Some(begin) = begins.of(&live, cat, || st.local_ok(cat, c) && places.open(c, &region)) else { continue };
                places.search(&region, &mut out, cat, c, begin, |place, rng, group, out| {
                    assert!(!none, "a place for a mob nobody had found");
                    self.fill(&places, &region, &mut st, place, rng, group, out, &mut fresh)
                });
                self.think_on();
            }
        }
        if let Some(crew) = crew {
            // Who may still come in the next tick, as far as can be told.
            let soon = |c: &Category| (monsters || c.friendly()) && spawning[c.index()].now(env.tick + 1) && st.room_for(*c);
            let cats = Category::SPAWNING.into_iter().filter(soon).collect();
            self.mobs.early_spawns = Some(Early::begin(crew, &places, &world, players.clone(), open.clone(), chunks, cats, next, &st));
        }
        drop(places);
        if !out.is_empty() {
            drop(scene);
            self.run_mob_actions(env, &region, out);
        }
    }

    /// The end of `NaturalSpawner.spawnCategoryForPosition`: a mob comes to a place, if the others
    /// leave it room.
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, places: &Places, region: &Region, st: &mut State, place: &Place, rng: &mut Rng, group: &mut Group, out: &mut Vec<mob::Action>, fresh: &mut Vec<Aabb>) -> Then {
        let &Place { entry: e, at: p, spot, biome, too_far, size, near } = place;
        let (t, biomes) = (types::get(e.ty), places.biomes);
        let cost = biomes[biome as usize].cost(e.ty);
        if !st.potential_ok(cost, p) {
            return Then::Not;
        }
        let mut cx = places.env.cx_at(region, places.scene, out, [p[0] as f64, p[2] as f64]);
        if !can_create(t, &cx) {
            return Then::Stop;
        }
        let mut m = Mob::new_of(e.ty, e.own, 0, spot, SpawnReason::Natural);
        let yaw = rng.float() * 360.0;
        m.yaw = yaw;
        m.head_yaw = yaw;
        m.body_yaw = yaw;
        if too_far && m.b.remove_when_far_away(&m, near.exact_sqr(spot)) {
            return Then::Not;
        }
        if !spawn::mob_spawn_rules(&m, &cx) || !spawn::spawn_obstruction_ok(&m, &cx, Some(fresh)) {
            return Then::Not;
        }
        // A school of fish follows its first one, so it needs its id now.
        if m.t.is_a(mob::types_gen::base::ABSTRACTSCHOOLINGFISH) {
            m.id = self.alloc_id();
        }
        own::finalize_spawn(&mut m, &mut cx, group);
        let bp = m.block_pos();
        let then = Then::Placed { most: spawn::max_cluster(&m), full: spawn::group_full(&m, size + 1) };
        fresh.push(m.bb());
        // `SpawnState.afterSpawn`.
        st.add_charge(bp, if bp == p { cost.map_or(0.0, |c| c.charge) } else { biomes[region.biome(bp[0], bp[1], bp[2]) as usize].cost(m.ty).map_or(0.0, |c| c.charge) });
        st.counts[t.category.index()] += 1;
        st.local.add(st.players, (bp[0] >> 4, bp[2] >> 4), t.category);
        drop(cx);
        self.add_mob(m);
        then
    }

    /// Vanilla `NaturalSpawner.spawnMobsForChunkGeneration`: the animals a freshly generated
    /// chunk starts with, from the decoration-seeded random so they match vanilla's.
    pub(in crate::game::sim) fn spawn_for_chunk_generation(&mut self, env: &Env, cx_: i32, cz_: i32) -> usize {
        // Superflat worlds and the debug world start without animals (`spawnOriginalMobs`), and so
        // does land whose settings say so.
        let none = |g: &crate::world::worldgen::terrain::Generator| g.settings.json["disable_mob_generation"] == true;
        if self.world.is_flat() || self.world.is_debug() || self.world.generator().is_some_and(none) || !self.rules.bool("spawn_mobs") {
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
        // `WorldGenRegion.getRandom`: what the animals look like comes of the seed, too.
        let mut level_rng = world.generator().map_or_else(Rng::new, |g| Rng::of_land(g.region_random(cx_, cz_)));
        let mut out = Vec::new();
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
                    let p = top_non_colliding(t, &region, x, z, self.dim());
                    if t.has(MobType::SUMMON) && spawn::placement_ok(t, &region, p) {
                        let w = t.width as f64;
                        let fx = (x as f64).clamp(xo as f64 + w, xo as f64 + 16.0 - w);
                        let fz = (z as f64).clamp(zo as f64 + w, zo as f64 + 16.0 - w);
                        let mut cx = env.cx(&region, &scene, &mut out);
                        // Land in the making knows neither night nor storm (`WorldGenRegion.getSkyDarken` is 0):
                        // where there is no grass, animals look at how bright it is.
                        cx.sky_darken = 0;
                        let rule_pos = [fx.floor() as i32, p[1], fz.floor() as i32];
                        if view::has_collision(&region, &spawn_box(t, fx, p[1] as f64, fz))
                            || !spawn::check_rules(t, &cx, &lv, SpawnReason::ChunkGeneration, rule_pos, &mut level_rng)
                            || !can_create(t, &cx)
                        {
                            continue; // vanilla retries the same spot
                        }
                        let mut m = Mob::new_of(e.ty, e.own, 0, [fx, p[1] as f64, fz], SpawnReason::ChunkGeneration);
                        let yaw = r.float() * 360.0;
                        m.yaw = yaw;
                        m.head_yaw = yaw;
                        m.body_yaw = yaw;
                        if spawn::mob_spawn_rules(&m, &cx) && spawn::spawn_obstruction_ok(&m, &cx, None) {
                            std::mem::swap(&mut m.rng.land, &mut level_rng.land);
                            own::finalize_spawn(&mut m, &mut cx, &mut group);
                            std::mem::swap(&mut m.rng.land, &mut level_rng.land);
                            log::debug!("chunk generation spawn: {} at {fx} {} {fz} in {cx_} {cz_}", t.name, p[1]);
                            drop(cx);
                            mob::save::read_back(&mut m);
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

impl Places<'_> {
    /// Chunks where mobs may be added: entities loaded and ticking.
    fn open(&self, c: (i32, i32), region: &Region) -> bool {
        self.open.contains(c) && region.loaded(c.0 * 16, c.1 * 16) && region.border().contains_chunk(c.0, c.1)
    }

    /// For each chunk the kinds (a bit each) that come upon a place there, as far as the world
    /// goes: found on every core.
    /// (`early`: which kinds may, where that is known already.)
    fn maybe(&self, crew: &Crew, chunks: &[(i32, i32)], cats: &[Category], st: &State, early: Option<&[u8]>) -> Vec<AtomicU8> {
        let found: Vec<AtomicU8> = chunks.iter().map(|_| AtomicU8::new(0)).collect();
        let next = AtomicUsize::new(0);
        let wanted = cats.iter().fold(0, |w, c| w | 1 << c.index());
        let left: Vec<u32> = (0..chunks.len()).filter(|&i| early.is_none_or(|e| e[i] & wanted != 0)).map(|i| i as u32).collect();
        crew.run_by(left.len().div_ceil(2 * PIECE), &|_| {
            let (region, mut out) = (Region::new(self.world), Vec::new());
            loop {
                let from = next.fetch_add(PIECE, Ordering::Relaxed);
                let Some(piece) = left.get(from..left.len().min(from + PIECE)).filter(|p| !p.is_empty()) else { break };
                for &i in piece {
                    let (c, found, early) = (chunks[i as usize], &found[i as usize], early.map_or(ANY, |e| e[i as usize]));
                    let Some(live) = self.world.look_in(ChunkPos { x: c.0, z: c.1 }) else { continue };
                    let dice = Begin::new(self.dice, c);
                    let mut kinds = 0;
                    for &cat in cats.iter().filter(|&&cat| early >> cat.index() & 1 != 0) {
                        // (Counts only go up while mobs are added: who has no room now gets none.)
                        let Some(begin) = dice.of(&live, cat, || st.local_ok(cat, c) && self.open(c, &region)) else { continue };
                        self.search(&region, &mut out, cat, c, begin, |_, _, _, _| {
                            kinds |= 1 << cat.index();
                            Then::Stop
                        });
                    }
                    found.store(kinds, Ordering::Relaxed);
                }
            }
            debug_assert!(out.is_empty(), "looking for a place did something");
        });
        found
    }

    /// `NaturalSpawner.spawnCategoryForPosition`: up to three groups around a spot of the chunk.
    /// `fill` is told of each place, and says what became of it.
    fn search(&self, region: &Region, out: &mut Vec<mob::Action>, cat: Category, chunk: (i32, i32), begin: ([i32; 3], Rng), mut fill: impl FnMut(&Place, &mut Rng, &mut Group, &mut Vec<mob::Action>) -> Then) {
        let open = |c| self.open(c, region);
        let seek = Seek { world: self.world, view: region, players: self.players, open: &open, biomes: self.biomes, spawn_point: self.spawn_point, steps: 0.0 };
        seek.search(cat, chunk, begin, |place, rng, group| {
            let (t, p, spot) = (types::get(place.entry.ty), place.at, place.spot);
            if !spawn::check_rules(t, &self.env.cx_at(region, self.scene, out, [p[0] as f64, p[2] as f64]), &self.lv, SpawnReason::Natural, p, rng) || view::has_collision(region, &spawn_box(t, spot[0], p[1] as f64, spot[2])) {
                return Then::Not;
            }
            fill(place, rng, group, out)
        });
    }
}

/// A search for places where mobs may stand, as far as it goes by the land and by how far away
/// players are.
struct Seek<'a, V: BlockView> {
    world: &'a World,
    view: &'a V,
    players: &'a Nearby,
    /// Whether mobs may be added to a chunk.
    open: &'a dyn Fn((i32, i32)) -> bool,
    biomes: &'a spawn::Biomes,
    spawn_point: [f64; 3],
    /// How far each player may be from where `players` has them. Where that matters, or another
    /// chunk is not open, the search ends (`unsure`).
    steps: f64,
}

/// The dice of a chunk's searches: which of them begin at all (most would end where they begin,
/// inside of rock), and where.
#[derive(Clone, Copy)]
struct Begin(u64);

impl Begin {
    fn new(dice: u64, chunk: (i32, i32)) -> Begin {
        Begin(Rng::of(dice, [chunk.0, chunk.1, 0]).u64())
    }

    /// Where the search for a kind begins (x and z in the chunk), and its dice from there on.
    /// (`Early` and `Places` throw the same.) `room`: whether any of them may come at all; that
    /// takes longer to tell than that the search ends where it begins.
    #[inline]
    fn of(self, live: &LiveChunk, cat: Category, room: impl FnOnce() -> bool) -> Option<([i32; 3], Rng)> {
        // (The end of SplitMix64.)
        let own = |n: u64| {
            let h = self.0.wrapping_add((cat.index() as u64 * 2 + n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let h = (h ^ h >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let h = (h ^ h >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
            h ^ h >> 31
        };
        live.search_begins(own(0), || room().then(|| Rng::seeded(own(1))))
    }
}

impl<V: BlockView> Seek<'_, V> {
    /// Whether nobody is within `d` of the spot. None: it depends on what the players do.
    #[inline]
    fn beyond(&self, near: &NearestFrom, spot: [f64; 3], d: f64) -> Option<bool> {
        if self.steps == 0.0 {
            return Some(near.beyond(spot, d));
        }
        let far = near.beyond(spot, d + self.steps);
        (far == near.beyond(spot, d - self.steps)).then_some(far)
    }

    /// `fill` is told of each place, and says what became of it. False: it cannot be told how the
    /// search goes on.
    fn search(&self, cat: Category, chunk: (i32, i32), (begin, mut rng): ([i32; 3], Rng), mut fill: impl FnMut(&Place, &mut Rng, &mut Group) -> Then) -> bool {
        let rng = &mut rng;
        let [start_x, y0, start_z] = [chunk.0 * 16 + begin[0], begin[1], chunk.1 * 16 + begin[2]];
        // The nearest player to any spot tried below: they all lie close to the start.
        let near = NearestFrom::new(self.players, [start_x as f64 + 0.5, y0 as f64, start_z as f64 + 0.5]);
        let mut cluster = 0;
        // The last chunk without structures.
        let mut plain = None;
        for _ in 0..3 {
            let (mut x, mut z) = (start_x, start_z);
            let mut data: Option<Entry> = None;
            let mut group = Group::default();
            let mut max = (rng.float() * 4.0).ceil() as i32;
            let (mut ll, mut size) = (0, 0);
            while ll < max {
                ll += 1;
                x += rng.int(6) - rng.int(6);
                z += rng.int(6) - rng.int(6);
                let p = [x, y0, z];
                let spot = [x as f64 + 0.5, y0 as f64, z as f64 + 0.5];
                // `isRightDistanceToPlayerAndSpawnPoint`.
                if near.nobody() {
                    continue;
                }
                let Some(far_enough) = self.beyond(&near, spot, 24.0) else { return false };
                if !far_enough || dist_sqr(self.spawn_point, spot) < 576.0 {
                    continue;
                }
                let pc = (x >> 4, z >> 4);
                if pc != chunk && !(self.open)(pc) {
                    if self.steps > 0.0 {
                        return false;
                    }
                    continue;
                }
                // (Few places are fit for a kind that is known already, which is quick to see.)
                if data.is_some_and(|e| !spawn::placement_ok(types::get(e.ty), self.view, p)) {
                    continue;
                }
                let biome = self.view.biome(x, y0, z);
                if plain != Some(pc) && self.world.with_sites(ChunkPos { x: pc.0, z: pc.1 }, |sites| sites.is_empty()) != Some(false) {
                    plain = Some(pc);
                }
                let of_structure = if plain == Some(pc) { None } else { mobs_in_structure(self.world, self.view, cat, p) };
                let mobs = of_structure.unwrap_or_else(|| self.biomes[biome as usize].mobs(cat));
                let first = data.is_none();
                if first {
                    // `getRandomSpawnMobAt`.
                    let pick = if cat == Category::WaterAmbient && spawn::biome_in(biome, "reduce_water_ambient_spawns") && rng.float() < 0.98 {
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
                // `NaturalSpawner.isValidSpawnPostitionForType`.
                if t.category == Category::Misc {
                    continue;
                }
                let Some(too_far) = self.beyond(&near, spot, t.category.despawn_distance() as f64) else { return false };
                if !t.has(MobType::FAR) && too_far || !t.has(MobType::SUMMON) || !mobs.contains(&e) || first && !spawn::placement_ok(t, self.view, p) {
                    continue;
                }
                match fill(&Place { entry: e, at: p, spot, biome, too_far, size, near: &near }, rng, &mut group) {
                    Then::Not => {}
                    Then::Stop => return true,
                    Then::Placed { most, full } => {
                        cluster += 1;
                        size += 1;
                        if cluster >= most {
                            return true;
                        }
                        if full {
                            break;
                        }
                    }
                }
            }
        }
        true
    }
}

/// The world as it is, for a look on the side: it takes no copy of a chunk, which would be in the
/// way of who changes it, and asks for no light, which would be made too often.
struct Land<'w> {
    world: &'w World,
    edges: Edges,
    /// The chunks read last, one of every other row and column.
    #[allow(clippy::type_complexity)]
    last: [RefCell<Option<((i32, i32), Option<Arc<LiveChunk>>)>>; 4],
    /// Chunks around this one are read, and how far away the farthest was.
    middle: std::cell::Cell<(i32, i32)>,
    reach: std::cell::Cell<i32>,
}

impl<'w> Land<'w> {
    fn new(world: &'w World) -> Land<'w> {
        Land { world, edges: world.border(), last: [const { RefCell::new(None) }; 4], middle: Default::default(), reach: Default::default() }
    }

    /// A chunk that `middle` is about has its turn.
    fn begin(&self, c: (i32, i32)) {
        self.middle.set(c);
        self.reach.set(0);
    }

    #[inline]
    fn with<R>(&self, x: i32, z: i32, f: impl FnOnce(Option<&LiveChunk>) -> R) -> R {
        let c = (x >> 4, z >> 4);
        let m = self.middle.get();
        self.reach.set(self.reach.get().max((c.0 - m.0).abs()).max((c.1 - m.1).abs()));
        let mut last = self.last[((c.0 & 1) << 1 | c.1 & 1) as usize].borrow_mut();
        if last.as_ref().is_none_or(|l| l.0 != c) {
            *last = Some((c, self.world.look_in(ChunkPos { x: c.0, z: c.1 })));
        }
        f(last.as_ref().and_then(|l| l.1.as_deref()))
    }
}

impl BlockView for Land<'_> {
    #[inline]
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..crate::world::height()).contains(&(y - crate::world::min_y())) {
            return crate::data::generated::AIR;
        }
        self.with(x, z, |c| c.map_or(crate::data::generated::AIR, |c| c.read().at(x, y, z)))
    }
    fn tell(&self, x: i32, y: i32, z: i32, f: &dyn Fn(u16) -> bool) -> bool {
        self.with(x, z, |c| c.map_or_else(|| f(crate::data::generated::AIR), |c| c.read().tell(x, y, z, f)))
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        self.with(x, z, |c| c.is_some())
    }
    fn light(&self, _x: i32, _y: i32, _z: i32) -> (u8, u8) {
        unreachable!("light is not looked at early")
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        self.with(x, z, |c| c.map_or(self.world.dim.min_y(), |c| c.read().top(kind, x, z)))
    }
    fn biome(&self, x: i32, y: i32, z: i32) -> u8 {
        self.with(x, z, |c| c.map_or(0, |c| c.read().biome(x, y, z)))
    }
    fn border(&self) -> Edges {
        self.edges
    }
}

/// How far a player may go until the next tick without a look being in vain.
const STEPS: f64 = 4.0;
/// Farther than this from its chunk no search goes.
const REACH: i32 = 7;

/// What the next tick's searches come upon, looked up by the crew when it has time. It holds for
/// all chunks around which no block changes until then.
pub(in crate::game::sim) struct Early {
    dice: u64,
    biomes: spawn::Biomes,
    edges: Edges,
    spawn_point: [f64; 3],
    /// `items::overlay_load`: data packs may change what is what.
    load: u64,
    players: Arc<Nearby>,
    open: Arc<ChunkSet>,
    /// Sorted.
    chunks: Arc<Vec<(i32, i32)>>,
    /// For each chunk the kinds that may find a place there, and from how far away blocks were
    /// looked at.
    maybe: Arc<Vec<[AtomicU8; 2]>>,
    work: Arc<Later>,
}

impl Drop for Early {
    fn drop(&mut self) {
        self.work.give_up();
    }
}

/// It is not known which kinds may find a place in a chunk.
const ANY: u8 = u8::MAX;

impl Early {
    /// `cats`: who may still come then. Whoever is not among them is not looked for, nor who has
    /// enough of his kind around already.
    fn begin(crew: &Crew, places: &Places, world: &Arc<World>, players: Arc<Nearby>, open: Arc<ChunkSet>, chunks: Vec<(i32, i32)>, cats: Vec<Category>, dice: u64, st: &State) -> Early {
        world.listen(Ear::Spawning);
        let chunks = Arc::new(chunks);
        let maybe: Arc<Vec<[AtomicU8; 2]>> = Arc::new(chunks.iter().map(|_| [AtomicU8::new(ANY), AtomicU8::new(0)]).collect());
        let mut e = Early {
            dice,
            biomes: places.biomes.clone(),
            edges: world.border(),
            spawn_point: places.spawn_point,
            load: crate::data::items::overlay_load(),
            players: players.clone(),
            open: open.clone(),
            chunks: chunks.clone(),
            maybe: maybe.clone(),
            work: crew.later(0, |_| ()),
        };
        let (world, biomes, spawn_point, local, most) = (world.clone(), e.biomes.clone(), e.spawn_point, st.local.clone(), st.most);
        e.work = crew.later(chunks.len().div_ceil(PIECE), move |piece| {
            let from = piece * PIECE;
            let land = Land::new(&world);
            let is_open = |c: (i32, i32)| open.contains(c) && land.loaded(c.0 * 16, c.1 * 16) && land.edges.contains_chunk(c.0, c.1);
            let seek = Seek { world: &world, view: &land, players: &players, open: &is_open, biomes: &biomes, spawn_point, steps: STEPS };
            for (&c, [found, reach]) in chunks[from..].iter().zip(&maybe[from..]).take(PIECE) {
                land.begin(c);
                if !is_open(c) {
                    continue;
                }
                let begins = Begin::new(dice, c);
                let mut kinds = ANY;
                for &cat in &cats {
                    let Some(begin) = land.with(c.0 * 16, c.1 * 16, |l| l.and_then(|l| begins.of(l, cat, || true))) else {
                        kinds &= !(1 << cat.index());
                        continue;
                    };
                    // (Where there is no room now there will hardly be any then.)
                    let room = players.by_chunk(c).any(|i| State::euclid_sqr(c, players.all[i]) < 129.0 * 129.0 && local.near(i, players.all[i])[cat.index()] < most[cat.index()]);
                    if !room {
                        continue;
                    }
                    let mut place = false;
                    let sure = seek.search(cat, c, begin, |_, _, _| {
                        place = true;
                        Then::Stop
                    });
                    if sure && !place {
                        kinds &= !(1 << cat.index());
                    }
                }
                reach.store(land.reach.get().min(REACH) as u8, Ordering::Relaxed);
                found.store(kinds, Ordering::Relaxed);
            }
        });
        e
    }

    /// The kinds that may find a place in each of `chunks` (sorted) now.
    fn finish(&self, crew: &Crew, places: &Places, chunks: &[(i32, i32)]) -> Option<Vec<u8>> {
        self.work.finish(crew);
        let (old, new) = (&self.players.all, &places.players.all);
        let same = self.dice == places.dice
            && Arc::ptr_eq(&self.biomes, places.biomes)
            && self.edges == places.world.border()
            && self.spawn_point == places.spawn_point
            && self.load == crate::data::items::overlay_load()
            && old.len() == new.len();
        if !same {
            return None;
        }
        // Around who has gone farther than anybody was expected to, nothing is known.
        let far = old.iter().zip(new).filter(|(a, b)| dist_sqr(**a, **b) >= STEPS * STEPS);
        let lost = ChunkSet::around(far.flat_map(|(a, b)| [a, b]).map(|p| ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4)), 12);
        let at = |c: (i32, i32)| self.chunks.binary_search(&c).ok();
        let forget = |i: usize| self.maybe[i][0].store(ANY, Ordering::Relaxed);
        let changed = places.world.heard(Ear::Spawning, &mut 0).into_iter().map(|c| (c.x, c.z));
        // (Where mobs cannot be added any more, the search takes another way. Where they can now, it
        // had ended.)
        let closed = self.open.iter().filter(|&c| !places.open.contains(c));
        for c in changed.chain(closed) {
            for x in c.0 - REACH..=c.0 + REACH {
                for z in c.1 - REACH..=c.1 + REACH {
                    let away = (x - c.0).abs().max((z - c.1).abs());
                    if let Some(i) = at((x, z)).filter(|&i| self.maybe[i][1].load(Ordering::Relaxed) as i32 >= away) {
                        forget(i);
                    }
                }
            }
        }
        let mut j = 0;
        let known = chunks.iter().map(|&c| {
            while self.chunks.get(j).is_some_and(|&o| o < c) {
                j += 1;
            }
            if self.chunks.get(j) != Some(&c) || lost.contains(c) { ANY } else { self.maybe[j][0].load(Ordering::Relaxed) }
        });
        Some(known.collect())
    }
}

/// The structure part of `NaturalSpawner.mobsAt` and `ChunkGenerator.getMobsAt`: what a
/// structure at the spot has come, perhaps nothing at all. None where the biome decides.
pub(in crate::game::sim) fn mobs_in_structure<V: BlockView>(world: &World, region: &V, cat: Category, p: [i32; 3]) -> Option<&'static List> {
    world.with_sites(ChunkPos::of_block(p[0], p[2]), |sites| {
        if sites.is_empty() {
            return None;
        }
        // `isInNetherFortressBounds`. (The block last: hardly any structure is a fortress.)
        if cat == Category::Monster {
            static FORTRESS: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
            let fortress = *FORTRESS.get_or_init(|| structure::registry().def("fortress"));
            if sites.iter().any(|s| Some(s.def) == fortress && s.holds(p)) && region.block(p[0], p[1] - 1, p[2]) == crate::game::kind::default_state("nether_bricks") {
                return Some(spawn::fortress_enemies());
            }
        }
        sites.iter().find_map(|s| {
            let own = spawn::in_structure(s.def, cat)?;
            (if own.pieces { s.piece_at(p) } else { s.holds(p) }).then_some(&own.mobs)
        })
    })?
}

/// `NaturalSpawner.getTopNonCollidingPos`.
fn top_non_colliding(t: &MobType, v: &dyn BlockView, x: i32, z: i32, dim: Dim) -> [i32; 3] {
    let mut y = v.height(heightmap_index(t.heightmap), x, z);
    if dim.has_ceiling() {
        // Below the Nether's roof: down to the first air, and on to what lies under it.
        let air = |y| crate::world::worldgen::feature::level::is_air(v.block(x, y, z));
        loop {
            y -= 1;
            if air(y) || y <= dim.min_y() {
                break;
            }
        }
        loop {
            y -= 1;
            if !air(y) || y <= dim.min_y() {
                break;
            }
        }
    }
    spawn::adjust_position(t, v, [x, y, z])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever asks first, and whatever comes in between: a player has as many near as if all
    /// had been counted for everybody.
    #[test]
    fn mobs_near_a_player_are_counted_when_somebody_asks() {
        let mut rng = Rng::seeded(11);
        for round in 0..200 {
            // (Near a corner of the tiles, and on both sides of zero.)
            let spread = [40, 300, 900][round % 3];
            let at = |rng: &mut Rng| rng.int(spread) as f64 - spread as f64 / 2.0 + rng.int(16) as f64 / 16.0;
            let players = Nearby::new((0..1 + rng.int(30)).map(|_| [at(&mut rng), 64.0, at(&mut rng)]).collect());
            let mut mobs: FxHashMap<(i32, i32), [i32; 8]> = FxHashMap::default();
            let mut mob = |rng: &mut Rng, mobs: &mut FxHashMap<(i32, i32), [i32; 8]>| {
                let c = ((at(rng) as i32) >> 4, (at(rng) as i32) >> 4);
                let cat = Category::SPAWNING[rng.int(Category::SPAWNING.len() as i32) as usize];
                mobs.entry(c).or_default()[cat.index()] += 1;
                (c, cat)
            };
            for _ in 0..rng.int(120) {
                mob(&mut rng, &mut mobs);
            }
            let mut local = Locals::new(mobs.iter().map(|(c, n)| (*c, *n)).collect(), players.all.len());
            for _ in 0..60 {
                if rng.int(4) == 0 {
                    let (c, cat) = mob(&mut rng, &mut mobs);
                    local.add(&players, c, cat);
                }
                let i = rng.int(players.all.len() as i32) as usize;
                let mut all = [0; 8];
                for (_, n) in mobs.iter().filter(|m| State::euclid_sqr(*m.0, players.all[i]) < 16384.0) {
                    all.iter_mut().zip(n).for_each(|(a, n)| *a += n);
                }
                assert_eq!(*local.near(i, players.all[i]), all, "round {round}, player at {:?}", players.all[i]);
            }
        }
    }

    /// Below the Nether's roof animals look for the first ground (striders: lava) under the air.
    #[test]
    fn new_nether_land_is_looked_at_from_below_its_roof() {
        let mut v = view::TestView::new();
        for y in 0..128 {
            match y {
                0..=31 => v.set(0, y, 0, "lava"),
                90..=99 | 120..=127 => v.set(0, y, 0, "netherrack"),
                _ => {}
            }
        }
        let strider = types::get(types::by_name("strider").unwrap());
        assert_eq!(top_non_colliding(strider, &v, 0, 0, Dim::Nether)[1], 99);
        (90..100).for_each(|y| v.set(0, y, 0, "air"));
        let p = top_non_colliding(strider, &v, 0, 0, Dim::Nether);
        assert!(p[1] == 31 && spawn::placement_ok(strider, &v, p), "{p:?}");
    }
}
