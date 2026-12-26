//! Block predicates (`BlockPredicate`), structure rule tests (`RuleTest`) and the JSON shapes
//! they share with the rest of the feature data.

use super::super::biome::BiomeId;
use super::super::df::Coord;
use super::super::providers::Whole;
use super::super::rand::Random;
use super::super::structure::Biomes;
use super::level::*;
use super::survive::{View, can_survive};
use crate::data::blocks::registry;
use crate::data::java_to_bedrock;
use crate::data::reloaded::BlockTag;
use serde_json::Value;
use std::sync::Arc;

pub type R<T> = Result<T, String>;

pub fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

pub fn field<'a>(v: &'a Value, k: &str) -> R<&'a Value> {
    v.get(k).ok_or_else(|| format!("missing field {k}"))
}
pub fn int(v: &Value, k: &str) -> R<i32> {
    field(v, k)?.whole().map(|n| n as i32).ok_or_else(|| format!("{k} is not an int"))
}
pub fn int_or(v: &Value, k: &str, d: i32) -> i32 {
    v.get(k).and_then(|x| x.whole()).map(|n| n as i32).unwrap_or(d)
}
pub fn float(v: &Value, k: &str) -> R<f32> {
    field(v, k)?.as_f64().map(|n| n as f32).ok_or_else(|| format!("{k} is not a number"))
}
pub fn float_or(v: &Value, k: &str, d: f32) -> f32 {
    v.get(k).and_then(|x| x.as_f64()).map(|n| n as f32).unwrap_or(d)
}
pub fn bool_or(v: &Value, k: &str, d: bool) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(d)
}
pub fn str_of<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    field(v, k)?.as_str().ok_or_else(|| format!("{k} is not a string"))
}
pub fn ty(v: &Value) -> &str {
    strip(v.get("type").and_then(|t| t.as_str()).unwrap_or(""))
}
/// A `Vec3i` / `BlockPos` (a 3-element list).
pub fn vec3(v: Option<&Value>) -> R<P> {
    let Some(v) = v else { return Ok(P::default()) };
    let a = v.as_array().ok_or("position is not a list")?;
    let n = |i: usize| a.get(i).and_then(|x| x.whole()).map(|n| n as i32).ok_or("bad position");
    Ok(P::new(n(0)?, n(1)?, n(2)?))
}
pub fn dir(v: &Value, k: &str) -> R<Dir> {
    Dir::from_name(str_of(v, k)?).ok_or_else(|| format!("bad direction in {k}"))
}

/// A block state (`BlockState.CODEC`): "minecraft:x" (its default state) or {"id", "properties"}.
pub fn parse_state(v: &Value) -> R<u16> {
    let r = registry();
    if let Some(s) = v.as_str() {
        return r.block(strip(s)).map(|b| b.default).ok_or_else(|| format!("unknown block {s}"));
    }
    if let Some(state) = super::addon::by_bedrock(v) {
        return state;
    }
    let name = v.get("id").and_then(|n| n.as_str()).ok_or_else(|| format!("No key id in MapLike[{v}]"))?;
    let props = v.get("properties");
    r.state(strip(name), |k| props.and_then(|p| p.get(k)).and_then(|x| x.as_str())).ok_or_else(|| format!("unknown block {name}"))
}

/// The blocks of a tag in vanilla's order (`LinkedHashSet` with nested tags expanded in place).
pub fn tag_list(name: &str) -> Vec<u16> {
    fn add(name: &str, out: &mut Vec<u16>) {
        let n = strip(name.trim_start_matches('#'));
        let Some(j) = crate::data::items::datapack_json(&format!("tags/block/{n}")) else { return };
        for e in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let (id, required) = match e {
                Value::String(s) => (s.as_str(), true),
                _ => (e.get("id").and_then(|x| x.as_str()).unwrap_or(""), e.get("required").and_then(|x| x.as_bool()).unwrap_or(true)),
            };
            let _ = required;
            if let Some(t) = id.strip_prefix('#') {
                add(t, out);
            } else if let Some(b) = registry().block(strip(id)) {
                let i = registry().block_index(b.default);
                if !out.contains(&i) {
                    out.push(i);
                }
            }
        }
    }
    let mut out = Vec::new();
    add(name, &mut out);
    out
}

/// A `HolderSet<Block>`: one id, a list of ids, or a #tag.
#[derive(Clone)]
pub enum BlockSet {
    List(Vec<u16>),
    Tag(Arc<BlockTag>),
}

