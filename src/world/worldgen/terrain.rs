//! The terrain step (`NoiseBasedChunkGenerator.buildTerrain`): noise, aquifers, carvers and
//! material rules into a chunk, plus the biome steps before it, for one dimension and seed.

use super::aquifer::{AIR, ASK, Aquifer, FluidPicker, SOLID, WAY_BELOW_MIN_Y};
use super::biome::{self, BiomeId, NoiseBiomes, Source};
use super::blend::{Blender, Past};
use super::carver::{Carver, Mask};
use super::cells::Density;
use super::column::Column;
use super::df::Loader;
use super::layers::Layers;
use super::material::{Found, Inside, Rules, State, Stretch};
use super::rand::Random;
use super::router::{self, NoiseSettings, RandomState};
use super::sampler::{self, Ctx};
use super::volume::Volume;
use super::zoom::Biomes;
use crate::data::blocks::registry;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// How many densities from the first on are above zero, or are not.
fn stretch(densities: &[f32], solid: bool) -> usize {
    let (sixteens, _) = densities.as_chunks::<16>();
    let whole = |of: &&[f32; 16]| {
        let mut others = 0;
        for &d in *of {
            others |= ((d > 0.0) != solid) as u32;
        }
        others == 0
    };
    let n = sixteens.iter().take_while(whole).count() * 16;
    n + densities[n..].iter().take_while(|&&d| (d > 0.0) == solid).count()
}

/// The last density above zero.
fn highest_solid(densities: &[f32]) -> Option<usize> {
    let (rest, sixteens) = densities.as_rchunks::<16>();
    let none = |of: &&[f32; 16]| {
        let mut solid = 0;
        for &d in *of {
            solid |= (d > 0.0) as u32;
        }
        solid == 0
    };
    let n = rest.len() + (sixteens.len() - sixteens.iter().rev().take_while(none).count()) * 16;
    densities[..n].iter().rposition(|&d| d > 0.0)
}

/// Blocks and biomes of a chunk being generated (`ProtoChunk`).
pub struct Proto {
    pub cx: i32,
    pub cz: i32,
    /// How many blocks apart its columns are: 1, but 2, 4 or 8 for land that is only looked at from
    /// far away (`Generator::generate_far_coarse`), where `cx` and `cz` count in chunks as wide.
    pub step: i32,
    pub min_y: i32,
    pub height: i32,
    /// Block states, index ((y - min_y) * 16 + z) * 16 + x.
    pub blocks: Layers<u16>,
    /// Biome per block, same indexing.
    pub biomes: Biomes,
    /// Blocks whose fluid needs a tick once the chunk is live (`markPosForPostProcessing`).
    pub post: Vec<u32>,
    /// Heightmaps, block entities and ticks, once the terrain step is done.
    pub extra: super::feature::level::Extra,
}

impl Proto {
    pub fn new(cx: i32, cz: i32, min_y: i32, height: i32) -> Self {
        Proto { cx, cz, step: 1, min_y, height, blocks: Layers::new(height, AIR), biomes: Biomes::new(height, 0), post: Vec::new(), extra: Default::default() }
    }

    /// Where one of its columns is in the world.
    #[inline]
    pub fn block_x(&self, x: i32) -> i32 {
        ((self.cx << 4) + x) * self.step
    }
    #[inline]
    pub fn block_z(&self, z: i32) -> i32 {
        ((self.cz << 4) + z) * self.step
    }

    #[inline]
    pub fn idx(&self, x: i32, y: i32, z: i32) -> usize {
        (((y - self.min_y) * 16 + z) * 16 + x) as usize
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        if y < self.min_y || y >= self.min_y + self.height { AIR } else { self.blocks[self.idx(x, y, z)] }
    }

    /// `ChunkAccess.getBiome` with block coordinates relative to the chunk (y clamped).
    #[inline]
    pub fn biome(&self, x: i32, y: i32, z: i32) -> BiomeId {
        let y = y.clamp(self.min_y, self.min_y + self.height - 1);
        self.biomes[self.idx(x & 15, y, z & 15)]
    }
}

/// The noise biomes chunks were asked for lately. What nobody asks for between two turns goes.
#[derive(Default)]
struct Lately {
    now: HashMap<(i32, i32), Arc<NoiseBiomes>>,
    before: HashMap<(i32, i32), Arc<NoiseBiomes>>,
    /// Calls of `forget_idle` since the last turn.
    rounds: u32,
}

impl Lately {
    const MOST: usize = 2048;

    fn get(&mut self, at: (i32, i32)) -> Option<&Arc<NoiseBiomes>> {
        if let Some(n) = self.before.remove(&at) {
            self.insert(at, n);
        }
        self.now.get(&at)
    }

    fn insert(&mut self, at: (i32, i32), n: Arc<NoiseBiomes>) {
        if self.now.len() >= Self::MOST {
            self.turn();
        }
        self.now.insert(at, n);
    }

    fn turn(&mut self) {
        self.before = std::mem::take(&mut self.now);
        self.rounds = 0;
    }
}

/// Everything needed to generate one dimension's terrain for one seed.
pub struct Generator {
    pub seed: i64,
    /// The dimension's build range (the chunk), which can be taller than the noise
    /// (the Nether and End build to 256, their noise stops at 128).
    pub min_y: i32,
    pub height: i32,
    pub settings: NoiseSettings,
    pub rs: RandomState,
    pub source: Source,
    pub rules: Rules,
    pub(super) picker: FluidPicker,
    noise_biomes: Mutex<Lately>,
    /// The land of older versions that new chunks blend into (`set_past`).
    past: std::sync::OnceLock<std::sync::Weak<dyn Past>>,
    carver_biomes: CarverBiomes,
    carver_starts: super::carver::Starts,
    /// `ground_heights` looked up before: the structures of a set ask about the same columns.
    heights: Mutex<HashMap<(i32, i32), (i32, i32)>>,
    decorator: std::sync::OnceLock<super::feature::Decorator>,
    /// Features no biome lists (`feature::added`), the plugins' for this dimension.
    pub added: Vec<Arc<super::feature::added::Added>>,
    structures: std::sync::OnceLock<super::structure::State>,
    /// `spawn_target`: climate ranges a good spawn lies in (any one of the lists).
    spawn_target: Vec<Vec<(Arc<crate::world::worldgen::sampler::Sampler>, biome::Param)>>,
    /// A superflat world's column (`AIR`, `SOLID` or a fluid from the world's bottom up),
    /// which replaces the noise in `base_column`. See `Generator::flat`.
    flat: Option<Vec<u16>>,
    /// A superflat world's terrain: its layers from the world's bottom up, those that do not
    /// block motion left as air (`FlatLevelSource.fillFromNoise` after
    /// `adjustGenerationSettings`; the fill-layer features put them back).
    flat_blocks: Option<Vec<u16>>,
    /// The structure sets there are (a superflat world's structure overrides; None: every set).
    sets: Option<Vec<usize>>,
    /// What a superflat world's own features are made from (`Features::for_flat`).
    flat_features: Option<FlatFeatures>,
    /// The debug world: a grid of every block state (`DebugLevelSource`).
    debug: Option<DebugGrid>,
    /// The land is made by a plugin.
    pub own: Option<super::own::Own>,
}

/// See `Features::for_flat`.
struct FlatFeatures {
    biome: BiomeId,
    lakes: bool,
    decoration: bool,
    fills: Vec<(i32, u16)>,
}

/// The biomes that decide which carvers start in a chunk. Every chunk of terrain asks for all
/// those within 8 chunks, so its neighbours ask for nearly the same ones. A table without
/// locks: a place holds the last chunk that belongs there.
#[derive(Default)]
struct CarverBiomes(std::sync::OnceLock<Box<[AtomicU64]>>);

impl CarverBiomes {
    /// Places along each axis.
    const SIDE: usize = 64;

    fn place(&self, x: i32, z: i32) -> &AtomicU64 {
        let all = self.0.get_or_init(|| (0..Self::SIDE * Self::SIDE).map(|_| AtomicU64::new(0)).collect());
        &all[(x as usize % Self::SIDE) * Self::SIDE + z as usize % Self::SIDE]
    }

    /// The chunk as a place holds it: 27 bits an axis (a world has 22), and a bit for "in use".
    fn key(x: i32, z: i32) -> u64 {
        const AXIS: u64 = (1 << 27) - 1;
        1 << 63 | (x as u64 & AXIS) << 35 | (z as u64 & AXIS) << 8
    }

    fn get(&self, x: i32, z: i32) -> Option<BiomeId> {
        let v = self.place(x, z).load(Ordering::Relaxed);
        (v & !0xFF == Self::key(x, z)).then_some(v as BiomeId)
    }

    fn set(&self, x: i32, z: i32, b: BiomeId) {
        self.place(x, z).store(Self::key(x, z) | b as u64, Ordering::Relaxed);
    }
}

/// `DebugLevelSource`'s blocks: the states in the order of vanilla's block registry, on every
/// second block of a square.
struct DebugGrid {
    states: u16,
    width: i32,
    height: i32,
    barrier: u16,
}

impl DebugGrid {
    fn new() -> DebugGrid {
        // State ids count vanilla's own states in registry order.
        let r = registry();
        let states = r.vanilla_states as u16;
        let width = (states as f32).sqrt().ceil() as i32;
        let height = (states as f32 / width as f32).ceil() as i32;
        DebugGrid { states, width, height, barrier: r.state("barrier", |_| None).unwrap_or(AIR) }
    }

    /// `getBlockStateFor`.
    fn at(&self, x: i32, z: i32) -> u16 {
        if x > 0 && z > 0 && x % 2 != 0 && z % 2 != 0 {
            let (x, z) = (x / 2, z / 2);
            if x < self.width && z < self.height {
                return u16::try_from(x * self.width + z).ok().filter(|s| *s < self.states).unwrap_or(AIR);
            }
        }
        AIR
    }
}

/// What a superflat world is made of, for `Generator::flat`.
pub struct FlatSpec<'a> {
    /// Every layer block from the world's bottom up (`getLayers`).
    pub layers: &'a [u16],
    pub biome: BiomeId,
    /// Structure set ids, a tag as "#namespace:path" (None: every structure set).
    pub structure_overrides: Option<&'a [String]>,
    pub lakes: bool,
    pub features: bool,
}

/// Where a chunk has got its rock from `State::lay` before its columns are filled.
#[derive(Clone, Copy)]
pub(super) struct Laid {
    /// Below this height.
    pub below: i32,
    /// What was there: air, or the stone of a plugin's land.
    pub over: u16,
}

