//! Jigsaw structures (`JigsawStructure`, `JigsawPlacement`, template pools and their
//! elements): villages, pillager outposts, bastions, ancient cities, trail ruins, trial
//! chambers and abandoned camps.
//!
//! Vanilla tracks the space left for new pieces as a `VoxelShape` (a box minus every placed
//! piece, rebuilt with each `joinUnoptimized`). All coordinates are whole blocks, so here the
//! free space is the box plus a list of the boxes taken from it: the same answers, without
//! rebuilding a shape per piece. Surface heights asked for while placing are cached per column.

use super::bb::BoundingBox;
use super::even::{self, EvenGround, Street};
use super::piece::{PieceBase, Rotation};
use super::template::{self, Processor, Settings, json_to_nbt, transform};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::feature::placement::Placed;
use crate::world::worldgen::feature::{Features, placed_ref};
use crate::world::worldgen::providers::{HeightP, Whole};
use crate::world::worldgen::rand::{Random, pos_seed};
use crate::world::worldgen::sampler::Ctx;
use crate::world::worldgen::terrain::Generator;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, OnceLock, RwLock};

/// `Identifier.parse` as a string: "minecraft:" added when there is no namespace.
fn ns(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

/// What a template pool goes by here where one is asked for: its id, or for one that is written out in that place
/// the text of it (`StructureTemplatePool.CODEC` takes both).
fn pool_name(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(ns(s)),
        Value::Object(_) => Some(v.to_string()),
        _ => None,
    }
}

/// How the log names a pool.
fn told(pool: &str) -> &str {
    if pool.starts_with('{') { "<unregistered>" } else { pool }
}

const EMPTY: &str = "minecraft:empty";

// ---------------------------------------------------------------- pools

/// `StructureTemplatePool.Projection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    TerrainMatching,
    Rigid,
}

impl Projection {
    fn parse(v: Option<&Value>) -> Projection {
        match v.and_then(|p| p.as_str()) {
            Some("terrain_matching") => Projection::TerrainMatching,
            _ => Projection::Rigid,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Projection::TerrainMatching => "terrain_matching",
            Projection::Rigid => "rigid",
        }
    }
}

/// `StructurePoolElement`.
pub enum Element {
    Empty,
    /// `SinglePoolElement`, or `LegacySinglePoolElement` when `legacy` (air is not placed).
    Single {
        location: String,
        legacy: bool,
        processors: Vec<Arc<Processor>>,
        projection: Projection,
        /// `override_liquid_settings`: whether it takes the water that is there, whatever the
        /// structure says of its pieces.
        waterlogging: Option<bool>,
        corners: Corners,
        tag: Tag,
    },
    Feature {
        feature: Arc<Placed>,
        projection: Projection,
        corners: Corners,
        tag: Tag,
    },
    List {
        elements: Vec<Arc<Element>>,
        projection: Projection,
        corners: Corners,
        tag: Tag,
    },
}

/// `CornerConstraint`: an element only goes where the land is so at the corners of its box.
type Corners = Vec<CornerTest>;

/// `CornerConstraint.DensityPredicate`.
#[derive(Debug)]
pub struct CornerTest {
    /// A density function of the data packs, and what it may be.
    density: String,
    least: f64,
    most: f64,
    padding: i32,
    /// The corners asked about: those at the top, those at the bottom.
    top: bool,
    bottom: bool,
    /// At how many of them it has to be so.
    from: usize,
    to: usize,
}

impl CornerTest {
    /// `CornerConstraint.CODEC` (what it may look like: `land_format`).
    fn parse(v: Option<&Value>) -> Corners {
        let ends = |v: Option<&Value>| -> Option<(f64, f64)> {
            match v? {
                Value::Array(a) => Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?)),
                v @ Value::Object(_) => Some((v.get("min_inclusive")?.as_f64()?, v.get("max_inclusive")?.as_f64()?)),
                v => Some((v.as_f64()?, v.as_f64()?)),
            }
        };
        let one = |v: &Value| {
            let (least, most) = ends(v.get("acceptable_density"))?;
            let (from, to) = ends(v.get("required_corners"))?;
            let which = v.get("corners").and_then(|c| c.as_str()).unwrap_or("all");
            Some(CornerTest {
                density: v.get("density_function")?.as_str()?.to_string(),
                least,
                most,
                padding: v.get("padding").and_then(|p| p.whole()).unwrap_or(0) as i32,
                top: which != "bottom",
                bottom: which != "top",
                from: from as usize,
                to: to as usize,
            })
        };
        v.and_then(Value::as_array).and_then(|l| l.iter().map(one).collect()).unwrap_or_default()
    }

    /// `test`: whether the land is so around a box.
    fn holds(&self, g: &Generator, bb: &BoundingBox) -> bool {
        let Some(density) = g.rs.sampler_named(&self.density) else { return false };
        let bb = bb.inflated(self.padding, self.padding, self.padding);
        let mut ctx = Ctx::uncached();
        let mut so = |x: i32, y: i32, z: i32| (self.least..=self.most).contains(&(density.sample_value(&mut ctx, x, y, z) as f64));
        let ways = [(bb.max_y, self.top), (bb.min_y, self.bottom)];
        let mut n = 0;
        for (y, _) in ways.into_iter().filter(|w| w.1) {
            for (x, z) in [(bb.max_x, bb.max_z), (bb.min_x, bb.max_z), (bb.max_x, bb.min_z), (bb.min_x, bb.min_z)] {
                n += so(x, y, z) as usize;
            }
        }
        (self.from..=self.to).contains(&n)
    }
}

/// A jigsaw block of a template (`StructureTemplate.JigsawBlockInfo`).
#[derive(Clone, Debug)]
pub struct Jigsaw {
    pub pos: P,
    pub front: Dir,
    pub top: Dir,
    pub rollable: bool,
    /// None only for the jigsaw a feature element makes up.
    pub name: Option<Arc<str>>,
    pub pool: Arc<str>,
    pub target: Arc<str>,
    pub placement_priority: i32,
    pub selection_priority: i32,
}

impl Jigsaw {
    fn rotated(&self, offset: P, r: Rotation) -> Jigsaw {
        Jigsaw {
            pos: transform(self.pos, super::piece::Mirror::None, r, P::new(0, 0, 0)).add(offset),
            front: r.rotate(self.front),
            top: r.rotate(self.top),
            ..self.clone()
        }
    }
}

/// `JigsawBlock.canAttach`.
fn can_attach(s: &Jigsaw, t: &Jigsaw) -> bool {
    s.front == t.front.opposite() && (s.rollable || s.top == t.top) && t.name.as_ref().is_none_or(|n| *n == s.target)
}

/// The jigsaw blocks of an element as its template has them. An element is tried in each rotation, and most
/// are never placed: so only the order they are tried in is shuffled, and only those are turned that fit.
struct Jigsaws {
    all: Arc<Vec<Vec<Jigsaw>>>,
    palette: usize,
    /// A feature's made up one looks the same way in every rotation.
    turns: bool,
}

impl Jigsaws {
    fn list(&self) -> &[Jigsaw] {
        self.all.get(self.palette).map_or(&[], |l| l)
    }

    /// One of them where it is in an element placed at `pos`.
    fn placed(&self, i: u16, pos: P, rot: Rotation) -> Jigsaw {
        let j = &self.list()[i as usize];
        if self.turns { j.rotated(pos, rot) } else { Jigsaw { pos, ..j.clone() } }
    }

    /// Their order as `getShuffledJigsawBlocks` has it, into `order`.
    fn shuffled(&self, order: &mut Vec<u16>, r: &mut Random) {
        let list = self.list();
        order.clear();
        order.extend(0..list.len() as u16);
        shuffle(order, r);
        if list.iter().any(|j| j.selection_priority != list[0].selection_priority) {
            order.sort_by_key(|&i| std::cmp::Reverse(list[i as usize].selection_priority));
        }
    }
}

