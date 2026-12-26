//! Biomes for world generation: the multi-noise climate search (`Climate.RTree`), the
//! overworld/nether/end biome sources, noise biomes (one per 4x4x4 cell) and the per-block
//! biome zoom (`CachedChunkBiomeResolver`), plus the biome data generation needs
//! (temperature, carvers, features).

use super::nearest::Depths;
use super::noise::Simplex;
use super::own_biomes::{self, Takers};
use super::rand::Random;
use super::router::{self, RandomState};
use super::sampler::{Ctx, Sampler};
use super::volume::Volume;
use crate::data::blocks::registry;
use crate::memory::Kept;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, OnceLock};

pub type BiomeId = u8;

// ---------------------------------------------------------------- climate

/// `Climate.quantizeCoord`.
#[inline]
pub fn quantize(v: f32) -> i64 {
    (v * 10000.0) as i64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub min: i64,
    pub max: i64,
}

impl Param {
    #[inline]
    pub fn distance(self, t: i64) -> i64 {
        // (Vanilla's numbers go round too, where a pack's climate is beyond all bounds.)
        let above = t.wrapping_sub(self.max) + 1;
        let below = self.min.wrapping_sub(t);
        if above > 0 { above } else { below.max(0) }
    }
}

/// A `Param` of a parameter point: those are within -2 to 2, 20000 at most when quantized.
/// (There are 7,600 points with seven each, in the list and again in the search tree.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    min: i16,
    max: i16,
}

impl From<Param> for Span {
    fn from(p: Param) -> Span {
        let short = |v: i64| i16::try_from(v).expect("a climate parameter is within -2 to 2");
        Span { min: short(p.min), max: short(p.max) }
    }
}

impl From<Span> for Param {
    #[inline]
    fn from(s: Span) -> Param {
        Param { min: s.min as i64, max: s.max as i64 }
    }
}

impl Span {
    pub(super) fn with(self, o: Span) -> Span {
        Span { min: self.min.min(o.min), max: self.max.max(o.max) }
    }

    fn center(self) -> i64 {
        (self.min as i64 + self.max as i64) / 2
    }

    fn length(self) -> i64 {
        (self.max as i64 - self.min as i64).abs()
    }
}

/// A point in the seven dimensions, or a box around some.
pub(super) type Space = [Span; 7];

/// Its squared distance to a target.
#[inline]
pub(super) fn distance(s: &Space, t: &[i64; 7]) -> i64 {
    let mut d = 0i64;
    for i in 0..7 {
        let v = Param::from(s[i]).distance(t[i]);
        d = d.wrapping_add(v.wrapping_mul(v));
    }
    d
}

/// `distance` if it is below `best`, else any number from `best` up. Most boxes are too far off in
/// one of the first dimensions, and the others need not be looked at then.
#[inline]
fn distance_below(s: &Space, t: &[i64; 7], best: i64) -> i64 {
    let mut d = 0i64;
    for i in 0..7 {
        let v = Param { min: s[i].min as i64, max: s[i].max as i64 }.distance(t[i]);
        d = d.wrapping_add(v.wrapping_mul(v));
        if d >= best {
            break;
        }
    }
    d
}

enum Node {
    Leaf { space: Space, id: u32 },
    Sub { space: Space, children: Box<[Node]> },
}

impl Node {
    fn space(&self) -> &Space {
        match self {
            Node::Leaf { space, .. } | Node::Sub { space, .. } => space,
        }
    }
}

/// `Climate.RTree`: nearest parameter point search, built and searched exactly like vanilla
/// (ties go to the previous result of the same thread, as vanilla's thread-local does).
pub struct RTree {
    /// Made when a biome is first asked for: it takes a few ms, and most servers never open
    /// all the dimensions.
    root: OnceLock<Node>,
    leaves: Box<[(Space, BiomeId)]>,
    /// For whole columns (`nearest`).
    depths: OnceLock<Option<Depths>>,
    key: usize,
}

/// `Climate.RTree.build`. Vanilla sorts and copies whole nodes; here only the numbers of the
/// parameter points move (`Builder`), which comes to the same tree.
fn build(leaves: &[(Space, BiomeId)], per_node: usize) -> Node {
    let keys = leaves.iter().map(|(s, _)| Builder::key(s, 0, false)).collect();
    Builder { leaves, keys, per_node }.node((0..leaves.len() as u32).collect())
}

struct Builder<'a> {
    leaves: &'a [(Space, BiomeId)],
    /// The middles of each point's seven spans: `KEY_BITS` bits each, the first one on top.
    keys: Vec<u128>,
    per_node: usize,
}

/// Enough for every quantized climate value (within -20000..=20000) made positive.
const KEY_BITS: u32 = 18;

impl Builder<'_> {
    /// What nodes are sorted by: their middles, those of dimension `dim` first and the
    /// dimensions after it next.
    fn key(space: &Space, dim: usize, absolute: bool) -> u128 {
        (0..7).fold(0, |k, i| {
            let c = space[(dim + i) % 7].center();
            let c = if absolute { c.abs() } else { c } + (1 << (KEY_BITS - 1));
            debug_assert!((0..1 << KEY_BITS).contains(&c));
            k << KEY_BITS | c as u128
        })
    }

    fn space(&self, of: &[u32]) -> Space {
        let mut all = self.leaves[of[0] as usize].0;
        for &i in &of[1..] {
            for (a, p) in all.iter_mut().zip(&self.leaves[i as usize].0) {
                *a = a.with(*p);
            }
        }
        all
    }

    fn sub(&self, of: &[u32]) -> Node {
        let leaf = |&i: &u32| Node::Leaf { space: self.leaves[i as usize].0, id: i };
        Node::Sub { space: self.space(of), children: of.iter().map(leaf).collect() }
    }

    fn node(&self, mut of: Vec<u32>) -> Node {
        if of.len() <= self.per_node {
            if of.len() > 1 {
                of.sort_by_cached_key(|&i| self.leaves[i as usize].0.iter().map(|p| p.center().abs()).sum::<i64>());
            }
            return match of[..] {
                [one] => Node::Leaf { space: self.leaves[one as usize].0, id: one },
                _ => self.sub(&of),
            };
        }
        let per_node = self.per_node as f64;
        let size = per_node.powf(((of.len() as f64 - 0.01).ln() / per_node.ln()).floor()) as usize;
        let mut best: Option<(i64, usize, Vec<u32>)> = None;
        let mut sorted: Vec<(u128, u32)> = Vec::with_capacity(of.len());
        for dim in 0..7 {
            // (Each sort starts from the order the last one left, as in vanilla.)
            let (low, all) = (KEY_BITS * (7 - dim as u32), (1u128 << (KEY_BITS * 7)) - 1);
            sorted.clear();
            sorted.extend(of.iter().map(|&i| {
                let k = self.keys[i as usize];
                ((k << (KEY_BITS * dim as u32) | k >> low) & all, i)
            }));
            sorted.sort_by_key(|e| e.0);
            of.clear();
            of.extend(sorted.iter().map(|e| e.1));
            let cost: i64 = of.chunks(size).flat_map(|b| self.space(b)).map(Span::length).sum();
            if best.as_ref().is_none_or(|b| b.0 > cost) {
                best = Some((cost, dim, of.clone()));
            }
        }
        let (_, dim, of) = best.unwrap();
        let mut parts: Vec<(u128, &[u32])> = of.chunks(size).map(|b| (Self::key(&self.space(b), dim, true), b)).collect();
        parts.sort_by_key(|p| p.0);
        let space = self.space(&of);
        Node::Sub { space, children: parts.into_iter().map(|(_, b)| self.node(b.to_vec())).collect() }
    }
}

