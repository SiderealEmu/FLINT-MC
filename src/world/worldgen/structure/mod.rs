//! Structures (`Structure`, `StructureSet`, `StructurePlacement`): which chunks start a
//! structure, the pieces it is made of, and their saved form.

pub mod bb;
pub mod beard;
pub mod end_city;
pub mod even;
pub mod fortress;
pub mod igloo;
pub mod jigsaw;
pub mod locate;
pub mod mineshaft;
pub mod monument;
pub mod mansion;
pub mod nether_fossil;
pub mod ocean_ruin;
pub mod palette;
pub mod piece;
pub mod ruined_portal;
pub mod scattered;
pub mod shipwreck;
pub mod stronghold;
pub mod template;

pub use bb::BoundingBox;
pub use piece::PieceBase;

use super::biome::{BiomeId, Source};
use super::feature::level::{Hm, P, Region};
use super::providers::Whole;
use super::rand::Random;
use super::sampler;
use super::terrain::Generator;
use super::volume::Volume;
use crate::data::reloaded::Reloaded;
use crate::data::items::datapack_json;
use crate::nbt::{Compound, Tag};
use serde_json::Value;
use std::sync::OnceLock;

/// Says of an entity in a generated chunk that it still has to get what a new mob gets
/// (`finalizeSpawn`: looks, gear, a villager's clothes); done as it joins the world
/// (`Sim::add_generated`).
pub const FINALIZE: &str = "flint:finalize";

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

// ---------------------------------------------------------------- definitions

/// A set of biomes (`HolderSet<Biome>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BiomeSet([u64; 4]);

/// A set of biomes as a data file writes it: what a tag has in it goes by the data packs' tags
/// at the time.
#[derive(Debug, Default)]
pub struct Biomes {
    from: Value,
    now: Reloaded<BiomeSet>,
}

impl Biomes {
    pub fn parse(v: &Value) -> Biomes {
        Biomes { from: v.clone(), now: Reloaded::new() }
    }
}

impl std::ops::Deref for Biomes {
    type Target = BiomeSet;
    #[inline]
    fn deref(&self) -> &BiomeSet {
        self.now.get_or_init(|| BiomeSet::parse(&self.from))
    }
}

impl BiomeSet {
    pub fn parse(v: &Value) -> BiomeSet {
        let mut list = Vec::new();
        let mut add = |s: &str| {
            if let Some(t) = s.strip_prefix('#') {
                super::feature::predicate::biome_tag(t, &mut list);
            } else if let Some(b) = crate::data::blocks::registry().biome(strip(s)) {
                list.push(b);
            }
        };
        match v {
            Value::String(s) => add(s),
            Value::Array(a) => a.iter().filter_map(|x| x.as_str()).for_each(add),
            _ => {}
        }
        let mut s = BiomeSet::default();
        for b in list {
            s.0[(b >> 6) as usize] |= 1 << (b & 63);
        }
        s
    }

    #[inline]
    pub fn contains(&self, b: BiomeId) -> bool {
        self.0[(b >> 6) as usize] >> (b & 63) & 1 != 0
    }

    pub fn any_of(&self, list: &[BiomeId]) -> bool {
        list.iter().any(|&b| self.contains(b))
    }
}

/// `TerrainAdjustment`: how terrain is shaped around a structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adapt {
    None,
    Bury,
    BeardThin,
    BeardBox,
    Encapsulate,
}

/// `GenerationStep.Decoration` names, in order.
pub const STEPS: [&str; 11] = [
    "raw_generation",
    "lakes",
    "local_modifications",
    "underground_structures",
    "surface_structures",
    "strongholds",
    "underground_ores",
    "underground_decoration",
    "fluid_springs",
    "vegetal_decoration",
    "top_layer_modification",
];

/// A structure from the data pack (`Structure` with its settings).
pub struct Def {
    /// Id without `minecraft:`, e.g. "desert_pyramid" or "pack:tower".
    pub id: String,
    /// Structure type without namespace, e.g. "jigsaw".
    pub ty: String,
    pub biomes: Biomes,
    pub step: usize,
    pub adapt: Adapt,
    pub json: Value,
}

impl Def {
    /// The whole id, e.g. "minecraft:desert_pyramid".
    pub fn full_id(&self) -> String {
        crate::data::start_files::full(&self.id)
    }

