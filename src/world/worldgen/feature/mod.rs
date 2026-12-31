//! Features: the decoration step (`ChunkGenerator.applyBiomeDecoration`) and every
//! configured feature type, ported from vanilla 26.x so that a decorated chunk matches
//! vanilla block for block.
//!
//! A configured feature is a `dyn Place`; a placed feature is a feature plus placement
//! modifiers (`placement.rs`). Both come from the datapack and are parsed once.

pub mod added;
pub mod basic;
pub mod beds;
pub mod cave;
pub mod dripstone;
pub mod level;
pub mod misc;
pub mod nether_end;
pub mod placement;
pub mod predicate;
pub mod sculk;
pub mod shape;
pub mod shape_blocks;
pub mod state;
pub mod survive;
pub mod templates;
pub mod tree;
mod vein;

use super::biome::{BiomeId, Source};
use super::rand::Random;
use crate::data::blocks::registry;
use level::*;
use placement::Placed;
use predicate::*;
use rustc_hash::FxHashMap;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// A configured feature (`Feature.place`).
pub trait Place: Send + Sync {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool;
}

pub type Feature = dyn Place;

/// Feature types not ported yet: they place nothing (listed once in the log).
struct Unported(String);

impl Place for Unported {
    fn place(&self, _: &Features, _: &mut Region, _: &mut Random, _: P) -> bool {
        false
    }
}

// ---------------------------------------------------------------- parsing

/// The feature of a type that there is.
fn known(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    if let Some(f) = basic::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = cave::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = tree::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = misc::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = dripstone::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = sculk::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = nether_end::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = templates::parse(t, v)? {
        return Ok(Some(f));
    }
    if let Some(f) = beds::parse(t, v)? {
        return Ok(Some(f));
    }
    Ok(None)
}

fn parse_type(v: &Value) -> R<Arc<Feature>> {
    let t = ty(v);
    if let Some(f) = known(t, v)? {
        return Ok(f);
    }
    if unported().lock().unwrap().insert(t.to_string()) {
        log::debug!("feature type {t} is not ported yet");
    }
    Ok(Arc::new(Unported(t.to_string())))
}

/// Feature types met that are not ported (they place nothing).
pub fn unported_types() -> Vec<String> {
    let mut v: Vec<String> = unported().lock().unwrap().iter().cloned().collect();
    v.sort();
    v
}

/// Whether there is a type of features of this name.
pub fn has_type(id: &str) -> bool {
    !matches!(known(strip(id), &Value::Null), Ok(None))
}

/// The first feature type in a feature's JSON that is not ported, once it was read.
fn unported_in(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) => {
            let own = m.get("type").and_then(|t| t.as_str()).map(strip).filter(|t| unported().lock().unwrap().contains(*t));
            own.map(String::from).or_else(|| m.values().find_map(unported_in))
        }
        Value::Array(a) => a.iter().find_map(unported_in),
        _ => None,
    }
}

fn unported() -> &'static Mutex<HashSet<String>> {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SEEN.get_or_init(Default::default)
}

/// A configured feature: a registry reference or an inline definition.
pub fn configured(v: &Value) -> R<Arc<Feature>> {
    match v.as_str() {
        Some(id) => configured_ref(id),
        None => parse_type(v),
    }
}

pub fn configured_ref(id: &str) -> R<Arc<Feature>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Feature>>>> = OnceLock::new();
    let id = strip(id).to_string();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(f) = cache.lock().unwrap().get(&id) {
        return Ok(f.clone());
    }
    let j = crate::data::items::datapack_json(&format!("worldgen/feature/{id}")).ok_or_else(|| format!("unknown feature {id}"))?;
    let f = parse_type(&j).map_err(|e| format!("feature {id}: {e}"))?;
    cache.lock().unwrap().insert(id, f.clone());
    Ok(f)
}

fn parse_placed_body(v: &Value, id: Option<u32>) -> R<Arc<Placed>> {
    let feature = configured(field(v, "feature")?)?;
    let mods = match v.get("placement") {
        Some(Value::Array(a)) => a.iter().map(placement::Modifier::parse).collect::<R<Vec<_>>>()?,
        _ => Vec::new(),
    };
    Ok(Arc::new(Placed { id, feature, mods }))
}

/// Placed feature names, by id (ids are handed out as names are first seen).
fn placed_names() -> &'static Mutex<(Vec<String>, HashMap<String, u32>)> {
    static N: OnceLock<Mutex<(Vec<String>, HashMap<String, u32>)>> = OnceLock::new();
    N.get_or_init(Default::default)
}

pub fn placed_id(name: &str) -> u32 {
    let name = strip(name);
    let mut n = placed_names().lock().unwrap();
    if let Some(&i) = n.1.get(name) {
        return i;
    }
    let i = n.0.len() as u32;
    n.0.push(name.to_string());
    n.1.insert(name.to_string(), i);
    i
}