impl BlockSet {
    pub fn parse(v: &Value) -> R<BlockSet> {
        let one = |s: &str| -> R<u16> { registry().block(strip(s)).map(|b| registry().block_index(b.default)).ok_or_else(|| format!("unknown block {s}")) };
        match v {
            Value::String(s) if s.starts_with('#') => Ok(BlockSet::Tag(Arc::new(BlockTag::named(&s[1..])))),
            Value::String(s) => Ok(BlockSet::List(vec![one(s)?])),
            Value::Array(a) => Ok(BlockSet::List(a.iter().map(|x| one(x.as_str().unwrap_or(""))).collect::<R<_>>()?)),
            _ => Err("bad block set".into()),
        }
    }
    #[inline]
    pub fn contains(&self, s: u16) -> bool {
        match self {
            BlockSet::List(l) => l.contains(&block_of(s)),
            BlockSet::Tag(t) => t.has(block_of(s)),
        }
    }
    /// Blocks in order (for random picks).
    pub fn ordered(&self) -> Vec<u16> {
        match self {
            BlockSet::List(l) => l.clone(),
            BlockSet::Tag(t) => tag_list(t.name()),
        }
    }
}

/// A biome tag's biomes, nested tags expanded.
pub fn biome_tag(t: &str, out: &mut Vec<BiomeId>) {
    let Some(j) = crate::data::items::datapack_json(&format!("tags/worldgen/biome/{}", strip(t))) else { return };
    for e in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
        let n = e.as_str().or_else(|| e.get("id").and_then(|x| x.as_str())).unwrap_or("");
        if let Some(t) = n.strip_prefix('#') {
            biome_tag(t, out);
        } else if let Some(b) = registry().biome(strip(n)) {
            if !out.contains(&b) {
                out.push(b);
            }
        }
    }
}

/// `HolderSet<Biome>`.
pub fn parse_biomes(v: &Value) -> R<Vec<BiomeId>> {
    let r = registry();
    let mut out = Vec::new();
    let mut add = |s: &str| -> R<()> {
        if let Some(t) = s.strip_prefix('#') {
            if crate::data::start_files::tag_ids("worldgen/biome", t).is_none() {
                return Err(format!("unknown biome tag {t}"));
            }
            biome_tag(t, &mut out);
        } else {
            out.push(r.biome(strip(s)).ok_or_else(|| format!("unknown biome {s}"))?);
        }
        Ok(())
    };
    match v {
        Value::String(s) => add(s)?,
        Value::Array(a) => {
            for x in a {
                add(x.as_str().unwrap_or(""))?;
            }
        }
        _ => return Err("bad biome set".into()),
    }
    Ok(out)
}

// ---------------------------------------------------------------- block predicates

pub enum BlockPred {
    True,
    Not(Box<BlockPred>),
    AllOf(Vec<BlockPred>),
    AnyOf(Vec<BlockPred>),
    Blocks(P, BlockSet),
    Fluids { off: P, kinds: Vec<u8>, source: Option<bool>, level: Option<(i32, i32)> },
    Biomes(Biomes),
    Sturdy(P, Dir),
    Solid(P),
    Replaceable(P),
    WouldSurvive(P, u16),
    InsideWorld(P),
    Unobstructed,
    HeightRange(Coord, Coord),
    Volume(P, P, Box<BlockPred>),
    BelowHeightmap(Hm),
}

