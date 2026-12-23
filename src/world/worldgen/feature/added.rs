//! Features no biome lists: what plugins add to newly made land (`plugin::land`).
//!
//! Each runs at the end of its generation step, after every feature of the biomes, with a
//! random of its own seeded from its name. So the biomes' features of that step land just
//! where they would without it, and adding or removing one never moves another.

use super::placement::{Modifier, Placed};
use super::predicate::{R, field, parse_biomes, strip, ty};
use crate::world::dim::Dim;
use serde_json::Value;
use std::sync::{Arc, OnceLock};

/// Vanilla's generation steps an added feature can go into (`GenerationStep.Decoration`).
pub const UNDERGROUND_ORES: usize = 6;
pub const VEGETAL_DECORATION: usize = 9;

/// The highest `count` vanilla takes.
const MAX_COUNT: i32 = 256;

/// One added feature.
pub struct Added {
    /// `gems:ruby_vein`: what its random is seeded from.
    pub id: String,
    /// The id of the dimension it is in. (The world's dimensions are not known yet when
    /// plugins name theirs.)
    pub dim: String,
    pub step: usize,
    pub placed: Placed,
}

impl Added {
    /// Read a placed feature as data packs write one. `biomes`: the only biomes it grows in
    /// (ids and `#tags`), all when empty. Its own `biome` check stands for these.
    pub fn parse(id: &str, dim: &str, step: usize, json: &Value, biomes: &[String]) -> R<Added> {
        // One of the game's own, or a data pack's, by its name.
        let named = match json.as_str() {
            Some(n) => {
                Some(crate::data::items::datapack_json(&format!("worldgen/placed_feature/{}", strip(n))).ok_or_else(|| format!("unknown placed feature {n}"))?)
            }
            None => None,
        };
        let json = named.as_ref().unwrap_or(json);
        let feature = super::configured(field(json, "feature")?)?;
        if let Some(t) = super::unported_in(json) {
            return Err(format!("unknown feature type {t}"));
        }
        let mut only = if biomes.is_empty() {
            None
        } else {
            let mut set = [0u64; 4];
            for b in parse_biomes(&Value::from(biomes.to_vec()))? {
                set[b as usize / 64] |= 1 << (b % 64);
            }
            Some(Modifier::In(set))
        };
        let mut mods = Vec::new();
        for m in json.get("placement").and_then(|p| p.as_array()).into_iter().flatten() {
            if ty(m) == "biome" {
                mods.extend(only.take());
            } else {
                let m = Modifier::parse(m)?;
                if let Modifier::Count(n) = &m {
                    let (min, max) = (n.min_inclusive(), n.max_inclusive());
                    if min < 0 || min > max || max > MAX_COUNT {
                        return Err(format!("a count is 0 to {MAX_COUNT}"));
                    }
                }
                mods.extend([m, Modifier::Near]);
            }
        }
        mods.extend(only);
        Ok(Added { id: id.to_string(), dim: dim.to_string(), step, placed: Placed { id: None, feature, mods } })
    }

    /// The feature's place in its step's order, as far as its random is concerned: from its
    /// name alone (FNV-1a), far away from the small numbers the biomes' features have.
    pub fn index(&self) -> i32 {
        let h = self.id.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
        (h | 1 << 30) as i32
    }
}

static ADDED: OnceLock<Vec<Arc<Added>>> = OnceLock::new();

/// Make these the server's added features (once, before any world opens). They run in the
/// order of their names, whichever order the plugins were loaded in.
pub fn install(mut all: Vec<Arc<Added>>) -> bool {
    all.sort_by(|a, b| a.id.cmp(&b.id));
    ADDED.set(all).is_ok()
}

