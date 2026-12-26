//! What Bedrock's add-ons put into new land, read as their own files have it: chains of features (`minecraft:scatter_feature`,
//! `minecraft:tree_feature`, ...) that begin with a rule (`minecraft:feature_rules`). `plugin-sdk/js/scripts/addon/land.js`
//! brings the files into the data packs as features of the type `flint:addon`, with names as Java has them.
//!
//! After Mojang's documentation of features for Bedrock 1.26. Bedrock rolls other dice than Java, so the land is of the
//! same kind as there, without every tree standing in the same place. Unlike features of Java's, one of these says where
//! it ended up, which is where the next one of a `minecraft:sequence_feature` begins.

use super::super::biome::info_noise;
use super::super::providers::IntP;
use super::super::rand::Random;
use super::level::*;
use super::predicate::*;
use super::survive::can_survive;
use super::tree::addon::AddonTree;
use super::{Feature, Features, Place, configured, configured_ref};
use crate::data::blocks::registry;
use crate::data::items::Bits;
use crate::nbt::{Compound, Tag};
use crate::plugin::formula::{About, Land, Names, Steps};
use crate::world::worldgen::structure::piece::{Mirror, ROTATIONS, Rotation};
use crate::world::worldgen::structure::template::{self, Settings, transform};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// How much one feature may do with all those it names: a place is one, a block of a building a part of one.
const MOST: u32 = 40_000;
/// How often one of them may be scattered.
const MOST_TIMES: f32 = 4096.0;
/// How far features may name others that name others.
const DEEPEST: usize = 32;

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    if t != "flint:addon" { Ok(None) } else { Ok(Some(Arc::new(One::read(v)?))) }
}

// ---------------------------------------------------------------- blocks

/// How a file of a data pack names a block by what Bedrock calls it: `{ "flint:bedrock": "minecraft:planks", "states": {} }`. The
/// files of an add-on do, where they are otherwise what Java has.
pub(in crate::world::worldgen) const BEDROCKS: &str = "flint:bedrock";

/// Such a block; None: it is named as Java does.
pub(super) fn by_bedrock(v: &Value) -> Option<R<u16>> {
    let name = v.get(BEDROCKS)?;
    Some(block(&json!({ "name": name, "states": v.get("states") })))
}

/// A block as an add-on's file names it: `minecraft:oak_log`, `{ name, states }`, or one of its own as Flint has it
/// (`cool:reeds[age=3]`).
pub(in crate::world::worldgen) fn block(v: &Value) -> R<u16> {
    let name = v.as_str().or_else(|| v.get("name")?.as_str()).ok_or_else(|| format!("{v} is no block"))?;
    let unknown = || format!("there is no block {name}");
    if name.contains(':') && !name.starts_with("minecraft:") {
        let (plain, given) = name.split_once('[').unwrap_or((name, ""));
        let given: Vec<(&str, &str)> = given.trim_end_matches(']').split(',').filter_map(|p| p.split_once('=')).collect();
        return registry().state(plain, |k| given.iter().find(|p| p.0 == k).map(|p| p.1)).ok_or_else(unknown);
    }
    let states = v.get("states").and_then(Value::as_object).into_iter().flatten().filter_map(|(k, v)| {
        let v = match v {
            Value::Bool(is) => Tag::Byte(*is as i8),
            Value::String(s) => Tag::String(s.clone()),
            v => Tag::Int(v.as_i64()? as i32),
        };
        Some((k.clone(), v))
    });
    let mut all = Compound::new();
    states.for_each(|(k, v)| all.insert(k, v));
    let mut c = Compound::new();
    c.insert("name", Tag::String(if name.contains(':') { name.into() } else { format!("minecraft:{name}") }));
    c.insert("states", Tag::Compound(all));
    crate::world::building::state_of_bedrock(&c).ok_or_else(unknown)
}

/// Names that once stood for several blocks, which their states told apart.
const ONCE_ONE: [(&str, &[&str]); 9] = [
    ("log", &["oak_log", "spruce_log", "birch_log", "jungle_log"]),
    ("log2", &["acacia_log", "dark_oak_log"]),
    ("leaves", &["oak_leaves", "spruce_leaves", "birch_leaves", "jungle_leaves"]),
    ("leaves2", &["acacia_leaves", "dark_oak_leaves"]),
    ("tallgrass", &["short_grass", "fern"]),
    ("double_plant", &["sunflower", "lilac", "tall_grass", "large_fern", "rose_bush", "peony"]),
    ("sapling", &["oak_sapling", "spruce_sapling", "birch_sapling", "jungle_sapling", "acacia_sapling", "dark_oak_sapling"]),
    ("red_flower", &["poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "oxeye_daisy"]),
    ("air", &["air", "cave_air", "void_air"]),
];

/// Java's tags for those that Bedrock's blocks have by themselves.
const TAGS: [(&str, &str); 9] = [
    ("dirt", "dirt"),
    ("grass", "supports_vegetation"),
    ("sand", "sand"),
    ("stone", "base_stone_overworld"),
    ("snow", "snow"),
    ("wood", "logs"),
    ("log", "logs"),
    ("leaves", "leaves"),
    ("flower", "flowers"),
];

/// The blocks that a list in an add-on's file means. One that Java does not have is no harm there.
#[derive(Clone, Default)]
pub(super) struct Kinds {
    blocks: Vec<u16>,
    states: Vec<u16>,
    tags: Vec<&'static Bits>,
}

impl Kinds {
    /// Of a block, or of a list of them.
    pub(super) fn read(v: &Value) -> Kinds {
        let mut all = Kinds::default();
        for one in v.as_array().map_or(std::slice::from_ref(v), |list| list.as_slice()) {
            if let Some(tags) = one.get("tags").and_then(Value::as_str) {
                let named = tags.split('\'').skip(1).step_by(2);
                all.tags
                    .extend(TAGS.iter().filter(|(theirs, _)| named.clone().any(|n| n.trim_start_matches("minecraft:") == *theirs)).map(|(_, java)| tag(java)));
                continue;
            }
            let name = strip(one.as_str().or_else(|| one.get("name")?.as_str()).unwrap_or_default());
            let whole = one.get("states").and_then(Value::as_object).is_none_or(|states| states.is_empty()) && !name.contains('[');
            match ONCE_ONE.iter().find(|(once, _)| whole && *once == name) {
                Some((_, now)) => all.blocks.extend(now.iter().map(|name| block_index(name))),
                None => match block(one) {
                    Ok(s) if whole => all.blocks.push(block_of(s)),
                    Ok(s) => all.states.push(s),
                    Err(_) => {}
                },
            }
        }
        all
    }

    pub(super) fn of(v: &Value, key: &str) -> Option<Kinds> {
        v.get(key).map(Kinds::read)
    }

    pub(super) fn has(&self, s: u16) -> bool {
        self.blocks.contains(&block_of(s)) || self.states.contains(&s) || self.tags.iter().any(|t| in_tag(s, t))
    }

    /// These too.
    pub(super) fn and(mut self, more: &[&str]) -> Kinds {
        self.blocks.extend(more.iter().map(|name| block_index(name)));
        self
    }

    pub(super) fn with(mut self, more: Kinds) -> Kinds {
        self.blocks.extend(more.blocks);
        self.states.extend(more.states);
        self.tags.extend(more.tags);
        self
    }

    /// The names of all its blocks, as Java's features want to have them.
    pub(super) fn names(&self) -> Value {
        let tagged = (0..registry().blocks.len() as u16).filter(|&b| self.tags.iter().any(|t| in_tag(registry().blocks[b as usize].default, t)));
        let mut all: Vec<u16> = self.blocks.iter().copied().chain(self.states.iter().map(|&s| block_of(s))).chain(tagged).collect();
        all.sort();
        all.dedup();
        all.into_iter().map(|b| told(registry().blocks[b as usize].default)["id"].take()).collect()
    }
}

/// One block, or several with how likely each is: `[{ block, weight }]`, `[[block, weight]]`.
fn choice(v: &Value) -> R<Vec<(u16, f32)>> {
    let Some(list) = v.as_array() else { return Ok(vec![(block(v)?, 1.0)]) };
    let one = |v: &Value| match v {
        Value::Array(pair) => Ok((block(pair.first().unwrap_or(v))?, pair.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32)),
        _ => Ok((block(v.get("block").unwrap_or(v))?, float_or(v, "weight", 1.0))),
    };
    let all = list.iter().map(one).collect::<R<Vec<_>>>()?;
    if all.is_empty() { Err("names no block".into()) } else { Ok(all) }
}

fn pick<'a, T>(of: &'a [(T, f32)], r: &mut Random) -> Option<&'a T> {
    let all: f32 = of.iter().map(|e| e.1.max(0.0)).sum();
    let mut at = r.next_float() * all;
    of.iter()
        .find(|e| {
            at -= e.1.max(0.0);
            at < 0.0
        })
        .or(of.last())
        .map(|e| &e.0)
}

