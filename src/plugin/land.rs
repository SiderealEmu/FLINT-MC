//! What plugins put into land as it is made (`land-addition` in the plugin API): ores,
//! plants and whatever else a data pack's placed feature can say.
//!
//! An addition is data, like the rest of what plugins add: collected once at start-up,
//! before any world opens. An ore becomes the placed feature vanilla would write for it, so
//! its veins have vanilla's shapes; the generator runs it after the biomes' own features
//! (`worldgen::feature::added`).

use super::recipes::{full_id, valid_name};
use super::{LandAddition, LandPart, LayeredOre, Ore, OreSpread, OreTarget};
use crate::world::worldgen::feature::added::{self, Added};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};

/// Most additions all plugins together may make.
const MAX_ADDITIONS: usize = 1024;
/// Most kinds of stone one ore may take the place of.
const MAX_TARGETS: usize = 16;
/// Most biomes and biome tags one addition may name.
const MAX_BIOMES: usize = 256;
const MAX_SIZE: u32 = 64;
const MAX_VEINS: f32 = 256.0;
/// How far a lump of layered stone goes from end to end, and most of them in a chunk: each is
/// tens of thousands of blocks to look at.
const LUMP_SIZES: std::ops::RangeInclusive<u32> = 4..=32;
const MAX_LUMPS: f32 = 16.0;
/// Most beds of one lump, most kinds of block in one, and how thick one is at most.
const MAX_BEDS: usize = 32;
const MAX_BED_BLOCKS: usize = 16;
const MAX_THICK: u32 = 16;
/// Longest feature in JSON.
const MAX_JSON: usize = 64 * 1024;

/// An addition that passed the checks that need no game table.
#[derive(Clone, Debug, PartialEq)]
pub struct Land {
    /// `gems:ruby_ore`: the plugin's id and the addition's name.
    pub id: String,
    /// The id of the dimension it is in, with its namespace.
    pub dim: String,
    pub biomes: Vec<String>,
    /// The generation step it belongs to.
    pub step: usize,
    /// The placed feature in the data pack's form, or the name of one.
    pub feature: Value,
}

static LAND: OnceLock<Vec<Land>> = OnceLock::new();

/// The plugins' land additions (none before start-up has collected them).
pub fn get() -> &'static [Land] {
    LAND.get().map_or(&[], |v| v.as_slice())
}

/// Check what the plugins declared: what is wrong is left out and logged.
pub fn check(declared: Vec<(String, LandAddition)>) -> Vec<Land> {
    let mut out: Vec<Land> = Vec::new();
    for (plugin, a) in declared {
        let id = format!("{plugin}:{}", a.name);
        if out.len() == MAX_ADDITIONS {
            log::warn!("plugins add more than {MAX_ADDITIONS} things to the land: the rest are left out, from \"{id}\" on");
            break;
        }
        let made = if !valid_name(&a.name) {
            Err("its name must be lowercase letters, digits and _".into())
        } else if out.iter().any(|l| l.id == id) {
            Err("the plugin has another of that name".into())
        } else if a.biomes.len() > MAX_BIOMES {
            Err(format!("it names more than {MAX_BIOMES} biomes"))
        } else {
            part(a.part)
        };
        match made {
            Ok((step, feature)) => {
                out.push(Land { id, dim: full_id(&a.dimension), biomes: a.biomes, step, feature });
            }
            Err(why) => log::warn!("the land addition \"{id}\" is left out: {why}"),
        }
    }
    out
}

/// The generation step and the placed feature of an addition's part.
fn part(p: LandPart) -> Result<(usize, Value), String> {
    let written = |s: String| -> Result<Value, String> {
        if s.len() > MAX_JSON {
            return Err(format!("its feature is longer than {MAX_JSON} bytes"));
        }
        if !s.trim_start().starts_with('{') {
            return Ok(Value::from(s.trim()));
        }
        serde_json::from_str(&s).map_err(|e| format!("its feature is not JSON: {e}"))
    };
    Ok(match p {
        LandPart::Ore(o) => (added::UNDERGROUND_ORES, ore(&o)?),
        LandPart::Layers(l) => (added::UNDERGROUND_ORES, layers(&l)?),
        LandPart::Underground(s) => (added::UNDERGROUND_ORES, written(s)?),
        LandPart::Surface(s) => (added::VEGETAL_DECORATION, written(s)?),
    })
}