impl Laid {
    pub const NOTHING: Laid = Laid { below: i32::MIN, over: AIR };
}

impl Generator {
    /// `preset` is a noise settings id (overworld, nether, end, ...); `min_y` and `height`
    /// are the dimension type's build range.
    pub fn new(preset: &str, source: Source, seed: i64, min_y: i32, height: i32) -> Result<Self, String> {
        Self::with_settings(&serde_json::Value::from(preset), source, seed, min_y, height)
    }

    /// `new`, for noise settings given by their id or as the settings themselves.
    pub fn with_settings(preset: &serde_json::Value, source: Source, seed: i64, min_y: i32, height: i32) -> Result<Self, String> {
        Self::with_loader(&mut Loader::default(), preset, source, seed, min_y, height, None)
    }

    /// `with_settings`, with what `loader` puts in place of some of the data packs' functions.
    pub(super) fn with_loader(
        loader: &mut Loader,
        preset: &serde_json::Value,
        source: Source,
        seed: i64,
        min_y: i32,
        height: i32,
        sea_level: Option<i32>,
    ) -> Result<Self, String> {
        let mut settings = match preset.as_str() {
            Some(id) => NoiseSettings::load(loader, id)?,
            None => NoiseSettings::parse(loader, preset.clone())?,
        };
        settings.sea_level = sea_level.unwrap_or(settings.sea_level);
        // NoiseSettings.clampToHeightAccessor: noise only where the dimension has blocks.
        let noise_min = settings.min_y.max(min_y);
        let noise_max = (settings.min_y + settings.height).min(min_y + height);
        settings.min_y = noise_min;
        settings.height = (noise_max - noise_min).max(0);
        settings.world_height = height;
        let rs = RandomState::new(&settings, seed);
        let rule_json = settings.json.get("material_rule").cloned().ok_or("noise settings without material_rule")?;
        let rule_json = super::own_biomes::with_grounds(rule_json, || source.possible_biomes());
        let rules = Rules::new(&rs, loader, &rule_json, settings.sea_level, settings.anchors())?;
        let default_fluid = super::feature::predicate::parse_state(settings.json.get("default_fluid").ok_or("No key default_fluid")?)?;
        let picker = FluidPicker { sea_level: settings.sea_level, default_fluid };
        let mut spawn_target = Vec::new();
        for point in settings.json.get("spawn_target").and_then(|v| v.as_array()).into_iter().flatten() {
            let mut list = Vec::new();
            for (id, range) in point.as_object().into_iter().flatten() {
                let f = loader.parse(&serde_json::Value::String(id.clone()))?;
                list.push((rs.sampler(&f), biome::parameter(range)?));
            }
            spawn_target.push(list);
        }
        Ok(Generator { seed, min_y, height, settings, rs, source, rules, picker, noise_biomes: Default::default(), past: Default::default(), carver_biomes: Default::default(), carver_starts: Default::default(), heights: Default::default(), decorator: Default::default(), added: Vec::new(), structures: Default::default(), spawn_target, flat: None, flat_blocks: None, sets: None, flat_features: None, debug: None, own: None })
    }

    /// The debug world's generator (vanilla `DebugLevelSource`).
    pub fn debug(seed: i64, min_y: i32, height: i32) -> Result<Self, String> {
        let plains = registry().biome("plains").ok_or("no plains")?;
        let mut g = Generator::new("overworld", Source::Fixed(plains), seed, min_y, height)?;
        g.debug = Some(DebugGrid::new());
        Ok(g)
    }

    pub fn is_debug(&self) -> bool {
        self.debug.is_some()
    }

    /// Whether the terrain has a surface that shows from far above (`worldgen::far`): its
    /// settings say where the surface is.
    pub fn seen_from_above(&self) -> bool {
        self.is_noise() && self.settings.surface_varies()
    }

    /// Whether the land comes from noise settings, and not from layers, a plugin or the debug world.
    pub fn is_noise(&self) -> bool {
        self.debug.is_none() && self.flat.is_none() && self.own.is_none()
    }

    /// A superflat world's generator (vanilla `FlatLevelSource`): its layers are the terrain
    /// everywhere, there is one biome, the sea level is -63 and structure heights count from
    /// y 0 (`getMinY`, `getGenDepth`, `getSeaLevel`). Structures come from the world's
    /// overrides, features from `Features::for_flat`.
    pub fn flat(spec: &FlatSpec, seed: i64, min_y: i32, height: i32) -> Result<Self, String> {
        let source = Source::Fixed(spec.biome);
        let mut g = Generator::new("overworld", source, seed, min_y, height)?;
        g.settings.min_y = min_y.max(0);
        g.settings.height = height.min(384);
        (g.settings.own_min_y, g.settings.own_height) = (0, 384);
        g.settings.sea_level = -63;
        // (Structures count the layers there is no room for as well: `getBaseColumn`.)
        let mut column: Vec<u16> = spec.layers.iter().map(|&s| if crate::world::chunk::motion_blocking(s) { s } else { AIR }).collect();
        let top = column.iter().rposition(|&s| !super::feature::level::is_air(s)).map_or(0, |i| i + 1);
        let cell = |&s: &u16| {
            if super::feature::level::is_air(s) {
                AIR
            } else if super::feature::level::liquid(s) {
                s
            } else {
                SOLID
            }
        };
        g.flat = Some(column[..top].iter().map(cell).collect());
        column.truncate(height.max(0) as usize);
        // `FlatLevelGeneratorSettings.adjustGenerationSettings`.
        let void = spec.layers.iter().all(|&s| s == AIR);
        let decoration = spec.features && (!void || registry().biomes.get(spec.biome as usize).is_some_and(|b| b.0.trim_start_matches("minecraft:") == "the_void"));
        let fills: Vec<(i32, u16)> = spec.layers.iter().enumerate().filter(|&(i, &s)| i < height.max(0) as usize && !crate::world::chunk::motion_blocking(s)).map(|(i, &s)| (i as i32, s)).collect();
        g.flat_features = Some(FlatFeatures { biome: spec.biome, lakes: spec.lakes, decoration, fills });
        g.flat_blocks = Some(column);
        g.sets = spec.structure_overrides.map(super::structure::sets_named);
        Ok(g)
    }

    /// Whether the biomes' features can be put in one order (vanilla only finds out while it
    /// generates its first chunk).
    pub fn check_features(&self) -> Result<(), String> {
        self.decorator().check()
    }

    /// The features in the order they are placed (worked out on first use).
    fn decorator(&self) -> &super::feature::Decorator {
        self.decorator.get_or_init(|| match &self.flat_features {
            Some(f) => super::feature::Decorator::with_features(&self.source, Some(super::feature::Features::for_flat(f.biome, f.lakes, f.decoration, &f.fills))),
            None if self.own.as_ref().is_some_and(|o| !o.plan.features) => super::feature::Decorator::with_features(&self.source, Some(super::feature::Features::none())),
            None => super::feature::Decorator::new(&self.source),
        })
    }

    /// Whether this is a superflat world's generator.
    pub fn is_flat(&self) -> bool {
        self.flat.is_some()
    }

    /// `NoiseSpawnFinder.findSpawnPosition`: the block x/z the spawn search starts from
    /// (0, 0 for settings without spawn targets).
    pub fn spawn_origin(&self) -> (i32, i32) {
        if self.spawn_target.is_empty() || self.own.is_some() {
            return (0, 0);
        }
        let mut ctx = Ctx::cached();
        let mut fitness = |x: i32, z: i32| -> i64 {
            let (qx, qz) = ((x >> 2) << 2, (z >> 2) << 2);
            let mut min = i64::MAX;
            for point in &self.spawn_target {
                let mut f = 0i64;
                for (sampler, param) in point {
                    let d = param.distance(biome::quantize(sampler.sample_value(&mut ctx, qx, 0, qz)));
                    f = f.wrapping_add(d.wrapping_mul(d));
                }
                min = min.min(f);
            }
            min.wrapping_mul(2048 * 2048).wrapping_add((x as i64) * (x as i64) + (z as i64) * (z as i64))
        };
        let mut best = ((0, 0), fitness(0, 0));
        for (max_radius, step) in [(2048.0f32, 512.0f32), (512.0, 32.0)] {
            let mut angle = 0.0f32;
            let mut radius = step;
            let origin = best.0;
            while radius <= max_radius {
                let x = origin.0 + ((angle as f64).sin() * radius as f64) as i32;
                let z = origin.1 + ((angle as f64).cos() * radius as f64) as i32;
                let f = fitness(x, z);
                if f < best.1 {
                    best = ((x, z), f);
                }
                angle += step / radius;
                if angle as f64 > std::f64::consts::PI * 2.0 {
                    angle = 0.0;
                    radius += step;
                }
            }
        }
        best.0
    }

    /// Noise biomes of a chunk, computed once and kept while neighbours may need them.
    pub fn noise_biomes(&self, cx: i32, cz: i32) -> Arc<NoiseBiomes> {
        if let Some(own) = &self.own {
            return own.biomes(self.seed, self.min_y, self.height, cx, cz);
        }
        if let Some(n) = self.noise_biomes.lock().unwrap().get((cx, cz)) {
            return n.clone();
        }
        let past = self.past();
        let n = past.as_ref().and_then(|p| p.noise_biomes(cx, cz)).unwrap_or_else(|| {
            let mut n = self.source.chunk_noise_biomes(&self.rs, cx, cz, self.min_y, self.height);
            if let Some(b) = past.as_ref().and_then(|p| Blender::of(&**p, cx, cz)) {
                b.blend_biomes(cx, cz, &mut n);
            }
            Arc::new(n)
        });
        let mut m = self.noise_biomes.lock().unwrap();
        if let Some(n) = m.get((cx, cz)) {
            return n.clone();
        }
        m.insert((cx, cz), n.clone());
        n
    }

    /// To be called every few seconds: noise biomes nobody has asked for in half a minute or more
    /// are forgotten.
    pub fn forget_idle(&self) {
        self.rs.forget_idle();
        let mut m = self.noise_biomes.lock().unwrap();
        m.rounds += 1;
        if m.rounds >= 6 {
            m.turn();
        }
    }

    /// Set once, for the generator of a world that may hold chunks of older versions.
    pub fn set_past(&self, past: std::sync::Weak<dyn Past>) {
        let _ = self.past.set(past);
    }

    pub fn past(&self) -> Option<Arc<dyn Past>> {
        self.past.get()?.upgrade()
    }