/// A block as it is at the side of another one that is in this direction: vines cling to it, cocoa grows out of it, what
/// hangs on a wall looks away from it.
pub(super) fn leaning(s: u16, to: Dir) -> u16 {
    if registry().values(s, to.name()).contains(&"true") {
        return with_prop(s, to.name(), "true");
    }
    let looks = if block_name(s) == "cocoa" { to } else { to.opposite() };
    if registry().values(s, "facing").contains(&looks.name()) { with_prop(s, "facing", looks.name()) } else { s }
}

/// The same block in water, if it can be, or out of it.
fn as_wet(l: &Region, p: P, s: u16) -> u16 {
    if !has_prop(s, "waterlogged") {
        return s;
    }
    with_prop(s, "waterlogged", if l.fluid(p).is_source_of(FLUID_WATER) { "true" } else { "false" })
}

// ---------------------------------------------------------------- numbers

/// `{ "range_min": 4, "range_max": 7 }`, which is 4 to 6, or one number.
pub(super) fn range(v: Option<&Value>, usual: i32, [low, high]: [i32; 2]) -> IntP {
    let whole = |v: Option<&Value>| v.and_then(Value::as_f64).map(|n| (n as i32).clamp(low, high));
    let of = |v: &Value| {
        let least = whole(v.get("range_min").or(v.get(0)))?;
        Some((least, whole(v.get("range_max").or(v.get(1))).unwrap_or(least)))
    };
    match v.and_then(of) {
        Some((least, most)) if most - 1 > least => IntP::Uniform(least, most - 1),
        Some((least, _)) => IntP::Const(least),
        None => IntP::Const(whole(v).unwrap_or(usual)),
    }
}

/// A chance: of a hundred, or `{ "numerator": 1, "denominator": 3 }`.
pub(super) fn chance(v: Option<&Value>, usual: f32) -> f32 {
    let Some(v) = v else { return usual };
    let of = |key: &str| v.get(key).and_then(Value::as_f64);
    match (of("numerator"), of("denominator")) {
        (Some(n), Some(d)) if d != 0.0 => (n / d) as f32,
        _ => v.as_f64().unwrap_or(0.0) as f32 / 100.0,
    }
}

/// A number, or a formula for one.
fn steps(v: Option<&Value>, usual: f32, names: &mut Names) -> R<Steps> {
    match v {
        None => Ok(Steps::number(usual)),
        Some(Value::String(text)) => Steps::read(text, names).map_err(|why| format!("the formula \"{text}\" {why}")),
        Some(Value::Bool(is)) => Ok(Steps::number(*is as u8 as f32)),
        Some(v) => v.as_f64().map(|n| Steps::number(n as f32)).ok_or_else(|| format!("{v} is no number")),
    }
}

struct Here<'a, 'l>(&'a Region<'l>);

impl Land for Here<'_, '_> {
    fn ask(&self, what: About, of: &[f32], names: &[String]) -> f32 {
        let at = |i: usize| of.get(i).copied().unwrap_or(0.0);
        let high = |hm: Hm| self.0.height_at(hm, at(0).floor() as i32, at(1).floor() as i32) as f32;
        match what {
            About::Heightmap => high(Hm::MotionBlocking),
            About::AboveSolid => high(Hm::OceanFloor),
            About::Noise => info_noise(at(0) as f64, at(1) as f64),
            About::Biome => {
                let is = self.0.biome(P::new(at(0) as i32, at(1) as i32, at(2) as i32));
                let is = registry().biomes[is as usize].0;
                names.iter().any(|n| strip(n) == strip(is)) as u8 as f32
            }
        }
    }
}

// ---------------------------------------------------------------- where

/// The distribution of a rule or of a `minecraft:scatter_feature`.
struct Scatter {
    times: Steps,
    chance: Steps,
    /// Which of x, y and z comes first.
    order: [usize; 3],
    axes: [Axis; 3],
    /// Up and down it counts from the ground.
    floor: bool,
}

enum Axis {
    At(Steps),
    Spread { how: Spread, from: Steps, to: Steps, step: i32, offset: i32 },
}

#[derive(Clone, Copy, PartialEq)]
enum Spread {
    Even,
    Middle,
    Edges,
    Grid { shakes: bool },
}

/// Where the variables are that every feature has: `originx` and on, `worldx` and on.
const VARIABLES: [&str; 6] = ["originx", "originy", "originz", "worldx", "worldy", "worldz"];