/// The jigsaw blocks of each palette of a template, in palette order, unrotated.
fn template_jigsaws(location: &str) -> Arc<Vec<Vec<Jigsaw>>> {
    static CACHE: OnceLock<RwLock<HashMap<String, Arc<Vec<Vec<Jigsaw>>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(j) = cache.read().unwrap().get(location) {
        return j.clone();
    }
    let t = template::get(location);
    let jigsaw = block_index("jigsaw");
    let id = |c: Option<&Compound>, k: &str| -> Arc<str> { Arc::from(ns(c.and_then(|c| c.str(k)).unwrap_or(EMPTY)).as_str()) };
    let palettes: Vec<Vec<Jigsaw>> = t
        .palettes
        .iter()
        .map(|pal| {
            pal.iter()
                .filter(|b| block_of(b.state) == jigsaw)
                .map(|b| {
                    let o = prop_value(b.state, "orientation").unwrap_or("north_up");
                    let (f, tp) = o.split_once('_').unwrap_or(("north", "up"));
                    let (front, top) = (Dir::from_name(f).unwrap_or(Dir::North), Dir::from_name(tp).unwrap_or(Dir::Up));
                    let nbt = b.nbt.as_deref();
                    let rollable = match nbt.and_then(|c| c.str("joint")) {
                        Some(j) => j == "rollable",
                        None => !front.is_horizontal(),
                    };
                    Jigsaw {
                        pos: b.pos,
                        front,
                        top,
                        rollable,
                        name: Some(id(nbt, "name")),
                        pool: id(nbt, "pool"),
                        target: id(nbt, "target"),
                        placement_priority: nbt.and_then(|c| c.int("placement_priority")).unwrap_or(0) as i32,
                        selection_priority: nbt.and_then(|c| c.int("selection_priority")).unwrap_or(0) as i32,
                    }
                })
                .collect()
        })
        .collect();
    let v = Arc::new(palettes);
    cache.write().unwrap().entry(location.to_string()).or_insert(v).clone()
}

impl Element {
    fn parse(v: &Value, forced: Option<Projection>) -> Result<Element, String> {
        let ty = v.get("element_type").and_then(|t| t.as_str()).ok_or("element_type")?;
        let projection = forced.unwrap_or_else(|| Projection::parse(v.get("projection")));
        let corners = CornerTest::parse(v.get("corner_constraint"));
        let mut tag = json_to_nbt(v);
        if let (Some(p), Tag::Compound(c)) = (forced, &mut tag) {
            c.insert("projection", Tag::String(p.name().to_string()));
        }
        Ok(match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "empty_pool_element" => Element::Empty,
            t @ ("single_pool_element" | "legacy_single_pool_element") => Element::Single {
                location: ns(v.get("location").and_then(|l| l.as_str()).ok_or("location")?),
                legacy: t.starts_with("legacy"),
                processors: template::processor_list(v.get("processors").ok_or("processors")?)?,
                projection,
                waterlogging: v.get("override_liquid_settings").and_then(|l| l.as_str()).map(|l| l != "ignore_waterlogging"),
                corners,
                tag,
            },
            "feature_pool_element" => {
                let f = v.get("feature").ok_or("feature")?;
                let feature = match f {
                    Value::String(id) => placed_ref(id)?,
                    _ => crate::world::worldgen::feature::placed(f)?,
                };
                Element::Feature { feature, projection, corners, tag }
            }
            "list_pool_element" => {
                let list = v.get("elements").and_then(|e| e.as_array()).ok_or("elements")?;
                let elements = list.iter().map(|e| Element::parse(e, Some(projection)).map(Arc::new)).collect::<Result<Vec<_>, _>>()?;
                if elements.is_empty() {
                    return Err("Elements are empty".into());
                }
                if let Tag::Compound(c) = &mut tag {
                    let tags: Vec<Tag> = elements.iter().map(|e| e.tag()).collect();
                    c.insert("elements", Tag::List(10, tags));
                }
                Element::List { elements, projection, corners, tag }
            }
            other => return Err(format!("unknown pool element {other}")),
        })
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Element::Empty)
    }

    pub fn projection(&self) -> Projection {
        match self {
            Element::Empty => Projection::TerrainMatching,
            Element::Single { projection, .. } | Element::Feature { projection, .. } | Element::List { projection, .. } => *projection,
        }
    }

    /// Whether it may stand with this box (`getCornerConstraint`).
    fn fits_land(&self, g: &Generator, bb: &BoundingBox) -> bool {
        match self {
            Element::Empty => true,
            Element::Single { corners, .. } | Element::Feature { corners, .. } | Element::List { corners, .. } => corners.iter().all(|c| c.holds(g, bb)),
        }
    }

    /// The element as `StructurePoolElement.CODEC` saves it.
    pub fn tag(&self) -> Tag {
        match self {
            Element::Empty => {
                let mut c = Compound::new();
                c.insert("element_type", Tag::String("minecraft:empty_pool_element".into()));
                Tag::Compound(c)
            }
            Element::Single { tag, .. } | Element::Feature { tag, .. } | Element::List { tag, .. } => tag.clone(),
        }
    }

    /// `getGroundLevelDelta`.
    pub fn ground_level_delta(&self) -> i32 {
        1
    }

    /// Its jigsaw blocks when it is placed at `pos`.
    fn jigsaws(&self, pos: P) -> Jigsaws {
        static NONE: OnceLock<Arc<Vec<Vec<Jigsaw>>>> = OnceLock::new();
        static OF_FEATURE: OnceLock<Arc<Vec<Vec<Jigsaw>>>> = OnceLock::new();
        match self {
            Element::Empty => Jigsaws { all: NONE.get_or_init(Default::default).clone(), palette: 0, turns: false },
            Element::Single { location, .. } => {
                let all = template_jigsaws(location);
                // StructurePlaceSettings.getRandomPalette with a random made from the position
                let palette = if all.len() <= 1 { 0 } else { Random::legacy(pos_seed(pos.x, pos.y, pos.z)).next_int_bound(all.len() as i32) as usize };
                Jigsaws { all, palette, turns: true }
            }
            Element::Feature { .. } => {
                let all = OF_FEATURE.get_or_init(|| {
                    let e: Arc<str> = Arc::from(EMPTY);
                    Arc::new(vec![vec![Jigsaw {
                        pos: P::new(0, 0, 0),
                        front: Dir::Down,
                        top: Dir::South,
                        rollable: true,
                        name: None,
                        pool: e.clone(),
                        target: e,
                        placement_priority: 0,
                        selection_priority: 0,
                    }]])
                });
                Jigsaws { all: all.clone(), palette: 0, turns: false }
            }
            Element::List { elements, .. } => elements[0].jigsaws(pos),
        }
    }

    /// `getShuffledJigsawBlocks`.
    fn shuffled_jigsaws(&self, pos: P, rot: Rotation, r: &mut Random) -> Vec<Jigsaw> {
        let of = self.jigsaws(pos);
        let mut order = Vec::new();
        of.shuffled(&mut order, r);
        order.into_iter().map(|i| of.placed(i, pos, rot)).collect()
    }

    /// Whether a feature is in it, whose box is the one block it is put at.
    fn has_feature(&self) -> bool {
        match self {
            Element::Feature { .. } => true,
            Element::List { elements, .. } => elements.iter().any(|e| e.has_feature()),
            Element::Empty | Element::Single { .. } => false,
        }
    }

    /// `getBoundingBox`.
    pub fn bounding_box(&self, pos: P, rot: Rotation) -> BoundingBox {
        match self {
            Element::Empty => BoundingBox::at(pos),
            Element::Single { location, .. } => template::get(location).bounding_box(pos, rot, P::new(0, 0, 0), super::piece::Mirror::None),
            Element::Feature { .. } => BoundingBox::at(pos),
            Element::List { elements, .. } => {
                BoundingBox::encapsulating(elements.iter().filter(|e| !e.is_empty()).map(|e| e.bounding_box(pos, rot))).unwrap_or(BoundingBox::at(pos))
            }
        }
    }

    /// `place`.
    #[allow(clippy::too_many_arguments)]
    pub fn place(&self, w: &mut Region, pos: P, reference: P, rot: Rotation, cbb: &BoundingBox, r: &mut Random, waterlogging: bool, keep_jigsaws: bool) -> bool {
        match self {
            Element::Empty => true,
            Element::Single { location, legacy, processors, projection, waterlogging: own, .. } => {
                let t = template::get(location);
                // SinglePoolElement.getSettings (LegacySinglePoolElement ignores air too, last)
                let mut list: Vec<Arc<Processor>> = Vec::with_capacity(processors.len() + 3);
                if !*legacy {
                    list.push(ignore_structure_block());
                }
                if !keep_jigsaws {
                    list.push(jigsaw_replacement());
                }
                list.extend(processors.iter().cloned());
                if *projection == Projection::TerrainMatching {
                    list.push(gravity());
                }
                if *legacy {
                    list.push(ignore_structure_and_air());
                }
                let s = Settings {
                    bb: Some(*cbb),
                    rotation: rot,
                    known_shape: true,
                    ignore_entities: false,
                    finalize_entities: true,
                    waterlogging: own.unwrap_or(waterlogging),
                    processors: list,
                    ..Default::default()
                };
                t.place_in_world(w, pos, reference, &s, r, 18)
            }
            Element::Feature { feature, .. } => feature.place(Features::get(), w, r, pos, false),
            Element::List { elements, .. } => elements.iter().all(|e| e.place(w, pos, reference, rot, cbb, r, waterlogging, keep_jigsaws)),
        }
    }
}