/// The features added to a dimension.
pub fn of(dim: Dim) -> Vec<Arc<Added>> {
    ADDED.get().into_iter().flatten().filter(|a| a.dim == dim.key()).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::world::worldgen::biome::{Source, preset};
    use crate::world::worldgen::terrain::{Generator, Proto};
    use serde_json::json;

    const STONE_ORE: &str = "#minecraft:stone_ore_replaceables";

    fn block(name: &str) -> u16 {
        registry().block(name).unwrap().default
    }

    /// The nine chunks around 0 0 with the middle one decorated, `added` included.
    fn decorated(added: Vec<Added>) -> Vec<Proto> {
        let mut g = Generator::new("overworld", Source::MultiNoise(preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        g.added = added.into_iter().map(Arc::new).collect();
        let mut chunks: Vec<Proto> = (0..9).map(|i| g.generate(i % 3 - 1, i / 3 - 1)).collect();
        g.decorate(chunks.iter_mut().collect(), None);
        chunks
    }

    fn vein(id: &str, block: &str, biomes: &[&str]) -> Added {
        let targets = json!([{"target": {"predicate_type": "tag_match", "tag": STONE_ORE.trim_start_matches('#')}, "state": block}]);
        let json = json!({
            "feature": {"type": "ore", "targets": targets, "size": 9, "discard_chance_on_air_exposure": 0.0},
            "placement": [
                {"type": "count", "count": 10},
                {"type": "in_square"},
                {"type": "height_range", "height": {"type": "uniform", "min_inclusive": {"absolute": 0}, "max_inclusive": {"absolute": 50}}},
                {"type": "biome"}
            ]
        });
        let biomes: Vec<String> = biomes.iter().map(|b| b.to_string()).collect();
        Added::parse(id, "minecraft:overworld", UNDERGROUND_ORES, &json, &biomes).unwrap()
    }

    /// Where a block is, in all nine chunks.
    fn places(chunks: &[Proto], state: u16) -> Vec<(usize, usize)> {
        chunks.iter().enumerate().flat_map(|(c, p)| p.blocks.iter().enumerate().filter(move |(_, s)| **s == state).map(move |(i, _)| (c, i))).collect()
    }

    #[test]
    fn an_added_ore_changes_nothing_else() {
        let (emerald, lapis) = (block("emerald_block"), block("lapis_block"));
        let plain = decorated(vec![]);
        let with = decorated(vec![vein("t:one", "minecraft:emerald_block", &[])]);
        let ore = places(&with, emerald);
        assert!((30..120).contains(&ore.len()), "ten veins of size 9: {}", ore.len());
        let other = |a: &[Proto], b: &[Proto], but: &[u16]| {
            a.iter().zip(b).flat_map(|(a, b)| a.blocks.iter().zip(b.blocks.iter())).filter(|(x, y)| x != y && !but.contains(x) && !but.contains(y)).count()
        };
        assert_eq!(other(&plain, &with, &[emerald]), 0, "all else is where it was");
        // A second one leaves the first where it is, and has places of its own.
        let both = decorated(vec![vein("t:one", "minecraft:emerald_block", &[]), vein("t:two", "minecraft:lapis_block", &[])]);
        assert_eq!(places(&both, emerald), ore);
        let second = places(&both, lapis);
        assert!((10..120).contains(&second.len()), "ten more veins: {}", second.len());
        assert_ne!(second, ore);
        // Made again, it is the same land.
        assert_eq!(places(&decorated(vec![vein("t:one", "minecraft:emerald_block", &[])]), emerald), ore);
    }

    #[test]
    fn an_added_feature_keeps_to_its_biomes() {
        let emerald = block("emerald_block");
        let plain = decorated(vec![]);
        let here = registry().biomes[plain[4].biome(8, 40, 8) as usize].0.trim_start_matches("minecraft:").to_string();
        assert!(places(&decorated(vec![vein("t:one", "minecraft:emerald_block", &["minecraft:the_void", "#minecraft:is_nether"])]), emerald).is_empty());
        assert!(!places(&decorated(vec![vein("t:one", "minecraft:emerald_block", &[&here])]), emerald).is_empty());
    }

    #[test]
    fn a_lump_has_beds_of_stone() {
        let (emerald, gold, lapis) = (block("emerald_block"), block("gold_block"), block("lapis_block"));
        let bed = |state: Option<&str>, thick: i32, instead: Value| {
            let mut b = json!({"instead": instead});
            if let Some(s) = state {
                b["state"] = Value::from(s);
            }
            json!({"blocks": [b], "thinnest": thick, "thickest": thick, "weight": 1})
        };
        let is = |b: &str| json!({"predicate_type": "block_match", "block": b});
        let deep = json!([{"target": is("minecraft:deepslate"), "state": "minecraft:lapis_block"}]);
        let lump = |y: i32, beds: Value| {
            let json = json!({
                "feature": {"type": "flint:layered_ore", "within": [is("minecraft:stone"), is("minecraft:deepslate")], "beds": beds, "size": 24},
                "placement": [{"type": "in_square"}, {"type": "height_range", "height": {"absolute": y}}]
            });
            Added::parse("t:lump", "minecraft:overworld", UNDERGROUND_ORES, &json, &[]).unwrap()
        };
        let two = json!([bed(Some("minecraft:emerald_block"), 2, deep), bed(Some("minecraft:gold_block"), 1, json!([]))]);
        let plain = decorated(vec![]);
        let with = decorated(vec![lump(20, two.clone())]);
        let (green, yellow) = (places(&with, emerald), places(&with, gold));
        // A ball 24 across has 7000 blocks; its rim is ragged, and caves may run through it.
        assert!((1500..7300).contains(&(green.len() + yellow.len())), "{} and {}", green.len(), yellow.len());
        assert!(green.len() > yellow.len(), "twice as thick: {} and {}", green.len(), yellow.len());
        // Only in those stones, and all else is as it was.
        let was = |c: usize, i: usize| registry().block_of(plain[c].blocks[i]).name;
        assert!(green.iter().chain(&yellow).all(|&(c, i)| matches!(was(c, i), "stone" | "deepslate")));
        let changed = plain.iter().zip(&with).flat_map(|(a, b)| a.blocks.iter().zip(b.blocks.iter())).filter(|(a, b)| a != b);
        let others: Vec<_> =
            changed.map(|(a, b)| [a, b].map(|&s| registry().block_of(s).name)).filter(|[_, b]| !matches!(*b, "emerald_block" | "gold_block")).collect();
        assert!(others.iter().flatten().all(|&b| matches!(b, "glow_lichen" | "water" | "air" | "cave_air")), "but for what grows on the stone: {others:?}");
        assert_eq!(places(&decorated(vec![lump(20, two.clone())]), emerald), green, "the same every time");
        // In deepslate the first bed has another look, and the second keeps its own.
        let low = decorated(vec![lump(-40, two)]);
        assert!(!places(&low, lapis).is_empty() && places(&low, emerald).is_empty());
        // A bed that leaves the stone as it is, and nothing over the ground.
        let gaps = decorated(vec![lump(20, json!([bed(Some("minecraft:emerald_block"), 1, json!([])), bed(None, 1, json!([]))]))]);
        assert!((500..places(&with, emerald).len() * 2).contains(&places(&gaps, emerald).len()));
        assert!(places(&decorated(vec![lump(300, json!([bed(Some("minecraft:gold_block"), 1, json!([]))]))]), gold).is_empty());
    }

    #[test]
    fn features_as_data_packs_write_them() {
        let gold = block("gold_block");
        let parse = |json: Value| Added::parse("t:x", "minecraft:overworld", VEGETAL_DECORATION, &json, &[]);
        let lump = |mods: Value| json!({"feature": {"type": "minecraft:simple_block", "to_place": {"type": "minecraft:simple", "state": {"Name": "minecraft:gold_block"}}}, "placement": mods});
        let ground = json!({"type": "minecraft:heightmap", "heightmap": "WORLD_SURFACE_WG"});
        let on_top = decorated(vec![parse(lump(json!([{"type": "minecraft:in_square"}, ground]))).unwrap()]);
        assert_eq!(places(&on_top, gold).len(), 1, "one on the ground");
        // An offset that leads out of the land being made is left out, and does no harm.
        for mods in [json!([{"type": "minecraft:offset", "x": 900, "y": 0, "z": 0}, ground]), json!([{"type": "minecraft:offset", "x": 0, "y": 5000, "z": 0}])]
        {
            assert!(places(&decorated(vec![parse(lump(mods)).unwrap()]), gold).is_empty());
        }
        // One of the game's own features, by its name.
        let own = Added::parse("t:gold", "minecraft:overworld", UNDERGROUND_ORES, &json!("minecraft:ore_diamond"), &[]).unwrap();
        assert!(own.placed.mods.len() > 2);
        // What the game does not know is told, not run.
        assert_eq!(parse(json!("minecraft:no_such_thing")).err().unwrap(), "unknown placed feature minecraft:no_such_thing");
        assert_eq!(parse(json!({"feature": {"type": "minecraft:volcano"}, "placement": []})).err().unwrap(), "unknown feature type volcano");
        assert_eq!(parse(lump(json!([{"type": "minecraft:count", "count": 1_000_000}]))).err().unwrap(), "a count is 0 to 256");
        assert!(parse(json!({"placement": []})).err().unwrap().contains("feature"));
        let bad = Added::parse("t:x", "minecraft:overworld", UNDERGROUND_ORES, &lump(json!([])), &["minecraft:moon".into()]);
        assert_eq!(bad.err().unwrap(), "unknown biome minecraft:moon");
    }
}