pub fn placed_name(id: u32) -> String {
    placed_names().lock().unwrap().0.get(id as usize).cloned().unwrap_or_default()
}

/// A placed feature: a registry reference or an inline definition.
pub fn placed(v: &Value) -> R<Arc<Placed>> {
    match v.as_str() {
        Some(id) => placed_ref(id),
        None => parse_placed_body(v, None),
    }
}

pub fn placed_ref(id: &str) -> R<Arc<Placed>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Placed>>>> = OnceLock::new();
    let id = strip(id).to_string();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(f) = cache.lock().unwrap().get(&id) {
        return Ok(f.clone());
    }
    let j = if id.starts_with('{') {
        // One a biome spells out in place of naming it (`biome::data`).
        serde_json::from_str(&id).map_err(|e| e.to_string())?
    } else {
        crate::data::items::datapack_json(&format!("worldgen/placed_feature/{id}")).ok_or_else(|| format!("unknown placed feature {id}"))?
    };
    let f = parse_placed_body(&j, Some(placed_id(&id))).map_err(|e| format!("placed feature {id}: {e}"))?;
    cache.lock().unwrap().insert(id, f.clone());
    Ok(f)
}

/// A placed feature holder set: a list, one entry, or a tag.
pub fn placed_list(v: &Value) -> R<Vec<Arc<Placed>>> {
    match v {
        Value::Array(a) => a.iter().map(placed).collect(),
        Value::String(s) if s.starts_with('#') => {
            let ids = crate::data::start_files::tag_ids("worldgen/placed_feature", s).ok_or_else(|| format!("unknown placed feature tag {s}"))?;
            ids.iter().map(|id| placed_ref(id)).collect()
        }
        v => Ok(vec![placed(v)?]),
    }
}

/// A `WeightedList`: entries {"data", "weight"}.
pub fn weighted<T>(v: &Value, mut parse: impl FnMut(&Value) -> R<T>) -> R<Vec<(T, i32)>> {
    v.as_array()
        .ok_or("weighted list")?
        .iter()
        .map(|e| Ok((parse(field(e, "data")?)?, int(e, "weight")?)))
        .collect()
}

/// `WeightedList.getRandom`.
pub fn pick_weighted<'a, T>(list: &'a [(T, i32)], r: &mut Random) -> Option<&'a T> {
    let total: i32 = list.iter().map(|e| e.1).sum();
    if total <= 0 {
        return None;
    }
    let mut n = r.next_int_bound(total);
    for (t, w) in list {
        n -= w;
        if n < 0 {
            return Some(t);
        }
    }
    None
}

// ---------------------------------------------------------------- biome feature lists

/// Placed features of every biome (`BiomeGenerationSettings.features`), by biome id.
pub struct Features {
    /// Per biome, per step: placed feature ids.
    pub steps: Vec<Vec<Vec<u32>>>,
    /// By placed feature id: the biomes that have it (`hasFeature`), a bit for each.
    pub having: FxHashMap<u32, [u64; 4]>,
    /// Parsed placed features by id.
    pub placed: HashMap<u32, Arc<Placed>>,
}