thread_local! {
    /// The last answer of each tree the thread has searched, by the tree's key. (There are few.)
    static LAST: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
}

impl RTree {
    pub fn new(entries: Vec<(Space, BiomeId)>) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        RTree { root: OnceLock::new(), leaves: entries.into(), depths: OnceLock::new(), key: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }
    }

    fn root(&self) -> &Node {
        self.root.get_or_init(|| build(&self.leaves, 19))
    }

    pub(super) fn points(&self) -> &[(Space, BiomeId)] {
        &self.leaves
    }

    /// The points by their depths, unless those are too many.
    pub(super) fn depths(&self) -> Option<&Depths> {
        fn walk(n: &Node, out: &mut Vec<u32>) {
            match n {
                Node::Leaf { id, .. } => out.push(*id),
                Node::Sub { children, .. } => children.iter().for_each(|c| walk(c, out)),
            }
        }
        let depths = self.depths.get_or_init(|| {
            let mut order = Vec::with_capacity(self.leaves.len());
            walk(self.root(), &mut order);
            Depths::new(&self.leaves, &order)
        });
        depths.as_ref()
    }

    /// What this thread's last search came to.
    pub(super) fn last(&self) -> Option<usize> {
        LAST.with(|l| l.borrow().iter().find(|(k, _)| *k == self.key).map(|(_, leaf)| *leaf))
    }

    pub(super) fn set_last(&self, leaf: Option<usize>) {
        let Some(leaf) = leaf else { return };
        LAST.with(|l| {
            let mut l = l.borrow_mut();
            match l.iter_mut().find(|(k, _)| *k == self.key) {
                Some(e) => e.1 = leaf,
                None => l.push((self.key, leaf)),
            }
        })
    }

    fn leaf_distance(&self, i: usize, t: &[i64; 7]) -> i64 {
        distance(&self.leaves[i].0, t)
    }

    /// Puts the nearest point below `n` in `best` (its distance and its number), if it is nearer than what is there.
    fn search_node(&self, n: &Node, t: &[i64; 7], best: &mut (i64, usize)) {
        match n {
            Node::Leaf { space, id } => {
                let d = distance_below(space, t, best.0);
                if d < best.0 {
                    *best = (d, *id as usize);
                }
            }
            Node::Sub { children, .. } => {
                for c in children.iter() {
                    // (Nothing is nearer than 0, and the next cell mostly lies in the box of the last one's point.)
                    if best.0 == 0 {
                        return;
                    }
                    if matches!(c, Node::Leaf { .. }) || distance_below(c.space(), t, best.0) < best.0 {
                        self.search_node(c, t, best);
                    }
                }
            }
        }
    }

    /// The number of the point nearest to a target. `last`, what was found for the target before this
    /// one, wins against points that are just as near.
    fn nearest(&self, target: [i64; 6], last: Option<usize>) -> usize {
        // (The 7th coordinate, offset, is 0.)
        let t = [target[0], target[1], target[2], target[3], target[4], target[5], 0];
        let mut best = last.map_or((i64::MAX, usize::MAX), |l| (self.leaf_distance(l, &t), l));
        self.search_node(self.root(), &t, &mut best);
        best.1
    }

    /// `findValue` for a quantized target.
    pub fn find(&self, target: [i64; 6]) -> BiomeId {
        let mut biome = 0;
        self.find_each([target], |b| biome = b);
        biome
    }

    /// `find` for one target after the other.
    pub fn find_each(&self, targets: impl IntoIterator<Item = [i64; 6]>, mut found: impl FnMut(BiomeId)) {
        let mut last = self.last();
        for t in targets {
            let leaf = self.nearest(t, last);
            last = Some(leaf);
            found(self.leaves[leaf].1);
        }
        self.set_last(last);
    }
}

/// The vanilla multi-noise presets (`tools/gen_biome_params.py`).
pub fn preset(name: &str) -> Option<Arc<RTree>> {
    static PRESETS: OnceLock<HashMap<String, Arc<RTree>>> = OnceLock::new();
    let p = PRESETS.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../../assets/biome_params.bin");
        let mut data = Vec::new();
        flate2::read::ZlibDecoder::new(RAW).read_to_end(&mut data).unwrap();
        let mut i = 0usize;
        let mut u8_ = |i: &mut usize| {
            *i += 1;
            data[*i - 1]
        };
        let _ = &mut u8_;
        let mut out = HashMap::new();
        let read_str = |data: &[u8], i: &mut usize| {
            let n = data[*i] as usize;
            *i += 1 + n;
            String::from_utf8(data[*i - n..*i].to_vec()).unwrap()
        };
        let np = data[i];
        i += 1;
        for _ in 0..np {
            let name = read_str(&data, &mut i);
            let nb = data[i] as usize;
            i += 1;
            let biomes: Vec<BiomeId> = (0..nb).map(|_| registry().biome(&read_str(&data, &mut i)).expect("unknown biome in presets")).collect();
            let n = u16::from_le_bytes([data[i], data[i + 1]]) as usize;
            i += 2;
            let mut entries = Vec::with_capacity(n);
            for _ in 0..n {
                let b = biomes[data[i] as usize];
                i += 1;
                let v: [i16; 13] = std::array::from_fn(|k| i16::from_le_bytes([data[i + 2 * k], data[i + 2 * k + 1]]));
                i += 26;
                let mut s = [Span { min: 0, max: 0 }; 7];
                for d in 0..6 {
                    s[d] = Span { min: v[2 * d], max: v[2 * d + 1] };
                }
                s[6] = Span { min: v[12], max: v[12] };
                entries.push((s, b));
            }
            out.insert(name, Arc::new(RTree::new(entries)));
        }
        out
    });
    p.get(name.strip_prefix("minecraft:").unwrap_or(name)).cloned()
}

// ---------------------------------------------------------------- biome sources

/// A dimension's `BiomeSource`.
#[derive(Clone)]
pub enum Source {
    MultiNoise(Arc<RTree>),
    End { end: BiomeId, highlands: BiomeId, midlands: BiomeId, islands: BiomeId, barrens: BiomeId },
    Fixed(BiomeId),
    /// `CheckerboardColumnBiomeSource`: biomes in turn on squares of `1 << shift` quarts.
    Checkerboard { biomes: Vec<BiomeId>, shift: u32 },
    /// These, wherever the plugin wants them that makes the land (`own`).
    Named(Vec<BiomeId>),
    /// Another one's, of which some biomes take a part (`own_biomes`).
    Shared(Arc<(Source, Arc<Takers>)>),
}

/// `Climate.Parameter.CODEC`: a number, `[min, max]` or `{"min", "max"}`, each within -2..2.
pub fn parameter(v: &serde_json::Value) -> Result<Param, String> {
    let one = |v: Option<&serde_json::Value>| -> Result<f32, String> {
        let f = v.and_then(|v| v.as_f64()).ok_or("bad climate parameter")? as f32;
        if (-2.0..=2.0).contains(&f) { Ok(f) } else { Err(format!("Value {f} outside of range [-2.0:2.0]")) }
    };
    let (min, max) = match v {
        serde_json::Value::Array(a) if a.len() == 2 => (one(a.first())?, one(a.get(1))?),
        serde_json::Value::Object(o) => (one(o.get("min"))?, one(o.get("max"))?),
        v => (one(Some(v))?, one(Some(v))?),
    };
    if min > max {
        return Err(format!("Cannon construct interval, min > max ({min} > {max})"));
    }
    Ok(Param { min: quantize(min), max: quantize(max) })
}

