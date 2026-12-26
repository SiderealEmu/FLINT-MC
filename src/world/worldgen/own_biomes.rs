//! Biomes that take a part of the game's land, each by itself. A data pack lays out a dimension's
//! biomes as a whole: the pack that wants one more has to name all of them, and only the last such
//! pack counts. Here a biome says in its own file where it wants to be, so any number of plugins and
//! packs bring biomes into one world, and none has to know of the others:
//!
//! ```json
//! "flint:land": {
//!     "takes": [{"dimension": "minecraft:overworld", "from": ["minecraft:plains"], "share": 0.25, "size": 300}],
//!     "ground": {"type": "minecraft:condition", "if_true": "...", "then_run": "..."}
//! }
//! ```
//!
//! `takes`: of the places where one of the biomes `from` would be (ids and `#tags`), this one is on
//! `share` of them, in patches some `size` blocks wide. Where several want a place, it goes to the one
//! whose own pattern is lowest there. `ground`: a material rule for the blocks of its ground, asked
//! before the dimension's own.
//!
//! `"flint:like": "minecraft:forest"` beside it: whatever the file does not say is as in that biome. A file for one of vanilla's own
//! can name itself there, and says only what is different.
//! `{"biome": "minecraft:forest", "without": ["minecraft:trees_birch_and_oak"]}` leaves out some of the
//! features that grow there.

use super::biome::BiomeId;
use super::feature::addon;
use super::feature::predicate::{R, parse_biomes, strip};
use super::noise::{NoiseStack, Perlin};
use super::rand::Random;
use crate::data::blocks::registry;
use crate::data::start_files::{self, Files};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};

const LAND: &str = "flint:land";
const LIKE: &str = "flint:like";
/// How wide its patches are if the file does not say, and what it may say.
const SIZE: f64 = 300.0;
const SIZES: std::ops::RangeInclusive<f64> = 16.0..=10_000.0;
/// A biome like one that is like another, so many times at most.
const DEEPEST: usize = 8;

/// What a biome's file says about its place.
struct Stand {
    takes: Vec<Take>,
    ground: Option<Value>,
    /// Blocks in it that there are not.
    unknown: Vec<String>,
}

struct Take {
    /// With its namespace.
    dim: String,
    from: Value,
    share: f32,
    size: f64,
}

impl Stand {
    fn parse(v: &Value) -> R<Option<Stand>> {
        let Some(v) = v.get(LAND) else { return Ok(None) };
        let mut takes = Vec::new();
        for t in v.get("takes").and_then(Value::as_array).into_iter().flatten() {
            let share = t.get("share").and_then(Value::as_f64).ok_or("flint:land takes a share, from 0 to 1")?;
            let size = t.get("size").map_or(Some(SIZE), Value::as_f64).ok_or("the size of flint:land is a number of blocks")?;
            if !(0.0..=1.0).contains(&share) {
                return Err(format!("a share of the land is from 0 to 1, not {share}"));
            }
            if !SIZES.contains(&size) {
                return Err(format!("the size of patches of land is from {} to {} blocks, not {size}", SIZES.start(), SIZES.end()));
            }
            let from = t.get("from").cloned().ok_or("flint:land names the biomes it takes land from")?;
            parse_biomes(&from)?;
            let dim = start_files::full(t.get("dimension").and_then(Value::as_str).unwrap_or("overworld"));
            takes.push(Take { dim, from, share: share as f32, size });
        }
        let mut ground = v.get("ground").cloned();
        let mut unknown = Vec::new();
        if let Some(ground) = &mut ground {
            javas_blocks(ground, &mut unknown);
        }
        Ok(Some(Stand { takes, ground, unknown }))
    }
}