impl Scatter {
    fn read(v: &Value, names: &mut Names) -> R<Scatter> {
        let share = v.get("scatter_chance").and_then(|c| Some(c.get("numerator")?.as_f64()? / c.get("denominator")?.as_f64()? * 100.0));
        let chance = match share {
            Some(share) => Steps::number(share as f32),
            None => steps(v.get("scatter_chance"), 100.0, names)?,
        };
        let order = v.get("coordinate_eval_order").and_then(Value::as_str).unwrap_or("xzy").to_ascii_lowercase();
        let order: Vec<usize> = ['x', 'y', 'z'].iter().filter_map(|a| order.find(*a)).collect();
        let [x, y, z] = <[usize; 3]>::try_from(order).map_err(|_| "coordinate_eval_order is no order of x, y and z")?;
        let mut turns = [0; 3];
        for (axis, turn) in [x, y, z].into_iter().enumerate() {
            *turns.get_mut(turn).ok_or("coordinate_eval_order is no order of x, y and z")? = axis;
        }
        let mut axes = Vec::new();
        for axis in ["x", "y", "z"] {
            let of = v.get(axis);
            let Some(extent) = of.and_then(|v| v.get("extent")) else {
                axes.push(Axis::At(steps(of, 0.0, names)?));
                continue;
            };
            let of = of.unwrap_or(&Value::Null);
            axes.push(Axis::Spread {
                how: match of.get("distribution").and_then(Value::as_str).unwrap_or("uniform") {
                    "uniform" => Spread::Even,
                    "gaussian" | "triangle" => Spread::Middle,
                    "inverse_gaussian" => Spread::Edges,
                    how @ ("fixed_grid" | "jittered_grid") => Spread::Grid { shakes: how == "jittered_grid" },
                    how => return Err(format!("there is no distribution \"{how}\"")),
                },
                from: steps(extent.get(0), 0.0, names)?,
                to: steps(extent.get(1), 0.0, names)?,
                step: int_or(of, "step_size", 1).clamp(1, 1024),
                offset: int_or(of, "grid_offset", 0).clamp(0, 1024),
            });
        }
        Ok(Scatter {
            times: steps(v.get("iterations"), 1.0, names)?,
            chance,
            order: turns,
            axes: <[Axis; 3]>::try_from(axes).map_err(|_| "three axes")?,
            floor: bool_or(v, "project_input_to_floor", false),
        })
    }
}

/// The place of a grid that comes after `cell` others, and how often it has gone through all of this axis.
fn in_grid(cell: i32, [low, high]: [i32; 2], step: i32, offset: i32) -> (i32, i32) {
    let wide = (high - low + 1).max(1);
    let at = offset.wrapping_add(cell.wrapping_mul(step)).max(0);
    (low + at % wide, at / wide)
}

// ---------------------------------------------------------------- features

/// What a feature is put with: how much it may still do is `left`.
pub(super) struct Cx<'a, 'l> {
    f: &'a Features,
    pub(super) l: &'a mut Region<'l>,
    pub(super) r: &'a mut Random,
    left: u32,
}

impl Cx<'_, '_> {
    fn pay(&mut self, much: usize) -> Option<()> {
        self.left = self.left.checked_sub(much as u32).or_else(|| {
            self.left = 0;
            None
        })?;
        Some(())
    }
}

/// A feature that another one names: an add-on's, or one of Java's.
#[derive(Clone)]
pub(super) enum Part {
    Own(Arc<One>),
    Game(Arc<Feature>),
}

impl Part {
    /// The one of this name, as the data packs have it, or one that is written out in its place.
    pub(super) fn named(v: &Value) -> R<Part> {
        static KNOWN: OnceLock<Mutex<HashMap<String, Part>>> = OnceLock::new();
        let Some(id) = v.as_str().map(strip) else {
            return if ty(v) == "flint:addon" { One::read(v).map(|one| Part::Own(Arc::new(one))) } else { configured(v).map(Part::Game) };
        };
        let known = KNOWN.get_or_init(Default::default);
        if let Some(part) = known.lock().unwrap().get(id) {
            return Ok(part.clone());
        }
        let file = crate::data::items::datapack_json(&format!("worldgen/feature/{id}")).ok_or_else(|| format!("there is no feature {id}"))?;
        let part = if ty(&file) == "flint:addon" {
            Part::Own(Arc::new(One::read(&file).map_err(|why| if why.starts_with(TOO_DEEP) { why } else { format!("{id}: {why}") })?))
        } else {
            Part::Game(configured_ref(id)?)
        };
        known.lock().unwrap().insert(id.to_string(), part.clone());
        Ok(part)
    }

    fn of(v: &Value, key: &str) -> R<Part> {
        Part::named(field(v, key)?)
    }

    /// Put it there. Where the next one goes on, None if there was no place for it.
    pub(super) fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        match self {
            Part::Own(one) => one.put(cx, p),
            Part::Game(feature) => {
                cx.pay(8)?;
                // (Java's own reach 16 blocks and more, and trust that they begin in the middle: see `Modifier::Near`.)
                let near = |v: i32, c: i32| (c * 16 - 8..c * 16 + 24).contains(&v);
                let there = near(p.x, cx.l.cx) && near(p.z, cx.l.cz) && !cx.l.is_outside_build_height(p.y);
                (there && feature.place(cx.f, cx.l, cx.r, p)).then_some(p)
            }
        }
    }
}

const TOO_DEEP: &str = "its features name one another";

/// One of an add-on's features, or a rule that says where one goes.
pub(super) struct One {
    what: What,
    names: Names,
}

enum What {
    /// All at the same place, up to the first that finds one (`Some(true)`) or finds none.
    All(Vec<Part>, Option<bool>),
    /// One after the other, each where the last one ended.
    Row(Vec<Part>),
    OneOf(Vec<(Part, f32)>),
    /// The first whose condition holds; or, if those count only that found a place, the first of these.
    When {
        of: Vec<(Part, Steps)>,
        placed: bool,
    },
    /// A rule's begins in the corner of its chunk at height 0, and only goes into these biomes.
    Scatter {
        how: Scatter,
        of: Part,
        rule: Option<[u64; 4]>,
    },
    Search {
        of: Part,
        min: P,
        max: P,
        axis: Dir,
        needs: i32,
    },
    Snap {
        of: Part,
        far: i32,
        to: Surface,
        air: bool,
        water: bool,
        on: Option<Kinds>,
    },
    Below {
        of: Part,
        by: i32,
    },
    Walls {
        of: Part,
        up: i32,
        down: i32,
        far: i32,
    },
    /// Over the whole ground of a chunk: everywhere, or in rectangles with this much left empty.
    Ground(Part),
    Rects {
        of: Vec<(Part, [i32; 2])>,
        empty: f32,
    },
    Block(Block),
    Column(Column),
    Clings(Clings),
    Lump {
        block: u16,
        radius: i32,
        chance: f32,
        open: Dir,
    },
    OnBark {
        block: u16,
        bark: bool,
        beside: bool,
    },
    Building(Building),
    Tree(Box<AddonTree>),
    /// One of Java's that does the same.
    Java(Arc<Feature>),
}

#[derive(Clone, Copy, PartialEq)]
enum Surface {
    Floor,
    Ceiling,
    Wall,
}

struct Block {
    of: Vec<(u16, f32)>,
    over: Option<Kinds>,
    beside: Option<Beside>,
    not_beside: Vec<(Dir, Kinds)>,
    survives: bool,
    room: bool,
    turns: bool,
}

struct Beside {
    /// (Those over and under it all have to be there.)
    ends: Vec<(Dir, Kinds)>,
    sides: Vec<(Dir, Kinds)>,
    all: Option<Kinds>,
    least: usize,
    turns: bool,
}