impl Features {
    pub fn get() -> &'static Features {
        static F: OnceLock<Features> = OnceLock::new();
        F.get_or_init(|| {
            let data = super::biome::data();
            let mut steps = Vec::new();
            let mut placed = HashMap::new();
            for (b, d) in data.iter().enumerate() {
                let mut biome_steps = Vec::new();
                for step in &d.features {
                    let mut ids = Vec::new();
                    for name in step {
                        let id = placed_id(name);
                        match placed_ref(name) {
                            Ok(p) => {
                                placed.insert(id, p);
                            }
                            Err(e) => log::warn!("biome {}: {e}", registry().biomes.get(b).map(|x| x.0).unwrap_or("?")),
                        }
                        ids.push(id);
                    }
                    biome_steps.push(ids);
                }
                steps.push(biome_steps);
            }
            Features { having: Self::having(&steps), steps, placed }
        })
    }

    /// A superflat world's features (`FlatLevelGeneratorSettings.adjustGenerationSettings`):
    /// for its biome only the lava lakes (`lakes`), the biome's own features outside the
    /// structure steps (`decoration`), and a fill-layer feature for each layer that does not
    /// block motion (`fills`: height above the world's bottom, block).
    pub fn for_flat(biome: BiomeId, lakes: bool, decoration: bool, fills: &[(i32, u16)]) -> Features {
        const LAKES: usize = 1;
        const UNDERGROUND_STRUCTURES: usize = 3;
        const SURFACE_STRUCTURES: usize = 4;
        const TOP_LAYER_MODIFICATION: usize = 10;
        let g = Features::get();
        let (mut steps, mut placed) = (g.steps.clone(), g.placed.clone());
        let mut list: Vec<Vec<u32>> = vec![Vec::new(); TOP_LAYER_MODIFICATION + 1];
        let mut add = |list: &mut Vec<Vec<u32>>, step: usize, id: u32| {
            if !list[step].contains(&id) {
                list[step].push(id);
            }
        };
        if lakes {
            for name in ["lake_lava_underground", "lake_lava_surface"] {
                match placed_ref(name) {
                    Ok(p) => {
                        let id = placed_id(name);
                        placed.insert(id, p);
                        add(&mut list, LAKES, id);
                    }
                    Err(e) => log::warn!("superflat lakes: {e}"),
                }
            }
        }
        if decoration {
            for (step, ids) in g.steps.get(biome as usize).into_iter().flatten().enumerate() {
                if step == UNDERGROUND_STRUCTURES || step == SURFACE_STRUCTURES || (lakes && step == LAKES) {
                    continue;
                }
                for &id in ids {
                    add(&mut list, step, id);
                }
            }
        }
        for &(height, state) in fills {
            let id = placed_id(&format!("flint:superflat_fill_layer/{height}"));
            placed.insert(id, Arc::new(Placed { id: Some(id), feature: basic::fill_layer(height, state), mods: Vec::new() }));
            add(&mut list, TOP_LAYER_MODIFICATION, id);
        }
        while list.last().is_some_and(|l| l.is_empty()) {
            list.pop();
        }
        if let Some(b) = steps.get_mut(biome as usize) {
            *b = list;
        }
        Features { having: Self::having(&steps), steps, placed }
    }

    /// Which biomes have which features in these lists.
    fn having(steps: &[Vec<Vec<u32>>]) -> FxHashMap<u32, [u64; 4]> {
        let mut having: FxHashMap<u32, [u64; 4]> = FxHashMap::default();
        for (b, steps) in steps.iter().enumerate() {
            for id in steps.iter().flatten() {
                having.entry(*id).or_default()[b / 64] |= 1 << (b % 64);
            }
        }
        having
    }

    /// Nothing grows or lies anywhere: land with structures only.
    pub fn none() -> Features {
        let g = Features::get();
        Features { steps: vec![Vec::new(); g.steps.len()], having: FxHashMap::default(), placed: g.placed.clone() }
    }

    /// The biomes that have a placed feature.
    #[inline]
    pub fn biomes_with(&self, id: u32) -> [u64; 4] {
        self.having.get(&id).copied().unwrap_or_default()
    }
}

/// `FeatureSorter.StepFeatureData` for one biome source: per step, the features in global
/// order and each one's index.
pub struct Decorator {
    pub steps: Vec<(Vec<u32>, HashMap<u32, i32>)>,
    pub possible: [u64; 4],
    /// The biomes' features when they are not vanilla's own (a superflat world).
    features: Option<Box<Features>>,
    /// The biomes whose feature lists contradict each other (a data pack's mistake).
    cycle: Option<Vec<BiomeId>>,
}

/// The features of some biomes as (step, id), sorted so that each biome's list keeps its
/// order. None: there is no such order.
fn feature_order(biomes: &[BiomeId], f: &Features) -> Option<Vec<(usize, u32)>> {
    type Node = (usize, i32);
    // Nodes are (step, first-seen index); edges follow each biome's feature order.
    let mut index: HashMap<u32, i32> = HashMap::new();
    let mut edges: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();
    let mut node_feature: HashMap<Node, u32> = HashMap::new();
    for &b in biomes {
        let mut list = Vec::new();
        for (step, ids) in f.steps[b as usize].iter().enumerate() {
            for &id in ids {
                let n = index.len() as i32;
                let i = *index.entry(id).or_insert(n);
                list.push((step, i));
                node_feature.insert((step, i), id);
            }
        }
        for k in 0..list.len() {
            let e = edges.entry(list[k]).or_default();
            if k + 1 < list.len() {
                e.insert(list[k + 1]);
            }
        }
    }
    // Depth-first topological sort, in node order. True: it came back to where it was.
    fn dfs(n: Node, edges: &BTreeMap<Node, BTreeSet<Node>>, discovered: &mut BTreeSet<Node>, visiting: &mut BTreeSet<Node>, out: &mut Vec<Node>) -> bool {
        if discovered.contains(&n) {
            return false;
        }
        if !visiting.insert(n) {
            return true;
        }
        if let Some(next) = edges.get(&n) {
            for &m in next {
                if dfs(m, edges, discovered, visiting, out) {
                    return true;
                }
            }
        }
        visiting.remove(&n);
        discovered.insert(n);
        out.push(n);
        false
    }
    let mut discovered = BTreeSet::new();
    let mut visiting = BTreeSet::new();
    let mut sorted = Vec::new();
    for &n in edges.keys() {
        if !discovered.contains(&n) && dfs(n, &edges, &mut discovered, &mut visiting, &mut sorted) {
            return None;
        }
    }
    Some(sorted.into_iter().rev().map(|n| (n.0, node_feature[&n])).collect())
}