/// Blocks that an add-on's ground is of, in Java's words: `{"name": "minecraft:dirt", "states": {"dirt_type": "coarse"}}`. Stone is
/// in the place of one that nobody knows: an add-on may be made for a newer game.
fn javas_blocks(rule: &mut Value, unknown: &mut Vec<String>) {
    match rule {
        Value::Object(o) => {
            for (k, v) in o {
                if k != "result_state" || v.get("name").is_none() {
                    javas_blocks(v, unknown);
                    continue;
                }
                *v = addon::block(v).map_or_else(
                    |why| {
                        if !unknown.contains(&why) {
                            unknown.push(why);
                        }
                        json!({"id": "minecraft:stone"})
                    },
                    addon::told,
                );
            }
        }
        Value::Array(l) => l.iter_mut().for_each(|v| javas_blocks(v, unknown)),
        _ => {}
    }
}

/// The biomes of packs that say something about their place, with what they say. (Broken ones are told by `check`.)
fn stands() -> &'static [(BiomeId, String, Stand)] {
    static ALL: OnceLock<Vec<(BiomeId, String, Stand)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let read = |(id, v): (&'static str, Value)| Some((registry().biome(id)?, start_files::full(id), Stand::parse(&v).ok()??));
        start_files::entries("worldgen/biome").filter_map(read).collect()
    })
}

/// Whether what a biome's file says of its place can be used.
pub fn check(v: &Value) -> R<()> {
    let Some(stand) = Stand::parse(v)? else { return Ok(()) };
    stand.unknown.iter().for_each(|why| log::warn!("The ground of a biome: {why}, stone is there instead"));
    let Some(ground) = stand.ground else { return Ok(()) };
    // (The game's own land always can be made: what is wrong is the biome's.)
    let g = super::terrain::Generator::new("overworld", super::biome::Source::Fixed(0), 0, -64, 384)?;
    super::material::Rules::new(&g.rs, &mut super::df::Loader::default(), &ground, g.settings.sea_level, g.settings.anchors()).map(|_| ())
}

/// A dimension's material rule with the ground of those of its biomes that bring one.
pub fn with_grounds(rule: Value, biomes: impl FnOnce() -> Vec<BiomeId>) -> Value {
    if stands().iter().all(|(.., s)| s.ground.is_none()) {
        return rule;
    }
    let there = biomes();
    let own = stands().iter().filter(|(b, ..)| there.contains(b)).filter_map(|(_, id, s)| {
        let ground = s.ground.as_ref()?;
        Some(json!({"type": "minecraft:condition", "if_true": {"type": "minecraft:biome", "biome_is": [id]}, "then_run": ground}))
    });
    let own: Vec<Value> = own.collect();
    if own.is_empty() {
        return rule;
    }
    let (mut all, rest) = bedrock_first(rule);
    all.extend(own);
    all.extend(rest);
    json!({"type": "minecraft:sequence", "sequence": all})
}

/// A dimension's rules in two parts: those at the beginning that lay its bedrock, which no biome takes away, and the others.
fn bedrock_first(rule: Value) -> (Vec<Value>, Vec<Value>) {
    let file = |v: &Value| crate::data::items::datapack_json(&format!("worldgen/material_rule/{}", strip(v.as_str()?)));
    let lays_it = |v: &Value| {
        file(v)
            .as_ref()
            .unwrap_or(v)
            .pointer("/then_run/result_state")
            .is_some_and(|b| b.get("id").unwrap_or(b).as_str().is_some_and(|b| strip(b) == "bedrock"))
    };
    let whole = file(&rule).unwrap_or_else(|| rule.clone());
    let mut first = match whole.get("sequence") {
        Some(Value::Array(all)) => all.clone(),
        _ => return (Vec::new(), vec![rule]),
    };
    let rest = first.split_off(first.iter().take_while(|v| lays_it(v)).count());
    (first, rest)
}

/// The biomes that take land in one dimension.
pub struct Takers {
    all: Vec<Taker>,
    /// Which biomes lose any land at all.
    losers: [u64; 4],
}