/// `Climate.ParameterList`'s codec: the `biomes` of a multi-noise source.
fn parameter_list(v: &serde_json::Value) -> Result<RTree, String> {
    const FIELDS: [&str; 6] = ["temperature", "humidity", "continentalness", "erosion", "depth", "weirdness"];
    let list = v.as_array().ok_or("biomes is not a list")?;
    if list.is_empty() {
        return Err("List must have contents".into());
    }
    let mut out: Vec<([Param; 7], BiomeId)> = Vec::with_capacity(list.len());
    for (i, e) in list.iter().enumerate() {
        let at = |s: String| format!("biome entry {i}: {s}");
        let p = e.get("parameters").ok_or_else(|| at("No key parameters".into()))?;
        let mut space = [Param { min: 0, max: 0 }; 7];
        for (k, f) in FIELDS.iter().enumerate() {
            space[k] = parameter(p.get(f).ok_or_else(|| at(format!("No key {f}")))?).map_err(|e| at(format!("{f}: {e}")))?;
        }
        let offset = p.get("offset").and_then(|o| o.as_f64()).ok_or_else(|| at("No key offset".into()))? as f32;
        if !(0.0..=1.0).contains(&offset) {
            return Err(at(format!("Value {offset} outside of range [0.0:1.0]")));
        }
        space[6] = Param { min: quantize(offset), max: quantize(offset) };
        out.push((space, biome_named(e.get("biome"))?));
    }
    // `ParameterList.validate`.
    for (i, (a, ab)) in out.iter().enumerate() {
        for (j, (b, bb)) in out.iter().enumerate().skip(i + 1) {
            if ab != bb && a[6] == b[6] && (0..6).all(|k| a[k] == b[k] || a[k].min.max(b[k].min) < a[k].max.min(b[k].max)) {
                return Err(format!("Entries {i} and {j} overlap in all noise parameters"));
            }
        }
    }
    Ok(RTree::new(out.into_iter().map(|(space, b)| (space.map(Span::from), b)).collect()))
}

fn biome_named(v: Option<&serde_json::Value>) -> Result<BiomeId, String> {
    let id = v.and_then(|b| b.as_str()).ok_or("no biome named")?;
    registry().biome(id).ok_or_else(|| format!("unknown biome {id}"))
}

impl Source {
    /// With the biomes of packs that want a part of the land of a dimension, for a world of this seed.
    pub fn shared(self, dim: &str, seed: i64) -> Source {
        // (A world of one biome is meant to be that.)
        if matches!(self, Source::Fixed(_) | Source::Named(_)) {
            return self;
        }
        match Takers::of(dim, seed) {
            Some(takers) => Source::Shared(Arc::new((self, takers))),
            None => self,
        }
    }

    /// Whether the biomes go by the climate, which the noises give for many places at once.
    pub fn by_climate(&self) -> bool {
        match self {
            Source::Shared(s) => s.0.by_climate(),
            s => matches!(s, Source::MultiNoise(_)),
        }
    }