impl BlockPred {
    pub fn parse(v: &Value) -> R<BlockPred> {
        let off = || vec3(v.get("offset"));
        Ok(match ty(v) {
            "true" => BlockPred::True,
            "not" => BlockPred::Not(Box::new(BlockPred::parse(field(v, "predicate")?)?)),
            "all_of" => BlockPred::AllOf(field(v, "predicates")?.as_array().ok_or("predicates")?.iter().map(BlockPred::parse).collect::<R<_>>()?),
            "any_of" => BlockPred::AnyOf(field(v, "predicates")?.as_array().ok_or("predicates")?.iter().map(BlockPred::parse).collect::<R<_>>()?),
            "matching_blocks" => BlockPred::Blocks(off()?, BlockSet::parse(field(v, "blocks")?)?),
            "matching_block_tag" => BlockPred::Blocks(off()?, BlockSet::Tag(Arc::new(BlockTag::named(str_of(v, "tag")?)))),
            "matching_fluids" => {
                let kind = |s: &str| match strip(s) {
                    "water" => Ok(FLUID_WATER),
                    "lava" => Ok(FLUID_LAVA),
                    "empty" => Ok(FLUID_NONE),
                    _ => Err(format!("unknown fluid {s}")),
                };
                let kinds = match field(v, "fluids")? {
                    Value::String(s) if s.starts_with('#') => {
                        let ids = crate::data::start_files::tag_ids("fluid", strip(&s[1..])).ok_or_else(|| format!("unknown tag {s}"))?;
                        ids.iter().filter_map(|id| kind(id).ok()).collect()
                    }
                    Value::String(s) => vec![kind(s)?],
                    Value::Array(a) => a.iter().map(|x| kind(x.as_str().unwrap_or(""))).collect::<R<_>>()?,
                    _ => return Err("bad fluids".into()),
                };
                let st = v.get("state");
                let source = st.and_then(|s| s.get("source")).and_then(|x| x.as_str()).map(|x| x == "true");
                let level = st.and_then(|s| s.get("level")).map(|l| match l {
                    Value::String(n) => {
                        let n = n.parse().unwrap_or(0);
                        (n, n)
                    }
                    _ => (int_or(l, "min", i32::MIN), int_or(l, "max", i32::MAX)),
                });
                BlockPred::Fluids { off: off()?, kinds, source, level }
            }
            "matching_biomes" => {
                parse_biomes(field(v, "biomes")?)?;
                BlockPred::Biomes(Biomes::parse(field(v, "biomes")?))
            }
            "has_sturdy_face" => BlockPred::Sturdy(off()?, dir(v, "direction")?),
            "solid" => BlockPred::Solid(off()?),
            "replaceable" => BlockPred::Replaceable(off()?),
            "would_survive" => BlockPred::WouldSurvive(off()?, parse_state(field(v, "state")?)?),
            "inside_world_bounds" => BlockPred::InsideWorld(off()?),
            "unobstructed" => BlockPred::Unobstructed,
            "height_range" => BlockPred::HeightRange(
                Coord::parse_anchor(field(v, "min_inclusive")?).ok_or("bad anchor")?,
                Coord::parse_anchor(field(v, "max_inclusive")?).ok_or("bad anchor")?,
            ),
            "volume_match" => BlockPred::Volume(vec3(v.get("min"))?, vec3(v.get("max"))?, Box::new(BlockPred::parse(field(v, "match")?)?)),
            "below_heightmap" => BlockPred::BelowHeightmap(Hm::from_name(str_of(v, "heightmap")?).ok_or("bad heightmap")?),
            t => return Err(format!("unknown block predicate {t}")),
        })
    }

    pub fn test(&self, l: &impl View, p: P) -> bool {
        match self {
            BlockPred::True => true,
            BlockPred::Not(q) => !q.test(l, p),
            BlockPred::AllOf(v) => v.iter().all(|q| q.test(l, p)),
            BlockPred::AnyOf(v) => v.iter().any(|q| q.test(l, p)),
            BlockPred::Blocks(o, set) => set.contains(l.get(p.add(*o))),
            BlockPred::Fluids { off, kinds, source, level } => {
                let f = l.fluid(p.add(*off));
                if !kinds.contains(&f.kind) {
                    return false;
                }
                if f.is_empty() {
                    return source.is_none() && level.is_none();
                }
                source.is_none_or(|s| s == f.source) && level.is_none_or(|(lo, hi)| (f.amount as i32) >= lo && (f.amount as i32) <= hi)
            }
            BlockPred::Biomes(b) => b.contains(l.biome(p)),
            BlockPred::Sturdy(o, d) => l.sturdy(p.add(*o), *d),
            BlockPred::Solid(o) => is_solid(l.get(p.add(*o))),
            BlockPred::Replaceable(o) => replaceable(l.get(p.add(*o))),
            BlockPred::WouldSurvive(o, s) => can_survive(l, p.add(*o), *s),
            BlockPred::InsideWorld(o) => !l.outside_height(p.y + o.y),
            BlockPred::Unobstructed => l.unobstructed(p),
            BlockPred::HeightRange(lo, hi) => {
                let a = l.anchors();
                p.y >= lo.resolve(&a) && p.y <= hi.resolve(&a)
            }
            BlockPred::Volume(min, max, m) => {
                for ox in min.x..=max.x {
                    for oz in min.z..=max.z {
                        for oy in min.y..=max.y {
                            if !m.test(l, p.offset(ox, oy, oz)) {
                                return false;
                            }
                        }
                    }
                }
                true
            }
            BlockPred::BelowHeightmap(h) => p.y < l.height_at(*h, p.x, p.z),
        }
    }
}

