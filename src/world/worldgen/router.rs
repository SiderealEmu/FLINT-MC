//! Noise generator settings (`worldgen/noise_settings`) and the per-seed state built from
//! them (`RandomState`): the compiled noise router and the named random streams.

use super::df::{Anchors, CompileCtx, Compiler, DfRef, Loader};
use super::edges::Rim;
use super::providers::Whole;
use super::rand::{Positional, Random};
use super::sampler::Sampler;
use super::waters::Waters;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Router function slots, in vanilla's `NoiseRouter` order.
pub const TEMPERATURE: usize = 0;
pub const VEGETATION: usize = 1;
pub const CONTINENTS: usize = 2;
pub const EROSION: usize = 3;
pub const DEPTH: usize = 4;
pub const RIDGES: usize = 5;
pub const SURFACE_LEVEL: usize = 6;
pub const FINAL_DENSITY: usize = 7;
pub const ROUTER_FIELDS: [&str; 8] = ["temperature", "vegetation", "continents", "erosion", "depth", "ridges", "chunk_surface_level", "final_density"];

/// The aquifer's density functions (`noise_settings.aquifers`).
pub const AQUIFER_FIELDS: [&str; 6] = ["barrier", "exclusion", "fluid_level_floodedness", "fluid_level_spread", "lava", "surface_level"];

/// `NoiseGeneratorSettings`.
pub struct NoiseSettings {
    /// Where there is noise: what the settings say, where the dimension has blocks.
    pub min_y: i32,
    pub height: i32,
    /// What the settings themselves say (`ChunkGenerator.getMinY`, `getGenDepth`).
    pub own_min_y: i32,
    pub own_height: i32,
    /// How high the dimension is.
    pub world_height: i32,
    pub sea_level: i32,
    pub legacy: bool,
    pub router: [DfRef; 8],
    pub aquifers: Option<[DfRef; 6]>,
    pub json: Value,
}

impl NoiseSettings {
    /// Loads a preset such as `minecraft:overworld` from the data packs.
    pub fn load(loader: &mut Loader, id: &str) -> Result<Self, String> {
        let path = id.strip_prefix("minecraft:").unwrap_or(id);
        let json = crate::data::items::datapack_json(&format!("worldgen/noise_settings/{path}")).ok_or_else(|| format!("unknown noise settings {id}"))?;
        Self::parse(loader, json)
    }

    /// `load`, from the settings themselves.
    pub fn parse(loader: &mut Loader, json: Value) -> Result<Self, String> {
        let noise = json.get("noise").ok_or("noise settings without noise")?;
        let int = |v: &Value, k: &str| v.get(k).and_then(|x| x.whole()).map(|x| x as i32).ok_or_else(|| format!("missing {k}"));
        let r = json.get("noise_router").ok_or("noise settings without router")?;
        let mut router = Vec::new();
        for f in ROUTER_FIELDS {
            router.push(match r.get(f) {
                Some(v) => loader.parse(v)?,
                None => loader.parse(&Value::from(0.0))?,
            });
        }
        let aquifers = match json.get("aquifers") {
            Some(a) => {
                let mut v = Vec::new();
                for f in AQUIFER_FIELDS {
                    v.push(loader.parse(a.get(f).ok_or_else(|| format!("aquifers: missing {f}"))?)?);
                }
                Some(v.try_into().map_err(|_| "aquifers")?)
            }
            None => None,
        };
        Ok(Self {
            min_y: int(noise, "min_y")?,
            height: int(noise, "height")?,
            own_min_y: int(noise, "min_y")?,
            own_height: int(noise, "height")?,
            world_height: i32::MAX,
            sea_level: int(&json, "sea_level")?,
            legacy: json.get("legacy_random_source").and_then(|v| v.as_bool()).unwrap_or(false),
            router: router.try_into().map_err(|_| "router")?,
            aquifers,
            json,
        })
    }

    /// Whether the settings say where the surface is (not one height everywhere, as caves
    /// and floating islands have it).
    pub fn surface_varies(&self) -> bool {
        !matches!(*self.router[SURFACE_LEVEL], super::df::Df::Const(_))
    }

    /// `VerticalAnchor.Context.from`: the higher bottom of the two and the lesser height, so
    /// their top may lie above that of the noise and of the dimension.
    pub fn anchors(&self) -> Anchors {
        Anchors { min_y: self.min_y, height: self.own_height.min(self.world_height), sea_level: self.sea_level }
    }
}