    /// Whether the structure is built when only the generation steps whose bit is set in
    /// `steps` are run. Which step a structure is in says little about where it stands when
    /// it is not vanilla's: a tower a plugin brings may well be an "underground structure".
    pub fn shows(&self, steps: u32) -> bool {
        steps >> self.step & 1 != 0 || self.id.contains(':')
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reducer {
    Default,
    Legacy1,
    Legacy2,
    Legacy3,
}

#[derive(Clone, Debug)]
pub enum Placement {
    Spread { spacing: i32, separation: i32, triangular: bool },
    Rings { distance: i32, spread: i32, count: i32, preferred: BiomeSet },
    Origin,
}

/// A structure set from the data pack.
pub struct SetDef {
    pub id: String,
    /// (structure index, weight).
    pub entries: Vec<(usize, i32)>,
    pub placement: Placement,
    pub locate_offset: (i32, i32, i32),
    pub reducer: Reducer,
    pub frequency: f32,
    pub salt: i32,
    /// (other set index, chunk count): `exclusion_zone` and Flint's own list of more,
    /// `flint:exclusion_zones`.
    pub exclusions: Vec<(usize, i32)>,
}

pub struct Registry {
    /// Every structure, by id order.
    pub defs: Vec<Def>,
    /// Every structure set, by id order (vanilla lists them so).
    pub sets: Vec<SetDef>,
}

impl Registry {
    pub fn def(&self, id: &str) -> Option<usize> {
        let id = strip(id);
        self.defs.iter().position(|d| d.id == id)
    }
    pub fn set(&self, id: &str) -> Option<usize> {
        let id = strip(id);
        self.sets.iter().position(|d| d.id == id)
    }
}

/// A superflat world's structure overrides as set indices, in their order: set ids and
/// "#namespace:path" structure set tags. Unknown ones are left out (vanilla drops them).
pub fn sets_named(names: &[String]) -> Vec<usize> {
    fn add(name: &str, out: &mut Vec<usize>, depth: u32) {
        let reg = registry();
        if let Some(tag) = name.strip_prefix('#') {
            let Some(j) = datapack_json(&format!("tags/worldgen/structure_set/{}", strip(tag))) else { return };
            for v in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
                let id = v.as_str().or_else(|| v.get("id").and_then(|i| i.as_str()));
                if let (Some(id), true) = (id, depth < 8) {
                    add(id, out, depth + 1);
                }
            }
        } else if let Some(i) = reg.set(name) {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    let mut out = Vec::new();
    for n in names {
        add(n, &mut out, 0);
    }
    out
}

/// Whether a data pack's structure can be used.
pub fn check_def(j: &Value) -> Result<(), String> {
    let ty = strip(j.get("type").and_then(|t| t.as_str()).ok_or("No key type")?);
    if builder(ty).is_none() {
        return Err(format!("unknown structure type {ty}"));
    }
    super::feature::predicate::parse_biomes(j.get("biomes").ok_or("No key biomes")?)?;
    let step = j.get("step").and_then(|s| s.as_str()).ok_or("No key step")?;
    if !STEPS.contains(&step) {
        return Err(format!("unknown generation step {step}"));
    }
    if let Some(a) = j.get("terrain_adaptation") {
        if !matches!(a.as_str(), Some("none" | "bury" | "beard_thin" | "beard_box" | "encapsulate")) {
            return Err(format!("unknown terrain adaptation {a}"));
        }
    }
    match ty {
        "jigsaw" => jigsaw::check_structure(j),
        "nether_fossil" => super::providers::HeightP::parse(j.get("height").ok_or("No key height")?).map(|_| ()),
        _ => Ok(()),
    }
}

/// Whether a data pack's structure set can be used.
pub fn check_set(j: &Value) -> Result<(), String> {
    let known = |reg: &str, id: &str| datapack_json(&format!("worldgen/{reg}/{}", strip(id))).is_some();
    let mut together = 0;
    for e in j.get("structures").and_then(|s| s.as_array()).ok_or("No key structures")? {
        let id = e.get("structure").and_then(|s| s.as_str()).ok_or("a structure without a name")?;
        if !known("structure", id) {
            return Err(format!("unknown structure {id}"));
        }
        let Some(weight) = e.get("weight").and_then(|w| w.whole()).filter(|&w| w >= 1) else {
            return Err(format!("structure {id} has no weight"));
        };
        together += weight.min(1 << 32);
        if together > i32::MAX as i64 {
            return Err("the weights of the structures are too much together".into());
        }
    }
    let p = j.get("placement").ok_or("No key placement")?;
    let int = |k: &str| p.get(k).and_then(|v| v.whole()).ok_or_else(|| format!("No key {k}"));
    if int("salt").is_ok_and(|s| s < 0) {
        return Err("Value must be non-negative: salt".into());
    }
    match strip(p.get("type").and_then(|t| t.as_str()).ok_or("placement without a type")?) {
        "concentric_rings" => {
            (int("distance")?, int("spread")?, int("count")?);
            super::feature::predicate::parse_biomes(p.get("preferred_biomes").ok_or("No key preferred_biomes")?)?;
        }
        "random_spread" => {
            let (spacing, separation) = (int("spacing")?, int("separation")?);
            if !(0..=4096).contains(&spacing) || !(0..=4096).contains(&separation) {
                return Err("spacing or separation outside of range [0:4096]".into());
            }
            if spacing <= separation {
                return Err("Spacing has to be larger than separation".into());
            }
        }
        "dimension_origin" => {}
        t => return Err(format!("unknown structure placement type {t}")),
    }
    for e in zones(p)? {
        let other = e.get("other_set").and_then(|s| s.as_str()).ok_or("exclusion_zone without other_set")?;
        if !known("structure_set", other) {
            return Err(format!("unknown structure set {other}"));
        }
    }
    Ok(())
}

/// The exclusion zones of a placement: vanilla's one, and any more in `flint:exclusion_zones`.
fn zones(placement: &Value) -> Result<Vec<&Value>, String> {
    let more = match placement.get("flint:exclusion_zones") {
        Some(l) => l.as_array().ok_or("flint:exclusion_zones is not a list")?.as_slice(),
        None => &[],
    };
    Ok(placement.get("exclusion_zone").into_iter().chain(more).collect())
}

fn load() -> Registry {
    let mut ids: Vec<&str> = crate::data::items::datapack_list("worldgen/structure/").map(|p| &p["worldgen/structure/".len()..]).collect();
    ids.sort_unstable_by(|a, b| crate::data::start_files::id_order(a, b));
    let mut defs = Vec::new();
    for id in ids {
        let Some(j) = datapack_json(&format!("worldgen/structure/{id}")) else { continue };
        let ty = strip(j.get("type").and_then(|t| t.as_str()).unwrap_or("")).to_string();
        let biomes = j.get("biomes").map(Biomes::parse).unwrap_or_default();
        let step = j.get("step").and_then(|s| s.as_str()).and_then(|s| STEPS.iter().position(|x| *x == s)).unwrap_or(4);
        let adapt = match j.get("terrain_adaptation").and_then(|s| s.as_str()).unwrap_or("none") {
            "bury" => Adapt::Bury,
            "beard_thin" => Adapt::BeardThin,
            "beard_box" => Adapt::BeardBox,
            "encapsulate" => Adapt::Encapsulate,
            _ => Adapt::None,
        };
        defs.push(Def { id: id.to_string(), ty, biomes, step, adapt, json: j });
    }
    let mut set_ids: Vec<&str> = crate::data::items::datapack_list("worldgen/structure_set/").map(|p| &p["worldgen/structure_set/".len()..]).collect();
    set_ids.sort_unstable_by(|a, b| crate::data::start_files::id_order(a, b));
    let mut sets = Vec::new();
    let mut exclusions = Vec::new();
    for id in &set_ids {
        let Some(j) = datapack_json(&format!("worldgen/structure_set/{id}")) else { continue };
        let mut entries = Vec::new();
        for e in j.get("structures").and_then(|s| s.as_array()).into_iter().flatten() {
            let name = e.get("structure").and_then(|s| s.as_str()).unwrap_or("");
            if let Some(i) = defs.iter().position(|d| d.id == strip(name)) {
                entries.push((i, e.get("weight").and_then(|w| w.whole()).unwrap_or(1) as i32));
            }
        }
        let p = j.get("placement").cloned().unwrap_or(Value::Null);
        let int = |k: &str, d: i64| p.get(k).and_then(|v| v.whole()).unwrap_or(d) as i32;
        let placement = match strip(p.get("type").and_then(|t| t.as_str()).unwrap_or("")) {
            "concentric_rings" => Placement::Rings {
                distance: int("distance", 0),
                spread: int("spread", 0),
                count: int("count", 1),
                preferred: p.get("preferred_biomes").map(BiomeSet::parse).unwrap_or_default(),
            },
            "dimension_origin" => Placement::Origin,
            _ => Placement::Spread {
                spacing: int("spacing", 1),
                separation: int("separation", 0),
                triangular: p.get("spread_type").and_then(|s| s.as_str()) == Some("triangular"),
            },
        };
        let lo =
            p.get("locate_offset").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.whole().unwrap_or(0) as i32).collect::<Vec<_>>()).unwrap_or_default();
        let reducer = match p.get("frequency_reduction_method").and_then(|s| s.as_str()).unwrap_or("default") {
            "legacy_type_1" => Reducer::Legacy1,
            "legacy_type_2" => Reducer::Legacy2,
            "legacy_type_3" => Reducer::Legacy3,
            _ => Reducer::Default,
        };
        let zone = |e: &Value| {
            (e.get("other_set").and_then(|s| s.as_str()).unwrap_or("").to_string(), e.get("chunk_count").and_then(|c| c.whole()).unwrap_or(1) as i32)
        };
        exclusions.push(zones(&p).unwrap_or_default().into_iter().map(zone).collect::<Vec<_>>());
        sets.push(SetDef {
            id: id.to_string(),
            entries,
            placement,
            locate_offset: (lo.first().copied().unwrap_or(0), lo.get(1).copied().unwrap_or(0), lo.get(2).copied().unwrap_or(0)),
            reducer,
            frequency: p.get("frequency").and_then(|f| f.as_f64()).unwrap_or(1.0) as f32,
            salt: int("salt", 0),
            exclusions: Vec::new(),
        });
    }
    for (i, e) in exclusions.into_iter().enumerate() {
        sets[i].exclusions = e.iter().filter_map(|(other, n)| Some((set_ids.iter().position(|s| *s == strip(other))?, *n))).collect();
    }
    Registry { defs, sets }
}

/// The structures data names: a tag (nested tags expanded), one structure or a list
/// of them.
pub fn named(names: &Value) -> Vec<usize> {
    fn walk(tag: &str, out: &mut Vec<usize>, depth: u8) {
        let name = tag.strip_prefix("minecraft:").unwrap_or(tag);
        let Some(j) = datapack_json(&format!("tags/worldgen/structure/{name}")) else { return };
        for e in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let n = e.as_str().or_else(|| e.get("id").and_then(|x| x.as_str())).unwrap_or("");
            match n.strip_prefix('#') {
                Some(inner) if depth < 8 => walk(inner, out, depth + 1),
                Some(_) => {}
                None => {
                    if let Some(d) = registry().def(n.strip_prefix("minecraft:").unwrap_or(n)) {
                        if !out.contains(&d) {
                            out.push(d);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for name in names.as_array().map_or(std::slice::from_ref(names), |l| l).iter().filter_map(|d| d.as_str()) {
        match name.strip_prefix('#') {
            Some(tag) => walk(tag, &mut out, 0),
            None => out.extend(registry().def(name.strip_prefix("minecraft:").unwrap_or(name))),
        }
    }
    out
}

pub fn registry() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(load)
}

// ---------------------------------------------------------------- placement

/// `ChunkGeneratorStructureState`: the structure sets a dimension can have, and where the
/// concentric-ring sets (strongholds) go.
pub struct State {
    pub seed: i64,
    /// `concentricRingsSeed`: the world seed, but 0 in a superflat world.
    ring_seed: i64,
    /// Indices of the sets with a structure in one of the dimension's biomes, in order.
    pub possible: Vec<usize>,
    possible_biomes: Vec<BiomeId>,
    rings: Vec<OnceLock<Option<Rings>>>,
    /// `getDimensionOrigin`: the chunk that a new world's spawn is looked for around.
    pub origin: (i32, i32),
}

impl State {
    /// Whether the world has a biome the structure may stand in.
    pub fn may_have(&self, d: usize) -> bool {
        registry().defs[d].biomes.any_of(&self.possible_biomes)
    }

    /// `ChunkGeneratorStructureState.createForNormal`: every structure set with a structure in
    /// one of the source's biomes.
    pub fn new(source: &Source, seed: i64) -> State {
        Self::with_sets(source, seed, None)
    }

    /// `new`, with only these sets of all (None: all).
    pub fn with_sets(source: &Source, seed: i64, sets: Option<&[usize]>) -> State {
        Self::of_sets(source, seed, seed, sets)
    }

    /// `createForFlat`: only `sets` (a superflat world's structure overrides, in their order),
    /// and strongholds placed with ring seed 0.
    pub fn for_flat(source: &Source, seed: i64, sets: Option<&[usize]>) -> State {
        Self::of_sets(source, seed, 0, sets)
    }

    fn of_sets(source: &Source, seed: i64, ring_seed: i64, sets: Option<&[usize]>) -> State {
        let reg = registry();
        let possible_biomes = source.possible_biomes();
        let all: Vec<usize> = (0..reg.sets.len()).collect();
        let possible = sets.unwrap_or(&all).iter().copied().filter(|&i| reg.sets[i].entries.iter().any(|&(s, _)| reg.defs[s].biomes.any_of(&possible_biomes))).collect();
        State { seed, ring_seed, possible, possible_biomes, rings: (0..reg.sets.len()).map(|_| OnceLock::new()).collect(), origin: (0, 0) }
    }

    /// Whether a structure stands at the dimension's origin.
    pub fn asks_for_origin(&self) -> bool {
        self.possible.iter().any(|&i| matches!(registry().sets[i].placement, Placement::Origin))
    }

    /// `StructurePlacement.isStructureChunk`.
    pub fn is_structure_chunk(&self, g: &Generator, set: usize, cx: i32, cz: i32) -> bool {
        let s = &registry().sets[set];
        match &s.placement {
            Placement::Origin => (cx, cz) == self.origin,
            Placement::Spread { .. } => self.spread_chunk(s, cx, cz) == (cx, cz) && self.reduce(s, cx, cz) && !self.excluded(g, s, cx, cz),
            Placement::Rings { .. } => {
                self.rings(set).is_some_and(|r| r.holds(g, cx, cz)) && self.reduce(s, cx, cz) && !self.excluded(g, s, cx, cz)
            }
        }
    }

    /// `RandomSpreadStructurePlacement.getPotentialStructureChunk`.
    pub fn spread_chunk(&self, s: &SetDef, cx: i32, cz: i32) -> (i32, i32) {
        let Placement::Spread { spacing, separation, triangular } = s.placement else { return (cx, cz) };
        let gx = cx.div_euclid(spacing);
        let gz = cz.div_euclid(spacing);
        let mut r = Random::legacy(0);
        r.set_large_feature_with_salt(self.seed, gx, gz, s.salt);
        let limit = spacing - separation;
        let eval = |r: &mut Random| if triangular { (r.next_int_bound(limit) + r.next_int_bound(limit)) / 2 } else { r.next_int_bound(limit) };
        let x = eval(&mut r);
        let z = eval(&mut r);
        (gx * spacing + x, gz * spacing + z)
    }

    /// `applyAdditionalChunkRestrictions`: the frequency reducers.
    fn reduce(&self, s: &SetDef, cx: i32, cz: i32) -> bool {
        if s.frequency >= 1.0 {
            return true;
        }
        let seed = self.seed;
        let mut r = Random::legacy(0);
        match s.reducer {
            Reducer::Default => {
                // Vanilla passes (salt, x, z) where (x, z, salt) is expected.
                r.set_large_feature_with_salt(seed, s.salt, cx, cz);
                r.next_float() < s.frequency
            }
            Reducer::Legacy1 => {
                let (x, z) = (cx >> 4, cz >> 4);
                r.set_seed((x ^ (z << 4)) as i64 ^ seed);
                r.next_int();
                r.next_int_bound((1.0f32 / s.frequency) as i32) == 0
            }
            Reducer::Legacy2 => {
                r.set_large_feature_with_salt(seed, cx, cz, 10387320);
                r.next_float() < s.frequency
            }
            Reducer::Legacy3 => {
                r.set_large_feature_seed(seed, cx, cz);
                r.next_double() < s.frequency as f64
            }
        }
    }

    /// `ExclusionZone.isPlacementForbidden`.
    fn excluded(&self, g: &Generator, s: &SetDef, cx: i32, cz: i32) -> bool {
        s.exclusions.iter().any(|&(other, n)| (cx - n..=cx + n).any(|x| (cz - n..=cz + n).any(|z| self.is_structure_chunk(g, other, x, z))))
    }

    /// `getRingPositionsFor`, but each place is only looked for when somebody needs it.
    pub fn rings(&self, set: usize) -> Option<&Rings> {
        self.rings[set]
            .get_or_init(|| {
                let reg = registry();
                let s = &reg.sets[set];
                let Placement::Rings { distance, spread, count, preferred } = s.placement else { return None };
                if !self.possible.contains(&set) || !s.entries.iter().any(|&(d, _)| reg.defs[d].biomes.any_of(&self.possible_biomes)) {
                    return None;
                }
                Some(Rings::new(self.ring_seed, distance, spread, count, preferred))
            })
            .as_ref()
    }
}

/// How far (in blocks) from its spot on the circle a ring structure looks for a biome it likes.
const RING_SEARCH: i32 = 112;
/// How many chunks from that spot it ends up at most. (Both of the square's edges, 112 blocks
/// from the middle of the chunk, are in the seventh chunk.)
const RING_REACH: i32 = RING_SEARCH / 16;

/// The places of a concentric-ring set (`ChunkGeneratorStructureState.generateRingPositions`).
///
/// The spots on the circles cost next to nothing. What takes long is looking at 3,249 biomes
/// around each of 128 strongholds, which vanilla does when a world starts. Here a place is
/// looked for when a chunk near it is made or somebody searches for the structure: the outcome
/// is the same, as each has random numbers of its own.
pub struct Rings {
    preferred: BiomeSet,
    /// In vanilla's order.
    pub list: Vec<RingPlace>,
    /// `list` by the x of the spots.
    by_x: Vec<u32>,
}

pub struct RingPlace {
    /// The chunk of the spot on the circle.
    spot: (i32, i32),
    search: Random,
    found: OnceLock<(i32, i32)>,
}

impl Rings {
    fn new(seed: i64, distance: i32, mut spread: i32, count: i32, preferred: BiomeSet) -> Rings {
        let mut r = Random::legacy(seed);
        let mut angle = r.next_double() * std::f64::consts::PI * 2.0;
        let mut position_in_circle = 0;
        let mut circle = 0;
        let mut list = Vec::with_capacity(count as usize);
        for i in 0..count {
            let dist = (4 * distance + distance * circle * 6) as f64 + (r.next_double() - 0.5) * (distance as f64 * 2.5);
            let x = java_round(angle.cos() * dist) as i32;
            let z = java_round(angle.sin() * dist) as i32;
            list.push(RingPlace { spot: (x, z), search: r.fork(), found: OnceLock::new() });
            angle += std::f64::consts::PI * 2.0 / spread as f64;
            position_in_circle += 1;
            if position_in_circle == spread {
                circle += 1;
                position_in_circle = 0;
                spread += 2 * spread / (circle + 1);
                spread = spread.min(count - i);
                angle += r.next_double() * std::f64::consts::PI * 2.0;
            }
        }
        let mut by_x: Vec<u32> = (0..list.len() as u32).collect();
        by_x.sort_by_key(|&i| list[i as usize].spot.0);
        Rings { preferred, list, by_x }
    }

    /// Whether one of the structures is at this chunk.
    fn holds(&self, g: &Generator, cx: i32, cz: i32) -> bool {
        let from = self.by_x.partition_point(|&i| self.list[i as usize].spot.0 < cx - RING_REACH);
        self.by_x[from..]
            .iter()
            .map(|&i| &self.list[i as usize])
            .take_while(|p| p.spot.0 <= cx + RING_REACH)
            .any(|p| (p.spot.1 - cz).abs() <= RING_REACH && self.place(g, p) == (cx, cz))
    }

    /// The chunk one of `list` is at.
    pub fn place(&self, g: &Generator, p: &RingPlace) -> (i32, i32) {
        *p.found.get_or_init(|| {
            let (x, z) = p.spot;
            let at = find_biome_horizontal(g, &mut sampler::Ctx::cached(), (x << 4) + 8, 0, (z << 4) + 8, RING_SEARCH, &self.preferred, &mut p.search.clone());
            at.map_or(p.spot, |(bx, bz)| (bx >> 4, bz >> 4))
        })
    }

    /// Look for several of them at once, on threads of their own.
    pub fn look_for<'a>(&'a self, g: &Generator, places: impl Iterator<Item = &'a RingPlace>) {
        let open: Vec<&RingPlace> = places.filter(|p| p.found.get().is_none()).collect();
        if open.len() < 2 {
            return; // (`place` does it)
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(open.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| {
                    while let Some(p) = open.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        self.place(g, p);
                    }
                });
            }
        });
    }
}

impl RingPlace {
    /// The least and the most (squared) distance of the middle of its chunk from a block,
    /// going by its spot alone.
    pub fn between(&self, x: f64, z: f64) -> (f64, f64) {
        let axis = |spot: i32, at: f64| {
            let (from, to) = (((spot - RING_REACH) * 16 + 8) as f64, ((spot + RING_REACH) * 16 + 8) as f64);
            let near = (from - at).max(at - to).max(0.0);
            (near * near, (from - at).powi(2).max((to - at).powi(2)))
        };
        let ((x0, x1), (z0, z1)) = (axis(self.spot.0, x), axis(self.spot.1, z));
        (x0 + z0, x1 + z1)
    }
}

/// `Math.round(double)` as an int-sized long.
fn java_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// `BiomeSource.findBiomeHorizontal` (not closest-first, one step): a random matching quart
/// on the ring of the search radius... over the whole square, picked like reservoir sampling.
fn find_biome_horizontal(g: &Generator, ctx: &mut sampler::Ctx, x: i32, y: i32, z: i32, radius: i32, allowed: &BiomeSet, r: &mut Random) -> Option<(i32, i32)> {
    // `FixedBiomeSource.findBiomeHorizontal` (superflat worlds): any spot in the square.
    // (Too many chunks of a plugin's land would have to be made for it.)
    if g.own.is_some() && !matches!(g.source, super::biome::Source::Fixed(_)) {
        return None;
    }
    if let super::biome::Source::Fixed(b) = &g.source {
        if !allowed.contains(*b) {
            return None;
        }
        let bx = x - radius + r.next_int_bound(radius * 2 + 1);
        let bz = z - radius + r.next_int_bound(radius * 2 + 1);
        return Some((bx, bz));
    }
    let (qcx, qcz, qr, qy) = (x >> 2, z >> 2, radius >> 2, y >> 2);
    let mut result = None;
    let mut found = 0;
    for dz in -qr..=qr {
        for dx in -qr..=qr {
            let (qx, qz) = (qcx + dx, qcz + dz);
            let b = g.source.noise_biome(&g.rs, ctx, qx, qy, qz);
            if allowed.contains(b) {
                if result.is_none() || r.next_int_bound(found + 1) == 0 {
                    result = Some((qx << 2, qz << 2));
                }
                found += 1;
            }
        }
    }
    result
}

// ---------------------------------------------------------------- generation

/// `Structure.GenerationContext`.
pub struct Gc<'a> {
    pub g: &'a Generator,
    pub def: &'a Def,
    pub random: Random,
    pub seed: i64,
    pub cx: i32,
    pub cz: i32,
    /// The height accessor (the chunk): the dimension's build range.
    pub min_y: i32,
    pub height: i32,
    /// `/place structure`: whatever the biome.
    any_biome: bool,
    pub climate: sampler::Ctx<'static>,
}