    /// Noise biomes of a chunk holding at least the quart layers `q0..q1` (surface chunks,
    /// which never look at the rest: `get` answers with the nearest layer held). Kept like
    /// [`Generator::noise_biomes`], and widened when a neighbour needs more layers.
    pub fn noise_biomes_within(&self, cx: i32, cz: i32, q0: i32, q1: i32) -> Arc<NoiseBiomes> {
        let (q0, q1) = (q0.max(self.min_y >> 2), q1.min((self.min_y + self.height) >> 2));
        let part = |from: i32, to: i32| self.source.chunk_noise_biomes(&self.rs, cx, cz, from << 2, (to - from) << 2);
        let held = self.noise_biomes.lock().unwrap().get((cx, cz)).cloned();
        let n = match held {
            Some(n) => {
                let (h0, h1) = n.layers();
                if h0 <= q0 && q1 <= h1 {
                    return n;
                }
                let below = (q0 < h0).then(|| part(q0, h0));
                let above = (h1 < q1).then(|| part(h1, q1));
                NoiseBiomes::joined(below, &n, above)
            }
            None => part(q0, q1),
        };
        let n = Arc::new(n);
        let mut m = self.noise_biomes.lock().unwrap();
        // Another thread may have widened it meanwhile: keep whichever holds both.
        if let Some(now) = m.get((cx, cz)) {
            let ((a0, a1), (b0, b1)) = (now.layers(), n.layers());
            if a0 <= b0 && b1 <= a1 {
                return now.clone();
            }
        }
        m.insert((cx, cz), n.clone());
        n
    }

    /// Replaces a chunk's cached noise biomes (tests: vanilla's answer for exact climate ties).
    #[cfg(test)]
    fn set_noise_biomes(&self, cx: i32, cz: i32, n: NoiseBiomes) {
        self.noise_biomes.lock().unwrap().insert((cx, cz), Arc::new(n));
    }

    /// Tests: takes vanilla's noise biomes for a chunk (a GenDump "noise" line's biomes)
    /// where they differ from Flint's only by an exact climate tie, which vanilla breaks by
    /// its worker thread's last result. Returns (ties taken, real differences).
    #[cfg(test)]
    pub fn adopt_tied_noise_biomes(&self, cx: i32, cz: i32, want: &[BiomeId]) -> (usize, usize) {
        let nb = self.noise_biomes(cx, cz);
        let mut fixed = (*nb).clone();
        let (mut ties, mut bad, mut i) = (0, 0, 0);
        for qy in (self.min_y >> 2)..((self.min_y + self.height) >> 2) {
            for qz in 0..4 {
                for qx in 0..4 {
                    let got = nb.get(qx, qy, qz);
                    if got != want[i] {
                        let q = (qx, qy - (self.min_y >> 2), qz);
                        if self.source.tied(&self.rs, cx, cz, self.min_y, self.height, q, got, want[i]) {
                            ties += 1;
                            fixed.biomes[NoiseBiomes::idx(q.0, q.1, q.2)] = want[i];
                        } else {
                            bad += 1;
                        }
                    }
                    i += 1;
                }
            }
        }
        if ties > 0 {
            self.set_noise_biomes(cx, cz, fixed);
        }
        (ties, bad)
    }

    /// The biome steps and the terrain step for one chunk.
    pub fn generate(&self, cx: i32, cz: i32) -> Proto {
        self.generate_shaped(cx, cz, None)
    }

    /// `generate` with the density structures add around themselves (`Beardifier`, see
    /// structure::beard), when any shape this chunk.
    pub fn generate_shaped(&self, cx: i32, cz: i32, beardifier: Option<&dyn sampler::FieldSampler>) -> Proto {
        self.generate_coarse(cx, cz, 1, beardifier)
    }

    /// `generate_shaped` with columns `step` blocks apart in a chunk as many times as wide (which `cx`
    /// and `cz` count in), to be looked at from far away: without caves dug through it and ore veins.
    pub fn generate_coarse(&self, cx: i32, cz: i32, step: i32, beardifier: Option<&dyn sampler::FieldSampler>) -> Proto {
        if let Some(own) = &self.own {
            return self.own_land(own, cx, cz, beardifier);
        }
        let mut p = Proto::new(cx, cz, self.min_y, self.height);
        if let (Some(grid), Source::Fixed(biome)) = (&self.debug, &self.source) {
            let b = *biome;
            p.biomes.fill(b);
            for x in 0..16 {
                for z in 0..16 {
                    for (y, s) in [(60, grid.barrier), (70, grid.at((cx << 4) + x, (cz << 4) + z))] {
                        let i = p.idx(x, y, z);
                        p.blocks.set(i, s);
                    }
                }
            }
            p.prime();
            p.collect_palette(|_| b);
            return p;
        }
        if let (Some(column), Source::Fixed(biome)) = (&self.flat_blocks, &self.source) {
            // `FlatLevelSource`: the layers (no density, so no beardifier), one biome.
            p.biomes.fill(*biome);
            for (y, &s) in column.iter().enumerate() {
                if s != AIR {
                    p.blocks.fill_layer(y, s);
                }
            }
            p.prime();
            let b = *biome;
            p.collect_palette(|_| b);
            return p;
        }
        p.step = step;
        if step > 1 {
            self.coarse_biomes(&mut p, None);
            if self.settings.height > 0 {
                self.build_terrain(&mut p, beardifier, None);
            }
            p.prime();
            let first: Vec<BiomeId> = (0..p.height as usize / 16).map(|s| p.biomes[s * 4096]).collect();
            p.collect_palette(|s| first[s]);
            return p;
        }
        p.biomes = self.block_biomes(cx, cz);
        if self.settings.height > 0 {
            let blender = self.past().and_then(|past| Blender::of(&*past, cx, cz));
            self.build_terrain(&mut p, beardifier, blender.as_ref());
        }
        p.prime();
        let nb = self.noise_biomes(cx, cz);
        let min_y = self.min_y;
        p.collect_palette(|i| nb.get(0, (min_y + 16 * i as i32) >> 2, 0));
        p
    }

    /// A chunk of the land a plugin makes.
    fn own_land(&self, own: &super::own::Own, cx: i32, cz: i32, beardifier: Option<&dyn sampler::FieldSampler>) -> Proto {
        use super::feature::level::has_block_entity;
        let made = own.chunk(self.seed, self.min_y, self.height, cx, cz);
        let land = made.land;
        let mut p = Proto::new(cx, cz, self.min_y, self.height);
        match &self.source {
            Source::Fixed(b) => p.biomes.fill(*b),
            _ => p.biomes = self.block_biomes(cx, cz),
        }
        let mut blocks = land.blocks;
        // What is in chests and the like: nothing, where the plugin says nothing.
        let mut states = land.states;
        if states.is_empty() {
            states = blocks.clone();
            states.sort_unstable();
            states.dedup();
        }
        states.retain(|b| has_block_entity(*b));
        super::own::find(&blocks, &states, has_block_entity, |i, _| {
            p.extra.block_entities.insert(i, None);
        });
        blocks.resize(self.height as usize * 256, AIR);
        if let Some(beard) = beardifier {
            self.level_ground(&mut blocks, beard, cx, cz, land.dressed.then(|| self.default_block()));
        }
        p.blocks = Layers::from_slice(&blocks);
        // (Its neighbours have the same noise of ores and caves along their edges.)
        let mut edges = (land.dressed || own.plan.caves).then(|| self.rs.rim.take([cx, cz]));
        if land.dressed {
            edges = self.dress(&mut p, &blocks, edges);
        }
        if own.plan.caves {
            edges = self.dig_caves(own, &mut p, &blocks, beardifier, edges);
        }
        if let Some(edges) = edges {
            self.rs.rim.leave(*edges);
        }
        p.prime();
        let min_y = self.min_y;
        p.collect_palette(|i| made.biomes.get(0, (min_y + 16 * i as i32) >> 2, 0));
        p.extra.missing = made.missing;
        for (i, data) in land.contents {
            if let Some(ty) = crate::data::block_entities::of_block(registry().block_of(p.blocks[i as usize]).name) {
                let mut data = data;
                data.insert("id", crate::nbt::Tag::String(crate::data::block_entities::full_id(ty)));
                p.extra.block_entities.insert(i, Some(data));
            }
        }
        p
    }

    /// Give the stone of a plugin's land the ground that belongs to its biomes, as the material
    /// rules do for the game's own: grass, sand or snow where it is open above, deepslate and
    /// bedrock far down. `blocks` is what the plugin made; its other blocks stay. `edges`: as in `dig_caves`.
    fn dress(&self, p: &mut Proto, blocks: &[u16], edges: Option<Box<super::edges::Edges>>) -> Option<Box<super::edges::Edges>> {
        let s = &self.settings;
        let base = ((s.min_y - self.min_y) * 256) as usize;
        let blocks = &blocks[base..base + (s.height * 256) as usize];
        let used = super::own_ground::used_layers(blocks);
        if used == 0 {
            return edges;
        }
        let top = used as i32 - 1;
        let vol = Volume::blocks(16, s.height, 16, p.cx << 4, s.min_y, p.cz << 4);
        let with_blocks = Volume::blocks(16, top + 1, 16, vol.min_x, vol.min_y, vol.min_z);
        let mut ctx = Ctx::cached();
        ctx.edges = edges;
        // (Only carved caves ask it anything, and those come later: `dig_caves`.)
        let mut aquifer = Aquifer::Disabled(self.picker);
        let mut st = State::new(&self.rules, &self.rs, &mut ctx, with_blocks);
        st.open_everywhere();
        st.see_biomes(&p.biomes);
        // The columns as the noise would have left them. A block that is neither stone nor a
        // fluid is nothing to the rules.
        let stone = self.default_block();
        let cell = |b: u16| match b {
            b if b == stone => SOLID,
            b if super::feature::level::liquid(b) => b,
            _ => AIR,
        };
        // Column by column, each from the lowest block up.
        let mut columns = vec![AIR; used * 256];
        let mut last = (AIR, cell(AIR));
        for (y, layer) in blocks.as_chunks::<256>().0[..used].iter().enumerate() {
            if *layer == [layer[0]; 256] {
                let is = cell(layer[0]);
                if is != AIR {
                    columns[y..].iter_mut().step_by(used).for_each(|to| *to = is);
                }
                continue;
            }
            for (&b, to) in layer.iter().zip(columns[y..].iter_mut().step_by(used)) {
                if b != last.0 {
                    last = (b, cell(b));
                }
                *to = last.1;
            }
        }
        let column_of = |x: i32, z: i32| &columns[(x + z * 16) as usize * used..][..used];
        let tops: [i32; 256] = std::array::from_fn(|i| column_of(i as i32 & 15, i as i32 >> 4).iter().rposition(|&b| b != AIR).map_or(-1, |y| y as i32));
        let top_of = |x: i32, z: i32| tops[(x + z * 16) as usize];
        let laid = Laid { below: st.lay(&mut ctx, &mut p.blocks, p.min_y, s.min_y + used as i32, stone), over: stone };
        let mut column = Column::default();
        for z in 0..16 {
            for x in 0..16 {
                let grad_x = top_of((x + 1).min(15), z) - top_of((x - 1).max(0), z);
                let grad_z = top_of(x, (z + 1).min(15)) - top_of(x, (z - 1).max(0));
                column.of(column_of(x, z));
                self.fill_column(p, &mut st, &mut ctx, &mut aquifer, &column, top_of(x, z), x, z, grad_x, grad_z, None, None, 0, laid);
            }
        }
        st.release(&mut ctx);
        ctx.edges.take()
    }