fn ignore_structure_block() -> Arc<Processor> {
    static P: OnceLock<Arc<Processor>> = OnceLock::new();
    P.get_or_init(|| Arc::new(Processor::ignore(&["structure_block"]))).clone()
}

fn ignore_structure_and_air() -> Arc<Processor> {
    static P: OnceLock<Arc<Processor>> = OnceLock::new();
    P.get_or_init(|| Arc::new(Processor::ignore(&["structure_block", "air"]))).clone()
}

fn jigsaw_replacement() -> Arc<Processor> {
    static P: OnceLock<Arc<Processor>> = OnceLock::new();
    P.get_or_init(|| Arc::new(Processor::JigsawReplacement)).clone()
}

/// `Projection.TERRAIN_MATCHING`'s processor.
fn gravity() -> Arc<Processor> {
    static P: OnceLock<Arc<Processor>> = OnceLock::new();
    P.get_or_init(|| Arc::new(Processor::Gravity(Hm::WorldSurfaceWg, -1))).clone()
}

/// `StructureTemplatePool`.
pub struct Pool {
    pub id: String,
    pub fallback: String,
    /// Elements repeated by weight.
    pub templates: Vec<Arc<Element>>,
    max_size: OnceLock<i32>,
}

impl Pool {
    pub fn size(&self) -> usize {
        self.templates.len()
    }

    /// `getRandomTemplate`.
    pub fn random_template(&self, r: &mut Random) -> Arc<Element> {
        if self.templates.is_empty() {
            return Arc::new(Element::Empty);
        }
        self.templates[r.next_int_bound(self.templates.len() as i32) as usize].clone()
    }

    /// `getShuffledTemplates`.
    pub fn shuffled(&self, r: &mut Random) -> Vec<Arc<Element>> {
        let mut v = self.templates.clone();
        shuffle(&mut v, r);
        v
    }

    /// `getMaxSize`: the tallest element.
    pub fn max_size(&self) -> i32 {
        *self.max_size.get_or_init(|| {
            self.templates.iter().filter(|t| !t.is_empty()).map(|t| t.bounding_box(P::new(0, 0, 0), Rotation::None).y_span()).max().unwrap_or(0)
        })
    }
}

/// A template pool of the data pack (None when there is no such pool).
pub fn pool(id: &str) -> Option<Arc<Pool>> {
    static CACHE: OnceLock<RwLock<HashMap<String, Option<Arc<Pool>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(p) = cache.read().unwrap().get(id) {
        return p.clone();
    }
    let p = match load_pool(id) {
        Ok(p) => p.map(Arc::new),
        Err(e) => {
            log::warn!("template pool {}: {e}", told(id));
            None
        }
    };
    cache.write().unwrap().entry(id.to_string()).or_insert(p).clone()
}

/// A pool's file, or the pool itself if it is written out.
fn pool_json(id: &str) -> Option<Value> {
    if id.starts_with('{') {
        return serde_json::from_str(id).ok();
    }
    crate::data::items::datapack_json(&format!("worldgen/template_pool/{}", id.strip_prefix("minecraft:").unwrap_or(id)))
}

fn load_pool(id: &str) -> Result<Option<Pool>, String> {
    let Some(j) = pool_json(id) else { return Ok(None) };
    let fallback = j.get("fallback").and_then(pool_name).unwrap_or_else(|| EMPTY.into());
    let mut templates = Vec::new();
    for e in j.get("elements").and_then(|e| e.as_array()).into_iter().flatten() {
        let el = Arc::new(Element::parse(e.get("element").ok_or("element")?, None)?);
        // (Data packs give one from 1 to 150: `land_format`. A plugin may go further.)
        let weight = e.get("weight").and_then(|w| w.whole()).unwrap_or(1);
        if weight > 100_000 {
            return Err(format!("a weight of {weight} is too much"));
        }
        for _ in 0..weight {
            templates.push(el.clone());
        }
    }
    Ok(Some(Pool { id: id.to_string(), fallback, templates, max_size: OnceLock::new() }))
}

/// Whether a data pack's template pool can be used, with everything it names.
pub fn check_pool(id: &str) -> Result<(), String> {
    let p = load_pool(&if id.starts_with('{') { id.to_string() } else { ns(id) })?.ok_or("no such pool")?;
    match &p.fallback {
        f if f.starts_with('{') => check_pool(f),
        f if f != EMPTY && pool_json(f).is_none() => Err(format!("unknown fallback pool {f}")),
        _ => Ok(()),
    }
}