impl Decorator {
    /// `FeatureSorter.buildFeaturesPerStep` over the source's possible biomes.
    pub fn new(source: &Source) -> Decorator {
        Self::with_features(source, None)
    }

    /// `new` with the biomes' features from `features` (see `Features::for_flat`).
    pub fn with_features(source: &Source, features: Option<Features>) -> Decorator {
        let features = features.map(Box::new);
        let f: &Features = match &features {
            Some(f) => f,
            None => Features::get(),
        };
        let biomes = source.possible_biomes();
        let mut possible = [0u64; 4];
        for &b in &biomes {
            possible[b as usize / 64] |= 1 << (b % 64);
        }
        let mut cycle = None;
        let sorted = feature_order(&biomes, f).unwrap_or_else(|| {
            // Which biomes it takes to go around in a circle, as vanilla works it out.
            let mut involved = biomes.clone();
            loop {
                let before = involved.len();
                let mut i = 0;
                while i < involved.len() {
                    let b = involved.remove(i);
                    if feature_order(&involved, f).is_some() {
                        involved.insert(i, b);
                        i += 1;
                    }
                }
                if involved.len() == before {
                    break;
                }
            }
            cycle = Some(involved);
            Vec::new()
        });
        let max_step = biomes.iter().map(|&b| f.steps[b as usize].len()).max().unwrap_or(0);
        let mut steps = Vec::new();
        for step in 0..max_step {
            let ids: Vec<u32> = sorted.iter().filter(|n| n.0 == step).map(|n| n.1).collect();
            let map = ids.iter().enumerate().map(|(i, &id)| (id, i as i32)).collect();
            steps.push((ids, map));
        }
        Decorator { steps, possible, features, cycle }
    }

    /// Whether the biomes' feature lists agree on an order: `FeatureSorter`'s error if not.
    pub fn check(&self) -> Result<(), String> {
        let Some(c) = &self.cycle else { return Ok(()) };
        let names: Vec<String> = c.iter().map(|&b| crate::data::start_files::full(crate::data::blocks::registry().biomes[b as usize].0)).collect();
        Err(format!("Feature order cycle found, involved sources: [{}]", names.join(", ")))
    }

    /// `applyBiomeDecoration` for the region's centre chunk. `structures` (when structures
    /// are on): the generator and the chunk's references (`structure::chunk_references`).
    pub fn decorate(&self, l: &mut Region, structures: Option<(&super::terrain::Generator, &[(usize, Vec<super::structure::Shared>)])>) {
        self.decorate_steps(l, structures, u32::MAX, &[])
    }