    /// `default_block`: what the ground is before the rules see it.
    pub(super) fn default_block(&self) -> u16 {
        let named = self.settings.json.get("default_block").and_then(|b| b.as_str().or_else(|| b.get("Name")?.as_str()));
        named.and_then(|b| registry().state(b, |_| None)).unwrap_or(crate::data::generated::STONE)
    }

    /// The biome of every block of a chunk.
    pub(super) fn block_biomes(&self, cx: i32, cz: i32) -> Biomes {
        Biomes::of_noise(cx, cz, self.min_y, self.height, self.seed, &|dx, dz| self.noise_biomes(cx + dx, cz + dz))
    }

    /// Which chunks start structures (computed on first use).
    pub fn structure_state(&self) -> &super::structure::State {
        self.structures.get_or_init(|| match self.flat {
            Some(_) => super::structure::State::for_flat(&self.source, self.seed, self.sets.as_deref()),
            None => {
                let mut state = super::structure::State::with_sets(&self.source, self.seed, self.sets.as_deref());
                // (Only worked out for packs that place something at the origin.)
                if state.asks_for_origin() {
                    let (x, z) = self.spawn_origin();
                    state.origin = (x >> 4, z >> 4);
                }
                state
            }
        })
    }

    /// The features step for the centre of a 3x3 of terrain chunks (index (dz + 1) * 3 + dx + 1).
    /// `structures`: the centre chunk's structure references (`structure::chunk_references`),
    /// or None when structures are off.
    pub fn decorate(&self, chunks: Vec<&mut Proto>, structures: Option<&[(usize, Vec<super::structure::Shared>)]>) {
        self.decorate_steps(chunks, structures, u32::MAX)
    }

    /// `decorate` for the generation steps whose bit is set in `steps` (see
    /// `Decorator::decorate_steps`).
    pub fn decorate_steps(&self, chunks: Vec<&mut Proto>, structures: Option<&[(usize, Vec<super::structure::Shared>)]>, steps: u32) {
        let bare = self.own.as_ref().is_some_and(|o| !o.plan.features);
        if self.debug.is_some() || bare && structures.is_none_or(|s| s.is_empty()) {
            return;
        }
        let (cx, cz) = (chunks[4].cx, chunks[4].cz);
        let mut region = self.region(chunks, cx, cz);
        let added = if bare { &[][..] } else { &self.added };
        self.decorator().decorate_steps(&mut region, structures.map(|r| (self, r)), steps, added);
        super::blend::border_ticks(&mut region.chunks);
    }