// ---------------------------------------------------------------- rule tests

pub enum RuleTest {
    Always,
    Tag(BlockTag),
    Block(u16),
    State(u16),
    RandomBlock(u16, f32),
    RandomState(u16, f32),
    /// All states that are one on Bedrock, by its number there, and how likely.
    Bedrocks(u32, f32),
    Height(i32, i32),
    AllOf(Vec<RuleTest>),
    AnyOf(Vec<RuleTest>),
    Not(Box<RuleTest>),
}

impl RuleTest {
    pub fn parse(v: &Value) -> R<RuleTest> {
        let block = |k: &str| -> R<u16> {
            if v.get(k).is_some_and(Value::is_object) {
                return parse_state(&v[k]).map(block_of);
            }
            let s = str_of(v, k)?;
            registry().block(strip(s)).map(|b| registry().block_index(b.default)).ok_or_else(|| format!("unknown block {s}"))
        };
        let list = |k: &str| -> R<Vec<RuleTest>> { field(v, k)?.as_array().ok_or("rules")?.iter().map(RuleTest::parse).collect() };
        Ok(match strip(v.get("predicate_type").and_then(|t| t.as_str()).unwrap_or("")) {
            "always_true" => RuleTest::Always,
            "tag_match" => RuleTest::Tag(BlockTag::named(str_of(v, "tag")?)),
            "block_match" => RuleTest::Block(block("block")?),
            // (Bedrock knows less of a block than Java: all that are the same there.)
            "blockstate_match" | "random_blockstate_match" if super::addon::by_bedrock(field(v, "block_state")?).is_some() => {
                let state = parse_state(field(v, "block_state")?)?;
                RuleTest::Bedrocks(java_to_bedrock()[state as usize], v.get("probability").map_or(Ok(1.0), |_| float(v, "probability"))?)
            }
            "blockstate_match" => RuleTest::State(parse_state(field(v, "block_state")?)?),
            "random_block_match" => RuleTest::RandomBlock(block("block")?, float(v, "probability")?),
            "random_blockstate_match" => RuleTest::RandomState(parse_state(field(v, "block_state")?)?, float(v, "probability")?),
            "height_match" => RuleTest::Height(int(v, "min_inclusive")?, int(v, "max_inclusive")?),
            "all_of" => RuleTest::AllOf(list("rules")?),
            "any_of" => RuleTest::AnyOf(list("rules")?),
            "not" => RuleTest::Not(Box::new(RuleTest::parse(field(v, "rule")?)?)),
            t => return Err(format!("unknown rule test {t}")),
        })
    }

    /// Whether it asks only what block there is: not where, and not chance.
    pub fn is_of_state(&self) -> bool {
        match self {
            RuleTest::Always | RuleTest::Tag(_) | RuleTest::Block(_) | RuleTest::State(_) => true,
            RuleTest::RandomBlock(..) | RuleTest::RandomState(..) | RuleTest::Bedrocks(..) | RuleTest::Height(..) => false,
            RuleTest::AllOf(v) | RuleTest::AnyOf(v) => v.iter().all(RuleTest::is_of_state),
            RuleTest::Not(t) => t.is_of_state(),
        }
    }

    pub fn test(&self, s: u16, p: P, r: &mut Random) -> bool {
        match self {
            RuleTest::Always => true,
            RuleTest::Tag(t) => t.has(block_of(s)),
            RuleTest::Block(b) => block_of(s) == *b,
            RuleTest::State(x) => s == *x,
            RuleTest::RandomBlock(b, pr) => block_of(s) == *b && r.next_float() < *pr,
            RuleTest::RandomState(x, pr) => s == *x && r.next_float() < *pr,
            RuleTest::Bedrocks(id, pr) => java_to_bedrock().get(s as usize) == Some(id) && (*pr >= 1.0 || r.next_float() < *pr),
            RuleTest::Height(lo, hi) => *lo <= p.y && p.y <= *hi,
            RuleTest::AllOf(v) => v.iter().all(|t| t.test(s, p, r)),
            RuleTest::AnyOf(v) => v.iter().any(|t| t.test(s, p, r)),
            RuleTest::Not(t) => !t.test(s, p, r),
        }
    }
}