    /// `decorate` for the generation steps whose bit is set in `steps` only. Each feature's
    /// random is seeded from its own index and step, so the features of the steps that do
    /// run land where they would have with every step running. `added`: features no biome has,
    /// each at the end of its step (`added`).
    pub fn decorate_steps(
        &self,
        l: &mut Region,
        structures: Option<(&super::terrain::Generator, &[(usize, Vec<super::structure::Shared>)])>,
        steps: u32,
        added: &[Arc<added::Added>],
    ) {
        let f: &Features = match &self.features {
            Some(f) => f,
            None => Features::get(),
        };
        let (ox, oz) = (l.cx * 16, l.cz * 16);
        let origin = P::new(ox, l.min_y, oz);
        let mut random = Random::worldgen_xoro(0);
        let dec = random.set_decoration_seed(l.seed, ox, oz);
        let mut pal = [0u64; 4];
        for ch in &l.chunks {
            for k in 0..4 {
                pal[k] |= ch.extra.palette[k];
            }
        }
        for k in 0..4 {
            pal[k] &= self.possible[k];
        }
        let biomes: Vec<usize> = (0..256).filter(|&b| pal[b / 64] >> (b % 64) & 1 != 0).collect();
        let total = self.steps.len().max(11);
        let mut todo: Vec<i32> = Vec::new();
        for step in 0..total {
            // (Of a step that does not run there may still be structures: `Def::shows`.)
            if let Some((g, refs)) = structures.filter(|(_, refs)| !refs.is_empty()) {
                super::structure::place_step(g, l, refs, step, &mut random, dec);
            }
            if steps >> step & 1 == 0 {
                continue;
            }
            todo.clear();
            let none = Default::default();
            let (ids, map) = self.steps.get(step).unwrap_or(&none);
            for &b in &biomes {
                if let Some(list) = f.steps[b].get(step) {
                    for id in list {
                        if let Some(&i) = map.get(id) {
                            if !todo.contains(&i) {
                                todo.push(i);
                            }
                        }
                    }
                }
            }
            todo.sort_unstable();
            for &i in &todo {
                let id = ids[i as usize];
                random.set_feature_seed(dec, i, step as i32);
                if let Some(p) = f.placed.get(&id) {
                    #[cfg(test)]
                    level::TRACE_WHAT.with(|w| *w.borrow_mut() = placed_name(id));
                    #[cfg(test)]
                    if let Ok(v) = std::env::var("FLINT_RNG") {
                        let parts: Vec<&str> = v.split(',').collect();
                        let on = parts[0] == placed_name(id) && parts[1].parse() == Ok(l.cx) && parts[2].parse() == Ok(l.cz);
                        super::rand::TRACE_RNG.with(|t| t.set(on));
                    }
                    p.place(f, l, &mut random, origin, true);
                    #[cfg(test)]
                    super::rand::TRACE_RNG.with(|t| t.set(false));
                }
            }
            for a in added.iter().filter(|a| a.step == step) {
                random.set_feature_seed(dec, a.index(), step as i32);
                a.placed.place(f, l, &mut random, origin, false);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::biome::{self, Source};
    use super::super::terrain::{Generator, Proto};
    use crate::data::blocks::registry;
    use std::collections::HashMap;

    /// Terrain for the 7x7 chunks around `c`, then the 5x5 around it decorated row by row
    /// (west to east, north to south), as `GenDump features` does.
    fn decorate_around(g: &Generator, c: (i32, i32)) -> HashMap<(i32, i32), Proto> {
        let mut protos = HashMap::new();
        for dz in -3..=3 {
            for dx in -3..=3 {
                protos.insert((c.0 + dx, c.1 + dz), g.generate(c.0 + dx, c.1 + dz));
            }
        }
        let t = std::time::Instant::now();
        for dz in -2..=2 {
            for dx in -2..=2 {
                let (cx, cz) = (c.0 + dx, c.1 + dz);
                let mut taken: Vec<Proto> = Vec::new();
                for oz in -1..=1 {
                    for ox in -1..=1 {
                        taken.push(protos.remove(&(cx + ox, cz + oz)).unwrap());
                    }
                }
                g.decorate(taken.iter_mut().collect(), None);
                for p in taken {
                    protos.insert((p.cx, p.cz), p);
                }
            }
        }
        eprintln!("25 chunks decorated in {:?}", t.elapsed());
        protos
    }

    /// The palette and each chunk's lines of a `GenDump features` file.
    fn index(text: &str) -> (HashMap<u32, u16>, HashMap<(i32, i32), Vec<&str>>) {
        let mut pal: HashMap<u32, u16> = HashMap::new();
        let mut chunks: HashMap<(i32, i32), Vec<&str>> = HashMap::new();
        for line in text.lines() {
            let mut it = line.splitn(4, ' ');
            let kind = it.next().unwrap();
            if kind == "pal" {
                let id: u32 = it.next().unwrap().parse().unwrap();
                pal.insert(id, super::super::material::block_state(it.next().unwrap()).unwrap());
                continue;
            }
            let cx: i32 = it.next().unwrap().parse().unwrap();
            let cz: i32 = it.next().unwrap().parse().unwrap();
            chunks.entry((cx, cz)).or_default().push(line);
        }
        (pal, chunks)
    }

    fn state_name(s: u16) -> String {
        let r = registry();
        let props: Vec<String> = r.props(s).map(|(k, v)| format!("{k}={v}")).collect();
        if props.is_empty() { r.block_of(s).name.to_string() } else { format!("{}[{}]", r.block_of(s).name, props.join(",")) }
    }

    /// Compares one chunk's blocks and post-processing marks; returns the number of differences.
    fn compare_chunk(p: &Proto, lines: &[&str], pal: &HashMap<u32, u16>, max_kinds: usize) -> usize {
        let mut bad = 0;
        let (cx, cz) = (p.cx, p.cz);
        for line in lines {
            let mut it = line.split(' ');
            let kind = it.next().unwrap();
            let rest: Vec<&str> = it.skip(2).collect();
            match kind {
                "blocks" => {
                    let mut diffs: HashMap<(u16, u16), (usize, (i32, i32, i32))> = HashMap::new();
                    for (i, v) in rest.iter().enumerate() {
                        let want = pal[&v.parse::<u32>().unwrap()];
                        let (x, z, y) = ((i % 16) as i32, ((i / 16) % 16) as i32, i as i32 / 256 + p.min_y);
                        let got = p.block(x, y, z);
                        if got != want {
                            let e = diffs.entry((got, want)).or_insert((0, (x + cx * 16, y, z + cz * 16)));
                            e.0 += 1;
                            bad += 1;
                        }
                    }
                    let mut list: Vec<_> = diffs.into_iter().collect();
                    list.sort_by_key(|e| std::cmp::Reverse(e.1.0));
                    for ((got, want), (n, at)) in list.iter().take(max_kinds) {
                        eprintln!("chunk {cx},{cz}: {n} x got {} want {} (first at {:?})", state_name(*got), state_name(*want), at);
                    }
                }
                "biomes" => {
                    let r = registry();
                    let mut n = 0;
                    let mut first = None;
                    for (i, v) in rest.iter().enumerate() {
                        let (x, z, y) = ((i % 16) as i32, ((i / 16) % 16) as i32, i as i32 / 256 + p.min_y);
                        let got = r.biomes[p.biome(x, y, z) as usize].0;
                        if got.strip_prefix("minecraft:").unwrap_or(got) != *v {
                            n += 1;
                            first.get_or_insert((x + cx * 16, y, z + cz * 16, got.to_string(), v.to_string()));
                        }
                    }
                    if n > 0 {
                        eprintln!("chunk {cx},{cz}: {n} biomes differ, first {first:?}");
                        bad += n;
                    }
                }
                "post" => {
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
                        let missing = want.iter().filter(|w| !got.contains(w)).count();
                        let extra = got.iter().filter(|w| !want.contains(w)).count();
                        eprintln!("chunk {cx},{cz}: post processing differs ({missing} missing, {extra} extra)");
                        bad += 1;
                    }
                }
                _ => {}
            }
        }
        bad
    }

    /// Decorates around each center and compares its 3x3 chunks with the dump.
    /// Takes vanilla's side of exact climate ties from a dump's "noise" lines (the 7x7 around a
    /// center; vanilla's pick depends on its thread). Returns the real noise biome differences.
    fn adopt_tied_biomes(g: &Generator, chunks: &HashMap<(i32, i32), Vec<&str>>, c: (i32, i32)) -> usize {
        let mut bad = 0;
        for dz in -3..=3 {
            for dx in -3..=3 {
                let k = (c.0 + dx, c.1 + dz);
                if let Some(line) = chunks.get(&k).and_then(|l| l.iter().find(|l| l.starts_with("noise "))) {
                    let want: Vec<_> = line.split(' ').skip(3).map(|v| registry().biome(v).unwrap()).collect();
                    let (ties, real) = g.adopt_tied_noise_biomes(k.0, k.1, &want);
                    if ties > 0 || real > 0 {
                        eprintln!("chunk {},{}: {ties} noise biome ties (vanilla's taken), {real} real differences", k.0, k.1);
                    }
                    bad += real;
                }
            }
        }
        bad
    }

    fn compare_centers(g: &Generator, text: &str, centers: &[(i32, i32)], max_kinds: usize) -> usize {
        let (pal, chunks) = index(text);
        let mut bad = 0;
        for &c in centers {
            let mut here = adopt_tied_biomes(g, &chunks, c);
            let protos = decorate_around(g, c);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let k = (c.0 + dx, c.1 + dz);
                    here += compare_chunk(&protos[&k], &chunks[&k], &pal, max_kinds);
                }
            }
            eprintln!("center {},{}: {here} differences", c.0, c.1);
            bad += here;
        }
        bad
    }