/// `RandomState`: everything derived from the world seed for one generator.
pub struct RandomState {
    pub seed: i64,
    pub random: Positional,
    compiler: Mutex<Compiler>,
    pub router: [Arc<Sampler>; 8],
    pub aquifers: Option<[Arc<Sampler>; 6]>,
    /// What the aquifers of all chunks have in common, if it hangs on nothing but the place.
    pub waters: Option<Arc<Waters>>,
    /// The noise along the edges of chunks whose neighbours are not made yet.
    pub rim: Rim,
    /// The lowest block of the noise, and how many there are above each other.
    pub heights: (i32, i32),
    factories: Mutex<HashMap<String, Positional>>,
    /// Samplers of density functions asked for by name (`sampler_named`).
    named: Mutex<HashMap<String, Option<Arc<Sampler>>>>,
}

impl RandomState {
    pub fn new(settings: &NoiseSettings, seed: i64) -> Self {
        let ctx = CompileCtx::new(seed, settings.legacy, settings.anchors());
        let random = ctx.random;
        let mut compiler = Compiler::new(ctx);
        let router = std::array::from_fn(|i| if i == FINAL_DENSITY { compiler.sparing_sampler(&settings.router[i]) } else { compiler.sampler(&settings.router[i]) });
        let aquifers = settings.aquifers.as_ref().map(|a| std::array::from_fn(|i| compiler.sampler(&a[i])));
        let waters = aquifers.as_ref().is_some_and(|a: &[Arc<Sampler>; 6]| a.iter().all(|s| s.of_place_alone())).then(Default::default);
        Self { seed, random, compiler: Mutex::new(compiler), router, aquifers, waters, rim: Default::default(), heights: (settings.min_y, settings.height), factories: Default::default(), named: Default::default() }
    }

    /// To be called every five seconds: what chunks left for their neighbours goes when nobody
    /// came for it in a minute.
    pub fn forget_idle(&self) {
        const ROUNDS: u32 = 12;
        self.rim.forget_idle(ROUNDS);
        self.waters.iter().for_each(|w| w.forget_idle(ROUNDS));
    }

    /// Makes the next chunk one without neighbours.
    #[cfg(test)]
    pub fn forget_neighbours(&self) {
        self.rim.forget();
        self.waters.iter().for_each(|w| w.forget());
    }

    /// `getSampler` for any other density function (material rules, debug functions).
    pub fn sampler(&self, f: &DfRef) -> Arc<Sampler> {
        self.compiler.lock().unwrap().sampler(f)
    }

    /// The same of one of the data packs' functions, by its id (None: there is no such).
    pub fn sampler_named(&self, id: &str) -> Option<Arc<Sampler>> {
        if let Some(s) = self.named.lock().unwrap().get(id) {
            return s.clone();
        }
        let s = Loader::default().parse(&Value::from(id)).ok().map(|f| self.sampler(&f));
        self.named.lock().unwrap().entry(id.to_string()).or_insert(s).clone()
    }

    /// `getOrCreateRandomFactory`.
    pub fn factory(&self, name: &str) -> Positional {
        *self.factories.lock().unwrap().entry(name.to_string()).or_insert_with(|| self.random.from_hash(name).fork_positional())
    }

    /// A noise instance from the registry (`getOrCreateNoise`), for material rules.
    pub fn noise(&self, loader: &mut Loader, id: &str) -> Result<Arc<super::noise::NoiseStack>, String> {
        let n = loader.noise(id)?;
        Ok(self.compiler.lock().unwrap().ctx.noise(&n))
    }

    pub fn fresh_random(&self, name: &str) -> Random {
        self.random.from_hash(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::rand::tests::dump;
    use crate::world::worldgen::sampler::Ctx;
    use crate::world::worldgen::volume::Volume;

    fn points() -> Vec<[i32; 3]> {
        let mut s: i64 = 12345;
        let step = |s: &mut i64| *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (0..200)
            .map(|_| {
                step(&mut s);
                let x = (s >> 40) as i32 % 20000;
                step(&mut s);
                let y = (((s as u64) >> 40) % 384) as i32 - 64;
                step(&mut s);
                let z = (s >> 40) as i32 % 20000;
                [x, y, z]
            })
            .collect()
    }

    /// The ground is told the same with the noise left out that it doesn't need, whoever asks and how.
    #[test]
    fn the_ground_needs_no_more_noise() {
        for id in ["overworld", "large_biomes", "amplified", "nether", "end", "caves", "floating_islands"] {
            let settings = NoiseSettings::load(&mut Loader::default(), id).unwrap();
            let slow = Compiler::new(CompileCtx::new(9, settings.legacy, settings.anchors())).sampler(&settings.router[FINAL_DENSITY]);
            let quick = RandomState::new(&settings, 9).router[FINAL_DENSITY].clone();
            for [x, _, z] in points().into_iter().take(12) {
                let vol = Volume::blocks(16, settings.height, 16, x & !15, settings.min_y, z & !15);
                let of = |s: &Sampler| {
                    let mut out = vec![0.0; vol.size()];
                    s.sample_in_parts(&mut Ctx::cached(), &mut out, &vol);
                    out
                };
                let (a, b) = (of(&slow), of(&quick));
                assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()), "{id} at {x} {z}");
            }
            for [x, y, z] in points() {
                let of = |s: &Sampler| s.sample_value(&mut Ctx::uncached(), x, y, z).to_bits();
                assert_eq!(of(&slow), of(&quick), "{id} at {x} {y} {z}");
            }
        }
    }