    /// `BiomeSource.CODEC`.
    pub fn parse(v: &serde_json::Value) -> Result<Source, String> {
        let ty = v.get("type").and_then(|t| t.as_str()).ok_or("biome source without a type")?;
        match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "fixed" => Ok(Source::Fixed(biome_named(v.get("biome"))?)),
            "checkerboard" => {
                let ids: Vec<String> = match v.get("biomes") {
                    Some(serde_json::Value::String(s)) if s.starts_with('#') => crate::data::start_files::tag_ids("worldgen/biome", s).ok_or_else(|| format!("unknown biome tag {s}"))?,
                    Some(serde_json::Value::String(s)) => vec![s.clone()],
                    Some(serde_json::Value::Array(a)) => a.iter().filter_map(|b| b.as_str().map(String::from)).collect(),
                    _ => return Err("checkerboard without biomes".into()),
                };
                let biomes = ids.iter().map(|id| registry().biome(id).ok_or_else(|| format!("unknown biome {id}"))).collect::<Result<Vec<_>, _>>()?;
                if biomes.is_empty() {
                    return Err("checkerboard without biomes".into());
                }
                let scale = v.get("scale").map_or(Some(2), |s| s.as_u64()).filter(|s| *s <= 62).ok_or("scale outside of range [0:62]")?;
                Ok(Source::Checkerboard { biomes, shift: scale as u32 + 2 })
            }
            "multi_noise" => {
                if let Some(list) = v.get("biomes") {
                    return Ok(Source::MultiNoise(Arc::new(parameter_list(list)?)));
                }
                let name = match v.get("preset") {
                    Some(serde_json::Value::String(id)) => {
                        let path = id.strip_prefix("minecraft:").unwrap_or(id);
                        let j = crate::data::items::datapack_json(&format!("worldgen/multi_noise_biome_source_parameter_list/{path}")).ok_or_else(|| format!("unknown biome parameter list {id}"))?;
                        j.get("preset").and_then(|p| p.as_str()).ok_or("a biome parameter list without a preset")?.to_string()
                    }
                    Some(serde_json::Value::Object(o)) => o.get("preset").and_then(|p| p.as_str()).ok_or("a biome parameter list without a preset")?.to_string(),
                    _ => return Err("multi_noise needs biomes or a preset".into()),
                };
                preset(&name).map(Source::MultiNoise).ok_or_else(|| format!("Unknown preset: {name}"))
            }
            "the_end" => Ok(Source::the_end()),
            t => Err(format!("unknown biome source type {t}")),
        }
    }

    /// `BiomeSource.possibleBiomes()`, in vanilla's order (first occurrence in the
    /// parameter list for multi-noise sources).
    pub fn possible_biomes(&self) -> Vec<BiomeId> {
        match self {
            Source::Fixed(b) => vec![*b],
            Source::Named(all) => all.clone(),
            Source::Checkerboard { biomes, .. } => {
                let mut out: Vec<BiomeId> = Vec::new();
                for b in biomes {
                    if !out.contains(b) {
                        out.push(*b);
                    }
                }
                out
            }
            Source::End { end, highlands, midlands, islands, barrens } => vec![*end, *highlands, *midlands, *islands, *barrens],
            Source::Shared(s) => s.1.join(s.0.possible_biomes()),
            Source::MultiNoise(tree) => {
                let mut out: Vec<BiomeId> = Vec::new();
                for (_, b) in &tree.leaves {
                    if !out.contains(b) {
                        out.push(*b);
                    }
                }
                out
            }
        }
    }

    pub fn the_end() -> Self {
        let b = |n: &str| registry().biome(n).unwrap();
        Source::End { end: b("the_end"), highlands: b("end_highlands"), midlands: b("end_midlands"), islands: b("small_end_islands"), barrens: b("end_barrens") }
    }

    /// `Climate.Sampler.sample` + `getNoiseBiome`: the point path, used by carvers and the End.
    pub fn noise_biome(&self, rs: &RandomState, ctx: &mut Ctx, qx: i32, qy: i32, qz: i32) -> BiomeId {
        match self {
            Source::Fixed(b) => *b,
            // (Whoever wants to know better asks for the chunk.)
            Source::Named(all) => all[0],
            Source::Shared(s) => s.1.columns().at(s.0.noise_biome(rs, ctx, qx, qy, qz), qx, qz),
            Source::Checkerboard { biomes, shift } => {
                let cell = |q: i32| q >> (shift & 31);
                biomes[cell(qx).wrapping_add(cell(qz)).rem_euclid(biomes.len() as i32) as usize]
            }
            Source::MultiNoise(tree) => {
                let (x, y, z) = (qx << 2, qy << 2, qz << 2);
                let t: [i64; 6] = std::array::from_fn(|i| quantize(rs.router[CLIMATE[i]].sample_value(ctx, x, y, z)));
                tree.find(t)
            }
            Source::End { end, highlands, midlands, islands, barrens } => {
                let (bx, by, bz) = (qx << 2, qy << 2, qz << 2);
                let (cx, cz) = (bx >> 4, bz >> 4);
                if (cx as i64) * cx as i64 + (cz as i64) * cz as i64 <= 4096 {
                    return *end;
                }
                let wx = ((bx >> 4) * 2 + 1) * 8;
                let wz = ((bz >> 4) * 2 + 1) * 8;
                let h = rs.router[router::EROSION].sample_value(ctx, wx, by, wz) as f64;
                if h > 0.25 {
                    *highlands
                } else if h >= -0.0625 {
                    *midlands
                } else if h < -0.21875 {
                    *islands
                } else {
                    *barrens
                }
            }
        }
    }

    /// The climate at the points of a volume, for `biome_of`: nothing for the kinds that have none.
    pub fn volume_climates(&self, rs: &RandomState, ctx: &mut Ctx, vol: &Volume) -> Vec<Vec<f32>> {
        if !self.by_climate() {
            return Vec::new();
        }
        let of = |&f: &usize| {
            let mut b = vec![0f32; vol.size()];
            rs.router[f].sample_volume(ctx, &mut b, vol);
            b
        };
        CLIMATE.iter().map(of).collect()
    }

    /// The multi-noise biome at one of those points, which is in the column of quarts at `at`.
    pub fn biome_of(&self, climates: &[Vec<f32>], i: usize, at: (i32, i32)) -> BiomeId {
        match self {
            Source::MultiNoise(tree) => tree.find(std::array::from_fn(|k| quantize(climates[k][i]))),
            Source::Shared(s) => s.1.columns().at(s.0.biome_of(climates, i, at), at.0, at.1),
            _ => 0,
        }
    }

    /// Multi-noise biomes of a volume of quarts (`createResolverForChunk`), in volume order.
    pub fn volume_biomes(&self, rs: &RandomState, ctx: &mut Ctx, vol: &Volume) -> Vec<BiomeId> {
        if let Source::Shared(s) = self {
            let mut all = s.0.volume_biomes(rs, ctx, vol);
            let mut columns = s.1.columns();
            for x in 0..vol.size_x {
                for z in 0..vol.size_z {
                    for y in 0..vol.size_y {
                        if let Some(b) = all.get_mut(vol.index(x, y, z)) {
                            *b = columns.at(*b, vol.block_x(x) >> 2, vol.block_z(z) >> 2);
                        }
                    }
                }
            }
            return all;
        }
        let Source::MultiNoise(tree) = self else { return Vec::new() };
        let bufs = self.volume_climates(rs, ctx, vol);
        let mut out = Vec::with_capacity(vol.size());
        tree.find_each((0..vol.size()).map(|i| std::array::from_fn(|k| quantize(bufs[k][i]))), |b| out.push(b));
        out
    }

    /// `createNoiseBiomes` for one chunk: noise biomes for its 4 x height/4 x 4 cells, with a
    /// fresh caching context like vanilla.
    pub fn chunk_noise_biomes(&self, rs: &RandomState, cx: i32, cz: i32, min_y: i32, height: i32) -> NoiseBiomes {
        let qh = height >> 2;
        if let Source::Shared(s) = self {
            let mut all = s.0.chunk_noise_biomes(rs, cx, cz, min_y, height);
            let mut columns = s.1.columns();
            for (qx, qz) in (0..4).flat_map(|x| (0..4).map(move |z| (x, z))) {
                for qy in 0..qh {
                    let b = &mut all.biomes[NoiseBiomes::idx(qx, qy, qz)];
                    *b = columns.at(*b, (cx << 2) + qx, (cz << 2) + qz);
                }
            }
            return all;
        }
        let mut ctx = Ctx::cached();
        let mut biomes = vec![0u8; (16 * qh) as usize];
        match self {
            Source::MultiNoise(tree) => {
                let vol = Volume::stepped(4, qh, 4, cx << 4, min_y, cz << 4, 4, 4, 4);
                let bufs: Vec<Vec<f32>> = CLIMATE
                    .iter()
                    .map(|&f| {
                        let mut b = vec![0f32; vol.size()];
                        rs.router[f].sample_volume(&mut ctx, &mut b, &vol);
                        b
                    })
                    .collect();
                // (In `NoiseBiomeChunk.fillSections`' order: of two biomes that fit equally well, a cell
                // gets the one the cell before it got.)
                let columns: [usize; 16] = std::array::from_fn(|i| (i & 3) * 4 + (i >> 2));
                tree.find_columns(&bufs, &columns, qh as usize, &mut biomes);
            }
            _ => {
                // NoiseBiomeChunk.fillSections walks sections bottom-up, cells y, z, x.
                for qy in 0..qh {
                    for qz in 0..4 {
                        for qx in 0..4 {
                            biomes[NoiseBiomes::idx(qx, qy, qz)] = self.noise_biome(rs, &mut ctx, (cx << 2) + qx, (min_y >> 2) + qy, (cz << 2) + qz);
                        }
                    }
                }
            }
        }
        NoiseBiomes { biomes, qh, min_qy: min_y >> 2 }
    }

    /// The noise biomes at `x`, `z` in `n` heights, `step` blocks apart from `y` up.
    pub fn column(&self, rs: &RandomState, [x, y, z]: [i32; 3], step: i32, n: i32) -> Vec<BiomeId> {
        if let Source::Shared(s) = self {
            let mut columns = s.1.columns();
            return s.0.column(rs, [x, y, z], step, n).into_iter().map(|b| columns.at(b, x >> 2, z >> 2)).collect();
        }
        let mut ctx = Ctx::cached();
        let Source::MultiNoise(tree) = self else {
            return (0..n).map(|i| self.noise_biome(rs, &mut ctx, x >> 2, (y + i * step) >> 2, z >> 2)).collect();
        };
        if n <= 0 {
            return Vec::new();
        }
        let vol = Volume::stepped(1, n, 1, x, y, z, 4, step, 4);
        let mut climate = vec![[0i64; 6]; n as usize];
        let mut buf = vec![0f32; vol.size()];
        for (k, &f) in CLIMATE.iter().enumerate() {
            rs.router[f].sample_volume(&mut ctx, &mut buf, &vol);
            for (i, t) in climate.iter_mut().enumerate() {
                t[k] = quantize(buf[vol.index(0, i as i32, 0)]);
            }
        }
        let mut out = Vec::with_capacity(climate.len());
        tree.find_each(climate, |b| out.push(b));
        out
    }
}

#[cfg(test)]
impl Source {
    /// Whether biomes `a` and `b` are both nearest (an exact tie) at a quart of a chunk's
    /// noise biomes. Vanilla breaks such ties with the last result of the worker thread,
    /// so either is a correct answer.
    pub fn tied(&self, rs: &RandomState, cx: i32, cz: i32, min_y: i32, height: i32, q: (i32, i32, i32), a: BiomeId, b: BiomeId) -> bool {
        let Source::MultiNoise(tree) = self else { return false };
        let vol = Volume::stepped(4, height >> 2, 4, cx << 4, min_y, cz << 4, 4, 4, 4);
        let mut ctx = Ctx::cached();
        let i = vol.index(q.0, q.1, q.2);
        let t: Vec<i64> = CLIMATE
            .iter()
            .map(|&f| {
                let mut buf = vec![0f32; vol.size()];
                rs.router[f].sample_volume(&mut ctx, &mut buf, &vol);
                quantize(buf[i])
            })
            .collect();
        let t7 = [t[0], t[1], t[2], t[3], t[4], t[5], 0];
        let d: Vec<i64> = (0..tree.leaves.len()).map(|l| tree.leaf_distance(l, &t7)).collect();
        let best = *d.iter().min().unwrap();
        let has = |v: BiomeId| (0..d.len()).any(|l| d[l] == best && tree.leaves[l].1 == v);
        has(a) && has(b)
    }
}