    /// `decorate_around` with structures, as `GenDump structures` does: starts within 10
    /// chunks, each decorated chunk's references, structure pieces placed in each step.
    fn decorate_around_structures(g: &Generator, c: (i32, i32)) -> HashMap<(i32, i32), Proto> {
        use super::super::structure::{self, Shared};
        use std::sync::{Arc, Mutex};
        let state = g.structure_state();
        let t = std::time::Instant::now();
        // starts up to 11 chunks away: the 7x7 terrain chunks read references 8 chunks away
        // (All in this thread: in tests every thread has packs' templates of its own.)
        let keys = (-11..=11).flat_map(|dz| (-11..=11).map(move |dx| (c.0 + dx, c.1 + dz)));
        let starts: HashMap<(i32, i32), Vec<Shared>> =
            keys.map(|k| (k, structure::starts(g, state, k.0, k.1).into_iter().map(|s| Arc::new(Mutex::new(s))).collect())).collect();
        eprintln!("starts for {} chunks in {:?}", starts.len(), t.elapsed());
        let mut protos = HashMap::new();
        for dz in -3..=3 {
            for dx in -3..=3 {
                let (cx, cz) = (c.0 + dx, c.1 + dz);
                // FLINT_NO_BEARD: terrain without structure shaping (for GENDUMP_NO_BEARD dumps)
                let beard = if std::env::var("FLINT_NO_BEARD").is_ok() {
                    None
                } else {
                    structure::beard::Beardifier::for_chunk(&structure::chunk_references(cx, cz, |x, z| starts[&(x, z)].clone()), cx, cz)
                };
                protos.insert((cx, cz), g.generate_shaped(cx, cz, beard.as_ref().map(|b| b as &dyn super::super::sampler::FieldSampler)));
            }
        }
        for dz in -2..=2 {
            for dx in -2..=2 {
                let (cx, cz) = (c.0 + dx, c.1 + dz);
                let refs = structure::chunk_references(cx, cz, |x, z| starts[&(x, z)].clone());
                let mut taken: Vec<Proto> = Vec::new();
                for oz in -1..=1 {
                    for ox in -1..=1 {
                        taken.push(protos.remove(&(cx + ox, cz + oz)).unwrap());
                    }
                }
                g.decorate(taken.iter_mut().collect(), Some(&refs));
                for p in taken {
                    protos.insert((p.cx, p.cz), p);
                }
            }
        }
        protos
    }