impl<'a> Gc<'a> {
    pub fn new(g: &'a Generator, def: &'a Def, cx: i32, cz: i32) -> Self {
        let mut random = Random::legacy(0);
        random.set_large_feature_seed(g.seed, cx, cz);
        Gc { g, def, random, seed: g.seed, cx, cz, min_y: g.min_y, height: g.height, any_biome: false, climate: sampler::Ctx::cached() }
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.height - 1
    }

    /// `isValidBiome`: the biome at the start position (point path).
    pub fn is_valid_biome(&mut self, p: P) -> bool {
        let b = self.g.biome_at(&mut self.climate, p.x >> 2, p.y >> 2, p.z >> 2);
        self.allows(b)
    }

    fn allows(&self, b: BiomeId) -> bool {
        self.any_biome || self.def.biomes.contains(b)
    }

    /// `couldStructureExistInColumn` (multi-noise sources sample the column as a volume).
    pub fn could_exist_in_column(&mut self, x: i32, z: i32, min_y: i32, max_y: i32) -> bool {
        let (qx, qz, qmin, qmax) = (x >> 2, z >> 2, min_y >> 2, max_y >> 2);
        let g = self.g;
        if g.source.by_climate() {
            let n = qmax - qmin + 1;
            let vol = Volume::stepped(1, n, 1, qx << 2, qmin << 2, qz << 2, 4, 4, 4);
            let biomes = g.source.volume_biomes(&g.rs, &mut self.climate, &vol);
            return biomes.iter().any(|&b| self.allows(b));
        }
        (qmin..=qmax).any(|qy| {
            let b = g.biome_at(&mut self.climate, qx, qy, qz);
            self.allows(b)
        })
    }