/// Router slots of the climate parameters in `Climate.TargetPoint` order.
const CLIMATE: [usize; 6] = [router::TEMPERATURE, router::VEGETATION, router::CONTINENTS, router::EROSION, router::DEPTH, router::RIDGES];

/// One chunk's noise biomes (`NoiseBiomeChunk`).
#[derive(Clone)]
pub struct NoiseBiomes {
    pub(crate) biomes: Vec<BiomeId>,
    qh: i32,
    min_qy: i32,
}

impl NoiseBiomes {
    /// From the biomes of layers of 4x4 cells, the lowest of them at quart y `min_qy`.
    pub fn from_cells(biomes: Vec<BiomeId>, min_qy: i32) -> NoiseBiomes {
        NoiseBiomes { qh: biomes.len() as i32 / 16, biomes, min_qy }
    }

    #[inline]
    pub(crate) fn idx(qx: i32, qy: i32, qz: i32) -> usize {
        ((qy * 4 + qz) * 4 + qx) as usize
    }

    /// By absolute quart y; x and z are taken mod 4 and y is clamped, as vanilla does.
    #[inline]
    pub fn get(&self, qx: i32, qy: i32, qz: i32) -> BiomeId {
        let y = (qy - self.min_qy).clamp(0, self.qh - 1);
        self.biomes[Self::idx(qx & 3, y, qz & 3)]
    }

    /// As a chunk saves them: by section, a palette and the cells (`noise_biomes`).
    pub fn to_sections(&self) -> HashMap<i32, crate::nbt::Compound> {
        use crate::nbt::{Compound, Tag};
        let r = registry();
        let one = |(i, cells): (usize, &[BiomeId; 64])| {
            let mut pal: Vec<BiomeId> = Vec::new();
            let idx: Vec<u16> = cells.iter().map(|b| pal.iter().position(|p| p == b).unwrap_or_else(|| (pal.push(*b), pal.len() - 1).1) as u16).collect();
            let mut c = Compound::new();
            c.insert("palette", Tag::List(8, pal.iter().map(|&b| Tag::String(crate::data::start_files::full(r.biomes[b as usize].0))).collect()));
            if pal.len() > 1 {
                let bits = crate::world::chunk::bits_for(pal.len());
                c.insert("data", Tag::LongArray(crate::world::chunk::Packed::pack(bits, &idx).longs().iter().map(|&l| l as i64).collect()));
            }
            ((self.min_qy >> 2) + i as i32, c)
        };
        self.biomes.as_chunks::<64>().0.iter().enumerate().map(one).collect()
    }

    /// The quart layers held: from..to.
    pub fn layers(&self) -> (i32, i32) {
        (self.min_qy, self.min_qy + self.qh)
    }

    /// `below`, these and `above` as one: each continues where the one before ends.
    pub fn joined(below: Option<NoiseBiomes>, mid: &NoiseBiomes, above: Option<NoiseBiomes>) -> NoiseBiomes {
        let mut biomes = Vec::with_capacity(mid.biomes.len() + below.as_ref().map_or(0, |n| n.biomes.len()) + above.as_ref().map_or(0, |n| n.biomes.len()));
        let (mut min_qy, mut qh) = (mid.min_qy, mid.qh);
        if let Some(n) = &below {
            debug_assert_eq!(n.min_qy + n.qh, mid.min_qy);
            biomes.extend_from_slice(&n.biomes);
            min_qy = n.min_qy;
            qh += n.qh;
        }
        biomes.extend_from_slice(&mid.biomes);
        if let Some(n) = &above {
            debug_assert_eq!(mid.min_qy + mid.qh, n.min_qy);
            biomes.extend_from_slice(&n.biomes);
            qh += n.qh;
        }
        NoiseBiomes { biomes, qh, min_qy }
    }
}

/// `BiomeManager.obfuscateSeed`: the first 8 bytes (little endian) of SHA-256 of the seed.
pub fn zoom_seed(seed: i64) -> i64 {
    use sha2::Digest;
    let h = sha2::Sha256::digest(seed.to_le_bytes());
    i64::from_le_bytes(h[..8].try_into().unwrap())
}

#[inline]
fn lcg(seed: i64, salt: i64) -> i64 {
    seed.wrapping_mul(seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)).wrapping_add(salt)
}

#[inline]
fn fiddle(r: i64) -> f64 {
    let uniform = (r >> 24).rem_euclid(1024) as f64 / 1024.0;
    (uniform - 0.5) * 0.9
}

/// How far a cell's biome is moved along x, y and z.
#[inline]
pub fn cell_moved(zseed: i64, qx: i32, qy: i32, qz: i32) -> [f64; 3] {
    let mut f = zseed;
    for s in [qx, qy, qz, qx, qy, qz] {
        f = lcg(f, s as i64);
    }
    let mut by = [0.0; 3];
    for by in &mut by {
        *by = fiddle(f);
        f = lcg(f, zseed);
    }
    by
}

/// `BiomeManager.getBiome`: the biome at one block, picked among the 8 nearest noise
/// biomes (`noise(qx, qy, qz)`) by fiddled distance. `zseed` is `zoom_seed(seed)`.
pub fn block_biome(zseed: i64, x: i32, y: i32, z: i32, noise: &mut dyn FnMut(i32, i32, i32) -> BiomeId) -> BiomeId {
    let (ax, ay, az) = (x - 2, y - 2, z - 2);
    let (px, py, pz) = (ax >> 2, ay >> 2, az >> 2);
    let (fx, fy, fz) = ((ax & 3) as f64 / 4.0, (ay & 3) as f64 / 4.0, (az & 3) as f64 / 4.0);
    let mut min_i = 0;
    let mut min_d = f64::INFINITY;
    for i in 0..8 {
        let (xe, ye, ze) = (i & 4 == 0, i & 2 == 0, i & 1 == 0);
        let (cx, cy, cz) = (if xe { px } else { px + 1 }, if ye { py } else { py + 1 }, if ze { pz } else { pz + 1 });
        let mut f = zseed;
        for s in [cx, cy, cz, cx, cy, cz] {
            f = lcg(f, s as i64);
        }
        let fid_x = fiddle(f);
        f = lcg(f, zseed);
        let fid_y = fiddle(f);
        f = lcg(f, zseed);
        let fid_z = fiddle(f);
        let dx = if xe { fx } else { fx - 1.0 } + fid_x;
        let dy = if ye { fy } else { fy - 1.0 } + fid_y;
        let dz = if ze { fz } else { fz - 1.0 } + fid_z;
        // Vanilla's order: z, then y, then x.
        let d = dz * dz + dy * dy + dx * dx;
        if min_d > d {
            min_i = i;
            min_d = d;
        }
    }
    noise(if min_i & 4 == 0 { px } else { px + 1 }, if min_i & 2 == 0 { py } else { py + 1 }, if min_i & 1 == 0 { pz } else { pz + 1 })
}

/// Lends out a buffer for the biomes of a chunk's blocks. What is in it is anything.
pub fn with_block_buffer<R>(height: i32, f: impl FnOnce(&mut [BiomeId]) -> R) -> R {
    static ALL: Kept<Vec<BiomeId>> = Kept::new();
    ALL.with(Vec::new, |all| {
        all.resize(height as usize * 256, 0);
        f(all)
    })
}