    /// `GenDump structures 12345 /tmp/gd/struct1.txt overworld $(cat /tmp/gd/struct1.centers)`:
    /// placed structure pieces and terrain shaped around them, block for block. Other dumps:
    /// FLINT_STRUCT=/tmp/gd/base (reads base.txt and base.centers), FLINT_SEED=seed,
    /// FLINT_DIM=nether|end|amplified|large_biomes, FLINT_NO_BEARD=1 for dumps made with GENDUMP_NO_BEARD=1.
    #[test]
    #[ignore]
    fn placed_structures_match_vanilla() {
        let base = std::env::var("FLINT_STRUCT").unwrap_or("/tmp/gd/struct1".into());
        let Ok(text) = std::fs::read_to_string(format!("{base}.txt")) else { return };
        let Ok(list) = std::fs::read_to_string(std::env::var("FLINT_CENTERS").unwrap_or(format!("{base}.centers"))) else { return };
        let seed = std::env::var("FLINT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(12345);
        // FLINT_DIM: overworld (default), nether, end...
        let g = match std::env::var("FLINT_DIM").as_deref() {
            Ok("nether") => Generator::new("nether", Source::MultiNoise(biome::preset("nether").unwrap()), seed, 0, 256),
            Ok("end") => Generator::new("end", Source::the_end(), seed, 0, 256),
            // Or the noise settings of another kind of overworld ("amplified", "large_biomes").
            kind => Generator::new(kind.unwrap_or("overworld"), Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384),
        }
        .unwrap();
        assert_eq!(compare_structures(&g, &text, &list), 0);
    }

    /// The differences from a dump of `GenDump structures` around these centers.
    pub(crate) fn compare_structures(g: &Generator, text: &str, list: &str) -> usize {
        let max_kinds = std::env::var("FLINT_DIFF_KINDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
        let (pal, chunks) = index(text);
        let mut bad = 0;
        for c in centers_of(list) {
            bad += adopt_tied_biomes(g, &chunks, c);
            let protos = decorate_around_structures(g, c);
            let mut here = 0;
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let k = (c.0 + dx, c.1 + dz);
                    here += compare_chunk(&protos[&k], &chunks[&k], &pal, max_kinds);
                }
            }
            eprintln!("center {},{}: {here} differences", c.0, c.1);
            bad += here;
        }
        bad
    }

    fn generator(preset: &str) -> Generator {
        match preset {
            "nether" => Generator::new("nether", Source::MultiNoise(biome::preset("nether").unwrap()), 12345, 0, 256).unwrap(),
            "end" => Generator::new("end", Source::the_end(), 12345, 0, 256).unwrap(),
            _ => Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap(),
        }
    }

    fn centers_of(list: &str) -> Vec<(i32, i32)> {
        list.split_whitespace()
            .map(|c| {
                let (x, z) = c.split_once(',').unwrap();
                (x.parse().unwrap(), z.parse().unwrap())
            })
            .collect()
    }