/// `minecraft:growing_plant_feature` and `minecraft:multipart_block_column_feature`.
struct Column {
    heights: Vec<(IntP, f32)>,
    up: bool,
    parts: Parts,
    water: bool,
    on: Option<Kinds>,
    over: Option<Kinds>,
}

enum Parts {
    Plant {
        body: Vec<(u16, f32)>,
        head: Vec<(u16, f32)>,
        age: Option<IntP>,
    },
    /// The tip, what is below it, the middle and the foot.
    Cone([u16; 4]),
}

/// `minecraft:multiface_feature`
struct Clings {
    block: u16,
    far: i32,
    to: Vec<Dir>,
    spreads: f32,
    on: Option<Kinds>,
}

struct Building {
    id: String,
    far: i32,
    turned: Option<Rotation>,
    centre: bool,
    grounded: bool,
    unburied: bool,
    over: Option<Kinds>,
}

thread_local! {
    /// How deep in one another the features are that are being read right now.
    static DEEP: Cell<usize> = const { Cell::new(0) };
}

impl One {
    /// From a feature's or a rule's file, with `"type": "flint:addon"` beside what is in it.
    fn read(v: &Value) -> R<One> {
        let (kind, body) = v.as_object().and_then(|v| v.iter().find(|(k, _)| k.starts_with("minecraft:"))).ok_or("it is no feature")?;
        if DEEP.get() >= DEEPEST {
            return Err(format!("{TOO_DEEP} in a circle, or one another more than {DEEPEST} times"));
        }
        DEEP.set(DEEP.get() + 1);
        let mut names = Names::default();
        VARIABLES.iter().for_each(|name| _ = names.place(name));
        let what = What::read(strip(kind), body, &mut names);
        DEEP.set(DEEP.get() - 1);
        Ok(One { what: what?, names })
    }

    /// The variables of its formulas for a place.
    fn room(&self, p: P) -> Vec<f32> {
        let mut room = self.names.room();
        for (i, v) in [p.x, p.y, p.z, p.x, p.y, p.z].into_iter().enumerate() {
            room[i] = v as f32;
        }
        room
    }
}

fn number(of: &Steps, room: &mut [f32], cx: &mut Cx) -> f32 {
    of.always().unwrap_or_else(|| of.run_in(room, &mut fastrand::Rng::with_seed(cx.r.next_long() as u64), &Here(cx.l)))
}

impl Place for One {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        self.put(&mut Cx { f, l, r, left: MOST }, p).is_some()
    }
}

/// Air, or water if that will do.
fn open(l: &Region, p: P, air: bool, water: bool) -> bool {
    let s = l.get(p);
    air && is_air(s) || water && l.fluid(p).is_source_of(FLUID_WATER) && !is_solid(s)
}

/// The columns of the chunk that a place is in.
fn columns(p: P) -> impl Iterator<Item = (i32, i32)> {
    let (x, z) = (p.x >> 4 << 4, p.z >> 4 << 4);
    (0..256).map(move |i| (x + (i & 15), z + (i >> 4)))
}