struct Taker {
    biome: BiomeId,
    share: f32,
    from: [u64; 4],
    pattern: Pattern,
}

fn has(set: &[u64; 4], b: BiomeId) -> bool {
    set[b as usize / 64] >> (b % 64) & 1 == 1
}

fn add(set: &mut [u64; 4], b: BiomeId) {
    set[b as usize / 64] |= 1 << (b % 64);
}

impl Takers {
    /// None: nobody wants any of this dimension.
    pub fn of(dim: &str, seed: i64) -> Option<Arc<Takers>> {
        let mut t = Takers { all: Vec::new(), losers: [0; 4] };
        for (biome, id, stand) in stands() {
            for (i, take) in stand.takes.iter().enumerate().filter(|(_, t)| t.dim == dim && t.share > 0.0) {
                t.add(*biome, &format!("{id}/{i}"), take, seed);
            }
        }
        (!t.all.is_empty()).then(|| Arc::new(t))
    }

    /// A desert and a mushroom field on much of the overworld, for tests of who else reads its biomes.
    #[cfg(test)]
    pub fn some(seed: i64) -> Arc<Takers> {
        let mut t = Takers { all: Vec::new(), losers: [0; 4] };
        for (biome, share, from) in [("desert", 0.5, json!("#minecraft:is_overworld")), ("mushroom_fields", 0.3, json!(["plains", "ocean", "lush_caves"]))] {
            t.add(registry().biome(biome).unwrap(), biome, &Take { dim: String::new(), from, share, size: 40.0 }, seed);
        }
        Arc::new(t)
    }

    fn add(&mut self, biome: BiomeId, name: &str, take: &Take, seed: i64) {
        let mut from = [0; 4];
        for b in parse_biomes(&take.from).unwrap_or_default().into_iter().filter(|b| *b != biome) {
            add(&mut from, b);
            add(&mut self.losers, b);
        }
        self.all.push(Taker { biome, share: take.share, from, pattern: Pattern::new(name, seed, take.size) });
    }

    /// The biomes there can be, where `all` can be without them.
    pub fn join(&self, mut all: Vec<BiomeId>) -> Vec<BiomeId> {
        for t in &self.all {
            if !all.contains(&t.biome) && all.iter().any(|b| has(&t.from, *b)) {
                all.push(t.biome);
            }
        }
        all
    }

    /// What is in place of a biome, for one column of quarts after the other.
    pub fn columns(&self) -> Columns<'_> {
        Columns { of: self, at: None, heights: [f32::NAN; KEPT] }
    }
}

/// How many patterns of a column are kept.
const KEPT: usize = 16;

/// A column's patterns, worked out when first asked for.
pub struct Columns<'a> {
    of: &'a Takers,
    at: Option<(i32, i32)>,
    heights: [f32; KEPT],
}

impl Columns<'_> {
    pub fn at(&mut self, b: BiomeId, qx: i32, qz: i32) -> BiomeId {
        if !has(&self.of.losers, b) {
            return b;
        }
        if self.at != Some((qx, qz)) {
            self.at = Some((qx, qz));
            self.heights.fill(f32::NAN);
        }
        let (mut best, mut lowest) = (b, f32::MAX);
        for (i, t) in self.of.all.iter().enumerate().filter(|(_, t)| has(&t.from, b)) {
            let height = match self.heights.get(i) {
                Some(kept) if !kept.is_nan() => *kept,
                _ => t.pattern.at(qx, qz),
            };
            if let Some(keep) = self.heights.get_mut(i) {
                *keep = height;
            }
            if (height < t.share || t.share >= 1.0) && height < lowest {
                (best, lowest) = (t.biome, height);
            }
        }
        best
    }
}

/// Hills and hollows, from 0 to 1, as much land at one height as at another: what lies below 0.3 is
/// 0.3 of all land.
struct Pattern {
    noise: NoiseStack,
    /// The noise's values that so many of `STEPS` parts of the land are below.
    levels: Box<[f32]>,
}