/// An ore as the placed feature a data pack would have for it.
fn ore(o: &Ore) -> Result<Value, String> {
    if o.targets.is_empty() || o.targets.len() > MAX_TARGETS {
        return Err(format!("an ore needs 1 to {MAX_TARGETS} blocks or tags it takes the place of"));
    }
    if !(1..=MAX_SIZE).contains(&o.size) {
        return Err(format!("a vein's size is 1 to {MAX_SIZE}"));
    }
    if !(o.veins > 0.0 && o.veins <= MAX_VEINS) {
        return Err(format!("a chunk has more than 0 veins, and {MAX_VEINS} at most"));
    }
    if !(0.0..=1.0).contains(&o.hidden) {
        return Err("the chance to leave out open ore is 0 to 1".into());
    }
    let placement = placement(o.veins, o.lowest, o.highest, o.spread)?;
    Ok(json!({
        "feature": {"type": "minecraft:ore", "targets": targets(&o.targets), "size": o.size, "discard_chance_on_air_exposure": o.hidden},
        "placement": placement
    }))
}

/// Layered stone as a feature of Flint's own (`worldgen::feature::beds`).
fn layers(l: &LayeredOre) -> Result<Value, String> {
    if l.replaces.is_empty() || l.replaces.len() > MAX_TARGETS {
        return Err(format!("layers need 1 to {MAX_TARGETS} blocks or tags they take the place of"));
    }
    if l.beds.is_empty() || l.beds.len() > MAX_BEDS {
        return Err(format!("a lump has 1 to {MAX_BEDS} beds"));
    }
    if !LUMP_SIZES.contains(&l.size) {
        return Err(format!("a lump's size is {} to {}", LUMP_SIZES.start(), LUMP_SIZES.end()));
    }
    if !(l.lumps > 0.0 && l.lumps <= MAX_LUMPS) {
        return Err(format!("a chunk has more than 0 lumps, and {MAX_LUMPS} at most"));
    }
    for b in &l.beds {
        if b.blocks.is_empty() || b.blocks.len() > MAX_BED_BLOCKS || b.blocks.iter().any(|b| b.instead.len() > MAX_TARGETS) {
            return Err(format!("a bed is made of 1 to {MAX_BED_BLOCKS} blocks, each with {MAX_TARGETS} others at most"));
        }
        if b.thinnest == 0 || b.thinnest > b.thickest || b.thickest > MAX_THICK {
            return Err(format!("a bed is 1 to {MAX_THICK} blocks thick"));
        }
        if !(1..=1000).contains(&b.weight) {
            return Err("a bed's weight is 1 to 1000".into());
        }
    }
    let placement = placement(l.lumps, l.lowest, l.highest, l.spread)?;
    let beds: Vec<Value> = l
        .beds
        .iter()
        .map(|b| {
            let blocks: Vec<Value> = b
                .blocks
                .iter()
                .map(|b| {
                    let mut o = json!({"instead": targets(&b.instead)});
                    if let Some(block) = &b.block {
                        o["state"] = Value::from(full_id(block));
                    }
                    o
                })
                .collect();
            json!({"blocks": blocks, "thinnest": b.thinnest, "thickest": b.thickest, "weight": b.weight})
        })
        .collect();
    let within: Vec<Value> = l.replaces.iter().map(|r| stone(r)).collect();
    Ok(json!({"feature": {"type": "flint:layered_ore", "within": within, "beds": beds, "size": l.size}, "placement": placement}))
}

/// The test for a block or a `#tag`.
fn stone(what: &str) -> Value {
    match what.strip_prefix('#') {
        Some(tag) => json!({"predicate_type": "minecraft:tag_match", "tag": full_id(tag)}),
        None => json!({"predicate_type": "minecraft:block_match", "block": full_id(what)}),
    }
}

fn targets(all: &[OreTarget]) -> Vec<Value> {
    all.iter().map(|t| json!({"target": stone(&t.replaces), "state": full_id(&t.block)})).collect()
}