    /// A 3x3 of chunks round the one to be worked on.
    pub(super) fn region<'a>(&self, chunks: Vec<&'a mut Proto>, cx: i32, cz: i32) -> super::feature::level::Region<'a> {
        super::feature::level::Region {
            chunks,
            cx,
            cz,
            r: 1,
            min_y: self.min_y,
            height: self.height,
            sea_level: self.settings.sea_level,
            seed: self.seed,
            anchors: self.settings.anchors(),
            gen_depth: self.settings.own_height,
            random: self.region_random(cx, cz),
            frozen_wg: None,
            floors: Default::default(),
            log: None,
            shift: 0,
        }
    }

    /// `WorldGenRegion.getRandom` at the start of each step of a chunk's making.
    pub fn region_random(&self, cx: i32, cz: i32) -> super::rand::Random {
        self.rs.factory("minecraft:worldgen_region_random").at(cx * 16, 0, cz * 16)
    }

    /// Of all structure sets, only these (ids, or tags as `#namespace:path`).
    pub fn only_structures(&mut self, sets: &[String]) {
        self.sets = Some(super::structure::sets_named(sets));
    }

    /// The biome of a 4x4x4 cell, where it was not worked out for the whole chunk.
    pub fn biome_at(&self, ctx: &mut Ctx, qx: i32, qy: i32, qz: i32) -> BiomeId {
        match (&self.source, &self.own) {
            (Source::Named(_), Some(_)) => self.noise_biomes(qx >> 2, qz >> 2).get(qx, qy, qz),
            _ => self.source.noise_biome(&self.rs, ctx, qx, qy, qz),
        }
    }

    /// `NoiseBasedChunkGenerator.getBaseColumn` at a block column: the noise blocks (`AIR`,
    /// `SOLID` or a fluid) from the bottom of the noise up to the top non-air block, with the
    /// noise's bottom y. Structures place themselves with this before any terrain exists.
    pub fn base_column(&self, x: i32, z: i32) -> (i32, Vec<u16>) {
        if let Some(column) = &self.flat {
            return (self.min_y, column.clone());
        }
        if let Some(own) = &self.own {
            return (self.min_y, own.column(self, x, z));
        }
        let s = &self.settings;
        if s.height <= 0 {
            return (s.min_y, Vec::new());
        }
        let vol = Volume::blocks(1, s.height, 1, x, s.min_y, z);
        let mut ctx = Ctx::cached();
        let mut aquifer = Aquifer::new(&self.rs, &mut ctx, &vol, self.picker);
        let mut density = vec![0f32; vol.size()];
        self.rs.router[router::FINAL_DENSITY].sample_volume(&mut ctx, &mut density, &vol);
        let mut top = -1;
        for y in (0..vol.size_y).rev() {
            if aquifer.compute(&mut ctx, x, vol.block_y(y), z, density[vol.index(0, y, 0)] as f64) != AIR {
                top = y;
                break;
            }
        }
        let mut column = Vec::with_capacity((top + 1) as usize);
        for y in 0..=top {
            column.push(aquifer.compute(&mut ctx, x, vol.block_y(y), z, density[vol.index(0, y, 0)] as f64));
        }
        (s.min_y, column)
    }

    /// `ChunkGenerator.getFirstFreeHeight` for the worldgen heightmaps: WORLD_SURFACE_WG
    /// (`world_surface` true: above any noise block) or OCEAN_FLOOR_WG (above solid noise).
    pub fn first_free_height(&self, x: i32, z: i32, world_surface: bool) -> i32 {
        if let Some(own) = &self.own {
            return self.min_y + own.shape(self, x >> 4, z >> 4).map_or(0, |s| s.free_from(x, z, world_surface));
        }
        let (min_y, column) = self.base_column(x, z);
        if world_surface {
            return min_y + column.len() as i32;
        }
        match column.iter().rposition(|&b| b == SOLID) {
            Some(i) => min_y + i as i32 + 1,
            None => min_y,
        }
    }

    /// Both of `first_free_height`: on the water and on the ground below it. Remembered, for
    /// those who look at many columns.
    pub fn ground_heights(&self, x: i32, z: i32) -> (i32, i32) {
        const KEPT: usize = 1 << 16;
        if self.own.is_some() {
            return (self.first_free_height(x, z, true), self.first_free_height(x, z, false));
        }
        if let Some(&h) = self.heights.lock().unwrap().get(&(x, z)) {
            return h;
        }
        let h = self.look_down(x, z);
        let mut heights = self.heights.lock().unwrap();
        if heights.len() >= KEPT {
            heights.clear();
        }
        heights.insert((x, z), h);
        h
    }

    /// `ground_heights` without looking at anything below the ground.
    fn look_down(&self, x: i32, z: i32) -> (i32, i32) {
        const SLAB: i32 = 32;
        let s = &self.settings;
        if self.flat.is_some() || s.height <= 0 {
            return (self.first_free_height(x, z, true), self.first_free_height(x, z, false));
        }
        let vol = Volume::blocks(1, s.height, 1, x, s.min_y, z);
        let mut ctx = Ctx::cached();
        let mut aquifer = Aquifer::new(&self.rs, &mut ctx, &vol, self.picker);
        let density = &self.rs.router[router::FINAL_DENSITY];
        let sky = super::bound::layers_below_sky(density, &mut ctx, &vol).max(aquifer.air_from() - s.min_y).clamp(1, s.height);
        let mut water = None;
        let mut top = sky;
        while top > 0 {
            let from = (top - 1) / SLAB * SLAB;
            let slab = Volume::blocks(1, top - from, 1, x, s.min_y + from, z);
            let mut d = vec![0f32; slab.size()];
            density.sample_volume(&mut ctx, &mut d, &slab);
            for y in (0..slab.size_y).rev() {
                let b = aquifer.compute(&mut ctx, x, slab.block_y(y), z, d[slab.index(0, y, 0)] as f64);
                if b != AIR {
                    let above = slab.block_y(y) + 1;
                    let water = *water.get_or_insert(above);
                    if b == SOLID {
                        return (water, above);
                    }
                }
            }
            top = from;
        }
        (water.unwrap_or(s.min_y), s.min_y)
    }

    fn build_terrain(&self, p: &mut Proto, beardifier: Option<&dyn sampler::FieldSampler>, blender: Option<&Blender>) {
        let s = &self.settings;
        let rs = &self.rs;
        let (cx, cz) = (p.cx, p.cz);
        let step = p.step;
        let vol = Volume::stepped(16, s.height, 16, p.block_x(0), s.min_y, p.block_z(0), step, 1, step);
        let mut ctx = Ctx::cached();
        ctx.beardifier = beardifier;
        ctx.blender = blender;
        // NoiseChunk: aquifer first, then the density volume and each column's top.
        let mut aquifer = if step > 1 { Aquifer::Disabled(self.picker) } else { Aquifer::new(rs, &mut ctx, &vol, self.picker) };
        if step == 1 && blender.is_none() {
            ctx.edges = Some(rs.rim.take([cx, cz]));
        }
        // Everything above the ground and the water is air, whatever the noise there.
        let ground = super::bound::layers_below_sky(&rs.router[router::FINAL_DENSITY], &mut ctx, &vol);
        let sampled = ground.max(aquifer.air_from() - s.min_y).clamp(1, s.height);
        let mut density = Density::new(&rs.router[router::FINAL_DENSITY], &mut ctx, &vol, sampled);
        let sampled = density.layers();
        let what_is = |aquifer: &mut Aquifer, ctx: &mut Ctx, density: &mut Density, at: usize, x: i32, y: i32, z: i32| {
            let d = density.at(at);
            if d > 0.0 {
                return SOLID;
            }
            match aquifer.compute_or_ask(ctx, x, y, z, d as f64) {
                ASK => {
                    let d = density.ask(ctx, at);
                    aquifer.compute(ctx, x, y, z, d as f64)
                }
                b => b,
            }
        };
        let sy = vol.size_y;
        // From here up what is not solid is air, without asking the aquifer.
        let air = (aquifer.air_from() - s.min_y).max(0);
        let mut max_ys = [0i32; 256];
        for z in 0..16 {
            for x in 0..16 {
                let (bx, bz) = (vol.block_x(x), vol.block_z(z));
                let from = density.column(x, z);
                // The highest solid block, and whether there is water above it.
                let rock = highest_solid(density.run(from, from + sampled as usize - 1)).map_or(-1, |y| y as i32);
                let mut y = (sampled - 1).min(air - 1);
                while y > rock {
                    y = match aquifer.alike(&mut ctx, bx, vol.block_y(y), bz, vol.block_y(rock + 1)) {
                        Some((AIR, last)) => last - vol.min_y - 1,
                        Some(_) => break,
                        None if what_is(&mut aquifer, &mut ctx, &mut density, from + y as usize, bx, vol.block_y(y), bz) != AIR => break,
                        None => y - 1,
                    };
                }
                max_ys[(x + z * 16) as usize] = y.max(rock);
            }
        }
        // The ground that structures want otherwise.
        let noise_tops = max_ys;
        let mut changes = [None; 256];
        if let Some(even) = beardifier.and_then(|b| b.even_ground()) {
            for (i, top) in max_ys.iter_mut().enumerate() {
                let (x, z) = (i as i32 & 15, i as i32 >> 4);
                let (bx, bz) = (vol.block_x(x), vol.block_z(z));
                let from = density.column(x, z);
                let solid = |y: &i32| what_is(&mut aquifer, &mut ctx, &mut density, from + *y as usize, bx, vol.block_y(*y), bz) == SOLID;
                let water = *top + 1;
                let Some(ground) = (0..water).rev().find(solid).map(|y| y + 1) else { continue };
                changes[i] = even.change(bx, bz, ground, water, s.sea_level - s.min_y, s.min_y).filter(|c| c.becomes < sy);
                if let Some(c) = changes[i] {
                    *top = if water > ground { *top } else { 0 }.max(c.becomes - 1);
                }
            }
        }
        let max_y_of = |x: i32, z: i32| max_ys[(x + z * 16) as usize];
        // Carvers.
        let mask = match blender {
            _ if step > 1 => None,
            None => self.carving_mask(&mut ctx, cx, cz),
            // (Its caves are the usual ones, as far as old land lets them through.)
            Some(b) => self.carving_mask(&mut Ctx::cached(), cx, cz).and_then(|mut m| {
                if let Some(open) = b.caves() {
                    m.retain(open);
                }
                (!m.is_empty()).then_some(m)
            }),
        };
        // ChunkTerrainBuilder: compiling the rules prefills the ore vein densities.
        let top = *max_ys.iter().max().unwrap();
        let with_blocks = Volume { size_y: (vol.block_y(top) - vol.min_y + 1).max(1), ..vol };
        let mut st = if step > 1 { State::without_veins(&self.rules, rs, with_blocks) } else { State::new(&self.rules, rs, &mut ctx, with_blocks) };
        if let Some(edges) = ctx.edges.take() {
            rs.rim.leave(*edges);
        }
        st.see_biomes(&p.biomes);
        // Most of the ground is laid down for all columns at once.
        let to = s.min_y + max_ys.iter().min().unwrap() + 1;
        let laid = Laid { below: if step == 1 { st.lay(&mut ctx, &mut p.blocks, p.min_y, to, AIR) } else { i32::MIN }, over: AIR };
        let eroded = registry().biome("eroded_badlands");
        let frozen = registry().biome("frozen_ocean");
        let deep_frozen = registry().biome("deep_frozen_ocean");
        let uncarvable = crate::data::items::tags().block("uncarvable");
        let mut column = Column::default();
        let mut plain = Vec::new();
        for x in 0..16 {
            let bx = vol.block_x(x);
            for z in 0..16 {
                let bz = vol.block_z(z);
                // prepareColumn
                let max_y = max_y_of(x, z);
                column.clear();
                let mut top_index = max_y;
                let grad_x = (max_y_of((x + 1).min(15), z) - max_y_of((x - 1).max(0), z)) / step;
                let grad_z = (max_y_of(x, (z + 1).min(15)) - max_y_of(x, (z - 1).max(0))) / step;
                let from = density.column(x, z);
                let to = noise_tops[(x + z * 16) as usize] + 1;
                let mut y = 0;
                while y < to {
                    // Most of it is rock.
                    let rock = stretch(density.run(from + y as usize, from + to as usize - 1), true) as i32;
                    y += rock;
                    column.up_to(y, SOLID, false);
                    if y == to {
                        break;
                    }
                    let open = y + stretch(density.run(from + y as usize, from + to as usize - 1), false) as i32;
                    while y < open {
                        if let Some((b, last)) = aquifer.alike(&mut ctx, bx, vol.block_y(y), bz, vol.block_y(open - 1)) {
                            y = last - vol.min_y + 1;
                            column.up_to(y, b, false);
                            continue;
                        }
                        let b = what_is(&mut aquifer, &mut ctx, &mut density, from + y as usize, bx, vol.block_y(y), bz);
                        y += 1;
                        column.up_to(y, b, b != AIR && b != SOLID && aquifer.should_schedule_fluid_update());
                    }
                }
                let change: Option<super::structure::even::Change> = changes[(x + z * 16) as usize];
                if let Some(c) = change {
                    let (was, becomes) = (c.was as usize, c.becomes as usize);
                    plain.resize(sy as usize, AIR);
                    column.change(&mut plain, |column| {
                        if c.bridge {
                            column[becomes - 1] = SOLID;
                        } else if becomes > was {
                            column[was..becomes].fill(SOLID);
                        } else {
                            column[becomes..was].fill(AIR);
                        }
                        if c.firm {
                            column[becomes.saturating_sub(4)..becomes].fill(SOLID);
                        }
                    });
                }
                st.dug_to(change.filter(|c| c.becomes < c.was).map_or(i32::MAX, |c| s.min_y + c.becomes - 8));
                let mask = mask.as_ref().filter(|_| !change.is_some_and(|c| c.firm || c.bridge));
                let initial_height = s.min_y + top_index + 1;
                let surface_biome = p.biome(x, initial_height, z);
                if Some(surface_biome) == eroded {
                    plain.resize(sy as usize, AIR);
                    column.change(&mut plain, |column| self.rules.ext.eroded_badlands(column, &mut top_index, s.min_y, bx, bz));
                }
                self.fill_column(p, &mut st, &mut ctx, &mut aquifer, &column, top_index, x, z, grad_x, grad_z, mask, uncarvable, 0, laid);
                if Some(surface_biome) == frozen || Some(surface_biome) == deep_frozen {
                    let min_surface = st.min_surface_level(&mut ctx);
                    let carved = |y: i32| mask.is_some_and(|m| m.is_carved(x, y, z));
                    let (min_y, max_y) = (p.min_y, p.min_y + p.height - 1);
                    let cell = std::cell::RefCell::new(&mut *p);
                    self.rules.ext.frozen_ocean(
                        min_surface,
                        surface_biome,
                        bx,
                        bz,
                        initial_height,
                        &mut |y| cell.borrow().get(x, y, z),
                        &mut |y, b| {
                            if y >= min_y && y <= max_y && !carved(y) {
                                let mut p = cell.borrow_mut();
                                let i = p.idx(x, y, z);
                                p.blocks.set(i, b);
                            }
                        },
                    );
                }
            }
        }
        density.release(&mut ctx);
        st.release(&mut ctx);
    }

    /// The biome at the corner of a chunk, for its carvers.
    fn carver_biome(&self, ctx: &mut Ctx, sx: i32, sz: i32) -> BiomeId {
        if let Some(own) = &self.own {
            // (So many chunks would have to be made for it that all of its land has the same ones.)
            let has = |b: &&BiomeId| !biome::data()[**b as usize].carvers.is_empty();
            return own.plan.biomes.iter().find(has).copied().unwrap_or(own.plan.biomes[0]);
        }
        // Near the grids of the chunk being made the answer can hang on them.
        let own = ctx.grid_near(sx << 4, sz << 4, 16);
        if let Some(b) = self.carver_biomes.get(sx, sz).filter(|_| !own) {
            return b;
        }
        let b = self.source.noise_biome(&self.rs, ctx, (sx << 4) >> 2, 0, (sz << 4) >> 2);
        if !own {
            self.carver_biomes.set(sx, sz, b);
        }
        b
    }

    pub(super) fn carving_mask(&self, ctx: &mut Ctx, cx: i32, cz: i32) -> Option<Mask> {
        let a = self.settings.anchors();
        let min_y = a.min_y.max(self.min_y) + 1;
        let max_y = (a.min_y + a.height - 1).min(self.min_y + self.height - 1) - 7;
        let mut mask = Mask::new(min_y, max_y);
        let data = biome::data();
        let mut parts = Vec::new();
        for sx in cx - 8..=cx + 8 {
            let biomes: [BiomeId; 17] = std::array::from_fn(|i| self.carver_biome(ctx, sx, cz - 8 + i as i32));
            let keys: [u64; 17] = std::array::from_fn(|i| CarverBiomes::key(sx, cz - 8 + i as i32) | biomes[i] as u64);
            let make = |i: usize| {
                let mut parts = Vec::new();
                let mut random = Random::legacy(0);
                for (index, id) in data[biomes[i] as usize].carvers.iter().enumerate() {
                    let Some(carver) = Carver::get(id) else { continue };
                    let sz = cz - 8 + i as i32;
                    random.set_large_feature_seed(self.seed.wrapping_add(index as i64), sx, sz);
                    if carver.is_start_chunk(&mut random) {
                        carver.parts(&a, &mut random, sx, sz, &mut parts);
                    }
                }
                parts
            };
            self.carver_starts.find([cx, cz], [sx, cz - 8], &keys, make, &mut parts);
        }
        for part in &parts {
            part.carve(&a, cx, cz, &mut mask);
        }
        if mask.is_empty() { None } else { Some(mask) }
    }

    /// `bottom`: the lowest column index the material rules run for (0 = the whole column). `laid`: where the
    /// chunk has the rock of `State::lay` already.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fill_column(
        &self,
        p: &mut Proto,
        st: &mut State,
        ctx: &mut Ctx,
        aquifer: &mut Aquifer,
        column: &Column,
        top_index: i32,
        x: i32,
        z: i32,
        grad_x: i32,
        grad_z: i32,
        mask: Option<&Mask>,
        uncarvable: Option<&crate::data::items::Bits>,
        bottom: i32,
        laid: Laid,
    ) {
        let min_y = self.settings.min_y;
        let (bx, bz) = (p.block_x(x), p.block_z(z));
        st.update_xz(bx, bz, grad_x, grad_z);
        let mut solid_above = 0;
        let mut fluid_height = i32::MIN;
        let mut carved_top = false;
        let dirt = crate::data::generated::DIRT;
        let (pmin, ph) = (p.min_y, p.height);
        // The column's biomes are read straight from the proto while its blocks are written.
        let Proto { blocks, biomes: all_biomes, post, .. } = p;
        let all_biomes: &Biomes = all_biomes;
        let idx = |x: i32, y: i32, z: i32| (((y - pmin) * 16 + z) * 16 + x) as usize;
        let biomes = |_bx: i32, by: i32, _bz: i32| all_biomes[idx(x, by.clamp(pmin, pmin + ph - 1), z)];
        let all_carved = |low: i32, high: i32| mask.is_some_and(|m| m.carved_down(x, low, high, z) == low);
        let can_carve = |b: u16| !uncarvable.is_some_and(|t| t.contains(registry().block_index(b)));
        let fluid = |b: u16| registry().info(b).has(crate::data::blocks::flag::HAS_FLUID);
        // (What the rules say nothing of stays as it was, unless rock was laid down there.)
        let none = |low: i32| (low < laid.below).then_some(laid.over);
        // Where the next stretch of solid ground is tried as a whole.
        let mut try_from = i32::MAX;
        // The next block down the column that a cave takes, or one below the chunk.
        let mut next_carved = i32::MAX;
        let runs = column.runs();
        for (i, run) in runs.iter().enumerate().rev() {
            let from = if i == 0 { 0 } else { runs[i - 1].to };
            let mut y = (run.to - 1).min(top_index);
            if y < from {
                continue;
            }
            if y < bottom {
                break;
            }
            let low = from.max(bottom);
            if run.block != SOLID {
                let (low, high) = (min_y + low, min_y + y);
                carved_top = carved_top && all_carved(low, high);
                if run.block == AIR {
                    solid_above = 0;
                    fluid_height = i32::MIN;
                    let high = high.min(laid.below.saturating_sub(1));
                    if laid.over == AIR && high >= low {
                        blocks.set_up(idx(x, low, z), (high - low + 1) as usize, AIR);
                    }
                    continue;
                }
                if fluid_height == i32::MIN {
                    fluid_height = high + 1;
                }
                blocks.set_up(idx(x, low, z), (high - low + 1) as usize, run.block);
                if run.flows {
                    post.extend((low..=high).rev().map(|y| idx(x, y, z) as u32));
                }
                continue;
            }
            // (Rock that goes on below the column has no end.)
            let ceiling = if from == 0 { WAY_BELOW_MIN_Y } else { from };
            while y >= low {
                let by = min_y + y;
                solid_above += 1;
                let solid_below = y - ceiling + 1;
                // Down to where the ground ends, or what a cave takes of it, or leaves.
                if next_carved > by {
                    next_carved = mask.and_then(|m| m.highest_carved(x, pmin, by, z)).unwrap_or(pmin - 1);
                }
                let carved = next_carved == by;
                let low = match mask {
                    Some(m) if carved => m.carved_down(x, min_y + low, by, z),
                    _ => (min_y + low).max(next_carved + 1),
                };
                let mut stretch = Stretch { low, high: by, stone_above: solid_above, stone_below: solid_below, water_height: fluid_height, biome: 0 };
                let mut inside = None;
                match st.inside(ctx, &stretch, all_biomes, pmin) {
                    None => {}
                    Some(found) if carved => {
                        // All that a cave takes of one kind of rock and fills with one thing.
                        let (low, block) = match found {
                            Inside::Is(low, block) => (low, block),
                            Inside::Laid(low) => {
                                let same = (low..by).rev().take_while(|&y| can_carve(blocks[idx(x, y, z)])).count() as i32;
                                (by - same, Some(blocks[idx(x, by, z)]))
                            }
                        };
                        if block.is_none_or(can_carve)
                            && let Some((b, low)) = aquifer.alike(ctx, bx, by, bz, low)
                        {
                            let to = if b == AIR { by.min(laid.below.saturating_sub(1)) } else { by };
                            if to >= low {
                                blocks.set_up(idx(x, low, z), (to - low + 1) as usize, b);
                            }
                            carved_top |= solid_above == 1;
                            solid_above += by - low;
                            y -= by - low + 1;
                            continue;
                        }
                        inside = Some(block);
                    }
                    Some(Inside::Laid(low)) => {
                        let first = if carved_top { Some(blocks[idx(x, by, z)]) } else { None };
                        if first != Some(dirt) {
                            carved_top = false;
                            solid_above += by - low;
                            y -= by - low + 1;
                            continue;
                        }
                        inside = Some(first);
                    }
                    Some(Inside::Is(low, block)) => {
                        if !(carved_top && block == Some(dirt)) {
                            if let Some(b) = block.or(none(low)) {
                                if fluid(b) {
                                    post.extend((low..=by).rev().map(|y| idx(x, y, z) as u32));
                                }
                                blocks.set_up(idx(x, low, z), (by - low + 1) as usize, b);
                            }
                            carved_top = false;
                            solid_above += by - low;
                            y -= by - low + 1;
                            continue;
                        }
                        inside = Some(block);
                    }
                }
                if solid_above == 1 {
                    // (The surface's own block comes first.)
                    try_from = y - 1;
                } else if y <= try_from && !carved && !carved_top {
                    let (biome, low) = st.biome_run(by, low, all_biomes, pmin);
                    if low < by {
                        (stretch.low, stretch.biome) = (low, biome);
                        if let Ok(found) = st.over(ctx, &mut stretch) {
                            let low = stretch.low;
                            // (From the top down, as one by one.)
                            let places = (0..=by - low).map(|d| idx(x, by - d, z));
                            match found {
                                Found::One(b) => {
                                    if let Some(b) = b.or(none(low)) {
                                        if fluid(b) {
                                            post.extend(places.clone().map(|i| i as u32));
                                        }
                                        blocks.set_up(idx(x, low, z), (by - low + 1) as usize, b);
                                    }
                                }
                                Found::Each(all) => {
                                    for (i, b) in places.zip(all.iter().rev()).filter_map(|(i, b)| Some((i, b.or(none(low))?))) {
                                        blocks.set(i, b);
                                        if fluid(b) {
                                            post.push(i as u32);
                                        }
                                    }
                                }
                            }
                            solid_above += by - low;
                            y -= by - low + 1;
                            continue;
                        }
                        try_from = y - 6;
                    }
                }
                let mut block = match inside {
                    Some(block) => block,
                    None => {
                        st.update_y(solid_above, solid_below, fluid_height, by);
                        st.apply(ctx, &biomes)
                    }
                };
                if carved && block.is_none_or(can_carve) {
                    let a = aquifer.compute(ctx, bx, by, bz, 0.0);
                    if a == AIR {
                        if by < laid.below {
                            blocks.set(idx(x, by, z), AIR);
                        }
                        carved_top |= solid_above == 1;
                        y -= 1;
                        continue;
                    }
                    if a != SOLID {
                        carved_top |= solid_above == 1;
                        let i = idx(x, by, z);
                        blocks.set(i, a);
                        if aquifer.should_schedule_fluid_update() {
                            post.push(i as u32);
                        }
                        y -= 1;
                        continue;
                    }
                }
                if carved_top {
                    if block == Some(dirt) {
                        st.update_y(1, solid_below, fluid_height, by);
                        block = st.apply(ctx, &biomes);
                    }
                    carved_top = false;
                }
                if let Some(b) = block.or(none(by)) {
                    let i = idx(x, by, z);
                    blocks.set(i, b);
                    if fluid(b) {
                        post.push(i as u32);
                    }
                }
                y -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::material;
    use super::*;
    use serde_json::{Value, json};
    use std::collections::HashMap;

    fn overworld(seed: i64) -> Generator {
        Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384).unwrap()
    }

    #[test]
    fn stretches_of_densities() {
        let mut r = fastrand::Rng::with_seed(4);
        for _ in 0..20_000 {
            let odds = [1, 8, 60][r.usize(..3)];
            let mut d = r.f32() - 0.5;
            let all: Vec<f32> = (0..r.usize(..90))
                .map(|_| {
                    if r.u32(..odds) == 0 {
                        d = [r.f32() - 0.5, 0.0, f32::NAN][r.usize(..3)];
                    }
                    d
                })
                .collect();
            let count = |solid: bool| all.iter().take_while(|&&d| (d > 0.0) == solid).count();
            assert_eq!([stretch(&all, true), stretch(&all, false)], [count(true), count(false)], "{all:?}");
            assert_eq!(highest_solid(&all), all.iter().rposition(|&d| d > 0.0), "{all:?}");
        }
    }

    /// What is told of water and air by whole stretches is what each of their blocks is, whatever its density.
    #[test]
    fn stretches_of_water_and_air_are_the_same_as_one_by_one() {
        let mut settings = crate::data::items::datapack_json("worldgen/noise_settings/overworld").unwrap();
        let mut told = [0; 3];
        for (sea, fluid) in [(63, "water"), (-20, "water"), (-58, "water"), (100, "water"), (40, "lava")] {
            settings["sea_level"] = json!(sea);
            settings["default_fluid"] = json!(format!("minecraft:{fluid}"));
            let g = Generator::with_settings(&settings, Source::MultiNoise(biome::preset("overworld").unwrap()), 5, -64, 384).unwrap();
            for (cx, cz) in [(0, 0), (40, 40), (-310, 77), (900, -1204)] {
                let vol = Volume::blocks(16, 384, 16, cx * 16, -64, cz * 16);
                let (mut ctx, mut ctx2) = (Ctx::cached(), Ctx::cached());
                let mut aquifer = Aquifer::new(&g.rs, &mut ctx, &vol, g.picker);
                let mut single = Aquifer::new(&g.rs, &mut ctx2, &vol, g.picker);
                for (x, z) in (0..256).step_by(7).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16)) {
                    for up in [true, false] {
                        let end = if up { 319 } else { -64 };
                        let mut y = if up { -64 } else { 319 };
                        while y != end {
                            let to = aquifer.alike(&mut ctx, x, y, z, end);
                            told[to.is_some() as usize] += 1;
                            let last = to.map_or(y, |t| t.1);
                            assert!(if up { (y..=end).contains(&last) } else { (end..=y).contains(&last) });
                            for (y, d) in (y.min(last)..=y.max(last)).flat_map(|y| [0.0, -0.03, -0.4, -9.0].map(|d| (y, d))) {
                                let is = single.compute(&mut ctx2, x, y, z, d);
                                assert_eq!(aquifer.compute(&mut ctx, x, y, z, d), is);
                                if let Some((b, _)) = to {
                                    assert!(b == is && !single.should_schedule_fluid_update(), "{b} is {is} at {x} {y} {z}, {d}, sea level {sea}");
                                    told[2] += 1;
                                }
                            }
                            y = if last == end { end } else { last + if up { 1 } else { -1 } };
                        }
                    }
                }
            }
        }
        // (Most of it is told in stretches.)
        assert!(told[0] > 1000 && told[2] > 20 * 4 * told[0], "{told:?}");
    }

    /// Whole stretches of a column and the rules left in a biome give the blocks that vanilla's way
    /// does, one by one through all the rules: with vanilla's own, and with rules of each kind.
    #[test]
    fn stretches_are_the_same_as_one_by_one() {
        let noise = |name: &str, is_3d: bool, min: f64, max: f64| json!({"type": "noise_threshold", "noise": name, "is_3d": is_3d, "min_threshold": min, "max_threshold": max});
        let block = |name: &str| json!({"type": "block", "result_state": name});
        let when = |c: Value, then: Value| json!({"type": "condition", "if_true": c, "then_run": then});
        let not = |c: Value| json!({"type": "not", "invert": c});
        let all = |of: Vec<Value>| json!({"type": "sequence", "sequence": of});
        let depth = |ceiling: bool, offset: i32, secondary: i32| {
            json!({"type": "stone_depth", "offset": offset, "add_surface_depth": secondary > 0, "secondary_depth_range": secondary,
                "surface_type": if ceiling { "ceiling" } else { "floor" }})
        };
        let above = |y: i32, stone: bool| json!({"type": "y_above", "anchor": {"absolute": y}, "surface_depth_multiplier": 1, "add_stone_depth": stone});
        let water = |offset: i32, stone: bool| json!({"type": "water", "offset": offset, "surface_depth_multiplier": -1, "add_stone_depth": stone});
        let gradient = |low: i32, high: i32| json!({"type": "vertical_gradient", "random_name": "test", "true_at_and_below": {"absolute": low}, "false_at_and_above": {"absolute": high}});
        let made_up = all(vec![
            when(gradient(-60, -40), all(vec![when(noise("ice", true, 0.0, 0.3), block("ice")), when(noise("ice", true, 0.4, 9.0), block("blue_ice")), when(not(noise("gravel", true, -0.1, 9.0)), block("gravel"))])),
            when(depth(true, 1, 4), all(vec![when(json!({"type": "steep"}), block("tuff")), when(water(-3, true), block("calcite"))])),
            when(depth(false, 0, 0), when(json!({"type": "temperature"}), block("snow_block"))),
            when(depth(false, 2, 6), all(vec![when(water(0, false), block("water")), when(noise("surface", false, -0.2, 0.2), block("sand"))])),
            when(json!({"type": "biome", "biome_is": ["minecraft:forest", "minecraft:ocean", "minecraft:river"]}), all(vec![
                when(not(json!({"type": "temperature"})), when(noise("ice", true, 0.1, 9.0), block("mud"))),
                when(above(20, true), when(noise("patch", true, 0.05, 9.0), json!({"type": "bandlands"}))),
                when(not(above(-10, false)), block("deepslate")),
            ])),
            when(not(not(noise("patch", true, -0.1, 0.1))), all(vec![when(json!({"type": "above_preliminary_surface"}), block("clay")), when(gradient(-30, 90), block("andesite")), block("water")])),
            when(json!({"type": "hole"}), block("glass")),
            when(not(json!({"type": "biome", "biome_is": "minecraft:plains"})), json!({"type": "bandlands"})),
        ]);
        let mut worlds = vec![("overworld", None), ("nether", None), ("overworld", Some(made_up.clone())), ("nether", Some(made_up))];
        // Rules put together by chance, mostly about the inside of the rock: how high, below the surface or
        // not, one biome or another, with the game's ore veins now and then.
        let mut r = fastrand::Rng::with_seed(9);
        for i in 0..16 {
            let mut some = Vec::new();
            for _ in 0..r.usize(2..9) {
                let mut rule = match r.u32(..8) {
                    0 => json!(["minecraft:overworld/copper_ore_vein", "minecraft:overworld/iron_ore_vein"][r.usize(..2)]),
                    1 => block(["water", "lava", "dirt", "air"][r.usize(..4)]),
                    _ => block(["stone", "deepslate", "tuff", "sand", "bedrock"][r.usize(..5)]),
                };
                for _ in 0..r.u32(1..4) {
                    let y = r.i32(-64..90);
                    let mut c = match r.u32(..9) {
                        0 | 1 => gradient(y, y + r.i32(1..20)),
                        2 => json!({"type": "y_above", "anchor": {"absolute": y}, "surface_depth_multiplier": 0, "add_stone_depth": false}),
                        3 | 4 => json!({"type": "above_preliminary_surface"}),
                        5 => json!({"type": "biome", "biome_is": ["minecraft:forest", "minecraft:ocean", "minecraft:nether_wastes", "minecraft:lush_caves"]}),
                        6 => depth(r.bool(), r.i32(-2..8), r.i32(0..2) * 9),
                        7 => water(r.i32(-3..3), r.bool()),
                        _ => noise("patch", r.bool(), -0.1, 0.3),
                    };
                    if r.bool() {
                        c = not(c);
                    }
                    rule = when(c, rule);
                }
                some.push(rule);
            }
            // (Now and then nothing at all is said of some rock.)
            if r.u32(..4) > 0 {
                some.push(block("stone"));
            }
            worlds.push((["overworld", "overworld", "nether"][i % 3], Some(all(some))));
        }
        for (dimension, rules) in worlds {
            let mut settings = crate::data::items::datapack_json(&format!("worldgen/noise_settings/{dimension}")).unwrap();
            if let Some(rules) = rules {
                settings["material_rule"] = rules;
            }
            let (min_y, height) = if dimension == "nether" { (0, 256) } else { (-64, 384) };
            let g = Generator::with_settings(&settings, Source::MultiNoise(biome::preset(dimension).unwrap()), 77, min_y, height).unwrap();
            for (cx, cz) in [(0, 0), (120, -45), (-300, 310), (41, 900)] {
                let whole = g.generate(cx, cz);
                material::one_by_one(true);
                let single = g.generate(cx, cz);
                material::one_by_one(false);
                assert!(whole.post == single.post, "{dimension} {cx} {cz}: fluids");
                for i in 0..(whole.height * 256) as usize {
                    assert_eq!(whole.blocks[i], single.blocks[i], "{dimension} {cx} {cz}: {} {} {}", i & 15, whole.min_y + (i >> 8) as i32, i >> 4 & 15);
                }
            }
        }
    }

    /// Heights "below the top" count from the higher bottom and the lesser height, which may be
    /// above all noise (`VerticalAnchor.Context.from`): caves in a low world keep their roof open.
    #[test]
    fn heights_count_from_what_dimension_and_noise_have() {
        let plains = registry().biome("plains").unwrap();
        let of = |preset: &str, min_y: i32, height: i32| {
            let s = Generator::new(preset, Source::Fixed(plains), 1, min_y, height).unwrap().settings;
            let a = s.anchors();
            ((s.min_y, s.height), (a.min_y, a.height), (s.own_min_y, s.own_height))
        };
        assert_eq!(of("overworld", -64, 384), ((-64, 384), (-64, 384), (-64, 384)));
        assert_eq!(of("nether", 0, 256), ((0, 128), (0, 128), (0, 128)));
        assert_eq!(of("caves", 32, 128), ((32, 96), (32, 128), (-64, 192)));
        assert_eq!(of("nether", 64, 320), ((64, 64), (64, 128), (0, 128)));
    }

    /// A pack's density may come to no number at all (the root of less than 0): there is no ground there, but water up to the sea.
    #[test]
    fn a_density_that_is_no_number() {
        let root = json!({"type": "sqrt", "input": {"type": "noise", "noise": "surface", "xz_scale": 4, "y_scale": 0}});
        let slope = json!({"type": "gradient", "axis": "y", "from_coordinate": -64, "to_coordinate": 100, "from_value": 0.8, "to_value": -0.8});
        let cell = json!({"mode": "interpolate_linear", "cell_size": 4});
        let land = json!({"type": "add", "left": root, "right": slope});
        let mixed = |v: &Value| json!({"type": "upscale", "input": v, "x": cell, "y": cell, "z": cell});
        // (Whoever only knows that this is 0.5 to 1 thinks that it is ground.)
        let clamped = json!({"type": "clamp", "input": mixed(&root), "min": 0.5, "max": 1});
        // (Above 0 from x = 57 on, so the cells from 60 on have only numbers at their corners.)
        let east = json!({"type": "gradient", "axis": "x", "from_coordinate": 48, "to_coordinate": 64, "from_value": -1.1, "to_value": 0.9});
        let (mut vein, mut none) = (0, 0);
        for density in [mixed(&land), clamped, land.clone()] {
            let mut settings = crate::data::items::datapack_json("worldgen/noise_settings/overworld").unwrap();
            settings["noise_router"]["final_density"] = density;
            // An ore vein is wherever its density is not 0 or less.
            settings["material_rule"] = json!({"type": "ore_vein", "ore_block": "gold_ore", "raw_ore_block": "gold_ore", "filler_block": "dirt", "raw_ore_chance": 0,
                "density": {"type": "clamp", "input": mixed(&json!({"type": "log", "input": east})), "min": -1, "max": -0.5}, "richness": 0, "filler_gap": 0});
            let g = Generator::with_settings(&settings, Source::MultiNoise(biome::preset("overworld").unwrap()), 77, -64, 384).unwrap();
            let p = g.generate(3, 5);
            let column = |x: i32, z: i32| (0..p.height).map(|y| p.blocks[(y << 8 | z << 4 | x) as usize]).collect::<Vec<_>>();
            let (mut deep, mut dry) = (0, 0);
            // (A column by itself that stands on the corners of cells asks for nothing beside it, in vanilla too, and may be a number
            // where the chunk has none.)
            for (x, z) in (0..256).map(|i| (i & 15, i >> 4)).filter(|(x, z)| x & 3 != 0 && z & 3 != 0) {
                let c = column(x, z);
                c.iter().for_each(|&b| assert!(registry().info(b).emission < 16, "{x} {z}"));
                let ground = g.base_column(48 + x, 80 + z).1;
                deep += (!ground.contains(&SOLID) && c[126] == crate::data::generated::WATER) as i32;
                if let Some(y) = ground.iter().position(|&b| b == SOLID) {
                    dry += 1;
                    let dirt = c[y] == crate::data::generated::DIRT;
                    assert_eq!(dirt, x < 12, "{x} {y} {z}");
                    vein += dirt as i32;
                    none += !dirt as i32;
                }
            }
            assert!(deep > 10 && dry > 20, "{deep} {dry}");
        }
        assert!(vein > 20 && none > 5, "{vein} {none}");
    }

    /// `GenDump terrain 12345 /tmp/gd/terrain.txt overworld 0,0 -37,112 5,-3 100,100 -200,50 33,-77`
    #[test]
    fn terrain_matches_vanilla() {
        check(&["/tmp/gd/terrain.txt"], || overworld(12345));
    }

    /// Any GenDump terrain file: FLINT_TERRAIN=<file>, and FLINT_SEED=<seed> if that is not 12345.
    #[test]
    #[ignore]
    fn terrain_matches_vanilla_file() {
        let Ok(f) = std::env::var("FLINT_TERRAIN") else { return };
        check(&[&f], || overworld(std::env::var("FLINT_SEED").map_or(12345, |s| s.parse().unwrap())));
    }

    /// 40 random chunks within 3000 blocks: `GenDump terrain 987654321 /tmp/gd/terrain_ow2.txt overworld ...`.
    /// terrain_ow3.txt (the 3x3 chunks around -5,1774) supplies vanilla's side of a climate tie
    /// in the neighbouring chunk -4,1774.
    #[test]
    fn terrain_matches_vanilla_more() {
        check(&["/tmp/gd/terrain_ow3.txt", "/tmp/gd/terrain_ow2.txt"], || overworld(987654321));
    }

    /// `GenDump terrain 12345 /tmp/gd/terrain_nether.txt nether 0,0 -37,112 5,-3 100,100 -20,50 33,-77`
    #[test]
    fn nether_terrain_matches_vanilla() {
        check(&["/tmp/gd/terrain_nether.txt"], || {
            Generator::new("nether", Source::MultiNoise(biome::preset("nether").unwrap()), 12345, 0, 256).unwrap()
        });
    }

    /// `GenDump terrain 12345 /tmp/gd/terrain_end.txt end 0,0 3,-2 100,0 -70,80 33,-77 200,10`
    #[test]
    fn end_terrain_matches_vanilla() {
        check(&["/tmp/gd/terrain_end.txt"], || Generator::new("end", Source::the_end(), 12345, 0, 256).unwrap());
    }

    /// Compares noise biomes, per-block biomes, blocks and fluid post-processing marks of the
    /// chunks in GenDump terrain files with Flint's. Skips when a file is missing.
    ///
    /// Noise biomes are compared first, for every file. A difference is allowed only where both
    /// biomes are exactly as near to the climate (vanilla picks by its worker thread's last
    /// result there); vanilla's noise biomes then replace Flint's so the later steps compare.
    fn check(files: &[&str], make: impl FnOnce() -> Generator) {
        let mut texts = Vec::new();
        for f in files {
            let Ok(t) = std::fs::read_to_string(f) else { return };
            texts.push(t);
        }
        let g = make();
        let names: Vec<&str> = registry().biomes.iter().map(|(n, _)| *n).collect();
        let mut bad = 0usize;
        for text in &texts {
            for line in text.lines().filter(|l| l.starts_with("noise ")) {
                let mut it = line.split(' ').skip(1);
                let cx: i32 = it.next().unwrap().parse().unwrap();
                let cz: i32 = it.next().unwrap().parse().unwrap();
                let want: Vec<BiomeId> = it.map(|v| registry().biome(v).unwrap()).collect();
                let nb = g.noise_biomes(cx, cz);
                let (mut ties, mut nbad, mut i) = (0, 0, 0);
                let mut fixed = (*nb).clone();
                for qy in (g.min_y >> 2)..((g.min_y + g.height) >> 2) {
                    for qz in 0..4 {
                        for qx in 0..4 {
                            let got = nb.get(qx, qy, qz);
                            if got != want[i] {
                                let q = (qx, qy - (g.min_y >> 2), qz);
                                if g.source.tied(&g.rs, cx, cz, g.min_y, g.height, q, got, want[i]) {
                                    ties += 1;
                                    fixed.biomes[NoiseBiomes::idx(q.0, q.1, q.2)] = want[i];
                                } else {
                                    if nbad < 3 {
                                        eprintln!("noise biome {cx},{cz} q({qx},{qy},{qz}): got {} want {}", names[got as usize], names[want[i] as usize]);
                                    }
                                    nbad += 1;
                                }
                            }
                            i += 1;
                        }
                    }
                }
                if nbad > 0 {
                    eprintln!("chunk {cx},{cz}: {nbad} noise biomes differ");
                }
                if ties > 0 {
                    eprintln!("chunk {cx},{cz}: {ties} noise biomes are exact climate ties (vanilla's taken)");
                    g.set_noise_biomes(cx, cz, fixed);
                }
                bad += nbad;
            }
        }
        for text in &texts {
            bad += compare_steps(&g, text, &names);
        }
        assert_eq!(bad, 0);
    }

    fn compare_steps(g: &Generator, text: &str, names: &[&str]) -> usize {
        let mut pal: HashMap<u32, u16> = HashMap::new();
        let mut protos: HashMap<(i32, i32), Proto> = HashMap::new();
        let mut bad = 0usize;
        for line in text.lines() {
            let mut it = line.split(' ');
            let kind = it.next().unwrap();
            if kind == "pal" {
                let id: u32 = it.next().unwrap().parse().unwrap();
                let st = it.next().unwrap();
                pal.insert(id, crate::world::worldgen::material::block_state(st).unwrap());
                continue;
            }
            let cx: i32 = it.next().unwrap().parse().unwrap();
            let cz: i32 = it.next().unwrap().parse().unwrap();
            let rest: Vec<&str> = it.collect();
            match kind {
                "noise" => {
                    let t = std::time::Instant::now();
                    let p = g.generate(cx, cz);
                    eprintln!("chunk {cx},{cz} generated in {:?}", t.elapsed());
                    protos.insert((cx, cz), p);
                }
                "blocks" | "biomes" => {
                    let p = &protos[&(cx, cz)];
                    let mut n = 0;
                    let mut first = None;
                    for (i, v) in rest.iter().enumerate() {
                        let (got, want) = if kind == "blocks" {
                            let w = pal[&v.parse::<u32>().unwrap()];
                            (p.blocks[i] as u32, w as u32)
                        } else {
                            (p.biomes[i] as u32, registry().biome(v).unwrap() as u32)
                        };
                        if got != want {
                            n += 1;
                            if first.is_none() {
                                first = Some((i, got, want));
                            }
                        }
                    }
                    if let Some((i, got, want)) = first {
                        let (x, z, y) = (i % 16, (i / 16) % 16, i as i32 / 256 + g.min_y);
                        let show = |v: u32| if kind == "blocks" { registry().block_of(v as u16).name.to_string() } else { names[v as usize].to_string() };
                        eprintln!("chunk {cx},{cz} {kind}: {n} differ, first at {x},{y},{z}: got {} want {}", show(got), show(want));
                    }
                    bad += n;
                }
                "post" => {
                    let p = &protos[&(cx, cz)];
                    let mut want: Vec<u32> = rest
                        .iter()
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            let (sec, packed) = s.split_once(':').unwrap();
                            let sec: i32 = sec.parse().unwrap();
                            let packed: i32 = packed.parse::<i32>().unwrap() & 0xFFFF;
                            let (x, y, z) = (packed & 15, (packed >> 4) & 15, (packed >> 8) & 15);
                            (((sec * 16 + y) * 16 + z) * 16 + x) as u32
                        })
                        .collect();
                    let mut got = p.post.clone();
                    want.sort();
                    want.dedup();
                    got.sort();
                    got.dedup();
                    if got != want {
                        eprintln!("chunk {cx},{cz}: post processing differs ({} vs {} marks)", got.len(), want.len());
                        bad += 1;
                    }
                }
                _ => {}
            }
        }
        bad
    }

    /// The quick look from above finds the heights the whole column has.
    #[test]
    fn heights_from_above() {
        for (dim, src) in [("overworld", "overworld"), ("amplified", "overworld"), ("nether", "nether")] {
            let g = Generator::new(dim, Source::MultiNoise(biome::preset(src).unwrap()), 12345, -64, 384).unwrap();
            let places: Vec<(i32, i32)> = (0..150).map(|i| (i * 977 - 60_000, i * i * 13 - 90_000)).collect();
            let t = std::time::Instant::now();
            let whole: Vec<_> = places.iter().map(|&(x, z)| (g.first_free_height(x, z, true), g.first_free_height(x, z, false))).collect();
            let whole_took = t.elapsed() / 2;
            let t = std::time::Instant::now();
            let quick: Vec<_> = places.iter().map(|&(x, z)| g.ground_heights(x, z)).collect();
            println!("{dim}: {whole_took:?} for whole columns, {:?} from above", t.elapsed());
            assert_eq!(whole, quick, "{dim}");
        }
    }
}