    pub fn could_exist_in_terrain_column(&mut self, x: i32, z: i32) -> bool {
        let (lo, hi) = (self.min_y - 1, self.max_y());
        self.could_exist_in_column(x, z, lo, hi)
    }

    pub fn could_exist_on_top_of_chunk_center(&mut self) -> bool {
        let (x, z) = (self.cx * 16 + 8, self.cz * 16 + 8);
        self.could_exist_in_terrain_column(x, z)
    }

    /// `getFirstFreeHeight`.
    pub fn first_free_height(&self, x: i32, z: i32, hm: Hm) -> i32 {
        // (What there is yet is stone, water or lava, and any map but the ocean floor's counts all three.)
        self.g.first_free_height(x, z, !matches!(hm, Hm::OceanFloorWg | Hm::OceanFloor))
    }

    /// `getFirstOccupiedHeight`.
    pub fn first_occupied_height(&self, x: i32, z: i32, hm: Hm) -> i32 {
        self.first_free_height(x, z, hm) - 1
    }

    fn corner_heights(&self, min_x: i32, size_x: i32, min_z: i32, size_z: i32) -> [i32; 4] {
        let h = |x, z| self.first_occupied_height(x, z, Hm::WorldSurfaceWg);
        [h(min_x, min_z), h(min_x, min_z + size_z), h(min_x + size_x, min_z), h(min_x + size_x, min_z + size_z)]
    }

    /// `getMeanFirstOccupiedHeight`.
    pub fn mean_first_occupied_height(&self, min_x: i32, size_x: i32, min_z: i32, size_z: i32) -> i32 {
        let c = self.corner_heights(min_x, size_x, min_z, size_z);
        (c[0] + c[1] + c[2] + c[3]) / 4
    }

    /// `getLowestY` over a box at the chunk's corner.
    pub fn lowest_y(&self, size_x: i32, size_z: i32) -> i32 {
        self.lowest_y_at(self.cx * 16, self.cz * 16, size_x, size_z)
    }

    pub fn lowest_y_at(&self, min_x: i32, min_z: i32, size_x: i32, size_z: i32) -> i32 {
        let c = self.corner_heights(min_x, size_x, min_z, size_z);
        c[0].min(c[1]).min(c[2].min(c[3]))
    }

    /// `onTopOfChunkCenter`: the generation point on the surface at the chunk's middle, if a
    /// valid biome could exist in that column.
    pub fn on_top_of_chunk_center(&mut self, hm: Hm) -> Option<P> {
        if !self.could_exist_on_top_of_chunk_center() {
            return None;
        }
        let (x, z) = (self.cx * 16 + 8, self.cz * 16 + 8);
        Some(P::new(x, self.first_occupied_height(x, z, hm), z))
    }

    /// `onTopOfChunkCenterWithoutBiomeCheck`.
    pub fn on_top_of_chunk_center_unchecked(&self, hm: Hm) -> P {
        let (x, z) = (self.cx * 16 + 8, self.cz * 16 + 8);
        P::new(x, self.first_occupied_height(x, z, hm), z)
    }

    /// The structure's world-generation anchors (`WorldGenerationContext`).
    pub fn anchors(&self) -> super::df::Anchors {
        let a = self.g.settings.anchors();
        super::df::Anchors { min_y: a.min_y.max(self.min_y), height: a.height.min(self.height), sea_level: a.sea_level }
    }
}

// ---------------------------------------------------------------- pieces and starts

/// A piece of a structure start.
pub trait Piece: Send + Sync + std::any::Any {
    fn base(&self) -> &PieceBase;
    fn base_mut(&mut self) -> &mut PieceBase;
    /// The piece's own saved fields (`addAdditionalSaveData`).
    fn save(&self, _tag: &mut Compound) {}
    /// `postProcess`: places the part of the piece inside `cbb` (the chunk being decorated).
    fn place(&mut self, w: &mut Region, g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P);
    fn as_any(&self) -> &dyn std::any::Any;
    /// Whether it may put blocks into chunks beside the ones its box is in.
    fn spills(&self) -> bool {
        false
    }

    fn bb(&self) -> &BoundingBox {
        &self.base().bb
    }
    fn tag(&self) -> Compound {
        let mut c = self.base().tag();
        self.save(&mut c);
        c
    }
}

/// `StructureStart`.
pub struct Start {
    pub structure: usize,
    pub cx: i32,
    pub cz: i32,
    pub references: i32,
    pub pieces: Vec<Box<dyn Piece>>,
    /// Something of it has been built, and its pieces may have learned from that.
    begun: bool,
}

impl Start {
    /// `PiecesContainer.calculateBoundingBox`.
    pub fn pieces_box(&self) -> BoundingBox {
        BoundingBox::encapsulating(self.pieces.iter().map(|p| *p.bb())).unwrap_or(BoundingBox::new(0, 0, 0, 0, 0, 0))
    }

    /// The start's box (`getBoundingBox`: the pieces' box, `adjustBoundingBox`ed).
    pub fn bounding_box(&self) -> BoundingBox {
        let b = self.pieces_box();
        if registry().defs[self.structure].adapt != Adapt::None { b.inflated(12, 12, 12) } else { b }
    }

    /// Whether something of it may come to stand in a chunk its box does not reach, put there by
    /// a piece in the chunk beside that.
    fn spills_into(&self, cx: i32, cz: i32) -> bool {
        self.pieces.iter().any(|p| p.spills() && p.bb().intersects_xz(cx * 16 - 16, cz * 16 - 16, cx * 16 + 31, cz * 16 + 31))
    }

    /// `placeInChunk`.
    pub fn place_in_chunk(&mut self, w: &mut Region, g: &Generator, r: &mut Random, cbb: &BoundingBox) {
        let Some(first) = self.pieces.first() else { return };
        let fb = *first.bb();
        let c = fb.center();
        let ref_pos = P::new(c.x, fb.min_y, c.z);
        for (_i, p) in self.pieces.iter_mut().enumerate() {
            if p.bb().intersects(cbb) {
                self.begun = true;
                #[cfg(test)]
                super::feature::level::TRACE_WHAT.with(|t| *t.borrow_mut() = format!("{} piece {_i} {}", registry().defs[self.structure].id, p.base().ty));
                p.place(w, g, r, cbb, ref_pos);
            }
        }
        match registry().defs[self.structure].ty.as_str() {
            "desert_pyramid" => scattered::desert_pyramid_after_place(self, w, cbb),
            "woodland_mansion" => mansion::after_place(self, w, cbb),
            _ => {}
        }
    }

    /// `StructureStart.loadStaticStart`: a start as a chunk's data has it under the structure's id;
    /// None for one that is nothing (`INVALID`) or can't be read.
    pub fn read(structure: usize, seed: i64, c: &Compound) -> Option<Start> {
        let at = |k: &str| c.int(k).unwrap_or(0) as i32;
        let (cx, cz) = (at("ChunkX"), at("ChunkZ"));
        let saved = c.list("Children")?;
        let ty = registry().defs[structure].ty.as_str();
        // (Of a monument the first piece is enough.)
        let saved = &saved[..if ty == "ocean_monument" { saved.len().min(1) } else { saved.len() }];
        let pieces: Vec<Box<dyn Piece>> = saved.iter().filter_map(|t| if let Tag::Compound(p) = t { read_piece(structure, seed, cx, cz, p) } else { None }).collect();
        (!pieces.is_empty()).then_some(Start { structure, cx, cz, references: at("references"), pieces, begun: false })
    }

    /// `StructureStart.createTag` (saved under the structure's id).
    pub fn tag(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("ChunkX", Tag::Int(self.cx));
        c.insert("ChunkZ", Tag::Int(self.cz));
        c.insert("references", Tag::Int(self.references));
        c.insert("Children", Tag::List(10, self.pieces.iter().map(|p| Tag::Compound(p.tag())).collect()));
        c
    }
}

/// A saved piece of a structure (`StructurePieceType.load`; ids have been written in either case).
fn read_piece(structure: usize, seed: i64, cx: i32, cz: i32, c: &Compound) -> Option<Box<dyn Piece>> {
    let id = c.str("id")?.to_ascii_lowercase();
    let id = id.strip_prefix("minecraft:").unwrap_or(&id);
    let piece = match id {
        "jigsaw" => jigsaw::read(&registry().defs[structure].json, c),
        "orp" => ocean_ruin::read(id, c),
        "iglu" => igloo::read(id, c),
        "rupo" => ruined_portal::read(id, c),
        "ecp" => end_city::read(id, c),
        "wmp" => mansion::read(id, c),
        "shipwreck" => shipwreck::read(id, c),
        "nefos" => nether_fossil::read(id, c),
        "omb" => monument::read(seed, cx, cz, c),
        "tedp" | "tejp" | "tesh" | "btp" => scattered::read(id, c),
        _ if id.starts_with("ms") => mineshaft::read(id, c),
        _ if id.starts_with("ne") => fortress::read(id, c),
        _ if id.starts_with("sh") => stronghold::read(id, c),
        _ => None,
    };
    let depth = c.int("GD").unwrap_or(0) as i32;
    let piece = piece.map(|mut p| {
        p.base_mut().gen_depth = depth;
        p
    });
    if piece.is_none() {
        log::warn!("a saved piece {id} of a structure at chunk {cx} {cz} can't be read");
    }
    piece
}