    #[test]
    fn router_matches_vanilla() {
        let Some(lines) = dump("router.txt") else { return };
        let mut loader = Loader::default();
        let settings = NoiseSettings::load(&mut loader, "overworld").unwrap();
        let t = std::time::Instant::now();
        let rs = RandomState::new(&settings, 12345);
        eprintln!("compiled router in {:?}", t.elapsed());
        let pts = points();
        let mut it = lines.iter();
        let mut bad = 0;
        for (f, name) in ROUTER_FIELDS.iter().enumerate() {
            let mut fbad = 0;
            for p in &pts {
                let (label, hex) = it.next().unwrap();
                assert_eq!(label, &format!("pt {name}"));
                let want = u32::from_str_radix(hex, 16).unwrap();
                let got = rs.router[f].sample_value(&mut Ctx::uncached(), p[0], p[1], p[2]);
                if got.to_bits() != want {
                    if fbad < 3 {
                        eprintln!("{name} at {p:?}: got {got} want {}", f32::from_bits(want));
                    }
                    fbad += 1;
                }
            }
            if fbad > 0 {
                eprintln!("{name}: {fbad}/200 points differ");
            }
            bad += fbad;
        }
        // The chunk volumes and the cached points after them.
        let rest: Vec<_> = it.collect();
        let mut i = 0;
        for c in [[0, 0], [-37, 112]] {
            let (label, data) = rest[i];
            i += 1;
            assert!(label.starts_with("chunk"));
            // rsplit put the last value in `data`; take the full line from the label part.
            let mut vals: Vec<u32> = label.split(' ').skip(3).map(|h| u32::from_str_radix(h, 16).unwrap()).collect();
            vals.push(u32::from_str_radix(data, 16).unwrap());
            let vol = Volume::blocks(16, settings.height, 16, c[0] * 16, settings.min_y, c[1] * 16);
            let mut ctx = Ctx::cached();
            let mut out = vec![0f32; vol.size()];
            assert_eq!(vals.len(), out.len());
            let t = std::time::Instant::now();
            rs.router[FINAL_DENSITY].sample_volume(&mut ctx, &mut out, &vol);
            eprintln!("chunk {c:?} final density in {:?}", t.elapsed());
            assert!(out.iter().filter(|v| **v > 0.0).count() > 1000 && out.iter().filter(|v| **v < 0.0).count() > 1000);
            let cbad = out.iter().zip(&vals).filter(|(g, w)| g.to_bits() != **w).count();
            if cbad > 0 {
                let first = out.iter().zip(&vals).position(|(g, w)| g.to_bits() != *w).unwrap();
                eprintln!("chunk {c:?}: {cbad}/{} differ, first at {first}: got {} want {}", vals.len(), out[first], f32::from_bits(vals[first]));
            }
            bad += cbad;
            for f in 0..6 {
                for k in 0..16 {
                    let (label, hex) = rest[i];
                    i += 1;
                    assert_eq!(label, &format!("cpt {}", ROUTER_FIELDS[f]));
                    let (x, z, y) = (c[0] * 16 + k, c[1] * 16 + 15 - k, 60 + k * 3);
                    let got = rs.router[f].sample_value(&mut ctx, x, y, z);
                    let want = u32::from_str_radix(hex, 16).unwrap();
                    if got.to_bits() != want {
                        eprintln!("cached {} at {x},{y},{z}: got {got} want {}", ROUTER_FIELDS[f], f32::from_bits(want));
                        bad += 1;
                    }
                }
            }
        }
        assert_eq!(bad, 0);
    }
}