/// So many in a chunk, anywhere in it, between these heights.
fn placement(veins: f32, lowest: i32, highest: i32, spread: OreSpread) -> Result<Value, String> {
    if lowest > highest || lowest < -2048 || highest > 2047 {
        return Err("its lowest height has to be below its highest, both within -2048 to 2047".into());
    }
    // Whole veins, and one more in as many chunks of a thousand as the fraction says.
    let (whole, more) = (veins.floor() as i64, (veins.fract() * 1000.0).round() as i64);
    let count = if more == 0 {
        Value::from(whole)
    } else {
        json!({"type": "minecraft:weighted_list", "distribution": [{"data": whole, "weight": 1000 - more}, {"data": whole + 1, "weight": more}]})
    };
    let spread = match spread {
        OreSpread::Even => "minecraft:uniform",
        OreSpread::Middle => "minecraft:trapezoid",
    };
    Ok(json!([
        {"type": "minecraft:count", "count": count},
        {"type": "minecraft:in_square"},
        {"type": "minecraft:height_range", "height": {"type": spread, "min_inclusive": {"absolute": lowest}, "max_inclusive": {"absolute": highest}}},
        {"type": "minecraft:biome"}
    ]))
}

/// The additions the generator can run, once the plugins' blocks are in the block tables:
/// one that names a block, a biome or a feature there is none of is left out and logged.
pub fn features(all: &[Land]) -> Vec<Arc<Added>> {
    let read = |l: &Land| match Added::parse(&l.id, &l.dim, l.step, &l.feature, &l.biomes) {
        Ok(a) => Some(Arc::new(a)),
        Err(e) => {
            log::warn!("the land addition \"{}\" is left out: {e}", l.id);
            None
        }
    };
    all.iter().filter_map(read).collect()
}