/// Builds the pieces of one structure at a chunk, if it can start there.
type Builder = fn(&mut Gc) -> Option<Vec<Box<dyn Piece>>>;

/// The generator for a structure type, if ported.
fn builder(ty: &str) -> Option<Builder> {
    Some(match ty {
        "desert_pyramid" => scattered::desert_pyramid,
        "jungle_temple" => scattered::jungle_temple,
        "swamp_hut" => scattered::swamp_hut,
        "buried_treasure" => scattered::buried_treasure,
        "mineshaft" => mineshaft::generate,
        "igloo" => igloo::generate,
        "shipwreck" => shipwreck::generate,
        "ocean_ruin" => ocean_ruin::generate,
        "ruined_portal" => ruined_portal::generate,
        "nether_fossil" => nether_fossil::generate,
        "end_city" => end_city::generate,
        "jigsaw" => jigsaw::generate,
        "stronghold" => stronghold::generate,
        "fortress" => fortress::generate,
        "ocean_monument" => monument::generate,
        "woodland_mansion" => mansion::generate,
        _ => return None,
    })
}

/// `Structure.generate`: one structure's start in a chunk, if the place suits it.
pub fn generate_one(g: &Generator, d: usize, cx: i32, cz: i32) -> Option<Start> {
    let def = &registry().defs[d];
    let build = builder(&def.ty)?;
    let mut gc = Gc::new(g, def, cx, cz);
    let pieces = build(&mut gc)?;
    (!pieces.is_empty()).then_some(Start { structure: d, cx, cz, references: 0, pieces, begun: false })
}

/// `StructureSet.tryGenerateStartInChunk`.
pub fn try_generate(g: &Generator, set: usize, cx: i32, cz: i32) -> Option<Start> {
    let reg = registry();
    let s = &reg.sets[set];
    let generate = |d: usize| generate_one(g, d, cx, cz);
    if s.entries.len() == 1 {
        return generate(s.entries[0].0);
    }
    let mut options = s.entries.clone();
    let mut r = Random::legacy(0);
    r.set_large_feature_seed(g.seed, cx, cz);
    let mut total: i32 = options.iter().map(|e| e.1).sum();
    while !options.is_empty() {
        let mut choice = r.next_int_bound(total);
        let mut index = 0;
        for o in &options {
            choice -= o.1;
            if choice < 0 {
                break;
            }
            index += 1;
        }
        let (d, w) = options[index];
        if let Some(start) = generate(d) {
            return Some(start);
        }
        options.remove(index);
        total -= w;
    }
    None
}

/// `Structure.generate` as `/place structure` calls it: any biome passes.
pub fn generate_anywhere(g: &Generator, d: usize, cx: i32, cz: i32) -> Option<Start> {
    let def = &registry().defs[d];
    let build = builder(&def.ty)?;
    let mut gc = Gc::new(g, def, cx, cz);
    gc.any_biome = true;
    let pieces = build(&mut gc)?;
    (!pieces.is_empty()).then_some(Start { structure: d, cx, cz, references: 0, pieces, begun: false })
}

/// The structure starts of a chunk (`createStructures`): at most one per structure (a later
/// set's start replaces an earlier one of the same structure, as in vanilla's map).
#[cfg(test)]
pub fn starts(g: &Generator, state: &State, cx: i32, cz: i32) -> Vec<Start> {
    starts_of_steps(g, state, cx, cz, u32::MAX)
}

/// `starts` for the structures that show with the generation steps in `steps` (`Def::shows`).
/// Each structure set is placed and picks its structure by itself, so the starts that are
/// made are the ones `starts` makes.
pub fn starts_of_steps(g: &Generator, state: &State, cx: i32, cz: i32, steps: u32) -> Vec<Start> {
    let reg = registry();
    let wanted = |d: usize| reg.defs[d].shows(steps);
    let mut out: Vec<Start> = Vec::new();
    for &set in &state.possible {
        if steps != u32::MAX && !reg.sets[set].entries.iter().any(|e| wanted(e.0)) {
            continue;
        }
        if state.is_structure_chunk(g, set, cx, cz) {
            if let Some(s) = try_generate(g, set, cx, cz).filter(|s| wanted(s.structure)) {
                match out.iter_mut().find(|o| o.structure == s.structure) {
                    Some(o) => *o = s,
                    None => out.push(s),
                }
            }
        }
    }
    out
}

/// The starts in a chunk's `structures.starts`, those of the generation steps in `steps`.
pub fn saved_starts(g: &Generator, saved: &Compound, steps: u32) -> Vec<Start> {
    let reg = registry();
    let read = |(id, s): &(String, Tag)| {
        let d = reg.def(strip(id)).filter(|&d| reg.defs[d].shows(steps))?;
        Start::read(d, g.seed, s.as_compound()?)
    };
    saved.0.iter().filter_map(read).collect()
}

/// A start, shared by every chunk it reaches (pieces keep state between chunks, like the
/// height a swamp hut settled on).
pub type Shared = std::sync::Arc<std::sync::Mutex<Start>>;

/// The structure starts of a world's chunks, made once per chunk on first use (vanilla's
/// STRUCTURE_STARTS step) and shared by every chunk they reach. Any thread may ask; a chunk
/// asked for by two threads at once is made by one while the other waits.
pub struct Store {
    /// The generation steps whose structures are made (a bit each; all of them for a world's
    /// real chunks).
    steps: u32,
    /// (Every chunk of land asks for 289 of them, so finding one has to be quick.)
    map: std::sync::Mutex<rustc_hash::FxHashMap<(i32, i32), std::sync::Arc<StartCell>>>,
    /// Explorer map references to starts, by start chunk and structure. Vanilla keeps them in
    /// the half-generated chunk it saves at STRUCTURE_STARTS; Flint makes no such chunks, so
    /// the world saves this list and every start made from it gets its count back.
    map_refs: std::sync::Mutex<std::collections::HashMap<(i32, i32, usize), i32>>,
    map_refs_dirty: std::sync::atomic::AtomicBool,
    /// The starts there are, by squares of `PATCH` chunks (`near`).
    patches: std::sync::Mutex<std::collections::HashMap<(i32, i32), std::sync::Arc<OnceLock<Starts>>>>,
}

/// The chunks that have starts, and those.
pub type Starts = std::collections::HashMap<(i32, i32), Vec<Shared>>;

/// Chunks along a side of a patch.
const PATCH: i32 = 16;

/// The starts of one chunk.
#[derive(Default)]
struct StartCell {
    starts: OnceLock<Vec<Shared>>,
    /// Somebody makes them.
    taken: std::sync::atomic::AtomicBool,
}

impl Store {
    pub fn new() -> Self {
        Self::of_steps(u32::MAX)
    }

    /// A store that makes only the structures of the generation steps whose bit is set
    /// (surface chunks: the structures that stand on the ground).
    pub fn of_steps(steps: u32) -> Self {
        Store { steps, map: Default::default(), map_refs: Default::default(), map_refs_dirty: Default::default(), patches: Default::default() }
    }

    /// The starts of chunk (cx, cz).
    pub fn starts(&self, g: &Generator, cx: i32, cz: i32) -> Vec<Shared> {
        if g.own.as_ref().is_some_and(|o| o.is_back()) {
            self.map.lock().unwrap().clear();
            self.patches.lock().unwrap().clear();
        }
        let cell = self.map.lock().unwrap().entry((cx, cz)).or_default().clone();
        self.starts_of(&cell, g, cx, cz).clone()
    }

    /// A chunk's starts: those it was saved with, or else new ones.
    fn first_starts(&self, g: &Generator, cx: i32, cz: i32) -> Vec<Start> {
        let past = g.past();
        if let Some(saved) = past.as_ref().filter(|p| !p.all_new()).and_then(|p| p.starts(cx, cz)) {
            return saved_starts(g, &saved, self.steps);
        }
        let mut list = starts_of_steps(g, g.structure_state(), cx, cz, self.steps);
        if !list.is_empty()
            && let Some(saved) = past.and_then(|p| p.starts(cx, cz))
        {
            for s in saved_starts(g, &saved, self.steps) {
                if let Some(o) = list.iter_mut().find(|o| o.structure == s.structure) {
                    *o = s;
                }
            }
        }
        list
    }