/// Whether a data pack's jigsaw structure can be used (`JigsawStructure.CODEC`).
pub fn check_structure(j: &Value) -> Result<(), String> {
    HeightP::parse(j.get("start_height").ok_or("No key start_height")?)?;
    let start = pool_name(j.get("start_pool").ok_or("No key start_pool")?).ok_or("start_pool has to be a template pool")?;
    if start.starts_with('{') {
        check_pool(&start)?;
    } else if pool_json(&start).is_none() {
        return Err(format!("unknown template pool {start}"));
    }
    let size = j.get("size").and_then(|s| s.whole()).ok_or("No key size")?;
    if !(0..=20).contains(&size) {
        return Err(format!("Value {size} outside of range [0:20]"));
    }
    j.get("use_expansion_hack").and_then(|b| b.as_bool()).ok_or("No key use_expansion_hack")?;
    if let Some(h) = j.get("project_start_to_heightmap") {
        h.as_str().and_then(Hm::from_name).ok_or("unknown heightmap in project_start_to_heightmap")?;
    }
    let max = j.get("max_distance_from_center").ok_or("No key max_distance_from_center")?;
    let max = max.whole().or_else(|| max.get("horizontal")?.whole()).ok_or("bad max_distance_from_center")?;
    let edge = if matches!(j.get("terrain_adaptation").and_then(|t| t.as_str()), None | Some("none")) { 0 } else { 12 };
    if max + edge > 128 {
        return Err("Horizontal structure size including terrain adaptation must not exceed 128".into());
    }
    if let Some(l) = j.get("flint:level_ground") {
        LevelGround::parse(l)?;
    }
    if let Some(e) = j.get("flint:even_ground") {
        EvenGround::parse(e)?;
        if edge == 0 {
            return Err("flint:even_ground needs a terrain_adaptation".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- aliases

/// `PoolAliasLookup.create`: the alias bindings resolved with a random made from the seed
/// and the start position.
fn resolve_aliases(list: Option<&Value>, start: P, seed: i64) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(list) = list.and_then(|l| l.as_array()).filter(|l| !l.is_empty()) else { return out };
    let mut r = Random::legacy(seed).fork_positional().at(start.x, start.y, start.z);
    for b in list {
        resolve_alias(b, &mut r, &mut out);
    }
    out
}

/// `WeightedList.getRandomOrThrow` over `[{data, weight}]`.
fn pick<'a>(list: &'a [Value], r: &mut Random) -> Option<&'a Value> {
    let total: i64 = list.iter().map(|e| e.get("weight").and_then(|w| w.whole()).unwrap_or(1)).sum();
    let total = i32::try_from(total).ok().filter(|&t| t > 0)?;
    let mut n = r.next_int_bound(total) as i64;
    for e in list {
        n -= e.get("weight").and_then(|w| w.whole()).unwrap_or(1);
        if n < 0 {
            return e.get("data");
        }
    }
    None
}

fn resolve_alias(b: &Value, r: &mut Random, out: &mut HashMap<String, String>) {
    let s = |k: &str| ns(b.get(k).and_then(|v| v.as_str()).unwrap_or(""));
    match b.get("type").and_then(|t| t.as_str()).map(|t| t.strip_prefix("minecraft:").unwrap_or(t)) {
        Some("direct") => {
            out.insert(s("alias"), s("target"));
        }
        Some("random") => {
            let targets = b.get("targets").and_then(|t| t.as_array()).map(|v| v.as_slice()).unwrap_or(&[]);
            if let Some(t) = pick(targets, r).and_then(|t| t.as_str()) {
                out.insert(s("alias"), ns(t));
            }
        }
        Some("random_group") => {
            let groups = b.get("groups").and_then(|t| t.as_array()).map(|v| v.as_slice()).unwrap_or(&[]);
            if let Some(g) = pick(groups, r).and_then(|g| g.as_array()) {
                for x in g {
                    resolve_alias(x, r, out);
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- pieces

/// `JigsawJunction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Junction {
    pub source_x: i32,
    pub source_ground_y: i32,
    pub source_z: i32,
    pub delta_y: i32,
    pub dest: Projection,
}

impl Junction {
    fn tag(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("source_x", Tag::Int(self.source_x));
        c.insert("source_ground_y", Tag::Int(self.source_ground_y));
        c.insert("source_z", Tag::Int(self.source_z));
        c.insert("delta_y", Tag::Int(self.delta_y));
        c.insert("dest_proj", Tag::String(self.dest.name().to_string()));
        Tag::Compound(c)
    }
}

/// `PoolElementStructurePiece`.
pub struct JigsawPiece {
    b: PieceBase,
    pub element: Arc<Element>,
    pub pos: P,
    pub ground_level_delta: i32,
    pub rotation: Rotation,
    pub junctions: Vec<Junction>,
    /// `LiquidSettings.APPLY_WATERLOGGING` (the default) or `IGNORE_WATERLOGGING`.
    pub waterlogging: bool,
    /// The jigsaw block editor's "keep jigsaws": the piece's jigsaw blocks stay as they
    /// are instead of turning into their final state. Not saved (generation never sets it).
    pub keep_jigsaws: bool,
    /// How high it lies, for a street of a structure with `flint:even_ground`.
    pub street: Option<Street>,
    /// That key of its structure.
    even: Option<Arc<EvenGround>>,
}

impl JigsawPiece {
    fn new(element: Arc<Element>, pos: P, ground_level_delta: i32, rotation: Rotation, bb: BoundingBox, waterlogging: bool) -> Self {
        JigsawPiece { b: PieceBase::new("jigsaw", 0, bb), element, pos, ground_level_delta, rotation, junctions: Vec::new(), waterlogging, keep_jigsaws: false, street: None, even: None }
    }

    fn move_by(&mut self, dx: i32, dy: i32, dz: i32) {
        self.b.bb.move_by(dx, dy, dz);
        self.pos = self.pos.offset(dx, dy, dz);
    }

    /// The columns a street lies on.
    pub fn cells(&self) -> Vec<(i32, i32)> {
        match &*self.element {
            Element::Single { location, .. } => even::cells(&template::get(location), self.pos, self.rotation),
            _ => Vec::new(),
        }
    }
}

impl Piece for JigsawPiece {
    fn base(&self) -> &PieceBase {
        &self.b
    }
    fn base_mut(&mut self) -> &mut PieceBase {
        &mut self.b
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn spills(&self) -> bool {
        self.element.has_feature()
    }
    fn save(&self, t: &mut Compound) {
        t.insert("PosX", Tag::Int(self.pos.x));
        t.insert("PosY", Tag::Int(self.pos.y));
        t.insert("PosZ", Tag::Int(self.pos.z));
        t.insert("ground_level_delta", Tag::Int(self.ground_level_delta));
        t.insert("pool_element", self.element.tag());
        t.insert("rotation", Tag::String(self.rotation.name().to_string()));
        t.insert("junctions", Tag::List(10, self.junctions.iter().map(|j| j.tag()).collect()));
        if !self.waterlogging {
            t.insert("liquid_settings", Tag::String("ignore_waterlogging".into()));
        }
        if let Some(s) = &self.street {
            t.insert("flint:street", s.tag());
        }
    }
    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        self.element.place(w, self.pos, ref_pos, self.rotation, cbb, r, self.waterlogging, self.keep_jigsaws);
        if let (Some(street), Some(even)) = (&self.street, &self.even) {
            street.finish(w, even, &self.cells(), cbb);
        } else if let (Some(even), Element::Single { .. }) = (&self.even, &*self.element) {
            even::stand(w, even, &self.b.bb, self.b.bb.min_y + self.ground_level_delta, cbb);
        }
    }
}

// ---------------------------------------------------------------- placement

/// Space where pieces may still go: a box minus the boxes of pieces placed in it.
struct Free {
    outer: BoundingBox,
    taken: Vec<BoundingBox>,
}

impl Free {
    /// `!Shapes.joinIsNotEmpty(free, box.deflate(0.25), ONLY_SECOND)`: every block of `b` free.
    fn fits(&self, b: &BoundingBox) -> bool {
        let o = &self.outer;
        b.min_x >= o.min_x
            && b.min_y >= o.min_y
            && b.min_z >= o.min_z
            && b.max_x <= o.max_x
            && b.max_y <= o.max_y
            && b.max_z <= o.max_z
            && !self.taken.iter().any(|t| t.intersects(b))
    }

    /// Whether nothing is above or below it either.
    fn clear(&self, b: &BoundingBox) -> bool {
        !self.taken.iter().any(|t| t.intersects_xz(b.min_x, b.min_z, b.max_x, b.max_z))
    }
}

struct Placer<'a, 'b> {
    gc: &'a mut Gc<'b>,
    max_depth: i32,
    expansion_hack: bool,
    aliases: &'a HashMap<String, String>,
    waterlogging: bool,
    pieces: Vec<JigsawPiece>,
    free: Vec<Free>,
    /// `SequencedPriorityIterator`: highest priority first, in insertion order within one.
    queue: BTreeMap<i32, VecDeque<(usize, usize, i32)>>,
    heights: HashMap<(i32, i32), i32>,
    even: Option<Arc<EvenGround>>,
}

impl Placer<'_, '_> {
    fn alias<'s>(&'s self, id: &'s str) -> &'s str {
        self.aliases.get(id).map(|s| s.as_str()).unwrap_or(id)
    }

    /// `getFirstFreeHeight(x, z, WORLD_SURFACE_WG)`.
    fn height(&mut self, x: i32, z: i32) -> i32 {
        let gc = &*self.gc;
        *self.heights.entry((x, z)).or_insert_with(|| gc.first_free_height(x, z, Hm::WorldSurfaceWg))
    }

    /// How high the land is round a place, without its small bumps (`flint:even_ground`).
    fn land(g: &Generator, x: i32, z: i32) -> f32 {
        const STEP: i32 = LevelGround::STEP;
        const FAR: f32 = 11.0;
        let (i, j) = (x.div_euclid(STEP), z.div_euclid(STEP));
        let (mut sum, mut weights) = (0.0, 0.0);
        for (i, j) in (i - 1..=i + 2).flat_map(|i| (j - 1..=j + 2).map(move |j| (i, j))) {
            let away = (((i * STEP - x).pow(2) + (j * STEP - z).pow(2)) as f32).sqrt();
            if away < FAR {
                sum += (FAR - away) * g.ground_heights(i * STEP, j * STEP).0 as f32;
                weights += FAR - away;
            }
        }
        sum / weights
    }

    /// How high an end of a piece is.
    fn level(&self, piece: usize, x: i32, z: i32) -> f32 {
        let p = &self.pieces[piece];
        match &p.street {
            Some(s) => s.level(x, z),
            None => (p.b.bb.min_y + p.ground_level_delta) as f32,
        }
    }

    /// The street that `te` would be, from its end at `at` on, where it is as high as what it leaves.
    fn street(&self, even: &EvenGround, te: &Element, at: &Jigsaw, pos: P, rot: Rotation, all: &[Jigsaw], level: f32) -> Street {
        let goes_on = |j: &Jigsaw| {
            let streets = |id: &str| pool(id).is_some_and(|p| p.templates.iter().any(|t| !t.is_empty() && t.projection() == te.projection()));
            j.front.is_horizontal() && (streets(self.alias(&j.pool)) || pool(self.alias(&j.pool)).is_some_and(|p| streets(&p.fallback)))
        };
        let mut ends = vec![(at.pos.add(pos), at.front)];
        ends.extend(all.iter().filter(|j| j.pos != at.pos && goes_on(j)).map(|j| (j.pos.add(pos), j.front)));
        // Its width shows where it starts.
        let (start, out) = ends[0];
        let cells = match te {
            Element::Single { location, .. } => even::cells(&template::get(location), pos, rot),
            _ => Vec::new(),
        };
        let aside = |&(x, z): &(i32, i32)| {
            let (along, aside) = if out.step().0 != 0 { (x - start.x, z - start.z) } else { (z - start.z, x - start.x) };
            (along == 0).then_some(aside.abs())
        };
        let half = cells.iter().filter_map(aside).max().unwrap_or(0);
        let g = self.gc.g;
        Street::over(even, &ends, half, level, |x, z| Self::land(g, x, z))
    }

    /// Whether the land is not too far from where a house would stand, and most of it on the ground.
    fn fits_land(g: &Generator, max_change: i32, b: &BoundingBox, level: i32) -> bool {
        let lands = Self::lands(g, b);
        let off = |h: &i32| level - h;
        lands.iter().all(|h| off(h).abs() <= max_change) && lands.iter().filter(|h| off(h) > 3).count() * 3 <= lands.len()
    }

    /// How high the land is in places all over a box, the lowest first.
    fn lands(g: &Generator, b: &BoundingBox) -> Vec<i32> {
        const STEP: i32 = LevelGround::STEP;
        let within = |lo: i32, hi: i32| (lo + STEP / 2).div_euclid(STEP)..=(hi + STEP / 2).div_euclid(STEP);
        let places = within(b.min_x, b.max_x).flat_map(|i| within(b.min_z, b.max_z).map(move |j| (i, j)));
        let mut all: Vec<i32> = places.map(|(i, j)| g.ground_heights(i * STEP, j * STEP).0).collect();
        all.sort_unstable();
        all
    }

    fn next(&mut self) -> Option<(usize, usize, i32)> {
        let mut e = self.queue.last_entry()?;
        let item = e.get_mut().pop_front();
        if e.get().is_empty() {
            e.remove();
        }
        item
    }

    /// With the expansion hack: how tall the parts are that go on inside of an element's box.
    fn expand_to(&self, te: &Element, of: &Jigsaws, rot: Rotation) -> i32 {
        let zero = P::new(0, 0, 0);
        let hack_box = if self.expansion_hack { te.bounding_box(zero, rot) } else { return 0 };
        if hack_box.y_span() > 16 {
            return 0;
        }
        let tall = |tj: Jigsaw| {
            if !hack_box.is_inside(tj.pos.rel(tj.front)) {
                return 0;
            }
            match pool(self.alias(&tj.pool)) {
                Some(cp) => cp.max_size().max(pool(&cp.fallback).map_or(0, |f| f.max_size())),
                None => 0,
            }
        };
        (0..of.list().len() as u16).map(|i| tall(of.placed(i, zero, rot))).max().unwrap_or(0)
    }

    /// `Placer.tryPlacingChildren`.
    fn try_placing_children(&mut self, src: usize, context_free: usize, depth: i32) {
        let src_el = self.pieces[src].element.clone();
        let src_pos = self.pieces[src].pos;
        let src_rot = self.pieces[src].rotation;
        let src_proj = src_el.projection();
        let src_rigid = src_proj == Projection::Rigid;
        let mut source_free: Option<usize> = None;
        let src_bb = self.pieces[src].b.bb;
        let src_box_y = src_bb.min_y;
        let jigsaws = src_el.shuffled_jigsaws(src_pos, src_rot, &mut self.gc.random);
        let mut order = Vec::new();
        'jigsaws: for sj in &jigsaws {
            let front = sj.front;
            let sj_pos = sj.pos;
            let target_pos = sj_pos.rel(front);
            let sj_local_y = sj_pos.y - src_box_y;
            let mut base_height = i32::MIN;
            let pool_name = self.alias(&sj.pool).to_string();
            let Some(target_pool) = pool(&pool_name) else {
                log::warn!("Empty or non-existent pool: {pool_name}");
                continue;
            };
            if target_pool.size() == 0 && pool_name != EMPTY {
                log::warn!("Empty or non-existent pool: {pool_name}");
                continue;
            }
            let Some(fallback) = pool(&target_pool.fallback) else { continue };
            if fallback.size() == 0 && fallback.id != EMPTY {
                log::warn!("Empty or non-existent fallback pool: {}", told(&fallback.id));
                continue;
            }
            let children_free = if src_bb.is_inside(target_pos) {
                *source_free.get_or_insert_with(|| {
                    self.free.push(Free { outer: src_bb, taken: Vec::new() });
                    self.free.len() - 1
                })
            } else {
                context_free
            };
            let mut targets: Vec<Arc<Element>> = Vec::new();
            if depth != self.max_depth {
                targets.extend(target_pool.shuffled(&mut self.gc.random));
            }
            targets.extend(fallback.shuffled(&mut self.gc.random));
            let priority = sj.placement_priority;
            for te in &targets {
                if te.is_empty() {
                    break;
                }
                let t_proj = te.projection();
                let t_rigid = t_proj == Projection::Rigid;
                let zero = P::new(0, 0, 0);
                let of = te.jigsaws(zero);
                let named = |j: &Jigsaw| j.name.as_ref().is_none_or(|n| *n == sj.target);
                let any = of.list().iter().any(named);
                for trot in Rotation::shuffled(&mut self.gc.random) {
                    of.shuffled(&mut order, &mut self.gc.random);
                    if !any {
                        continue;
                    }
                    // How far it is expanded, once something fits.
                    let mut expansion = None;
                    for &i in order.iter().filter(|i| named(&of.list()[**i as usize])) {
                        let tj = &of.placed(i, zero, trot);
                        if !can_attach(sj, tj) {
                            continue;
                        }
                        let expand_to = *expansion.get_or_insert_with(|| self.expand_to(te, &of, trot));
                        let raw_pos = target_pos.sub(tj.pos);
                        let raw_bb = te.bounding_box(raw_pos, trot);
                        let tj_local_y = tj.pos.y;
                        let delta_y = sj_local_y - tj_local_y + front.step().1;
                        let target_box_y = if src_rigid && t_rigid {
                            src_box_y + delta_y
                        } else if self.even.is_some() {
                            base_height = self.level(src, sj_pos.x, sj_pos.z).round() as i32;
                            base_height - tj_local_y
                        } else {
                            if base_height == i32::MIN {
                                base_height = self.height(sj_pos.x, sj_pos.z);
                            }
                            base_height - tj_local_y
                        };
                        let y_off = target_box_y - raw_bb.min_y;
                        let mut tbb = raw_bb.moved(0, y_off, 0);
                        let tpos = raw_pos.offset(0, y_off, 0);
                        if expand_to > 0 {
                            let size = (expand_to + 1).max(tbb.max_y - tbb.min_y);
                            tbb.encapsulate_pos(P::new(tbb.min_x, tbb.min_y + size, tbb.min_z));
                        }
                        if !self.free[children_free].fits(&tbb) || !te.fits_land(self.gc.g, &tbb) {
                            continue;
                        }
                        let mut street = None;
                        if let Some(even) = self.even.clone() {
                            if children_free == 0 && !self.free[0].clear(&tbb) {
                                continue;
                            }
                            if t_rigid {
                                let level = tbb.min_y + if src_rigid { self.pieces[src].ground_level_delta - delta_y } else { tj_local_y };
                                if !Self::fits_land(self.gc.g, even.max_change, &tbb, level) {
                                    continue;
                                }
                            } else {
                                let tjs: Vec<Jigsaw> = order.iter().map(|&i| of.placed(i, zero, trot)).collect();
                                let s = self.street(&even, te, tj, tpos, trot, &tjs, self.level(src, sj_pos.x, sj_pos.z));
                                // (Where it goes no further nothing is asked: it has to end somehow.)
                                let g = self.gc.g;
                                if s.goes_on() && s.levels().any(|(x, z, level)| (Self::land(g, x, z) - level).abs() > even.max_change as f32) {
                                    continue;
                                }
                                street = Some(s);
                            }
                        }
                        let src_gld = self.pieces[src].ground_level_delta;
                        let t_gld = if t_rigid { src_gld - delta_y } else { te.ground_level_delta() };
                        self.free[children_free].taken.push(tbb);
                        let junction_y = if src_rigid {
                            src_box_y + sj_local_y
                        } else if t_rigid {
                            target_box_y + tj_local_y
                        } else {
                            if base_height == i32::MIN {
                                base_height = self.height(sj_pos.x, sj_pos.z);
                            }
                            base_height + delta_y / 2
                        };
                        self.pieces[src].junctions.push(Junction {
                            source_x: target_pos.x,
                            source_ground_y: junction_y - sj_local_y + src_gld,
                            source_z: target_pos.z,
                            delta_y,
                            dest: t_proj,
                        });
                        let mut tp = JigsawPiece::new(te.clone(), tpos, t_gld, trot, tbb, self.waterlogging);
                        tp.junctions.push(Junction {
                            source_x: sj_pos.x,
                            source_ground_y: junction_y - tj_local_y + t_gld,
                            source_z: sj_pos.z,
                            delta_y: -delta_y,
                            dest: src_proj,
                        });
                        tp.street = street;
                        tp.even = self.even.clone();
                        self.pieces.push(tp);
                        if depth < self.max_depth {
                            self.queue.entry(priority).or_default().push_back((self.pieces.len() - 1, children_free, depth + 1));
                        }
                        continue 'jigsaws;
                    }
                }
            }
        }
    }
}

/// Flint's own `flint:level_ground` of a jigsaw structure: it is made only where the ground
/// within `radius` blocks of its middle is nowhere more than `max_difference` blocks higher
/// than elsewhere, and nowhere jumps by more than `max_step` from one place looked at to the
/// next, so not at the edge of a cliff, and nowhere lies under more than `max_water` blocks of
/// water. Its set then tries another structure.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LevelGround {
    radius: i32,
    max_difference: i32,
    max_step: i32,
    max_water: i32,
}

impl LevelGround {
    /// How far apart the places are that it looks at.
    const STEP: i32 = 6;

    fn of(structure: &Value) -> Option<LevelGround> {
        Self::parse(structure.get("flint:level_ground")?).ok()
    }

    fn parse(v: &Value) -> Result<LevelGround, String> {
        let int = |k: &str, lo: i64, hi: i64| match v.get(k) {
            None => Err(format!("flint:level_ground without {k}")),
            Some(n) => n.whole().filter(|n| (lo..=hi).contains(n)).map(|n| n as i32).ok_or_else(|| format!("{k} of flint:level_ground is not a number from {lo} to {hi}")),
        };
        let max_difference = int("max_difference", 0, 4096)?;
        let or = |k: &str, without: i32| if v.get(k).is_some() { int(k, 0, 4096) } else { Ok(without) };
        Ok(LevelGround { radius: int("radius", 1, 128)?, max_difference, max_step: or("max_step", max_difference)?, max_water: or("max_water", i32::MAX)? })
    }

    /// `heights` tells of a column where its water and where its ground ends; `on_water` whether
    /// the structure stands on the water.
    fn holds(&self, x: i32, z: i32, on_water: bool, heights: impl Fn(i32, i32) -> (i32, i32)) -> bool {
        // The same places for every structure (whole steps from the world's middle), so that a
        // set which tries one after the other looks at each only once.
        let reach = self.radius + Self::STEP / 2;
        let within = |c: i32| (c - reach).div_euclid(Self::STEP)..=(c + reach).div_euclid(Self::STEP);
        let away = |i: i32, j: i32| (i * Self::STEP - x).pow(2) + (j * Self::STEP - z).pow(2);
        let mut places: Vec<(i32, i32)> = within(x).flat_map(|i| within(z).map(move |j| (i, j))).filter(|&(i, j)| away(i, j) <= reach * reach).collect();
        // A few places all over it first, then from the edge inwards: most of the uneven
        // ground shows itself early, and every place looked at takes time.
        places.sort_by_key(|&(i, j)| (i.rem_euclid(4) != 0 || j.rem_euclid(4) != 0, -away(i, j), i, j));
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        let mut seen = HashMap::with_capacity(places.len());
        for (i, j) in places {
            let (water, ground) = heights(i * Self::STEP, j * Self::STEP);
            let h = if on_water { water } else { ground };
            (lo, hi) = (lo.min(h), hi.max(h));
            let near = [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)];
            if hi - lo > self.max_difference
                || water - ground > self.max_water
                || near.iter().filter_map(|p| seen.get(p)).any(|q: &i32| (q - h).abs() > self.max_step)
            {
                return false;
            }
            seen.insert((i, j), h);
        }
        true
    }
}

/// `JigsawStructure.findGenerationPoint` + `JigsawPlacement.addPieces`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let j = &gc.def.json;
    let height = HeightP::parse(j.get("start_height")?).ok()?;
    let start_pool = pool_name(j.get("start_pool")?)?;
    let start_jigsaw = j.get("start_jigsaw_name").and_then(|s| s.as_str()).map(ns);
    let max_depth = j.get("size").and_then(|s| s.whole()).unwrap_or(0) as i32;
    let expansion_hack = j.get("use_expansion_hack").and_then(|b| b.as_bool()).unwrap_or(false);
    let project = j.get("project_start_to_heightmap").and_then(|h| h.as_str()).and_then(Hm::from_name);
    let (max_h, max_v) = match j.get("max_distance_from_center") {
        Some(n @ Value::Number(_)) => (n.whole().unwrap_or(80) as i32, n.whole().unwrap_or(80) as i32),
        Some(o) => (o.get("horizontal").and_then(|h| h.whole()).unwrap_or(80) as i32, o.get("vertical").and_then(|h| h.whole()).unwrap_or(4064) as i32),
        None => (80, 80),
    };
    let (pad_bottom, pad_top) = match j.get("dimension_padding") {
        Some(n @ Value::Number(_)) => (n.whole().unwrap_or(0) as i32, n.whole().unwrap_or(0) as i32),
        Some(o) => (o.get("bottom").and_then(|h| h.whole()).unwrap_or(0) as i32, o.get("top").and_then(|h| h.whole()).unwrap_or(0) as i32),
        None => (0, 0),
    };
    let waterlogging = j.get("liquid_settings").and_then(|l| l.as_str()) != Some("ignore_waterlogging");
    let aliases_json = j.get("pool_aliases").cloned();

    let anchors = gc.anchors();
    let y = height.sample(&mut gc.random, &anchors);
    let start = P::new(gc.cx * 16, y, gc.cz * 16);
    let aliases = resolve_aliases(aliases_json.as_ref(), start, gc.seed);

    let rot = Rotation::random(&mut gc.random);
    let alias = |id: &str| aliases.get(id).cloned().unwrap_or_else(|| id.to_string());
    let center_pool = pool(&alias(&start_pool)).or_else(|| pool(&start_pool))?;
    let center = center_pool.random_template(&mut gc.random);
    if center.is_empty() {
        return None;
    }
    let anchored = match &start_jigsaw {
        Some(name) => {
            let found = center.shuffled_jigsaws(start, rot, &mut gc.random).into_iter().find(|j| j.name.as_deref() == Some(name.as_str())).map(|j| j.pos);
            match found {
                Some(p) => p,
                None => {
                    log::error!("No starting jigsaw {name} found in start pool {}", told(&start_pool));
                    return None;
                }
            }
        }
        None => start,
    };
    let local_anchor = anchored.sub(start);
    let adjusted = start.sub(local_anchor);
    let bb = center.bounding_box(adjusted, rot);
    let mut piece = JigsawPiece::new(center.clone(), adjusted, center.ground_level_delta(), rot, bb, waterlogging);
    let center_x = (bb.max_x + bb.min_x) / 2;
    let center_z = (bb.max_z + bb.min_z) / 2;
    let bottom_y = match project {
        None => adjusted.y,
        Some(hm) => {
            let (lo, hi) = (gc.min_y, gc.max_y());
            if !gc.could_exist_in_column(center_x, center_z, lo, hi) {
                return None;
            }
            start.y + gc.first_free_height(center_x, center_z, hm)
        }
    };
    let old_ground = bb.min_y + piece.ground_level_delta;
    piece.move_by(0, bottom_y - old_ground, 0);
    let bb = piece.b.bb;
    if (pad_bottom, pad_top) != (0, 0) && (bb.min_y < gc.min_y + pad_bottom || bb.max_y > gc.max_y() - pad_top) {
        return None;
    }
    if !center.fits_land(gc.g, &bb) {
        return None;
    }
    let center_y = bottom_y + local_anchor.y;
    if !gc.is_valid_biome(P::new(center_x, center_y, center_z)) {
        return None;
    }
    if max_depth <= 0 {
        return None;
    }
    // Last, because it looks at the ground in many places. `/place` puts it where it is told to.
    if let Some(level) = LevelGround::of(j).filter(|_| !gc.any_biome)
        && !level.holds(center_x, center_z, !matches!(project, Some(Hm::OceanFloorWg | Hm::OceanFloor)), |x, z| gc.g.ground_heights(x, z))
    {
        return None;
    }
    // (Only the game's own way of making land can fit it to the village.)
    let even = EvenGround::of(j).filter(|_| gc.g.own.is_none()).map(Arc::new);
    if let Some(even) = &even {
        // Its middle is as high as most of the land there.
        let lands = Placer::lands(gc.g, &piece.b.bb);
        let level = lands[lands.len() / 2];
        piece.move_by(0, level - (piece.b.bb.min_y + piece.ground_level_delta), 0);
        // (It may be a big square, and without it there is no village.)
        if !gc.any_biome && !Placer::fits_land(gc.g, even.max_change * 3 / 2, &piece.b.bb, level) {
            return None;
        }
    }
    let bb = piece.b.bb;
    let mut outer = BoundingBox::new(
        center_x - max_h,
        (center_y - max_v).max(gc.min_y + pad_bottom),
        center_z - max_h,
        center_x + max_h,
        (center_y + max_v + 1).min(gc.max_y() + 1 - pad_top) - 1,
        center_z + max_h,
    );
    if even.is_some() {
        // What is further from the chunk it starts in would not be built: a street would just stop.
        let (x, z) = (gc.cx * 16, gc.cz * 16);
        let (near, far) = (12 - 8 * 16, 8 * 16 + 15 - 12);
        outer = BoundingBox::new(outer.min_x.max(x + near), outer.min_y, outer.min_z.max(z + near), outer.max_x.min(x + far), outer.max_y, outer.max_z.min(z + far));
    }
    let mut placer = Placer {
        gc,
        max_depth,
        expansion_hack,
        aliases: &aliases,
        waterlogging,
        pieces: vec![piece],
        free: vec![Free { outer, taken: vec![bb] }],
        queue: BTreeMap::new(),
        heights: HashMap::new(),
        even,
    };
    placer.pieces[0].even = placer.even.clone();
    placer.try_placing_children(0, 0, 0);
    while let Some((p, f, d)) = placer.next() {
        placer.try_placing_children(p, f, d);
    }
    for p in &mut placer.pieces {
        if let Some((low, high)) = p.street.as_ref().map(|s| s.span()) {
            let tall = p.b.bb.y_span();
            p.b.bb.min_y = low - 1;
            p.b.bb.max_y = high - 2 + tall;
        }
    }
    Some(placer.pieces.into_iter().map(|p| Box::new(p) as Box<dyn Piece>).collect())
}

/// `JigsawPlacement.generateJigsaw` (the `/place jigsaw` command): `addPieces` from a pool,
/// anchored on the start jigsaw named `target` at `pos`, with no heightmap projection, no
/// aliases, no padding and a 128 block reach. `gc` is a context for `pos`'s chunk (its
/// structure definition is not used). None when vanilla returns false.
pub fn generate_from_pool(gc: &mut Gc, start_pool: &str, target: &str, max_depth: i32, pos: P, keep_jigsaws: bool) -> Option<Vec<Box<dyn Piece>>> {
    let rot = Rotation::random(&mut gc.random);
    let center = pool(start_pool)?.random_template(&mut gc.random);
    if center.is_empty() {
        return None;
    }
    let anchored = center.shuffled_jigsaws(pos, rot, &mut gc.random).into_iter().find(|j| j.name.as_deref() == Some(target)).map(|j| j.pos);
    let Some(anchored) = anchored else {
        log::error!("No starting jigsaw {target} found in start pool {start_pool}");
        return None;
    };
    let local_anchor = anchored.sub(pos);
    let adjusted = pos.sub(local_anchor);
    let bb = center.bounding_box(adjusted, rot);
    let mut piece = JigsawPiece::new(center.clone(), adjusted, center.ground_level_delta(), rot, bb, true);
    let center_x = (bb.max_x + bb.min_x) / 2;
    let center_z = (bb.max_z + bb.min_z) / 2;
    let bottom_y = adjusted.y;
    piece.move_by(0, bottom_y - (bb.min_y + piece.ground_level_delta), 0);
    let bb = piece.b.bb;
    let center_y = bottom_y + local_anchor.y;
    let aliases = HashMap::new();
    let mut placer = Placer {
        gc,
        max_depth,
        expansion_hack: false,
        aliases: &aliases,
        waterlogging: true,
        pieces: vec![piece],
        free: Vec::new(),
        queue: BTreeMap::new(),
        heights: HashMap::new(),
        even: None,
    };
    if max_depth > 0 {
        let (min_y, max_y) = (placer.gc.min_y, placer.gc.max_y());
        let outer = BoundingBox::new(center_x - 128, (center_y - 128).max(min_y), center_z - 128, center_x + 128, (center_y + 128 + 1).min(max_y + 1) - 1, center_z + 128);
        placer.free.push(Free { outer, taken: vec![bb] });
        placer.try_placing_children(0, 0, 0);
        while let Some((p, f, d)) = placer.next() {
            placer.try_placing_children(p, f, d);
        }
    }
    Some(placer.pieces.into_iter().map(|p| Box::new(JigsawPiece { keep_jigsaws, ..p }) as Box<dyn Piece>).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_ground_keeps_off_cliffs() {
        let read = |v: serde_json::Value| LevelGround::parse(&v);
        // Dry land of this height.
        fn dry(h: impl Fn(i32, i32) -> i32) -> impl Fn(i32, i32) -> (i32, i32) {
            move |x, z| (h(x, z), h(x, z))
        }
        let level = read(serde_json::json!({ "radius": 20, "max_difference": 5 })).unwrap();
        assert!(level.holds(0, 0, true, dry(|_, _| 70)));
        assert!(level.holds(0, 0, true, dry(|x, _| 70 + x / 10)), "a gentle slope");
        assert!(!level.holds(0, 0, true, dry(|x, _| if x > 14 { 40 } else { 70 })), "an edge at its side");
        assert!(level.holds(0, 0, true, dry(|x, _| if x > 23 { 40 } else { 70 })), "an edge further off");
        assert!(!level.holds(0, 0, true, dry(|x, z| if x.abs() < 4 && z.abs() < 4 { 90 } else { 70 })), "a spike in the middle");
        let hill = read(serde_json::json!({ "radius": 48, "max_difference": 20, "max_step": 6 })).unwrap();
        assert!(hill.holds(100, -300, true, dry(|x, _| 70 + (x - 100) / 6)), "a long slope");
        assert!(!hill.holds(100, -300, true, dry(|x, _| if x > 120 { 60 } else { 70 })), "a small cliff");
        let shore = read(serde_json::json!({ "radius": 20, "max_difference": 5, "max_water": 2 })).unwrap();
        assert!(shore.holds(0, 0, true, |_, _| (63, 61)), "a puddle");
        assert!(!shore.holds(0, 0, true, |x, _| (63, if x > 10 { 55 } else { 63 })), "a lake");
        let tiny = read(serde_json::json!({ "radius": 1, "max_difference": 0 })).unwrap();
        assert!(tiny.holds(3, 3, true, dry(|_, _| 70)));
        assert!(read(serde_json::json!({ "radius": 200, "max_difference": 5 })).is_err());
        assert!(read(serde_json::json!({ "radius": 20 })).is_err());
        assert!(read(serde_json::json!({ "radius": 20, "max_difference": 5, "max_step": -1 })).is_err());
        assert_eq!(LevelGround::of(&serde_json::json!({})), None);
    }

    /// `corner_constraint` and `override_liquid_settings`, which vanilla's own pools never use.
    #[test]
    fn an_element_is_particular_about_its_land() {
        use serde_json::json;
        let g = Generator::new("overworld", crate::world::worldgen::biome::Source::MultiNoise(crate::world::worldgen::biome::preset("overworld").unwrap()), 1, -64, 384).unwrap();
        let of = |more: Value| {
            let mut v = json!({"element_type": "single_pool_element", "location": "minecraft:igloo/top", "processors": {"processors": []}, "projection": "rigid"});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            Element::parse(&v, None).unwrap()
        };
        // `minecraft:y` is as dense as it is high; the box reaches from 10 to 20.
        let bb = BoundingBox { min_x: 0, min_y: 10, min_z: 0, max_x: 5, max_y: 20, max_z: 5 };
        let test = |density: Value, more: Value| {
            let mut t = json!({"density_function": "minecraft:y", "acceptable_density": density, "required_corners": [1, 8]});
            t.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            of(json!({"corner_constraint": [t]})).fits_land(&g, &bb)
        };
        assert!(of(json!({})).fits_land(&g, &bb));
        assert!(test(json!([10, 12]), json!({"required_corners": 4})));
        assert!(!test(json!([10, 12]), json!({"required_corners": [5, 8]})));
        assert!(!test(json!([10, 20]), json!({"required_corners": {"min_inclusive": 1, "max_inclusive": 7}})));
        assert!(test(json!({"min_inclusive": 10, "max_inclusive": 20}), json!({"required_corners": 8})));
        assert!(!test(json!(10), json!({"corners": "top"})) && test(json!(20), json!({"corners": "top"})) && test(json!(10), json!({"corners": "bottom"})));
        assert!(!test(json!(10), json!({"padding": 2})) && test(json!(8), json!({"padding": 2})));
        let own = |v: Value| match of(v) {
            Element::Single { waterlogging, .. } => waterlogging,
            _ => unreachable!(),
        };
        assert_eq!((own(json!({})), own(json!({"override_liquid_settings": "ignore_waterlogging"})), own(json!({"override_liquid_settings": "apply_waterlogging"}))), (None, Some(false), Some(true)));
    }

    #[test]
    fn template_pools_parse() {
        let mut n = 0;
        for p in crate::data::items::datapack_list("worldgen/template_pool/") {
            let id = format!("minecraft:{}", p.strip_prefix("worldgen/template_pool/").unwrap());
            let pool = load_pool(&id).unwrap_or_else(|e| panic!("{id}: {e}")).unwrap();
            assert!(super::pool(&pool.fallback).is_some(), "{id}: fallback {}", pool.fallback);
            n += 1;
        }
        eprintln!("{n} template pools");
    }
}

/// The piece as it was saved.
pub fn read(structure: &Value, c: &Compound) -> Option<Box<dyn Piece>> {
    let at = |k: &str| c.int(k).unwrap_or(0) as i32;
    let element = Element::parse(&crate::world::dimgen::to_json(c.get("pool_element")?), None).map_err(|e| log::warn!("a saved structure's piece: {e}")).ok()?;
    let junctions = c.list("junctions").unwrap_or(&[]).iter().filter_map(|t| {
        let Tag::Compound(j) = t else { return None };
        let at = |k: &str| j.int(k).unwrap_or(0) as i32;
        let dest = if j.str("dest_proj") == Some("terrain_matching") { Projection::TerrainMatching } else { Projection::Rigid };
        Some(Junction { source_x: at("source_x"), source_ground_y: at("source_ground_y"), source_z: at("source_z"), delta_y: at("delta_y"), dest })
    });
    Some(Box::new(JigsawPiece {
        b: PieceBase::read("jigsaw", c)?,
        element: Arc::new(element),
        pos: P::new(at("PosX"), at("PosY"), at("PosZ")),
        ground_level_delta: at("ground_level_delta"),
        rotation: Rotation::from_name(c.str("rotation")?)?,
        junctions: junctions.collect(),
        waterlogging: c.str("liquid_settings") != Some("ignore_waterlogging"),
        keep_jigsaws: false,
        street: match c.get("flint:street") {
            Some(Tag::Compound(s)) => Street::read(s),
            _ => None,
        },
        even: EvenGround::of(structure).map(Arc::new),
    }))
}