impl One {
    pub(super) fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        cx.pay(1)?;
        if !cx.l.has_chunk(p.x >> 4, p.z >> 4) {
            return None;
        }
        match &self.what {
            What::All(all, stop) => {
                let mut any = None;
                for part in all {
                    let placed = part.put(cx, p);
                    any = any.or(placed.map(|_| p));
                    if *stop == Some(placed.is_some()) {
                        break;
                    }
                }
                any
            }
            What::Row(all) => all.iter().try_fold(p, |at, part| part.put(cx, at)),
            What::OneOf(all) => pick(all, cx.r)?.put(cx, p),
            What::When { of, placed } => {
                let mut room = self.room(p);
                for (part, when) in of {
                    if number(when, &mut room, cx) != 0.0 {
                        let at = part.put(cx, p);
                        if at.is_some() || !placed {
                            return at;
                        }
                    }
                }
                None
            }
            What::Scatter { how, of, rule } => self.scatter(how, of, rule.as_ref(), cx, p),
            What::Search { of, min, max, axis, needs } => {
                let ends = |a: Dir| {
                    let of = |p: P| [p.x, p.y, p.z][a.axis() as usize];
                    let all = of(*min)..=of(*max);
                    if a.step() == (a.step().0.abs(), a.step().1.abs(), a.step().2.abs()) { all.collect::<Vec<_>>() } else { all.rev().collect() }
                };
                let [first, second, third] = match axis.axis() {
                    0 => [*axis, Dir::Up, Dir::South],
                    1 => [*axis, Dir::South, Dir::East],
                    _ => [*axis, Dir::Up, Dir::East],
                };
                let mut found = 0;
                for a in ends(first) {
                    for b in ends(second) {
                        for c in ends(third) {
                            let mut at = [p.x, p.y, p.z];
                            for (dir, by) in [(first, a), (second, b), (third, c)] {
                                at[dir.axis() as usize] += by;
                            }
                            if let Some(at) = of.put(cx, P::new(at[0], at[1], at[2])) {
                                found += 1;
                                if found >= *needs {
                                    return Some(at);
                                }
                            }
                        }
                    }
                }
                None
            }
            What::Snap { of, far, to, air, water, on } => {
                let way = match to {
                    Surface::Floor => Dir::Down,
                    Surface::Ceiling => Dir::Up,
                    Surface::Wall => Dir::random_horizontal(cx.r),
                };
                let mut at = p;
                for _ in 0..*far {
                    if !open(cx.l, at, *air, *water) {
                        return None;
                    }
                    let next = at.rel(way);
                    let s = cx.l.get(next);
                    if is_solid(s) {
                        let same = cx.l.biome(at) == cx.l.biome(p) && on.as_ref().is_none_or(|on| on.has(s));
                        return if same { of.put(cx, at) } else { None };
                    }
                    at = next;
                }
                None
            }
            What::Below { of, by } => {
                if p.y + by > cx.l.height_at(Hm::WorldSurfaceWg, p.x, p.z) {
                    return None;
                }
                of.put(cx, p)
            }
            What::Walls { of, up, down, far } => {
                let mut high = false;
                for dir in Dir::HORIZONTAL {
                    for n in 1..=*far {
                        let at = p.rel_n(dir, n);
                        let by = cx.l.height_at(Hm::WorldSurface, at.x, at.z) - p.y;
                        if -by > *down {
                            return None;
                        }
                        high |= by >= *up;
                    }
                }
                if high { of.put(cx, p) } else { None }
            }
            What::Ground(of) => {
                let mut any = None;
                for (x, z) in columns(p) {
                    any = of.put(cx, P::new(x, cx.l.height_at(Hm::WorldSurface, x, z), z)).or(any);
                }
                any
            }
            What::Rects { of, empty } => {
                let (x, z) = (p.x >> 4 << 4, p.z >> 4 << 4);
                let mut taken = [false; 256];
                let (mut left, mut any) = ((256.0 * (1.0 - empty)) as i32, None);
                for _ in 0..64 {
                    let (part, [wide, deep]) = &of[cx.r.next_int_bound(of.len() as i32) as usize];
                    let (dx, dz) = (cx.r.next_int_bound(17 - wide), cx.r.next_int_bound(17 - deep));
                    let cells = || (0..wide * deep).map(|i| (dx + i % wide + (dz + i / wide) * 16) as usize);
                    if left < wide * deep || cells().any(|c| taken[c]) {
                        continue;
                    }
                    cells().for_each(|c| taken[c] = true);
                    left -= wide * deep;
                    let (x, z) = (x + dx + wide / 2, z + dz + deep / 2);
                    any = part.put(cx, P::new(x, cx.l.height_at(Hm::WorldSurface, x, z), z)).or(any);
                }
                any
            }
            What::Block(one) => one.put(cx, p),
            What::Column(one) => one.put(cx, p),
            What::Clings(one) => one.put(cx, p),
            What::Lump { block, radius, chance, open } => {
                let mut any = None;
                for (x, y, z) in cube(*radius) {
                    let at = p.offset(x, y, z);
                    let bare = |d: Dir| !is_solid(cx.l.get(at.rel(d)));
                    if is_solid(cx.l.get(at)) && Dir::ALL.iter().all(|&d| d == *open || !bare(d)) && bare(*open) && cx.r.next_float() < *chance {
                        cx.l.set3(at, *block);
                        any = Some(at);
                    }
                }
                any
            }
            What::OnBark { block, bark, beside } => {
                let s = cx.l.get(p);
                if *bark && !in_tag(s, blocks().logs) {
                    return None;
                }
                let along = prop_value(s, "axis").unwrap_or("y");
                let mut ways = Dir::HORIZONTAL;
                shuffle(&mut ways, cx.r);
                let of = *ways.iter().find(|d| !*bark || along != if matches!(d, Dir::East | Dir::West) { "x" } else { "z" })?;
                let at = p.rel(of);
                let lonely = *beside || Dir::HORIZONTAL.iter().all(|&d| !cx.l.is(at.rel(d), block_of(*block)));
                (lonely && cx.l.is_air(at)).then(|| {
                    cx.l.set3(at, leaning(*block, of.opposite()));
                    at
                })
            }
            What::Building(one) => one.put(cx, p),
            What::Tree(tree) => {
                cx.pay(64)?;
                tree.put(cx, p)
            }
            What::Java(feature) => Part::Game(feature.clone()).put(cx, p),
        }
    }

    fn scatter(&self, how: &Scatter, of: &Part, rule: Option<&[u64; 4]>, cx: &mut Cx, p: P) -> Option<P> {
        let p = if rule.is_some() { P::new(p.x >> 4 << 4, 0, p.z >> 4 << 4) } else { p };
        let mut room = self.room(p);
        let share = number(&how.chance, &mut room, cx) / 100.0;
        if share < 1.0 && cx.r.next_float() >= share {
            return None;
        }
        let times = number(&how.times, &mut room, cx).clamp(0.0, MOST_TIMES) as i32;
        let mut last = None;
        for n in 0..times {
            let from = [p.x, p.y, p.z];
            let mut at = from;
            let mut cell = n;
            for &a in &how.order {
                let by = match &how.axes[a] {
                    Axis::At(at) => number(at, &mut room, cx) as i32,
                    Axis::Spread { how, from, to, step, offset } => {
                        let ends = [from, to].map(|v| number(v, &mut room, cx) as i32);
                        let [low, high] = [ends[0].min(ends[1]), ends[0].max(ends[1])];
                        // (Far more than any land has, but no number that overflows.)
                        let [low, high] = [low.clamp(-4096, 4096), high.clamp(-4096, 4096)];
                        let wide = (high - low) as f32;
                        let middle = |r: &mut Random| (r.next_float() + r.next_float()) / 2.0;
                        match how {
                            _ if low == high => low,
                            Spread::Even => low + cx.r.next_int_bound(high - low),
                            Spread::Middle => low + (middle(cx.r) * wide) as i32,
                            Spread::Edges => low + ((middle(cx.r) + 0.5).fract() * wide) as i32,
                            Spread::Grid { shakes } => {
                                let shake = if *shakes { cx.r.next_int_bound(*step) } else { 0 };
                                let (at, next) = in_grid(cell, [low, high], *step, *offset);
                                cell = next;
                                (at + shake).min(high)
                            }
                        }
                    }
                };
                let from = if a == 1 && how.floor { cx.l.height_at(Hm::MotionBlocking, at[0], at[2]) } else { from[a] };
                at[a] = from.saturating_add(by.clamp(-30_000_000, 30_000_000));
                room[3 + a] = at[a] as f32;
            }
            let at = P::new(at[0], at[1], at[2]);
            let here = |set: &[u64; 4]| {
                let biome = cx.l.biome(at.at_y(at.y.clamp(cx.l.min_y, cx.l.max_y())));
                set[biome as usize / 64] >> (biome % 64) & 1 == 1
            };
            if cx.l.has_chunk(at.x >> 4, at.z >> 4) && rule.is_none_or(here) {
                last = of.put(cx, at).or(last);
            }
            if cx.left == 0 {
                break;
            }
        }
        last
    }
}

/// All places around one, as far as this along each axis.
fn cube(far: i32) -> impl Iterator<Item = (i32, i32, i32)> {
    let one = move || -far..=far;
    one().flat_map(move |x| one().flat_map(move |y| one().map(move |z| (x, y, z))))
}

impl Block {
    fn read(v: &Value) -> R<Block> {
        let side = |v: &Value, d: Dir, name: &str| v.get(name).map(|of| (d, Kinds::read(of)));
        let sides = |v: &Value| -> Vec<(Dir, Kinds)> {
            let own = Dir::HORIZONTAL.iter().filter_map(|&d| side(v, d, d.name()));
            own.chain(Dir::HORIZONTAL.iter().filter_map(|&d| side(v, d, "sides"))).collect()
        };
        let ends = |v: &Value| [side(v, Dir::Up, "top"), side(v, Dir::Down, "bottom")].into_iter().flatten().collect::<Vec<_>>();
        Ok(Block {
            of: choice(field(v, "places_block")?)?,
            over: Kinds::of(v, "may_replace"),
            beside: v.get("may_attach_to").map(|v| Beside {
                ends: ends(v),
                sides: sides(v),
                all: Kinds::of(v, "all"),
                least: int_or(v, "min_sides_must_attach", 1).clamp(0, 6) as usize,
                turns: bool_or(v, "auto_rotate", true),
            }),
            not_beside: v.get("may_not_attach_to").map_or_else(Vec::new, |v| {
                let all = Dir::ALL.iter().filter_map(|&d| side(v, d, "all"));
                ends(v).into_iter().chain(sides(v)).chain(all).collect()
            }),
            survives: bool_or(v, "enforce_survivability_rules", false),
            room: bool_or(v, "enforce_placement_rules", false),
            turns: bool_or(v, "randomize_rotation", false),
        })
    }

    fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        let mut s = *pick(&self.of, cx.r)?;
        let was = cx.l.get(p);
        let fits = match &self.over {
            Some(over) => over.has(was),
            None => !self.room || replaceable(was),
        };
        if !fits || cx.l.is_outside_build_height(p.y) {
            return None;
        }
        let near = |of: &(Dir, Kinds)| of.1.has(cx.l.get(p.rel(of.0)));
        if self.not_beside.iter().any(near) {
            return None;
        }
        if let Some(beside) = &self.beside {
            let to: Vec<Dir> = match &beside.all {
                Some(all) => Dir::ALL.into_iter().filter(|&d| all.has(cx.l.get(p.rel(d)))).collect(),
                None => beside.sides.iter().filter(|of| near(of)).map(|of| of.0).collect(),
            };
            let asked = beside.all.is_some() || !beside.sides.is_empty();
            if !beside.ends.iter().all(near) || asked && to.len() < beside.least {
                return None;
            }
            if beside.turns && !to.is_empty() {
                s = leaning(s, to[cx.r.next_int_bound(to.len() as i32) as usize]);
            }
        }
        if self.turns {
            let to = Dir::random_horizontal(cx.r).name();
            if registry().values(s, "facing").contains(&to) {
                s = with_prop(s, "facing", to);
            }
        }
        s = as_wet(cx.l, p, s);
        if self.survives && !can_survive(cx.l, p, s) {
            return None;
        }
        cx.l.set3(p, s).then_some(p)
    }
}

impl Column {
    fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        let way = if self.up { Dir::Up } else { Dir::Down };
        let stands_on = cx.l.get(p.rel(way.opposite()));
        if self.on.as_ref().map_or(!is_solid(stands_on), |on| !on.has(stands_on)) {
            return None;
        }
        let long = pick(&self.heights, cx.r)?.sample(cx.r);
        let free = |cx: &Cx, at: P| match &self.over {
            Some(over) => over.has(cx.l.get(at)),
            None => open(cx.l, at, true, self.water),
        };
        let long = (0..long).take_while(|&n| free(cx, p.rel_n(way, n))).count() as i32;
        for n in 0..long {
            let at = p.rel_n(way, n);
            let mut s = match &self.parts {
                Parts::Plant { head, age, .. } if n + 1 == long => {
                    let s = *pick(head, cx.r)?;
                    match age {
                        Some(age) if has_prop(s, "age") => super::state::try_set(s, "age", &age.sample(cx.r).to_string()),
                        _ => s,
                    }
                }
                Parts::Plant { body, .. } => *pick(body, cx.r)?,
                Parts::Cone([tip, below, middle, foot]) => match long - n {
                    1 => *tip,
                    2 => *below,
                    _ if n == 0 => *foot,
                    _ => *middle,
                },
            };
            if registry().values(s, "facing").contains(&way.name()) {
                s = with_prop(s, "facing", way.name());
            }
            s = as_wet(cx.l, at, s);
            cx.l.set3(at, s);
        }
        (long > 0).then(|| p.rel_n(way, long))
    }
}

impl Clings {
    /// What it would cling to there.
    fn side(&self, cx: &Cx, p: P, ways: &[Dir]) -> Option<Dir> {
        let s = cx.l.get(p);
        if !is_air(s) && !cx.l.fluid(p).is_source_of(FLUID_WATER) {
            return None;
        }
        let holds = |&d: &Dir| {
            let at = p.rel(d);
            cx.l.sturdy(at, d.opposite()) && self.on.as_ref().is_none_or(|on| on.has(cx.l.get(at)))
        };
        ways.iter().copied().find(holds)
    }

    fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        let mut ways = self.to.clone();
        shuffle(&mut ways, cx.r);
        // Here, or as far away along one of its ways as there is nothing between.
        let from = |cx: &Cx, way: Dir| {
            (1..=self.far).map(|n| p.rel_n(way, n)).take_while(|&at| !is_solid(cx.l.get(at))).find_map(|at| Some((at, self.side(cx, at, &ways)?)))
        };
        let (mut at, mut side) = self.side(cx, p, &ways).map(|d| (p, d)).or_else(|| ways.iter().find_map(|&way| from(cx, way)))?;
        let first = at;
        for _ in 0..16 {
            let s = as_wet(cx.l, at, leaning(self.block, side));
            cx.l.set3(at, s);
            if cx.r.next_float() >= self.spreads {
                break;
            }
            let mut next: Vec<Dir> = Dir::ALL.into_iter().filter(|d| d.axis() != side.axis()).collect();
            shuffle(&mut next, cx.r);
            let Some(to) = next.iter().map(|&d| at.rel(d)).find_map(|q| Some((q, self.side(cx, q, &[side]).or_else(|| self.side(cx, q, &ways))?))) else {
                break;
            };
            (at, side) = to;
        }
        Some(first)
    }
}

impl Building {
    fn read(v: &Value) -> R<Building> {
        let limits = v.get("constraints");
        let limit = |name: &str| limits.and_then(|l| l.get(name));
        let lets = limit("block_intersection").and_then(|b| b.get("block_allowlist").or(b.get("block_whitelist")));
        Ok(Building {
            id: str_of(v, "structure_name")?.to_string(),
            far: int_or(v, "adjustment_radius", 0).clamp(0, 16),
            // (As Bedrock has saved it, it looks south.)
            turned: match v.get("facing_direction").and_then(Value::as_str).unwrap_or("random") {
                "south" => Some(Rotation::None),
                "west" => Some(Rotation::Cw90),
                "north" => Some(Rotation::Cw180),
                "east" => Some(Rotation::Ccw90),
                _ => None,
            },
            centre: bool_or(v, "rotate_around_center", false),
            grounded: limit("grounded").is_some(),
            unburied: limit("unburied").is_some(),
            over: lets.map(Kinds::read),
        })
    }

    fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        let t = template::find(&self.id)?;
        let turned = self.turned.unwrap_or_else(|| ROTATIONS[cx.r.next_int_bound(4) as usize]);
        let pivot = if self.centre { P::new(t.size.x / 2, 0, t.size.z / 2) } else { P::default() };
        let blocks = t.palettes.first()?;
        let limited = self.grounded || self.unburied || self.over.is_some();
        let mut around: Vec<P> = cube(self.far).filter(|at| at.1 == 0).map(|(x, _, z)| p.offset(x, 0, z)).collect();
        around.sort_by_key(|at| at.manhattan(p));
        for at in around {
            // (One costs as much as it has blocks to look at.)
            cx.pay(1 + blocks.len() / 64)?;
            let fits = |cx: &Cx| {
                blocks.iter().all(|b| {
                    let q = transform(b.pos, Mirror::None, turned, pivot).add(at);
                    let over = self.over.as_ref().is_none_or(|over| over.has(cx.l.get(q)));
                    let stands = !self.grounded || b.pos.y > 0 || is_air(b.state) || is_solid(cx.l.get(q.below()));
                    let bare = !self.unburied || b.pos.y + 1 < t.size.y || is_air(b.state) || cx.l.is_air(q.above());
                    over && stands && bare
                })
            };
            if limited && !fits(cx) {
                continue;
            }
            let s = Settings { rotation: turned, pivot, ..Default::default() };
            return t.place_in_world(cx.l, at, at, &s, cx.r, 2).then_some(at);
        }
        None
    }
}