    fn starts_of<'a>(&self, cell: &'a StartCell, g: &Generator, cx: i32, cz: i32) -> &'a Vec<Shared> {
        cell.starts.get_or_init(|| {
            cell.taken.store(true, std::sync::atomic::Ordering::Relaxed);
            let mut list = self.first_starts(g, cx, cz);
            let refs = self.map_refs.lock().unwrap();
            if !refs.is_empty() {
                for s in &mut list {
                    if let Some(&n) = refs.get(&(cx, cz, s.structure)) {
                        s.references = s.references.max(n);
                    }
                }
            }
            drop(refs);
            list.into_iter().map(|s| std::sync::Arc::new(std::sync::Mutex::new(s))).collect()
        })
    }

    /// One more explorer map points at the start of `structure` in chunk (cx, cz), whose chunk
    /// is not generated yet: the start counts it, and the world saves it. The new count.
    pub fn add_map_reference(&self, g: &Generator, cx: i32, cz: i32, structure: usize) -> Option<i32> {
        let s = self.start_of(g, cx, cz, structure)?;
        let n = {
            let mut s = s.lock().unwrap();
            s.references += 1;
            s.references
        };
        self.map_refs.lock().unwrap().insert((cx, cz, structure), n);
        self.map_refs_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        Some(n)
    }

    /// The explorer map references recorded for a start (0 if none).
    pub fn map_references(&self, cx: i32, cz: i32, structure: usize) -> i32 {
        self.map_refs.lock().unwrap().get(&(cx, cz, structure)).copied().unwrap_or(0)
    }

    /// Take the saved list back (`refs_tag`'s format), before any start is made.
    pub fn load_map_references(&self, c: &Compound) {
        let reg = registry();
        let mut refs = self.map_refs.lock().unwrap();
        for e in c.list("references").into_iter().flatten() {
            let Tag::Compound(e) = e else { continue };
            let Some(d) = e.str("structure").and_then(|n| reg.def(n.strip_prefix("minecraft:").unwrap_or(n))) else { continue };
            let (Some(x), Some(z), Some(n)) = (e.int("x"), e.int("z"), e.int("references")) else { continue };
            refs.insert((x as i32, z as i32, d), n as i32);
        }
    }

    /// The list to save, when it changed since the last call.
    pub fn take_map_references_tag(&self) -> Option<Compound> {
        if !self.map_refs_dirty.swap(false, std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let reg = registry();
        let refs = self.map_refs.lock().unwrap();
        let mut keys: Vec<_> = refs.iter().collect();
        keys.sort();
        let list = keys
            .into_iter()
            .map(|(&(x, z, d), &n)| {
                let mut e = Compound::new();
                e.insert("x", Tag::Int(x));
                e.insert("z", Tag::Int(z));
                e.insert("structure", Tag::String(reg.defs[d].full_id()));
                e.insert("references", Tag::Int(n));
                Tag::Compound(e)
            })
            .collect();
        let mut c = Compound::new();
        c.insert("references", Tag::List(10, list));
        Some(c)
    }

    /// The starts whose box reaches chunk (cx, cz) (STRUCTURE_REFERENCES).
    pub fn references(&self, g: &Generator, cx: i32, cz: i32) -> Vec<(usize, Vec<Shared>)> {
        let cells = self.cells(g, || around_for_references(cx, cz));
        let mut cells = cells.iter();
        chunk_references(cx, cz, |x, z| self.starts_of(cells.next().unwrap(), g, x, z).clone())
    }

    /// Whether anything of a structure may stand in chunk (cx, cz): the box of one reaches it, or
    /// a piece in a chunk beside it puts blocks there (the ground around a ruined portal, or a
    /// tree among the pieces of a structure that has no room added around it).
    pub fn touch(&self, g: &Generator, cx: i32, cz: i32) -> bool {
        // (A chunk beside this one builds what starts up to 8 chunks from there.)
        let around = || around(cx, cz, 9);
        self.cells(g, around).iter().zip(around()).any(|(cell, (x, z))| {
            self.starts_of(cell, g, x, z).iter().any(|s| {
                let s = s.lock().unwrap();
                let near = (x - cx).abs() <= 8 && (z - cz).abs() <= 8;
                near && s.bounding_box().intersects_xz(cx * 16, cz * 16, cx * 16 + 15, cz * 16 + 15) || s.spills_into(cx, cz)
            })
        })
    }

    /// The cells of some chunks, with the starts in them.
    fn cells<I: Iterator<Item = (i32, i32)>>(&self, g: &Generator, chunks: impl Fn() -> I) -> Vec<std::sync::Arc<StartCell>> {
        let cells: Vec<_> = {
            let mut map = self.map.lock().unwrap();
            chunks().map(|at| map.entry(at).or_default().clone()).collect()
        };
        // Neighbours need nearly the same ones, often at the same time: whoever comes second
        // makes others first instead of waiting for this one.
        for (cell, (x, z)) in cells.iter().zip(chunks()) {
            if cell.starts.get().is_none() && !cell.taken.swap(true, std::sync::atomic::Ordering::Relaxed) {
                self.starts_of(cell, g, x, z);
            }
        }
        cells
    }

    /// The starts within 8 chunks of a square of `side` chunks from (cx, cz), which are all that can
    /// reach it. For land that is looked at from afar: it is wide, and nearly all of it has none, so
    /// they are looked for where the sets may have one and not in every chunk.
    pub fn near(&self, g: &Generator, cx: i32, cz: i32, side: i32) -> Starts {
        let mut out = Starts::new();
        let patches = |from: i32| (from - 8).div_euclid(PATCH)..=(from + side + 7).div_euclid(PATCH);
        for px in patches(cx) {
            for pz in patches(cz) {
                let patch = self.patches.lock().unwrap().entry((px, pz)).or_default().clone();
                let there = patch.get_or_init(|| self.look_for_starts(g, px * PATCH, pz * PATCH));
                let near = |&(x, z): &(i32, i32)| (cx - 8..cx + side + 8).contains(&x) && (cz - 8..cz + side + 8).contains(&z);
                out.extend(there.iter().filter(|(at, _)| near(at)).map(|(at, s)| (*at, s.clone())));
            }
        }
        out
    }

    /// The chunks of a square (`near`) that structures reach, and those.
    pub fn references_in(&self, g: &Generator, cx: i32, cz: i32, side: i32) -> Vec<((i32, i32), Vec<(usize, Vec<Shared>)>)> {
        let near = self.near(g, cx, cz, side);
        if near.is_empty() {
            return Vec::new();
        }
        let boxes: Vec<BoundingBox> = near.values().flatten().map(|s| s.lock().unwrap().bounding_box()).collect();
        (0..side * side)
            .map(|i| (cx + i % side, cz + i / side))
            .filter(|(x, z)| boxes.iter().any(|b| b.intersects_xz(x * 16, z * 16, x * 16 + 15, z * 16 + 15)))
            .map(|(x, z)| ((x, z), chunk_references(x, z, |x, z| near.get(&(x, z)).cloned().unwrap_or_default())))
            .filter(|(_, refs)| !refs.is_empty())
            .collect()
    }

    fn look_for_starts(&self, g: &Generator, x0: i32, z0: i32) -> Starts {
        let mut places = std::collections::BTreeSet::new();
        let state = g.structure_state();
        for &set in &state.possible {
            let s = &registry().sets[set];
            if self.steps != u32::MAX && !s.entries.iter().any(|e| registry().defs[e.0].shows(self.steps)) {
                continue;
            }
            // One in each cell of a spread, and of the rest nothing is known beforehand.
            let apart = if let Placement::Spread { spacing, .. } = s.placement { spacing.max(1) } else { 1 };
            let cells = |from: i32| (from.div_euclid(apart)..=(from + PATCH - 1).div_euclid(apart)).map(move |c| c * apart);
            for x in cells(x0) {
                for z in cells(z0) {
                    let (x, z) = state.spread_chunk(s, x, z);
                    if (x0..x0 + PATCH).contains(&x) && (z0..z0 + PATCH).contains(&z) && !places.contains(&(x, z)) && state.is_structure_chunk(g, set, x, z) {
                        places.insert((x, z));
                    }
                }
            }
        }
        let starts = |(x, z)| ((x, z), self.first_starts(g, x, z).into_iter().map(|s| std::sync::Arc::new(std::sync::Mutex::new(s))).collect::<Vec<_>>());
        places.into_iter().map(starts).filter(|(_, s)| !s.is_empty()).collect()
    }

    /// Forget the starts of the patches nobody looks at: `keep` is asked for the middle chunk of each.
    pub fn trim(&self, keep: impl Fn(i32, i32) -> bool) {
        self.patches.lock().unwrap().retain(|(x, z), _| keep(x * PATCH + PATCH / 2, z * PATCH + PATCH / 2));
    }

    /// Forget the starts of the chunks that `near` does not want, or a server keeps those of every
    /// chunk it ever made. They come out the same when they are made again. What the pieces of one
    /// learned while it was built is saved with its chunk: one that is built in part stays until
    /// `saved` finds it there.
    pub fn forget(&self, near: impl Fn(i32, i32) -> bool, saved: impl Fn(i32, i32) -> bool) {
        use std::sync::Arc;
        let mut begun = Vec::new();
        self.map.lock().unwrap().retain(|&(x, z), cell| {
            // (Whoever has the cell is about to use it.)
            if near(x, z) || Arc::strong_count(cell) > 1 {
                return true;
            }
            let used = |s: &Shared| Arc::strong_count(s) > 1 || s.try_lock().is_ok_and(|s| s.begun);
            let stays = cell.starts.get().is_some_and(|l| l.iter().any(used));
            if stays {
                begun.push((x, z));
            }
            stays
        });
        begun.retain(|&(x, z)| saved(x, z));
        let mut map = self.map.lock().unwrap();
        for at in begun {
            if let std::collections::hash_map::Entry::Occupied(e) = map.entry(at)
                && Arc::strong_count(e.get()) == 1
                && e.get().starts.get().is_some_and(|l| l.iter().all(|s| Arc::strong_count(s) == 1))
            {
                e.remove();
            }
        }
        if map.capacity() > 4096 && map.len() * 4 < map.capacity() {
            map.shrink_to_fit();
        }
    }

    /// The start of `structure` made in chunk (cx, cz), if there is one.
    pub fn start_of(&self, g: &Generator, cx: i32, cz: i32, structure: usize) -> Option<Shared> {
        self.starts(g, cx, cz).into_iter().find(|s| s.lock().unwrap().structure == structure)
    }

    /// Chunks whose starts are held.
    pub fn len(&self) -> usize {
        self.map.lock().unwrap().len()
    }

    /// The chunk's saved "structures" compound (`ChunkSerializer.packStructureData`): its own
    /// starts and its references. A start's own "references" count is the maps pointing at
    /// it (`StructureStart.references`), not the chunks it reaches.
    pub fn chunk_tag(&self, g: &Generator, cx: i32, cz: i32) -> Compound {
        let reg = registry();
        let mut starts_tag = Compound::new();
        for s in self.starts(g, cx, cz) {
            let s = s.lock().unwrap();
            starts_tag.insert(reg.defs[s.structure].full_id(), Tag::Compound(s.tag()));
        }
        let mut refs_tag = Compound::new();
        for (structure, list) in self.references(g, cx, cz) {
            let mut keys = Vec::with_capacity(list.len());
            for s in &list {
                let s = s.lock().unwrap();
                keys.push(pack(s.cx, s.cz));
            }
            if !keys.is_empty() {
                refs_tag.insert(reg.defs[structure].full_id(), Tag::LongArray(keys));
            }
        }
        let mut c = Compound::new();
        c.insert("starts", Tag::Compound(starts_tag));
        c.insert("References", Tag::Compound(refs_tag));
        c
    }
}