/// Per-block biomes of one chunk from the noise biomes of it and its 8 neighbours
/// (`CachedChunkBiomeResolver`). `nb(dx, dz)` gives the neighbour at chunk offset dx, dz.
pub fn fill_block_biomes(cx: i32, cz: i32, min_y: i32, height: i32, seed: i64, nb: &dyn Fn(i32, i32) -> Arc<NoiseBiomes>, out: &mut [BiomeId]) {
    debug_assert!(min_y % 4 == 0 && height % 4 == 0, "whole cells");
    let zseed = zoom_seed(seed);
    let min_qx = (cx << 2) - 1;
    let min_qy = (min_y >> 2) - 1;
    let min_qz = (cz << 2) - 1;
    let ysize = (height >> 2) + 2;
    let n = (6 * ysize * 6) as usize;
    let mut cells = vec![0u8; n];
    let index = |x: i32, y: i32, z: i32| ((y * 6 + z) * 6 + x) as usize;
    let chunks: [Arc<NoiseBiomes>; 9] = std::array::from_fn(|i| nb(i as i32 / 3 - 1, i as i32 % 3 - 1));
    for y in 0..ysize {
        for z in 0..6 {
            for x in 0..6 {
                let (qx, qy, qz) = (min_qx + x, min_qy + y, min_qz + z);
                let c = &chunks[(((qx >> 2) - cx + 1) * 3 + ((qz >> 2) - cz + 1)) as usize];
                cells[index(x, y, z)] = c.get(qx, qy, qz);
            }
        }
    }
    // How far a cell's biome is moved along x, y and z. (NaN: nobody asked yet.)
    static FIDDLES: Kept<Vec<[f64; 3]>> = Kept::new();
    let mut fiddles = FIDDLES.take().unwrap_or_default();
    fiddles.clear();
    fiddles.resize(n, [f64::NAN; 3]);
    let mut moved = |x: i32, y: i32, z: i32| {
        let to = &mut fiddles[index(x, y, z)];
        if to[0].is_nan() {
            *to = cell_moved(zseed, min_qx + x, min_qy + y, min_qz + z);
        }
        *to
    };
    // The blocks that lie between the same 8 cells: from two before the second one, or the chunk's
    // edge, to two before the next.
    let between = |p: i32, size: i32| (p * 4 - 2).max(0)..(p * 4 + 2).min(size);
    for py in 0..ysize - 1 {
        let ys = between(py, height);
        // Mostly there is only one biome far and wide.
        let around = &cells[index(0, py, 0)..index(0, py + 2, 0)];
        if around[1..] == around[..around.len() - 1] {
            out[ys.start as usize * 256..ys.end as usize * 256].fill(around[0]);
            continue;
        }
        // Where the 8 are all the same, it does not matter which is the nearest: that is alike in all
        // these layers, so it is laid out for one of them.
        let mut layer = [0; 256];
        let mut mixed = [[false; 5]; 5];
        for (pz, mixed) in mixed.iter_mut().enumerate() {
            let mut row = [0; 5];
            for (px, (biome, mixed)) in row.iter_mut().zip(mixed).enumerate() {
                let four = |y: i32| {
                    let at = index(px as i32, y, pz as i32);
                    [cells[at], cells[at + 1], cells[at + 6], cells[at + 7]]
                };
                let (low, high) = (four(py), four(py + 1));
                *biome = low[0];
                *mixed = low != [low[0]; 4] || high != low;
            }
            // (Which cell a block is in: `between`.)
            let row: [BiomeId; 16] = [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4].map(|px: usize| row[px]);
            between(pz as i32, 16).for_each(|z| layer[z as usize * 16..][..16].copy_from_slice(&row));
        }
        ys.clone().for_each(|y| out[y as usize * 256..][..256].copy_from_slice(&layer));
        for pz in 0..5 {
            let zs = between(pz, 16);
            for px in (0..5).filter(|&px| mixed[pz as usize][px as usize]) {
                let xs = between(px, 16);
                let corner = |i: i32| (px + (i >> 2), py + (i >> 1 & 1), pz + (i & 1));
                let biomes: [BiomeId; 8] = std::array::from_fn(|i| {
                    let (x, y, z) = corner(i as i32);
                    cells[index(x, y, z)]
                });
                // Squares of the distances to each corner along each axis, for the 4 places between.
                let mut squares = [[[0f64; 4]; 3]; 8];
                for (i, of) in (0..).zip(&mut squares) {
                    let (x, y, z) = corner(i);
                    let by = moved(x, y, z);
                    for (axis, far) in [i >> 2, i >> 1 & 1, i & 1].into_iter().enumerate() {
                        for at in 0..4 {
                            let d = at as f64 / 4.0 - far as f64 + by[axis];
                            of[axis][at] = d * d;
                        }
                    }
                }
                for y in ys.clone() {
                    for z in zs.clone() {
                        let (fy, fz) = (((y + 2) & 3) as usize, ((z + 2) & 3) as usize);
                        let (mut least, mut nearest) = ([f64::INFINITY; 4], [0u64; 4]);
                        for (i, of) in (0u64..).zip(&squares) {
                            for x in 0..4 {
                                let d = of[0][x] + of[1][fy] + of[2][fz];
                                let nearer = d < least[x];
                                least[x] = if nearer { d } else { least[x] };
                                nearest[x] = if nearer { i } else { nearest[x] };
                            }
                        }
                        let row = &mut out[((y * 16 + z) * 16) as usize..][..16];
                        for x in xs.clone() {
                            row[x as usize] = biomes[nearest[((x + 2) & 3) as usize] as usize];
                        }
                    }
                }
            }
        }
    }
    FIDDLES.put(fiddles);
}

// ---------------------------------------------------------------- biome data

#[derive(Clone, Debug, Default)]
pub struct BiomeData {
    pub temperature: f32,
    pub downfall: f32,
    pub precipitation: bool,
    pub frozen: bool,
    pub carvers: Vec<String>,
    pub features: Vec<Vec<String>>,
}

/// A holder set in a biome (`Holder` or `HolderSet` of carvers or placed features) as ids:
/// a tag's members, and an entry spelled out in place as its JSON text. (What cannot be read is
/// left out: `promotePartial`. `entry_check` has told of it. A plugin's biome, `all`, has whatever
/// can be made.)
fn holders(registry_name: &'static str, v: Option<&serde_json::Value>, all: bool) -> Vec<String> {
    use serde_json::Value;
    let one = |v: &Value| match v {
        Value::String(s) => (all || crate::game::codec::is_id(s)).then(|| s.clone()),
        o @ Value::Object(_) => (all || crate::game::entry_format::can_be_read(registry_name, o)).then(|| o.to_string()),
        _ => None,
    };
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(one).collect(),
        Some(Value::String(s)) if s.starts_with('#') => crate::data::start_files::tag_ids(registry_name, s).unwrap_or_default(),
        v => v.and_then(one).into_iter().collect(),
    }
}

/// The features of each step (`PlacedFeature.LIST_OF_LISTS_CODEC`): a step that is no list and no tag
/// does not count, and the next ones take its place. (A plugin may name one feature alone.)
fn steps(biome: &serde_json::Value, all: bool) -> Vec<Vec<String>> {
    let steps = biome.get("features").and_then(|f| f.as_array()).into_iter().flatten();
    let one = |s: &serde_json::Value| s.is_array() || s.as_str().is_some_and(|s| all || s.starts_with('#')) || all && s.is_object();
    steps.filter(|s| one(s)).map(|s| holders("worldgen/placed_feature", Some(s), all)).collect()
}