/// Give these to the world generator (once, at start-up, before any world opens). How many
/// it took.
pub fn install(all: Vec<Land>) -> usize {
    let features = features(&all);
    let n = features.len();
    let _ = LAND.set(all);
    if added::install(features) { n } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::super::OreTarget;
    use super::*;

    fn ore_of(change: impl FnOnce(&mut Ore)) -> LandAddition {
        let targets = vec![
            OreTarget { replaces: "#stone_ore_replaceables".into(), block: "gems:ruby_ore".into() },
            OreTarget { replaces: "minecraft:netherrack".into(), block: "gold_block".into() },
        ];
        let mut ore = Ore { targets, size: 6, veins: 2.0, lowest: -10, highest: 40, spread: OreSpread::Even, hidden: 0.5 };
        change(&mut ore);
        LandAddition { name: "ruby_ore".into(), dimension: "the_nether".into(), biomes: vec!["minecraft:nether_wastes".into()], part: LandPart::Ore(ore) }
    }

    fn checked(a: LandAddition) -> Option<Land> {
        check(vec![("gems".into(), a)]).pop()
    }

    #[test]
    fn an_ore_is_written_like_the_games_own() {
        let l = checked(ore_of(|_| ())).unwrap();
        assert_eq!((l.id.as_str(), l.dim.as_str(), l.step), ("gems:ruby_ore", "minecraft:the_nether", 6));
        let f = &l.feature;
        assert_eq!(
            f["feature"]["targets"][0],
            json!({"target": {"predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables"}, "state": "gems:ruby_ore"})
        );
        assert_eq!(
            f["feature"]["targets"][1],
            json!({"target": {"predicate_type": "minecraft:block_match", "block": "minecraft:netherrack"}, "state": "minecraft:gold_block"})
        );
        assert_eq!(f["placement"][0]["count"], 2);
        assert_eq!(f["placement"][2]["height"], json!({"type": "minecraft:uniform", "min_inclusive": {"absolute": -10}, "max_inclusive": {"absolute": 40}}));
        // A quarter of a vein: none in three chunks of four, one in the fourth.
        let l = checked(ore_of(|o| (o.veins, o.spread) = (0.25, OreSpread::Middle))).unwrap();
        assert_eq!(l.feature["placement"][0]["count"]["distribution"], json!([{"data": 0, "weight": 750}, {"data": 1, "weight": 250}]));
        assert_eq!(l.feature["placement"][2]["height"]["type"], "minecraft:trapezoid");
    }

    #[test]
    fn what_is_wrong_with_an_addition_leaves_it_out() {
        for wrong in [
            (|o: &mut Ore| o.targets.clear()) as fn(&mut Ore),
            |o| o.size = 0,
            |o| o.size = 65,
            |o| o.veins = 0.0,
            |o| o.veins = f32::NAN,
            |o| o.veins = 257.0,
            |o| o.hidden = 1.5,
            |o| o.lowest = 41,
            |o| o.highest = i32::MAX,
        ] {
            assert_eq!(checked(ore_of(wrong)), None);
        }
        assert_eq!(checked(LandAddition { name: "Ruby Ore".into(), ..ore_of(|_| ()) }), None);
        assert_eq!(checked(LandAddition { part: LandPart::Surface("{\"feature\": ".into()), ..ore_of(|_| ()) }), None);
        // Two of one name: the first counts.
        let two = check(vec![("gems".into(), ore_of(|_| ())), ("gems".into(), ore_of(|o| o.size = 9)), ("other".into(), ore_of(|_| ()))]);
        assert_eq!(
            two.iter().map(|l| (l.id.as_str(), l.feature["feature"]["size"].as_i64())).collect::<Vec<_>>(),
            [("gems:ruby_ore", Some(6)), ("other:ruby_ore", Some(6))]
        );
    }

    #[test]
    fn stone_in_layers_is_a_feature_of_its_own() {
        use super::super::{BedBlock, OreBed};
        let bed = |block: Option<&str>, thickest| {
            let instead = vec![OreTarget { replaces: "deepslate".into(), block: "gold_block".into() }];
            OreBed { blocks: vec![BedBlock { block: block.map(String::from), instead }], thinnest: 1, thickest, weight: 2 }
        };
        let with = |change: fn(&mut LayeredOre)| {
            let beds = vec![bed(Some("emerald_block"), 3), bed(None, 2)];
            let mut l =
                LayeredOre { replaces: vec!["#stone_ore_replaceables".into()], beds, size: 24, lumps: 0.1, lowest: 0, highest: 60, spread: OreSpread::Even };
            change(&mut l);
            checked(LandAddition { part: LandPart::Layers(l), ..ore_of(|_| ()) })
        };
        let l = with(|_| ()).unwrap();
        let f = &l.feature["feature"];
        assert_eq!((l.step, f["type"].as_str(), f["size"].as_i64()), (6, Some("flint:layered_ore"), Some(24)));
        assert_eq!(f["within"][0]["tag"], "minecraft:stone_ore_replaceables");
        assert_eq!((f["beds"][0]["blocks"][0]["state"].as_str(), f["beds"][1]["blocks"][0].get("state")), (Some("minecraft:emerald_block"), None));
        assert_eq!(f["beds"][1]["blocks"][0]["instead"][0]["state"], "minecraft:gold_block");
        assert_eq!(features(&[l]).len(), 1, "the generator knows it");
        for wrong in [
            (|l| l.beds.clear()) as fn(&mut LayeredOre),
            |l| l.replaces.clear(),
            |l| l.size = 33,
            |l| l.lumps = 17.0,
            |l| l.lowest = 61,
            |l| l.beds[0].blocks.clear(),
            |l| l.beds[1].thinnest = 3,
            |l| l.beds[1].thinnest = 0,
            |l| l.beds[0].thickest = 17,
            |l| l.beds[0].weight = 0,
        ] {
            assert_eq!(with(wrong), None);
        }
        assert!(features(&[with(|l| l.beds[0].blocks[0].block = Some("gems:none".into())).unwrap()]).is_empty());
    }

    #[test]
    fn additions_that_name_nothing_real_are_not_run() {
        let gold = |replaces: &str, block: &str| ore_of(|o| o.targets = vec![OreTarget { replaces: replaces.into(), block: block.into() }]);
        let run = |a: LandAddition| features(&[checked(a).unwrap()]).len();
        assert_eq!(run(gold("netherrack", "gold_block")), 1);
        assert_eq!(run(gold("netherrack", "gems:no_such_block")), 0);
        assert_eq!(run(gold("no_such_stone", "gold_block")), 0);
        assert_eq!(run(LandAddition { biomes: vec!["#minecraft:no_such_tag".into()], ..gold("netherrack", "gold_block") }), 0);
        assert_eq!(run(LandAddition { part: LandPart::Underground("minecraft:ore_gold_nether".into()), ..gold("netherrack", "gold_block") }), 1);
    }
}