/// `ChunkPos.pack`.
pub fn pack(cx: i32, cz: i32) -> i64 {
    (cx as u32 as i64) | ((cz as u32 as i64) << 32)
}

/// fastutil `HashCommon.mix`.
fn mix(x: i64) -> i64 {
    let h = x.wrapping_mul(0x9E37_79B9_7F4A_7C15u64 as i64);
    let h = h ^ ((h as u64) >> 32) as i64;
    h ^ ((h as u64) >> 16) as i64
}

/// The order a fastutil `LongOpenHashSet` (default size) iterates `keys` in, added in that
/// order: open addressing with linear probing, read from the last slot down, 0 first.
pub fn long_set_order(keys: impl IntoIterator<Item = i64>) -> Vec<i64> {
    fn array_size(expected: usize) -> usize {
        ((expected as f64 / 0.75).ceil() as usize).next_power_of_two().max(2)
    }
    fn insert(table: &mut [i64], k: i64) -> bool {
        let mask = table.len() - 1;
        let mut pos = (mix(k) as i32 as usize) & mask;
        while table[pos] != 0 {
            if table[pos] == k {
                return false;
            }
            pos = (pos + 1) & mask;
        }
        table[pos] = k;
        true
    }
    let mut table = vec![0i64; 32];
    let mut max_fill = 24;
    let mut has_zero = false;
    let mut size = 0usize;
    for k in keys {
        let added = if k == 0 { !std::mem::replace(&mut has_zero, true) } else { insert(&mut table, k) };
        if !added {
            continue;
        }
        size += 1;
        if size - 1 >= max_fill {
            let n = array_size(size + 1);
            let mut fresh = vec![0i64; n];
            for &old in table.iter().rev() {
                if old != 0 {
                    insert(&mut fresh, old);
                }
            }
            table = fresh;
            max_fill = ((n as f64 * 0.75).ceil() as usize).min(n - 1);
        }
    }
    let mut out = Vec::with_capacity(size);
    if has_zero {
        out.push(0);
    }
    out.extend(table.iter().rev().filter(|&&k| k != 0));
    out
}

/// The chunks whose structures may reach chunk (cx, cz), in the order vanilla looks at them.
fn around_for_references(cx: i32, cz: i32) -> impl Iterator<Item = (i32, i32)> {
    around(cx, cz, 8)
}

fn around(cx: i32, cz: i32, r: i32) -> impl Iterator<Item = (i32, i32)> {
    (cx - r..=cx + r).flat_map(move |x| (cz - r..=cz + r).map(move |z| (x, z)))
}

/// `createReferences` and `startsForStructure` for one chunk: per structure, the starts
/// within 8 chunks whose box reaches the chunk, in the order vanilla's reference set
/// iterates them (which is the order they are placed in).
pub fn chunk_references(cx: i32, cz: i32, mut starts_at: impl FnMut(i32, i32) -> Vec<Shared>) -> Vec<(usize, Vec<Shared>)> {
    let mut per: Vec<(usize, Vec<(i64, Shared)>)> = Vec::new();
    for (sx, sz) in around_for_references(cx, cz) {
        for s in starts_at(sx, sz) {
            let (structure, reaches) = {
                let st = s.lock().unwrap();
                (st.structure, st.bounding_box().intersects_xz(cx * 16, cz * 16, cx * 16 + 15, cz * 16 + 15))
            };
            if !reaches {
                continue;
            }
            match per.iter_mut().find(|e| e.0 == structure) {
                Some(e) => e.1.push((pack(sx, sz), s)),
                None => per.push((structure, vec![(pack(sx, sz), s)])),
            }
        }
    }
    per.into_iter()
        .map(|(structure, list)| {
            let order = long_set_order(list.iter().map(|e| e.0));
            (structure, order.iter().map(|k| list.iter().find(|e| e.0 == *k).unwrap().1.clone()).collect())
        })
        .collect()
}

/// Per decoration step, the structures placed in it, in registry order (`structuresByStep`).
pub fn by_step() -> &'static Vec<Vec<usize>> {
    static BY_STEP: OnceLock<Vec<Vec<usize>>> = OnceLock::new();
    BY_STEP.get_or_init(|| {
        let reg = registry();
        let mut v: Vec<Vec<usize>> = vec![Vec::new(); STEPS.len()];
        for (i, d) in reg.defs.iter().enumerate() {
            v[d.step].push(i);
        }
        v
    })
}

/// All the structures that reach a chunk, step by step.
pub fn place_all(g: &Generator, w: &mut Region, refs: &[(usize, Vec<Shared>)]) {
    let mut random = Random::worldgen_xoro(0);
    let seed = random.set_decoration_seed(w.seed, w.cx * 16, w.cz * 16);
    (0..STEPS.len()).for_each(|step| place_step(g, w, refs, step, &mut random, seed));
}