impl BiomeData {
    /// Only what a biome's file says of its climate.
    pub fn climate_of(j: &serde_json::Value) -> BiomeData {
        BiomeData {
            temperature: j.get("temperature").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32,
            downfall: j.get("downfall").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32,
            precipitation: j.get("has_precipitation").and_then(|v| v.as_bool()).unwrap_or(true),
            frozen: j.get("temperature_modifier").and_then(|v| v.as_str()) == Some("frozen"),
            ..Default::default()
        }
    }
}

/// Generation data of every biome, by Flint biome id.
pub fn data() -> &'static [BiomeData] {
    static D: OnceLock<Vec<BiomeData>> = OnceLock::new();
    D.get_or_init(|| {
        registry()
            .biomes
            .iter()
            .map(|(name, _)| {
                let Some(j) = crate::data::items::datapack_json(&format!("worldgen/biome/{name}")) else { return BiomeData::default() };
                let all = crate::data::start_files::by_plugin("worldgen/biome", name);
                BiomeData {
                    carvers: holders("worldgen/carver", j.get("carvers"), all),
                    features: steps(&j, all),
                    ..BiomeData::climate_of(&j)
                }
            })
            .collect()
    })
}

/// Whether everything a data pack's biome names can be used.
pub fn check(id: &str, v: &serde_json::Value) -> Result<(), String> {
    let all = crate::data::start_files::by_plugin("worldgen/biome", id);
    let tag = |reg: &str, v: Option<&serde_json::Value>| match v.and_then(|v| v.as_str()).and_then(|s| s.strip_prefix('#')) {
        Some(t) if crate::data::start_files::tag_ids(reg, t).is_none() => Err(format!("unknown tag {t} of {reg}")),
        _ => Ok(()),
    };
    own_biomes::check(v)?;
    let carvers = v.get("carvers").ok_or("No key carvers")?;
    tag("worldgen/carver", Some(carvers))?;
    for c in holders("worldgen/carver", Some(carvers), all) {
        super::carver::Carver::get(&c).ok_or_else(|| format!("unknown or broken carver {c}"))?;
    }
    for step in v.get("features").and_then(|f| f.as_array()).ok_or("No key features")? {
        tag("worldgen/placed_feature", Some(step))?;
    }
    for f in steps(v, all).into_iter().flatten() {
        super::feature::placed_ref(&f)?;
    }
    Ok(())
}

/// `Biome.validateRegistry`: biomes with features that may lie further off than vanilla lets them (more than one
/// chunk out), what it says of each, and whether that is a plugin's doing. Vanilla's own are all in order, so only
/// what packs bring is looked at.
pub fn placed_too_far() -> Vec<(String, String, bool)> {
    use crate::data::start_files::{by_plugin, entries, gone, ids};
    const PLACED: &str = "worldgen/placed_feature";
    const BIOMES: &str = "worldgen/biome";
    const LET: (i32, i32) = (-16, 31);
    let short = |id: &str| id.strip_prefix("minecraft:").unwrap_or(id).to_string();
    let written_out = entries(BIOMES).flat_map(|(id, v)| steps(&v, by_plugin(BIOMES, id))).flatten().filter(|f| f.starts_with('{'));
    let mut far = HashMap::new();
    for f in ids(PLACED).map(short).chain(written_out) {
        if let Ok(placed) = super::feature::placed_ref(&f) {
            let reach = placed.reach();
            if !reach.is_some_and(|(lo, hi)| LET.0 <= lo && hi <= LET.1) {
                far.insert(f, reach);
            }
        }
    }
    if far.is_empty() {
        return Vec::new();
    }
    // (In the order of their registry: the first one that has a feature is told of.)
    let vanilla = crate::vanilla::datapack().names().filter(|n| !gone(n)).filter_map(|n| n.strip_prefix(BIOMES)?.strip_prefix('/'));
    let all: std::collections::BTreeSet<(&str, &str)> = vanilla.chain(ids(BIOMES)).map(|id| id.split_once(':').map_or((id, "minecraft"), |(ns, path)| (path, ns))).collect();
    let mut out = Vec::new();
    for (path, ns) in all {
        let id = crate::data::start_files::key(ns, path);
        let Some(biome) = crate::data::items::datapack_json(&format!("{BIOMES}/{id}")) else { continue };
        let (mut told, mut plugin) = (Vec::new(), by_plugin(BIOMES, &id));
        for (i, step) in steps(&biome, plugin).iter().enumerate() {
            for (j, f) in step.iter().enumerate() {
                let f = short(f);
                let Some(reach) = far.remove(&f) else { continue };
                plugin |= by_plugin(PLACED, &f);
                let name = if f.starts_with('{') { "[unregistered]".to_string() } else { crate::data::start_files::full(&f) };
                told.push(match reach {
                    Some((lo, hi)) => format!("{name} (features[{i}][{j}]) has [{lo}, {hi}]"),
                    None => format!("{name} (features[{i}][{j}]): min_inclusive must be less than or equal to max_inclusive"),
                });
            }
        }
        if !told.is_empty() {
            out.push((id, format!("Placement(s) cover too large domain in XZ plane, must be at most [{}, {}]: {}", LET.0, LET.1, told.join(", ")), plugin));
        }
    }
    out
}

struct ClimateNoises {
    temperature: Simplex,
    frozen: [(Simplex, f64, f32); 3],
    info: Simplex,
}

fn climate_noises() -> &'static ClimateNoises {
    static N: OnceLock<ClimateNoises> = OnceLock::new();
    N.get_or_init(|| {
        let temperature = Simplex::new_scaled(&mut Random::legacy(1234), 0.0);
        let mut r = Random::legacy(3456);
        let a = Simplex::new_scaled(&mut r, 0.0);
        let b = Simplex::new_scaled(&mut r, 0.0);
        let c = Simplex::new_scaled(&mut r, 0.0);
        let info = Simplex::new_scaled(&mut Random::legacy(2345), 0.0);
        ClimateNoises { temperature, frozen: [(a, 1.0, 0.14285715), (b, 0.5, 0.2857143), (c, 0.25, 0.5714286)], info }
    })
}

/// `Biome.BIOME_INFO_NOISE.get(x, z)`.
pub fn info_noise(x: f64, z: f64) -> f32 {
    climate_noises().info.get2(x, z)
}

/// `Biome.getTemperature` (height adjusted, with the frozen modifier).
pub fn temperature(b: BiomeId, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
    temperature_in(&data()[b as usize], x, y, z, sea_level)
}

fn temperature_in(d: &BiomeData, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
    let mut t = d.temperature;
    if d.frozen {
        let n = climate_noises();
        let mut large = 0f32;
        for (s, f, a) in &n.frozen {
            large += *a * s.get2(x as f64 * 0.05 * f, z as f64 * 0.05 * f);
        }
        let large = (large * 7.0) as f64;
        let edge = n.info.get2(x as f64 * 0.2, z as f64 * 0.2) as f64;
        if large + edge < 0.3 && (n.info.get2(x as f64 * 0.09, z as f64 * 0.09) as f64) < 0.8 {
            t = 0.2;
        }
    }
    let snow = sea_level + 17;
    if y > snow {
        let v = climate_noises().temperature.get2((x as f32 / 8.0) as f64, (z as f32 / 8.0) as f64) * 8.0;
        t - (v + y as f32 - snow as f32) * 0.05 / 40.0
    } else {
        t
    }
}

pub fn cold_enough_to_snow(b: BiomeId, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
    temperature(b, x, y, z, sea_level) < 0.15
}

/// The climate a biome has for now: that of the look it wears (`data::biome_looks`), or else its
/// own. (Land is made by its own.)
pub fn climate_now(b: BiomeId) -> &'static BiomeData {
    crate::data::biome_looks::climate(b).unwrap_or_else(|| &data()[b as usize])
}