// ---------------------------------------------------------------- reading

/// A block as Java's features want to have it.
pub(in crate::world::worldgen) fn told(s: u16) -> Value {
    let name = block_name(s);
    let props: serde_json::Map<String, Value> = registry().props(s).map(|(k, v)| (k.to_string(), Value::from(v))).collect();
    let name = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    json!({"id": name, "properties": props})
}

/// A range as Java writes one.
fn written(of: &IntP) -> Value {
    json!({"type": "uniform", "min_inclusive": of.min_inclusive(), "max_inclusive": of.max_inclusive()})
}

impl What {
    fn read(kind: &str, v: &Value, names: &mut Names) -> R<What> {
        let parts = |key: &str| -> R<Vec<Part>> { field(v, key)?.as_array().ok_or_else(|| format!("{key} is no list"))?.iter().map(Part::named).collect() };
        let java = |of: Value| configured(&of).map(What::Java);
        Ok(match kind {
            "aggregate_feature" => What::All(
                parts("features")?,
                match v.get("early_out").and_then(Value::as_str) {
                    Some("first_success") => Some(true),
                    Some("first_failure") => Some(false),
                    _ => None,
                },
            ),
            "sequence_feature" => What::Row(parts("features")?),
            "weighted_random_feature" => {
                let one = |v: &Value| Ok((Part::named(v.get(0).unwrap_or(v))?, v.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32));
                What::OneOf(field(v, "features")?.as_array().ok_or("features is no list")?.iter().map(one).collect::<R<_>>()?)
            }
            "conditional_list" => {
                let mut of = Vec::new();
                for one in field(v, "conditional_features")?.as_array().ok_or("conditional_features is no list")? {
                    of.push((Part::of(one, "places_feature")?, steps(one.get("condition"), 1.0, names)?));
                }
                What::When { of, placed: v.get("early_out_scheme").and_then(Value::as_str) == Some("placement_success") }
            }
            "scatter_feature" => {
                What::Scatter { how: Scatter::read(v.get("distribution").unwrap_or(v), names)?, of: Part::of(v, "places_feature")?, rule: None }
            }
            "feature_rules" => {
                let mut set = [0u64; 4];
                for b in parse_biomes(field(v, "biomes")?)? {
                    set[b as usize / 64] |= 1 << (b % 64);
                }
                let how = Scatter::read(v.get("distribution").unwrap_or(&Value::Null), names)?;
                What::Scatter { how, of: Part::of(field(v, "description")?, "places_feature")?, rule: Some(set) }
            }
            "search_feature" => {
                let volume = field(v, "search_volume")?;
                let end = |key: &str| vec3(volume.get(key)).map(|p| P::new(p.x.clamp(-16, 16), p.y.clamp(-64, 64), p.z.clamp(-16, 16)));
                let axis = match str_of(v, "search_axis")? {
                    "-x" => Dir::West,
                    "+x" => Dir::East,
                    "-y" => Dir::Down,
                    "+y" => Dir::Up,
                    "-z" => Dir::North,
                    "+z" => Dir::South,
                    axis => return Err(format!("there is no axis \"{axis}\"")),
                };
                What::Search { of: Part::of(v, "places_feature")?, min: end("min")?, max: end("max")?, axis, needs: int_or(v, "required_successes", 1).max(1) }
            }
            "snap_to_surface_feature" => What::Snap {
                of: Part::of(v, "feature_to_snap")?,
                far: int_or(v, "search_range", int_or(v, "vertical_search_range", 12)).clamp(1, 384),
                to: match v.get("surface").and_then(Value::as_str) {
                    Some("ceiling") => Surface::Ceiling,
                    Some("random_horizontal") => Surface::Wall,
                    _ => Surface::Floor,
                },
                air: bool_or(v, "allow_air_placement", true),
                water: bool_or(v, "allow_underwater_placement", false),
                on: Kinds::of(v, "allowed_surface_blocks"),
            },
            "surface_relative_threshold_feature" => {
                What::Below { of: Part::of(v, "feature_to_place")?, by: int_or(v, "minimum_distance_below_surface", 0).clamp(-512, 512) }
            }
            "height_difference_filter_feature" => What::Walls {
                of: Part::of(v, "places_feature")?,
                up: int_or(v, "min_required_upward_height_diff", 0),
                down: int_or(v, "max_allowed_downward_height_diff", 512),
                far: int_or(v, "search_radius", 1).clamp(1, 16),
            },
            // (Only what is built in it: the land around it stays as it is.)
            "beards_and_shavers" => What::All(vec![Part::of(v, "places_feature")?], None),
            "scan_surface" => What::Ground(Part::of(v, "scan_surface_feature")?),
            "rect_layout" => {
                let size = |v: &Value, i: usize| v.get("area_dimensions").and_then(|a| a.get(i)?.as_i64()).unwrap_or(1).clamp(1, 16) as i32;
                let areas = field(v, "feature_areas")?.as_array().ok_or("feature_areas is no list")?;
                let of = areas.iter().map(|v| Ok((Part::of(v, "feature")?, [size(v, 0), size(v, 1)]))).collect::<R<Vec<_>>>()?;
                if of.is_empty() {
                    return Err("feature_areas is empty".into());
                }
                What::Rects { of, empty: float_or(v, "ratio_of_empty_space", 0.0).clamp(0.0, 1.0) }
            }
            "single_block_feature" => What::Block(Block::read(v)?),
            "growing_plant_feature" => {
                let one = |v: &Value| (range(v.get(0), 1, [1, 384]), v.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32);
                What::Column(Column {
                    heights: field(v, "height_distribution")?.as_array().ok_or("height_distribution is no list")?.iter().map(one).collect(),
                    up: v.get("growth_direction").and_then(Value::as_str).is_none_or(|d| !d.eq_ignore_ascii_case("down")),
                    parts: Parts::Plant {
                        body: choice(field(v, "body_blocks")?)?,
                        head: choice(field(v, "head_blocks")?)?,
                        age: v.get("age").map(|v| range(Some(v), 0, [0, 25])),
                    },
                    water: bool_or(v, "allow_water", false),
                    on: None,
                    over: None,
                })
            }
            "multipart_block_column_feature" => {
                let one =
                    |v: &Value| (range(v.get("value").or(v.get(0)), 1, [1, 384]), v.get("weight").or(v.get(1)).and_then(Value::as_f64).unwrap_or(1.0) as f32);
                let block = |key: &str| block(field(v, key)?);
                What::Column(Column {
                    heights: match v.get("weighted_heights").and_then(Value::as_array) {
                        Some(all) => all.iter().map(one).collect(),
                        None => vec![(range(v.get("height_range"), 1, [1, 384]), 1.0)],
                    },
                    up: v.get("direction").and_then(Value::as_str).is_none_or(|d| !d.eq_ignore_ascii_case("down")),
                    parts: Parts::Cone([block("tip_block")?, block("frustum_block")?, block("middle_block")?, block("base_block")?]),
                    water: true,
                    on: Some(Kinds::of(v, "may_place_on").unwrap_or_default()).filter(|_| v.get("may_place_on").is_some()),
                    over: Kinds::of(v, "may_replace"),
                })
            }
            "multiface_feature" => {
                let may = |key: &str| bool_or(v, key, false);
                let mut to: Vec<Dir> = if may("can_place_on_wall") { Dir::HORIZONTAL.to_vec() } else { Vec::new() };
                to.extend([("can_place_on_floor", Dir::Down), ("can_place_on_ceiling", Dir::Up)].iter().filter(|w| may(w.0)).map(|w| w.1));
                What::Clings(Clings {
                    block: block(field(v, "places_block")?)?,
                    far: int_or(v, "search_range", 1).clamp(0, 64),
                    to,
                    spreads: float_or(v, "chance_of_spreading", 0.0),
                    on: Kinds::of(v, "can_place_on"),
                })
            }
            "partially_exposed_blob_feature" => What::Lump {
                block: block(field(v, "places_block")?)?,
                radius: int_or(v, "placement_radius_around_floor", 1).clamp(1, 8),
                chance: float_or(v, "placement_probability_per_valid_position", 1.0),
                open: v.get("exposed_face").and_then(Value::as_str).and_then(Dir::from_name).unwrap_or(Dir::Up),
            },
            "horizontal_tree_decoration_feature" => {
                What::OnBark { block: block(field(v, "places_block")?)?, bark: bool_or(v, "bark_side_only", false), beside: bool_or(v, "allow_adjacent", true) }
            }
            "structure_template_feature" => What::Building(Building::read(v)?),
            "tree_feature" => What::Tree(Box::new(AddonTree::read(v)?)),
            "ore_feature" => {
                let mut targets = Vec::new();
                let rules = v.get("replace_rules").and_then(Value::as_array).map_or(std::slice::from_ref(v), |r| r.as_slice());
                for rule in rules {
                    let puts = told(block(field(rule, "places_block")?)?);
                    let over = Kinds::of(rule, "may_replace").map(|kinds| kinds.names());
                    let test = |name: &Value| json!({"target": {"predicate_type": "block_match", "block": name}, "state": puts});
                    if over.is_none() {
                        targets.push(json!({"target": {"predicate_type": "tag_match", "tag": "minecraft:stone_ore_replaceables"}, "state": puts}));
                    }
                    targets.extend(over.iter().filter_map(Value::as_array).flatten().map(test));
                }
                java(json!({"type": "ore", "targets": targets, "size": int_or(v, "count", 9).clamp(1, 64), "discard_chance_on_air_exposure": 0.0}))?
            }
            "vegetation_patch_feature" => {
                // (Java's names the plants by their file.)
                Part::of(v, "vegetation_feature")?;
                java(json!({
                    "type": if bool_or(v, "waterlogged", false) { "waterlogged_vegetation_patch" } else { "vegetation_patch" },
                    "replaceable": Kinds::of(v, "replaceable_blocks").unwrap_or_default().names(),
                    "ground_state": told(block(field(v, "ground_block")?)?),
                    "vegetation_feature": {"feature": field(v, "vegetation_feature")?, "placement": []},
                    "surface": if v.get("surface").and_then(Value::as_str) == Some("ceiling") { "ceiling" } else { "floor" },
                    "depth": written(&range(v.get("depth"), 1, [1, 32])),
                    "extra_bottom_block_chance": float_or(v, "extra_deep_block_chance", 0.0),
                    "vertical_range": int_or(v, "vertical_range", 5).clamp(1, 64),
                    "vegetation_chance": float_or(v, "vegetation_chance", 0.0),
                    "xz_radius": written(&range(v.get("horizontal_radius"), 1, [0, 12])),
                    "extra_edge_column_chance": float_or(v, "extra_edge_column_chance", 0.0)
                }))?
            }
            "geode_feature" => {
                let layer = |key: &str| block(field(v, key)?).map(told);
                let between = |least: &str, most: &str, [low, high]: [i32; 2]| {
                    let [a, b] = [int_or(v, least, low).clamp(0, 20), int_or(v, most, high).clamp(1, 20)];
                    json!({"type": "uniform", "min_inclusive": a.min(b), "max_inclusive": b})
                };
                let inside = v.get("inner_placements").and_then(Value::as_array).into_iter().flatten().map(|b| block(b).map(told)).collect::<R<Vec<_>>>()?;
                java(json!({
                    "type": "geode",
                    "blocks": {
                        "filling_provider": layer("filler")?,
                        "inner_layer_provider": layer("inner_layer")?,
                        "alternate_inner_layer_provider": layer("alternate_inner_layer")?,
                        "middle_layer_provider": layer("middle_layer")?,
                        "outer_layer_provider": layer("outer_layer")?,
                        "inner_placements": inside,
                        "cannot_replace": "#minecraft:features_cannot_replace",
                        "invalid_blocks": "#minecraft:geode_invalid_blocks"
                    },
                    "crack": {
                        "generate_crack_chance": float_or(v, "generate_crack_chance", 1.0),
                        "base_crack_size": float_or(v, "base_crack_size", 2.0).clamp(0.0, 5.0),
                        "crack_point_offset": float_or(v, "crack_point_offset", 2.0).clamp(0.0, 10.0) as i32
                    },
                    "use_potential_placements_chance": if inside.is_empty() { 0.0 } else { float_or(v, "use_potential_placements_chance", 0.35) },
                    "use_alternate_layer0_chance": float_or(v, "use_alternate_layer0_chance", 0.0),
                    "placements_require_layer0_alternate": bool_or(v, "placements_require_layer0_alternate", true),
                    "outer_wall_distance": between("min_outer_wall_distance", "max_outer_wall_distance", [4, 5]),
                    "distribution_points": between("min_distribution_points", "max_distribution_points", [3, 4]),
                    "point_offset": between("min_point_offset", "max_point_offset", [1, 2]),
                    "min_gen_offset": -int_or(v, "max_radius", 16).clamp(1, 16),
                    "max_gen_offset": int_or(v, "max_radius", 16).clamp(1, 16),
                    "noise_multiplier": float_or(v, "noise_multiplier", 0.05).clamp(0.0, 1.0),
                    "invalid_blocks_threshold": int_or(v, "invalid_blocks_threshold", 1)
                }))?
            }
            "sculk_patch_feature" => java(json!({
                "type": "sculk_patch",
                "charge_count": int_or(v, "cursor_count", 10).clamp(1, 32),
                "amount_per_charge": int_or(v, "charge_amount", 32).clamp(1, 500),
                "spread_attempts": int_or(v, "spread_attempts", 64).clamp(1, 64),
                "growth_rounds": int_or(v, "growth_rounds", 0).clamp(0, 8),
                "spread_rounds": int_or(v, "spread_rounds", 1).clamp(0, 8)
            }))?,
            kind => return Err(format!("Flint does not know features of the kind {kind}")),
        })
    }
}

#[cfg(test)]
#[path = "addon_tests.rs"]
mod tests;