    /// `GenDump features 12345 /tmp/gd/feat_<preset>.txt <preset> $(cat /tmp/gd/feat_<preset>.centers)`
    /// for the Nether and the End.
    #[test]
    #[ignore]
    fn features_match_vanilla_dimensions() {
        let max_kinds = std::env::var("FLINT_DIFF_KINDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
        let mut bad = 0;
        for preset in ["nether", "end"] {
            let Ok(text) = std::fs::read_to_string(format!("/tmp/gd/feat_{preset}.txt")) else { continue };
            let Ok(list) = std::fs::read_to_string(format!("/tmp/gd/feat_{preset}.centers")) else { continue };
            eprintln!("{preset}:");
            bad += compare_centers(&generator(preset), &text, &centers_of(&list), max_kinds);
        }
        assert_eq!(bad, 0);
    }

    /// Every placed feature of every biome parses, with every feature type ported.
    #[test]
    fn all_biome_features_parse() {
        let mut errors = Vec::new();
        for d in biome::data() {
            for name in d.features.iter().flatten() {
                if let Err(e) = super::placed_ref(name) {
                    errors.push(format!("{name}: {e}"));
                }
            }
        }
        errors.sort();
        errors.dedup();
        assert!(errors.is_empty(), "{errors:#?}");
        let unported = super::unported().lock().unwrap().clone();
        // (But for the one the tests of `added` make up.)
        let unported: Vec<_> = unported.into_iter().filter(|t| t != "volcano").collect();
        assert!(unported.is_empty(), "{unported:?}");
    }

    /// `GenDump features 12345 /tmp/gd/feat1.txt overworld 0,0`
    #[test]
    fn features_match_vanilla() {
        let Ok(text) = std::fs::read_to_string("/tmp/gd/feat1.txt") else { return };
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        assert_eq!(compare_centers(&g, &text, &[(0, 0)], 12), 0);
    }

    /// `GenDump features 12345 /tmp/gd/feat_biomes.txt overworld $(cat /tmp/gd/feat_biomes.centers)`:
    /// one center in each of 27 biomes.
    #[test]
    #[ignore]
    fn features_match_vanilla_biomes() {
        let file = std::env::var("FLINT_FEAT").unwrap_or("/tmp/gd/feat_biomes".into());
        let Ok(text) = std::fs::read_to_string(format!("{file}.txt")) else { return };
        let Ok(list) = std::fs::read_to_string(format!("{file}.centers")) else { return };
        let centers: Vec<(i32, i32)> = list.split_whitespace().map(|c| {
            let (x, z) = c.split_once(',').unwrap();
            (x.parse().unwrap(), z.parse().unwrap())
        }).collect();
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let max_kinds = std::env::var("FLINT_DIFF_KINDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
        assert_eq!(compare_centers(&g, &text, &centers, max_kinds), 0);
    }

    /// Lists a chunk for each surface biome (seed 12345), for picking `GenDump features` centers.
    #[test]
    #[ignore]
    fn biome_sample_chunks() {
        let g = generator(&std::env::var("FLINT_PRESET").unwrap_or_else(|_| "overworld".into()));
        let mut seen: std::collections::BTreeMap<String, (i32, i32)> = Default::default();
        for r in 0i32..120 {
            for cz in -r..=r {
                for cx in -r..=r {
                    if cx.abs() != r && cz.abs() != r || (cx + cz) % 3 != 0 {
                        continue;
                    }
                    let nb = g.noise_biomes(cx * 2, cz * 2);
                    let b = nb.get(2, 16, 2);
                    let name = crate::data::blocks::registry().biomes[b as usize].0.to_string();
                    seen.entry(name).or_insert((cx * 2, cz * 2));
                }
            }
        }
        for (k, v) in &seen {
            eprintln!("{k} {},{}", v.0, v.1);
        }
    }
}

/// How much the order neighbouring chunks are decorated in changes the result: vanilla's
/// own worlds differ the same way between runs, so live worlds can't be compared block for
/// block (GenDump decorates in a fixed order instead).
#[cfg(test)]
mod order_probe {
    use super::super::biome::{self, Source};
    use super::super::terrain::{Generator, Proto};
    use std::collections::HashMap;

    fn run(g: &Generator, c: (i32, i32), order: &[(i32, i32)]) -> HashMap<(i32, i32), Proto> {
        let mut protos = HashMap::new();
        for dz in -3..=3 {
            for dx in -3..=3 {
                protos.insert((c.0 + dx, c.1 + dz), g.generate(c.0 + dx, c.1 + dz));
            }
        }
        for &(dx, dz) in order {
            let (cx, cz) = (c.0 + dx, c.1 + dz);
            let mut taken: Vec<Proto> = Vec::new();
            for oz in -1..=1 {
                for ox in -1..=1 {
                    taken.push(protos.remove(&(cx + ox, cz + oz)).unwrap());
                }
            }
            g.decorate(taken.iter_mut().collect(), None);
            for p in taken {
                protos.insert((p.cx, p.cz), p);
            }
        }
        protos
    }

    #[test]
    #[ignore]
    fn decoration_order_effect() {
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let c = (6, -3);
        let mut fwd = Vec::new();
        for dz in -2..=2 {
            for dx in -2..=2 {
                fwd.push((dx, dz));
            }
        }
        let rev: Vec<_> = fwd.iter().rev().copied().collect();
        let a = run(&g, c, &fwd);
        let b = run(&g, c, &rev);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let k = (c.0 + dx, c.1 + dz);
                let n = a[&k].blocks.iter().zip(b[&k].blocks.iter()).filter(|(x, y)| x != y).count();
                eprintln!("chunk {:?}: {n} blocks differ between orders", k);
            }
        }
    }
}