/// The structure part of one decoration step: every structure of the step, in registry
/// order, with the feature seed of its index, places its starts that reach the chunk.
pub fn place_step(g: &Generator, w: &mut Region, refs: &[(usize, Vec<Shared>)], step: usize, random: &mut Random, decoration_seed: i64) {
    let Some(list) = by_step().get(step) else { return };
    let cbb = BoundingBox::new(w.cx * 16, w.min_y + 1, w.cz * 16, w.cx * 16 + 15, w.min_y + w.height - 1, w.cz * 16 + 15);
    for (index, &d) in list.iter().enumerate() {
        random.set_feature_seed(decoration_seed, index as i32, step as i32);
        if let Some((_, starts)) = refs.iter().find(|e| e.0 == d) {
            #[cfg(test)]
            if let Ok(v) = std::env::var("FLINT_RNG") {
                let parts: Vec<&str> = v.split(',').collect();
                let on = parts[0] == strip(&registry().defs[d].id) && parts[1].parse() == Ok(w.cx) && parts[2].parse() == Ok(w.cz);
                super::rand::TRACE_RNG.with(|t| t.set(on));
            }
            for s in starts {
                s.lock().unwrap().place_in_chunk(w, g, random, &cbb);
            }
            #[cfg(test)]
            super::rand::TRACE_RNG.with(|t| t.set(false));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::world::worldgen::biome;

    fn overworld(seed: i64) -> Generator {
        Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384).unwrap()
    }

    /// `first_free_height` against vanilla's getFirstFreeHeight (GenDump heights).
    #[test]
    fn heights_match_vanilla() {
        let Ok(text) = std::fs::read_to_string("/tmp/gd/heights.txt") else { return };
        let g = overworld(12345);
        let mut bad = 0;
        let mut n = 0;
        for l in text.lines() {
            let v: Vec<i32> = l.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
            let (ws, of) = (g.first_free_height(v[0], v[1], true), g.first_free_height(v[0], v[1], false));
            n += 1;
            if (ws, of) != (v[2], v[3]) {
                bad += 1;
                if bad < 10 {
                    eprintln!("{} {}: ours {ws} {of}, vanilla {} {}", v[0], v[1], v[2], v[3]);
                }
            }
        }
        assert_eq!(bad, 0, "{bad} of {n} columns differ");
    }

    /// Strongholds are looked for one by one, when somebody needs one: each is in reach of its
    /// spot, found by the chunks around it, and the nearest one is the nearest of all of them.
    #[test]
    fn strongholds_are_found_when_needed() {
        let set = registry().set("strongholds").unwrap();
        let def = registry().def("stronghold").unwrap();
        for seed in [12345, -777] {
            let g = overworld(seed);
            let state = g.structure_state();
            // (Before any other was looked for.)
            for origin in [[0, 64, 0], [9000, 64, -4000], [-20000, 64, 23000]] {
                let found = locate::find_nearest(&g, &[def], origin, 100, &mut |_, _| true).unwrap().0;
                let rings = State::new(&g.source, seed);
                let rings = rings.rings(set).unwrap();
                let settled = state.rings(set).unwrap().list.iter().filter(|p| p.found.get().is_some()).count();
                assert!(settled < 80, "{settled} of 128 looked for");
                rings.look_for(&g, rings.list.iter());
                let d = |c: (i32, i32)| ((c.0 * 16 + 8 - origin[0]) as i64).pow(2) + ((c.1 * 16 + 8 - origin[2]) as i64).pow(2);
                let nearest = rings.list.iter().map(|p| rings.place(&g, p)).min_by_key(|&c| d(c)).unwrap();
                assert_eq!((found[0] >> 4, found[2] >> 4), nearest, "from {origin:?} with seed {seed}");
            }
            let rings = state.rings(set).unwrap();
            assert_eq!(rings.list.len(), 128);
            rings.look_for(&g, rings.list.iter());
            let all: Vec<(i32, i32)> = rings.list.iter().map(|p| rings.place(&g, p)).collect();
            for (p, &(cx, cz)) in rings.list.iter().zip(&all) {
                assert!((p.spot.0 - cx).abs() <= RING_REACH && (p.spot.1 - cz).abs() <= RING_REACH, "{:?} -> {cx} {cz}", p.spot);
                for x in cx - 9..=cx + 9 {
                    for z in cz - 9..=cz + 9 {
                        assert_eq!(rings.holds(&g, x, z), all.contains(&(x, z)), "{x} {z}");
                    }
                }
                let (near, far) = p.between(100.0, -50.0);
                let d = ((cx * 16 + 8 - 100) as f64).powi(2) + ((cz * 16 + 8 + 50) as f64).powi(2);
                assert!(near <= d && d <= far);
            }
        }
    }

    /// Every structure's start says the same again once it was saved and read.
    #[test]
    fn starts_read_back() {
        let g = overworld(12345);
        let reg = registry();
        let mut kinds = std::collections::HashSet::new();
        for (d, def) in reg.defs.iter().enumerate() {
            let Some(mut start) = (0..400).find_map(|i| generate_anywhere(&g, d, i * 7 % 101, i * 13)) else { continue };
            start.references = 2;
            let tag = start.tag();
            let mut saved = Compound::new();
            saved.insert(def.full_id(), Tag::Compound(tag.clone()));
            let back = saved_starts(&g, &saved, u32::MAX);
            assert_eq!((back.len(), back[0].structure), (1, d), "{}", def.id);
            assert!(back[0].tag() == tag, "{}: {:?} / {tag:?}", def.id, back[0].tag());
            assert_eq!(back[0].bounding_box(), start.bounding_box(), "{}", def.id);
            kinds.insert(def.ty.clone());
        }
        // (All but the kinds that stand in the Nether and the End.)
        assert!(kinds.len() >= 13, "{kinds:?}");
        let mut none = Compound::new();
        none.insert("minecraft:igloo", Tag::Compound(Compound::of(vec![("id".into(), Tag::String("INVALID".into()))])));
        assert!(saved_starts(&g, &none, u32::MAX).is_empty());
    }

    /// A choice by weights needs a sum that is a number.
    #[test]
    fn weights_have_an_end() {
        let set = |weights: &[i64]| {
            let all: Vec<_> = weights.iter().map(|w| serde_json::json!({"structure": "minecraft:igloo", "weight": w})).collect();
            check_set(&serde_json::json!({"structures": all, "placement": {"type": "minecraft:random_spread", "salt": 1, "spacing": 32, "separation": 8}}))
        };
        assert_eq!(set(&[1, 5]), Ok(()));
        assert_eq!(set(&[i32::MAX as i64 - 1, 1]), Ok(()));
        assert!([&[i32::MAX as i64, 1][..], &[i64::MAX, i64::MAX], &[0]].iter().all(|w| set(w).is_err()));
    }

    /// Stronghold ring positions against GenDump rings.
    #[test]
    fn rings_match_vanilla() {
        let Ok(text) = std::fs::read_to_string("/tmp/gd/rings.txt") else { return };
        let g = overworld(12345);
        let state = State::new(&g.source, 12345);
        let set = registry().set("strongholds").unwrap();
        let t = std::time::Instant::now();
        let rings = state.rings(set).unwrap();
        rings.look_for(&g, rings.list.iter());
        let ours: Vec<(i32, i32)> = rings.list.iter().map(|p| rings.place(&g, p)).collect();
        eprintln!("rings in {:?}", t.elapsed());
        let want: Vec<(i32, i32)> = text
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split(' ').collect();
                (f[2].parse().unwrap(), f[3].parse().unwrap())
            })
            .collect();
        let bad: Vec<_> = ours.iter().zip(&want).enumerate().filter(|(_, (a, b))| a != b).collect();
        assert!(bad.is_empty() && ours.len() == want.len(), "{} of {} differ: {:?}", bad.len(), want.len(), &bad[..bad.len().min(5)]);
    }

    /// Which sets qualify in which chunks (placement, reducers, exclusion zones) and the
    /// starts of ported structure types, against GenDump starts.
    #[test]
    fn starts_match_vanilla() {
        let file = std::env::var("FLINT_STARTS").unwrap_or("/tmp/gd/starts2.txt".into());
        let Ok(text) = std::fs::read_to_string(file).or_else(|_| std::fs::read_to_string("/tmp/gd/starts1.txt")) else { return };
        check_starts(&overworld(12345), &text);
    }

    /// `GenDump starts 12345 /tmp/gd/starts_nether.txt nether x0 z0 x1 z1` (FLINT_STARTS=file).
    #[test]
    #[ignore]
    fn starts_match_vanilla_nether() {
        let file = std::env::var("FLINT_STARTS").unwrap_or("/tmp/gd/starts_nether.txt".into());
        let Ok(text) = std::fs::read_to_string(file) else { return };
        let g = Generator::new("nether", Source::MultiNoise(biome::preset("nether").unwrap()), 12345, 0, 256).unwrap();
        check_starts(&g, &text);
    }

    /// `GenDump starts 12345 /tmp/gd/starts_end.txt end x0 z0 x1 z1` (FLINT_STARTS=file).
    #[test]
    #[ignore]
    fn starts_match_vanilla_end() {
        let file = std::env::var("FLINT_STARTS").unwrap_or("/tmp/gd/starts_end.txt".into());
        let Ok(text) = std::fs::read_to_string(file) else { return };
        let g = Generator::new("end", Source::the_end(), 12345, 0, 256).unwrap();
        check_starts(&g, &text);
    }

    /// The chunks nearest to the middle, up to `r` away, where each structure starts.
    pub(crate) fn nearest_starts(g: &Generator, r: i32) -> std::collections::BTreeMap<String, (i32, i32)> {
        let state = g.structure_state();
        let mut found = std::collections::BTreeMap::new();
        for d in 0..=r {
            for (cx, cz) in (-d..=d).flat_map(|a| [(a, -d), (a, d), (-d, a), (d, a)]) {
                for s in starts(g, state, cx, cz) {
                    found.entry(registry().defs[s.structure].id.clone()).or_insert((cx, cz));
                }
            }
        }
        found
    }

    pub(crate) fn check_starts(g: &Generator, text: &str) {
        let state = State::new(&g.source, g.seed);
        let reg = registry();
        let sets: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("set ")).map(|s| s.trim_start_matches("minecraft:")).collect();
        let ours: Vec<&str> = state.possible.iter().map(|&i| reg.sets[i].id.as_str()).collect();
        assert_eq!(ours, sets);
        // "only minecraft:x" (GENDUMP_SET): the dump covers that set alone
        let only: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("only ")).map(|s| s.trim_start_matches("minecraft:")).collect();
        let mut want = std::collections::BTreeMap::new();
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for l in text.lines() {
            let f: Vec<&str> = l.split(' ').collect();
            if f[0] != "start" && f[0] != "none" {
                continue;
            }
            let (cx, cz): (i32, i32) = (f[1].parse().unwrap(), f[2].parse().unwrap());
            (x0, z0, x1, z1) = (x0.min(cx), z0.min(cz), x1.max(cx), z1.max(cz));
            want.entry((cx, cz)).or_insert_with(Vec::new).push((f[0].to_string(), f[3].to_string(), f.get(4).map(|s| s.to_string())));
        }
        let mut bad = 0;
        let mut checked = 0;
        let mut missing = std::collections::BTreeMap::new();
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                let w = want.get(&(cx, cz)).cloned().unwrap_or_default();
                let mut got_sets = Vec::new();
                for &set in &state.possible {
                    if !only.is_empty() && !only.contains(&reg.sets[set].id.as_str()) {
                        continue;
                    }
                    if state.is_structure_chunk(&g, set, cx, cz) {
                        got_sets.push(set);
                    }
                }
                if got_sets.len() != w.len() {
                    bad += 1;
                    eprintln!("chunk {cx} {cz}: sets {:?}, vanilla {:?}", got_sets.iter().map(|&s| &reg.sets[s].id).collect::<Vec<_>>(), w);
                    continue;
                }
                for (&set, (kind, id, nbt)) in got_sets.iter().zip(&w) {
                    let start = try_generate(&g, set, cx, cz);
                    let ported = reg.sets[set].entries.iter().all(|&(d, _)| builder(&reg.defs[d].ty).is_some());
                    // a start of a ported structure in a set with unported ones (bastions next to
                    // fortresses) still compares: vanilla's earlier picks failed, as ours do
                    let start_ported = kind == "start" && reg.def(id.trim_start_matches("minecraft:")).is_some_and(|d| builder(&reg.defs[d].ty).is_some());
                    if !ported && !start_ported {
                        *missing.entry(reg.sets[set].id.clone()).or_insert(0) += 1;
                        continue;
                    }
                    checked += 1;
                    match (kind.as_str(), start) {
                        ("none", None) => {}
                        ("start", Some(s)) => {
                            let own = &reg.defs[s.structure].id;
                            let name = if own.contains(':') { own.clone() } else { format!("minecraft:{own}") };
                            if &name != id {
                                bad += 1;
                                eprintln!("chunk {cx} {cz}: {name}, vanilla {id}");
                                continue;
                            }
                            let want = decode(nbt.as_deref().unwrap());
                            let got = s.tag();
                            if let Some(d) = diff(&Tag::Compound(want), &Tag::Compound(got), "") {
                                bad += 1;
                                eprintln!("chunk {cx} {cz} {id}: {d}");
                            }
                        }
                        (k, s) => {
                            bad += 1;
                            eprintln!("chunk {cx} {cz}: vanilla {k} {id}, ours {:?}", s.map(|s| reg.defs[s.structure].id.clone()));
                        }
                    }
                }
            }
        }
        eprintln!("checked {checked} starts; not ported yet: {missing:?}");
        assert_eq!(bad, 0);
    }

    fn decode(b64: &str) -> Compound {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        crate::nbt::read_root(&bytes).unwrap()
    }

    /// The first difference between two tags (compound keys compared as sets).
    pub fn diff(a: &Tag, b: &Tag, path: &str) -> Option<String> {
        match (a, b) {
            (Tag::Compound(x), Tag::Compound(y)) => {
                for (k, v) in &x.0 {
                    match y.get(k) {
                        Some(w) => {
                            if let Some(d) = diff(v, w, &format!("{path}.{k}")) {
                                return Some(d);
                            }
                        }
                        None => return Some(format!("{path}.{k} missing (vanilla {v:?})")),
                    }
                }
                for (k, v) in &y.0 {
                    if x.get(k).is_none() {
                        return Some(format!("{path}.{k} extra ({v:?})"));
                    }
                }
                None
            }
            (Tag::List(_, x), Tag::List(_, y)) => {
                if x.len() != y.len() {
                    return Some(format!("{path}: {} entries, vanilla {}", y.len(), x.len()));
                }
                x.iter().zip(y).enumerate().find_map(|(i, (v, w))| diff(v, w, &format!("{path}[{i}]")))
            }
            _ if a == b => None,
            _ => Some(format!("{path}: ours {b:?}, vanilla {a:?}")),
        }
    }
}