const STEPS: usize = 64;

impl Pattern {
    fn new(name: &str, seed: i64, size: f64) -> Pattern {
        let mut r = Random::xoroshiro(seed).fork_positional().from_hash(name);
        // (Half the land is lower than the middle: a hollow and a hill side by side are two patches wide. The
        // smaller waves fray the edges.)
        let wide = 1.0 / (size * 2.0);
        let mut wave = |often: f64, high: f32| (Perlin::new(&mut r), wide * often, high);
        let noise = NoiseStack::new(vec![wave(1.0, 1.0), wave(2.1, 0.4), wave(6.3, 0.12)]);
        // Which heights there are is the same for every noise of this kind, all but a little: looked up at places
        // that have nothing to do with one another.
        let mut some: Vec<f32> = (0..64 * STEPS as i32).map(|i| noise.get2((i % 64) as f64 * size * 7.3, (i / 64) as f64 * size * 7.3)).collect();
        some.sort_by(f32::total_cmp);
        let levels = (0..=STEPS).map(|i| some[(i * 64).min(some.len() - 1)]).collect();
        Pattern { noise, levels }
    }

    fn at(&self, qx: i32, qz: i32) -> f32 {
        // (In the middle of the quart.)
        let v = self.noise.get2((qx as f64 + 0.5) * 4.0, (qz as f64 + 0.5) * 4.0);
        let above = self.levels.partition_point(|l| *l <= v);
        if above == 0 {
            return 0.0;
        }
        if above > STEPS {
            return 1.0;
        }
        let (low, high) = (self.levels[above - 1], self.levels[above]);
        (above as f32 - 1.0 + (v - low) / (high - low)) / STEPS as f32
    }
}