/// `cold_enough_to_snow` for the weather.
pub fn cold_enough_now(b: BiomeId, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
    temperature_in(climate_now(b), x, y, z, sea_level) < 0.15
}

#[allow(dead_code)]
fn _unused(_: &Sampler) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(children: Vec<Node>) -> Node {
        let mut space: [Option<Span>; 7] = [None; 7];
        for c in &children {
            for d in 0..7 {
                space[d] = Some(space[d].map_or(c.space()[d], |s: Span| s.with(c.space()[d])));
            }
        }
        Node::Sub { space: space.map(|p| p.unwrap()), children: children.into() }
    }

    fn sort_dim(nodes: &mut [Node], dim: usize, absolute: bool) {
        let key = |n: &Node| -> [i64; 7] {
            let s = n.space();
            std::array::from_fn(|i| {
                let c = s[(dim + i) % 7].center();
                if absolute { c.abs() } else { c }
            })
        };
        nodes.sort_by_cached_key(key);
    }

    fn bucketize(nodes: Vec<Node>, per_node: usize) -> Vec<Node> {
        let expected = (per_node as f64).powf(((nodes.len() as f64 - 0.01).ln() / (per_node as f64).ln()).floor()) as usize;
        let mut buckets = Vec::new();
        let mut cur = Vec::new();
        for n in nodes {
            cur.push(n);
            if cur.len() >= expected {
                buckets.push(sub(std::mem::take(&mut cur)));
            }
        }
        if !cur.is_empty() {
            buckets.push(sub(cur));
        }
        buckets
    }

    fn cost(space: &Space) -> i64 {
        space.iter().map(|p| p.length()).sum()
    }

    /// Clone a node tree (bucketize consumes; vanilla keeps sorting the same list).
    fn clone_node(n: &Node) -> Node {
        match n {
            Node::Leaf { space, id } => Node::Leaf { space: *space, id: *id },
            Node::Sub { space, children } => Node::Sub { space: *space, children: children.iter().map(clone_node).collect() },
        }
    }

    fn as_vanilla(mut children: Vec<Node>, per_node: usize) -> Node {
        if children.len() == 1 {
            return children.pop().unwrap();
        }
        if children.len() <= per_node {
            children.sort_by_cached_key(|n| n.space().iter().map(|p| p.center().abs()).sum::<i64>());
            return sub(children);
        }
        let mut min_cost = i64::MAX;
        let mut min_dim = 0;
        let mut min_buckets: Option<Vec<Node>> = None;
        for d in 0..7 {
            sort_dim(&mut children, d, false);
            let buckets = bucketize(children.iter().map(clone_node).collect(), per_node);
            let total: i64 = buckets.iter().map(|b| cost(b.space())).sum();
            if min_cost > total {
                min_cost = total;
                min_dim = d;
                min_buckets = Some(buckets);
            }
        }
        let mut buckets = min_buckets.unwrap();
        sort_dim(&mut buckets, min_dim, true);
        sub(buckets
            .into_iter()
            .map(|b| match b {
                Node::Sub { children, .. } => as_vanilla(children.into_vec(), per_node),
                leaf => leaf,
            })
            .collect())
    }

    fn same(a: &Node, b: &Node) -> bool {
        a.space() == b.space()
            && match (a, b) {
                (Node::Leaf { id: i, .. }, Node::Leaf { id: j, .. }) => i == j,
                (Node::Sub { children: c, .. }, Node::Sub { children: d, .. }) => c.len() == d.len() && c.iter().zip(d.iter()).all(|(c, d)| same(c, d)),
                _ => false,
            }
    }

    /// The tree is the one vanilla's `RTree.build` makes by sorting and copying nodes: which
    /// of two equally near biomes is found depends on its shape.
    #[test]
    fn climate_trees_are_vanillas() {
        for name in ["overworld", "nether"] {
            let t = preset(name).unwrap();
            for n in [1, 2, 19, 20, 361, 362, 1000, t.leaves.len()] {
                let Some(leaves) = t.leaves.get(..n) else { continue };
                let nodes = leaves.iter().enumerate().map(|(i, (s, _))| Node::Leaf { space: *s, id: i as u32 }).collect();
                assert!(same(&build(leaves, 19), &as_vanilla(nodes, 19)), "{name}, {n} points");
            }
        }
    }

    /// The biomes of a chunk's blocks are those that `block_biome` finds for each: in land of one
    /// biome, of a few, and with another one in every cell.
    #[test]
    fn a_chunks_blocks_get_their_biomes() {
        let mut r = fastrand::Rng::with_seed(3);
        for round in 0..24 {
            let (cx, cz) = (r.i32(-2000..2000), r.i32(-2000..2000));
            let (min_y, height, seed) = ([-64, 0, 16][round % 3], [384, 16, 96][round % 3], r.i64(..));
            let often = [0, 40, 400, 1][round % 4];
            let mut chunks = Vec::new();
            for _ in 0..9 {
                let cells = (0..height as usize * 4).map(|i| if often != 0 && r.usize(..often) == 0 { r.u8(..) } else { (i / 480) as u8 }).collect();
                chunks.push(Arc::new(NoiseBiomes::from_cells(cells, min_y >> 2)));
            }
            let near = |dx: i32, dz: i32| chunks[((dx + 1) * 3 + dz + 1) as usize].clone();
            let mut all = vec![255; height as usize * 256];
            fill_block_biomes(cx, cz, min_y, height, seed, &near, &mut all);
            let zseed = zoom_seed(seed);
            for (i, got) in (0..).zip(&all) {
                let (x, y, z) = ((cx << 4) + (i & 15), min_y + (i >> 8), (cz << 4) + (i >> 4 & 15));
                let want = block_biome(zseed, x, y, z, &mut |qx, qy, qz| near((qx >> 2) - cx, (qz >> 2) - cz).get(qx, qy, qz));
                assert_eq!(*got, want, "round {round}: {x} {y} {z}");
            }
        }
    }

    /// Vanilla's search, which works out every distance in full.
    fn as_vanilla_finds(tree: &RTree, n: &Node, t: &[i64; 7], cand: Option<usize>) -> Option<usize> {
        let children = match n {
            Node::Leaf { id, .. } => return Some(*id as usize),
            Node::Sub { children, .. } => children,
        };
        let mut min = cand.map_or(i64::MAX, |c| tree.leaf_distance(c, t));
        let mut closest = cand;
        for c in children.iter() {
            if min > distance(c.space(), t) {
                let leaf = as_vanilla_finds(tree, c, t, closest);
                let d = leaf.map_or(i64::MAX, |l| tree.leaf_distance(l, t));
                if min > d {
                    min = d;
                    closest = leaf;
                }
            }
        }
        closest
    }

    /// The same point is found as in vanilla, also where several are equally near: from one place to
    /// the next close by, as in a chunk, and far from anywhere.
    #[test]
    fn climates_lead_to_vanillas_points() {
        for name in ["overworld", "nether"] {
            let tree = preset(name).unwrap();
            let mut r = super::super::rand::Random::legacy(7);
            let (mut last, mut t) = (None, [0i64; 6]);
            for i in 0..40_000 {
                for v in &mut t {
                    // (Whole hundreds lie on the edges of boxes, where ties are.)
                    *v = if i % 50 == 0 { (r.next_int_bound(500) as i64 - 250) * 100 } else { *v + (r.next_int_bound(5) as i64 - 2) * 50 };
                }
                let full = [t[0], t[1], t[2], t[3], t[4], t[5], 0];
                let want = as_vanilla_finds(&tree, tree.root(), &full, last);
                assert_eq!(Some(tree.nearest(t, last)), want, "{name} {t:?} after {last:?}");
                last = want;
            }
        }
    }
}