/// Fills in what a biome that is like another does not say itself, before anything reads the files.
pub fn like_others(files: &mut Files) {
    const DIR: &str = "worldgen/biome/";
    let theirs: Vec<String> =
        files.iter().filter(|(k, v)| k.starts_with(DIR) && v.as_ref().is_some_and(|v| v.get(LIKE).is_some())).map(|(k, _)| k.clone()).collect();
    for key in theirs {
        match whole(files, &key, 0) {
            Ok(v) => {
                files.insert(key, Some(Arc::new(v)));
            }
            Err(e) => log::error!("the biome {}: {e}", start_files::full(&key[DIR.len()..])),
        }
    }
    fn whole(files: &Files, key: &str, deep: usize) -> R<Value> {
        let mut own = match files.get(key) {
            Some(v) => v.as_deref().cloned(),
            None => crate::vanilla::datapack().get(key).and_then(|b| serde_json::from_slice(&b).ok()),
        }
        .ok_or_else(|| format!("there is no {}", start_files::full(&key[DIR.len()..])))?;
        let Some(like) = own.as_object_mut().and_then(|o| o.remove(LIKE)) else { return Ok(own) };
        if deep == DEEPEST {
            return Err("it is like a biome that is like it".into());
        }
        let id = like.as_str().or_else(|| like.get("biome")?.as_str()).ok_or("flint:like names a biome")?;
        let id = format!("{DIR}{}", strip(id));
        // (One that is like itself says what is different from vanilla's.)
        let mut v = if id == key { whole(&Files::default(), key, deep + 1)? } else { whole(files, &id, deep + 1)? };
        // (Where another one stands is its own affair.)
        v.as_object_mut().ok_or("it is like something that is no biome")?.remove(LAND);
        let without: Vec<&str> = like.get("without").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(strip).collect();
        for step in v.get_mut("features").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(step) = step.as_array_mut() {
                step.retain(|f| f.as_str().is_none_or(|f| !without.contains(&strip(f))));
            }
        }
        crate::game::plugin_packs::merge(&mut v, &own);
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(from: &[&str], share: f32, size: f64) -> Take {
        Take { dim: "minecraft:overworld".into(), from: json!(from), share, size }
    }

    fn b(name: &str) -> BiomeId {
        registry().biome(name).unwrap()
    }

    #[test]
    fn a_share_of_the_land_is_that_share() {
        for (share, size) in [(0.1, 300.0), (0.3, 300.0), (0.5, 64.0), (0.9, 1000.0), (1.0, 300.0)] {
            let mut t = Takers { all: Vec::new(), losers: [0; 4] };
            t.add(b("desert"), "a:x/0", &take(&["plains"], share, size), 7);
            let mut c = t.columns();
            let step = (size / 4.0 * 1.7) as i32;
            let mut n = 0;
            for x in 0..100 {
                for z in 0..100 {
                    n += (c.at(b("plains"), x * step, z * step) == b("desert")) as i32;
                    assert_eq!(c.at(b("forest"), x * step, z * step), b("forest"));
                }
            }
            assert!((n as f32 / 10_000.0 - share).abs() < 0.03, "{share} of the land is {n} of 10000");
            assert!(share < 1.0 || n == 10_000);
        }
    }

    /// How wide a patch is that somebody walks through who starts anywhere in one.
    #[test]
    fn patches_are_about_as_wide_as_they_say() {
        for size in [100.0, 400.0] {
            let mut t = Takers { all: Vec::new(), losers: [0; 4] };
            t.add(b("desert"), "a:x/0", &take(&["plains"], 0.3, size), 3);
            let mut c = t.columns();
            let (mut patches, mut inside) = (0, 0);
            for z in 0..200 {
                let mut before = false;
                for x in 0..2000 {
                    let now = c.at(b("plains"), x, z * 131) == b("desert");
                    patches += (now && !before) as i32;
                    inside += now as i32;
                    before = now;
                }
            }
            let wide = inside as f64 * 4.0 / patches as f64;
            println!("{size}: {wide}");
            assert!((0.4..1.4).contains(&(wide / size)), "patches of {size} are {wide} wide");
        }
    }

    #[test]
    fn several_biomes_share_what_they_all_want() {
        let mut t = Takers { all: Vec::new(), losers: [0; 4] };
        t.add(b("desert"), "a:x/0", &take(&["plains"], 1.0, 100.0), 3);
        t.add(b("badlands"), "a:y/0", &take(&["plains", "forest"], 1.0, 100.0), 3);
        let mut c = t.columns();
        let mut n = [0; 2];
        for i in 0..4000 {
            let x = i * 57;
            let there = c.at(b("plains"), x, -x);
            assert!(there == b("desert") || there == b("badlands"));
            n[(there == b("desert")) as usize] += 1;
            assert_eq!(c.at(b("forest"), x, -x), b("badlands"));
        }
        assert!(n.iter().all(|n| (1700..2300).contains(n)), "{n:?}");
        assert_eq!(t.join(vec![b("forest")]), [b("forest"), b("badlands")]);
    }

    #[test]
    fn a_biome_like_another() {
        let file = |v: Value| Some(Arc::new(v));
        let mut files = Files::from([
            ("worldgen/biome/a:mire".to_string(), file(json!({LIKE: {"biome": "forest", "without": ["forest_flowers"]}, "temperature": 0.9, LAND: {}}))),
            ("worldgen/biome/a:moor".to_string(), file(json!({LIKE: "a:mire", "effects": {"water_color": "#112233"}}))),
            ("worldgen/biome/a:loop".to_string(), file(json!({LIKE: "a:ring"}))),
            ("worldgen/biome/a:ring".to_string(), file(json!({LIKE: "a:loop"}))),
            // One of vanilla's, with something of its own, and one that is like it.
            ("worldgen/biome/plains".to_string(), file(json!({LIKE: "minecraft:plains", "downfall": 0.1}))),
            ("worldgen/biome/a:field".to_string(), file(json!({LIKE: "plains"}))),
        ]);
        like_others(&mut files);
        let forest = crate::data::items::datapack_json("worldgen/biome/forest").unwrap();
        let mire = files["worldgen/biome/a:mire"].as_ref().unwrap();
        assert_eq!((&mire["temperature"], &mire["downfall"], &mire["carvers"]), (&json!(0.9), &forest["downfall"], &forest["carvers"]));
        let all = |v: &Value| {
            v["features"].as_array().unwrap().iter().flat_map(|s| s.as_array().unwrap()).filter_map(|f| f.as_str().map(String::from)).collect::<Vec<_>>()
        };
        let mut left = all(&forest);
        left.retain(|f| f != "minecraft:forest_flowers");
        assert_eq!(all(mire), left);
        assert_eq!(left.len() + 1, all(&forest).len());
        let moor = files["worldgen/biome/a:moor"].as_ref().unwrap();
        assert_eq!((&moor["temperature"], &moor["effects"]["water_color"], moor.get(LAND)), (&json!(0.9), &json!("#112233"), None));
        let plains = crate::data::items::datapack_json("worldgen/biome/plains").unwrap();
        for id in ["plains", "a:field"] {
            let file = files[&format!("worldgen/biome/{id}")].as_ref().unwrap();
            assert_eq!((&file["downfall"], &file["features"], file.get(LIKE)), (&json!(0.1), &plains["features"], None), "{id}");
        }
        // (That one stays as it was, and is told of as every broken file is.)
        assert!(files["worldgen/biome/a:loop"].as_ref().unwrap().get("features").is_none());
    }

    #[test]
    fn what_is_wrong_is_told() {
        let wrong = |v: Value| check(&json!({ LAND: v })).unwrap_err();
        assert_eq!(wrong(json!({"takes": [{"from": "plains", "share": 2}]})), "a share of the land is from 0 to 1, not 2");
        assert_eq!(wrong(json!({"takes": [{"from": "plains", "share": 0.2, "size": 1}]})), "the size of patches of land is from 16 to 10000 blocks, not 1");
        assert_eq!(wrong(json!({"takes": [{"from": "nowhere", "share": 0.2}]})), "unknown biome nowhere");
        assert_eq!(wrong(json!({"ground": {"type": "block", "result_state": "nothing"}})), "unknown block nothing");
        assert!(check(&json!({ LAND: {"takes": [{"from": "#is_forest", "share": 0.2}], "ground": {"type": "block", "result_state": "stone"}} })).is_ok());
        let coarse = json!({ LAND: {"ground": {"type": "block", "result_state": {"name": "minecraft:dirt", "states": {"dirt_type": "coarse"}}}} });
        assert_eq!(Stand::parse(&coarse).unwrap().unwrap().ground.unwrap()["result_state"]["id"], "minecraft:coarse_dirt");
        check(&coarse).unwrap();
        // Bedrock is laid before any of that.
        let laid = |name: &str| (bedrock_first(json!(name)).0, bedrock_first(json!(name)).1.len() > 1);
        assert_eq!(laid("minecraft:nether"), (vec![json!("minecraft:bedrock_floor"), json!("minecraft:bedrock_roof")], true));
        assert_eq!(laid("overworld"), (vec![json!("minecraft:bedrock_floor")], true));
        assert_eq!(bedrock_first(json!("end")), (vec![], vec![json!("end")]));
        // A block of a newer game: stone, and it is told.
        let newer = json!({ LAND: {"ground": {"type": "block", "result_state": {"name": "minecraft:soap"}}} });
        let stand = Stand::parse(&newer).unwrap().unwrap();
        assert_eq!(
            (stand.ground.unwrap()["result_state"]["id"].as_str(), stand.unknown),
            (Some("minecraft:stone"), vec!["there is no block minecraft:soap".to_string()])
        );
        check(&newer).unwrap();
    }
}
