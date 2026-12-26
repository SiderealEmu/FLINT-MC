//! BiomeDefinitionList: the biomes Bedrock players are told of, vanilla's and those of the
//! data packs. The game gives a biome it does not know its own colours, climate and rain
//! from here.

use crate::data::{biome_looks, blocks, start_files};
use crate::net::buf::{Put, Reader};
use serde_json::Value;

/// The packet's body: vanilla's 90 biomes by name, recorded from Bedrock Dedicated Server
/// 1.26.71.1 with `tools/nethernet_bot payload <dump> 122`.
static VANILLA: &[u8] = include_bytes!("../../assets/bedrock_biome_definitions.bin");
/// A definition without its tags: name index, id, five floats, water colour, rain.
const FIXED: usize = 2 + 2 + 5 * 4 + 4 + 1;

/// The packet's body for this server.
pub fn body() -> Vec<u8> {
    if start_files::ids("worldgen/biome").next().is_none() && biome_looks::files().is_empty() {
        return VANILLA.to_vec();
    }
    let changed: Vec<_> = crate::plugin::biome_looks::changed().filter_map(|(id, v)| Some((format!("minecraft:{}", named(id)?), v))).collect();
    with_own(&own().collect::<Vec<_>>(), &changed).expect("the recorded biome list is whole")
}

/// Bedrock's name for one of vanilla's biomes (without `minecraft:`), if it has one that is just this: there the End is a single one.
pub fn named(java: &'static str) -> Option<&'static str> {
    Some(match java {
        "badlands" => "mesa",
        "dark_forest" => "roofed_forest",
        "end_barrens" | "end_highlands" | "end_midlands" | "small_end_islands" | "the_void" => return None,
        "eroded_badlands" => "mesa_bryce",
        "ice_spikes" => "ice_plains_spikes",
        "mushroom_fields" => "mushroom_island",
        "nether_wastes" => "hell",
        "old_growth_birch_forest" => "birch_forest_mutated",
        "old_growth_pine_taiga" => "mega_taiga",
        "old_growth_spruce_taiga" => "redwood_taiga_mutated",
        "snowy_beach" => "cold_beach",
        "snowy_plains" => "ice_plains",
        "snowy_taiga" => "cold_taiga",
        "soul_sand_valley" => "soulsand_valley",
        "sparse_jungle" => "jungle_edge",
        "stony_shore" => "stone_beach",
        "swamp" => "swampland",
        "windswept_forest" => "extreme_hills_plus_trees",
        "windswept_gravelly_hills" => "extreme_hills_mutated",
        "windswept_hills" => "extreme_hills",
        "windswept_savanna" => "savanna_mutated",
        "wooded_badlands" => "mesa_plateau_stone",
        same => same,
    })
}

struct Own {
    name: String,
    /// The biome whose tags it has: itself, but for a look of one.
    of: String,
    id: i16,
    json: Value,
}

/// The packs' new biomes, and the looks biomes can take on.
fn own() -> impl Iterator<Item = Own> {
    blocks::registry().biomes.iter().filter(|b| b.1 >= blocks::FIRST_BEDROCK_PACK_BIOME).filter_map(|&(name, id)| {
        let json = start_files::get(&format!("worldgen/biome/{name}"))??;
        Some(Own { name: start_files::full(name), of: start_files::full(name), id, json })
    }).chain(biome_looks::files().iter().enumerate().map(|(i, l)| Own { name: l.id.clone(), of: start_files::full(&l.of), id: biome_looks::bedrock_id(i), json: l.json.clone() }))
}

/// The list with these besides, and with what packs change of vanilla's climates and waters (`changed`, by Bedrock's names).
fn with_own(own: &[Own], changed: &[(String, Value)]) -> Option<Vec<u8>> {
    let mut r = Reader::new(VANILLA);
    let count = r.uvar().ok()?;
    let defs = r.take(r.remaining()).ok()?;
    let mut r = Reader::new(defs);
    let mut starts = Vec::new();
    for _ in 0..count {
        starts.push(defs.len() - r.remaining());
        r.take(FIXED).ok()?;
        if r.bool().ok()? {
            let n = r.uvar().ok()? as usize;
            r.take(n * 2).ok()?;
        }
        if r.bool().ok()? {
            return None; // chunk generation: vanilla sends none
        }
    }
    let mut vanilla = defs[..defs.len() - r.remaining()].to_vec();
    let mut strings: Vec<String> = Vec::new();
    for _ in 0..r.uvar().ok()? {
        strings.push(r.str(1 << 15).ok()?.to_string());
    }
    for at in starts {
        let name = strings.get(u16::from_le_bytes([vanilla[at], vanilla[at + 1]]) as usize)?;
        let Some((_, new)) = changed.iter().find(|(id, _)| id == name) else { continue };
        let mut float = |i: usize, v: Option<f64>| {
            let bytes = &mut vanilla[at + 4 + i * 4..][..4];
            if let Some(v) = v {
                bytes.copy_from_slice(&(v as f32).to_le_bytes());
            }
            f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        };
        let temperature = float(0, new.get("temperature").and_then(Value::as_f64));
        float(1, new.get("downfall").and_then(Value::as_f64));
        let rain = new.get("has_precipitation").and_then(Value::as_bool);
        if rain.is_some() || new.get("temperature").is_some() {
            let falls = rain.unwrap_or(vanilla[at + FIXED - 1] != 0);
            vanilla[at + FIXED - 1] = falls as u8;
            vanilla[at + 12..][..4].copy_from_slice(&snow(falls, temperature).to_le_bytes());
        }
        if new.pointer("/effects/water_color").is_some() {
            vanilla[at + 24..][..4].copy_from_slice(&water_colour(new).to_le_bytes());
        }
    }
    let mut index = |s: &str| -> u16 {
        let at = strings.iter().position(|x| x == s).unwrap_or_else(|| {
            strings.push(s.to_string());
            strings.len() - 1
        });
        at as u16
    };
    let mut out = Vec::with_capacity(VANILLA.len() + own.len() * 64);
    out.uvar(count + own.len() as u32);
    out.extend_from_slice(&vanilla);
    for b in own {
        let num = |k: &str, d: f64| b.json.get(k).and_then(Value::as_f64).unwrap_or(d) as f32;
        let temperature = num("temperature", 0.5);
        let rain = b.json.get("has_precipitation").and_then(Value::as_bool).unwrap_or(true);
        out.u16_le(index(&b.name));
        out.u16_le(b.id as u16);
        out.f32_le(temperature);
        out.f32_le(num("downfall", 0.5));
        out.f32_le(snow(rain, temperature));
        out.f32_le(0.1); // depth and scale, as most of vanilla's have
        out.f32_le(0.2);
        out.i32_le(water_colour(&b.json));
        out.bool(rain);
        let tags = tags(&b.of);
        out.bool(true);
        out.uvar(tags.len() as u32);
        for t in tags {
            out.u16_le(index(t));
        }
        out.bool(false);
    }
    out.uvar(strings.len() as u32);
    for s in &strings {
        out.str(s);
    }
    Some(out)
}

/// How much snow lies on leaves.
fn snow(rain: bool, temperature: f32) -> f32 {
    if rain && temperature < 0.15 { 1.0 } else { 0.0 }
}

/// The biome's water colour as ARGB, as see-through as vanilla's (0xA5).
fn water_colour(json: &Value) -> i32 {
    let c = json.pointer("/effects/water_color");
    let rgb = match c {
        Some(Value::String(s)) => u32::from_str_radix(s.trim_start_matches('#'), 16).ok(),
        Some(v) => v.as_i64().map(|v| v as u32),
        None => None,
    };
    (0xa500_0000 | rgb.unwrap_or(0x3f76e4) & 0xff_ffff) as i32
}

/// Bedrock's tags for the dimension a biome belongs in, from Java's biome tags.
fn tags(id: &str) -> Vec<&'static str> {
    let is = |tag: &str| crate::game::predicate::tag_members("worldgen/biome", &format!("minecraft:{tag}")).is_some_and(|m| m.iter().any(|b| b == id));
    let mut out = Vec::new();
    if is("is_nether") {
        out.push("nether");
    } else if is("is_end") {
        out.push("the_end");
    } else {
        out.extend(["overworld", "animal", "monster"]);
    }
    for (java, bedrock) in [("is_ocean", "ocean"), ("is_forest", "forest"), ("is_mountain", "mountains"), ("is_beach", "beach"), ("is_river", "river"), ("is_taiga", "taiga"), ("is_savanna", "savanna"), ("is_jungle", "jungle"), ("is_badlands", "mesa")] {
        if is(java) {
            out.push(bedrock);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every biome of a list: name, id, temperature, water colour, rain, tags.
    fn read(b: &[u8]) -> Vec<(String, u16, f32, u32, bool, Vec<String>)> {
        let mut r = Reader::new(b);
        let mut raw = Vec::new();
        for _ in 0..r.uvar().unwrap() {
            let (name, id, t) = (r.u16_le().unwrap(), r.u16_le().unwrap(), r.f32_le().unwrap());
            r.take(16).unwrap();
            let (water, rain) = (r.i32_le().unwrap() as u32, r.bool().unwrap());
            let mut tags = Vec::new();
            if r.bool().unwrap() {
                for _ in 0..r.uvar().unwrap() {
                    tags.push(r.u16_le().unwrap());
                }
            }
            assert!(!r.bool().unwrap());
            raw.push((name, id, t, water, rain, tags));
        }
        let strings: Vec<String> = (0..r.uvar().unwrap()).map(|_| r.str(1 << 15).unwrap().to_string()).collect();
        assert_eq!(r.remaining(), 0);
        let s = |i: u16| strings[i as usize].clone();
        raw.into_iter().map(|(n, id, t, w, rain, tags)| (s(n), id, t, w, rain, tags.into_iter().map(s).collect())).collect()
    }

    /// The recorded list holds vanilla's 90 biomes (each with the "keep the game's id" -1).
    #[test]
    fn vanillas_biomes() {
        let b = read(&body());
        assert_eq!(b.len(), 90);
        assert!(b.iter().all(|b| b.1 == 0xffff));
        assert!(b.iter().any(|b| b.0 == "minecraft:plains") && b.iter().any(|b| b.0 == "minecraft:cherry_grove"));
    }

    #[test]
    fn a_packs_biome_joins_the_list() {
        let json: &'static Value =
            Box::leak(Box::new(serde_json::json!({"temperature": 0.05, "downfall": 0.4, "has_precipitation": true, "effects": {"water_color": "#102030"}})));
        let list = read(&with_own(&[Own { name: "pack:ice".into(), of: "pack:ice".into(), id: 30000, json: json.clone() }], &[]).unwrap());
        assert_eq!(list.len(), 91);
        assert_eq!(list[..90], read(VANILLA)[..]);
        let tags = ["overworld", "animal", "monster"].map(String::from).to_vec();
        assert_eq!(list[90], ("pack:ice".into(), 30000, 0.05, 0xa5102030, true, tags));
    }

    #[test]
    fn a_pack_changes_vanillas_climate() {
        let was = read(VANILLA);
        let new = |v| (format!("minecraft:{}", named("swamp").unwrap()), v);
        let list = read(&with_own(&[], &[new(serde_json::json!({"temperature": 0.0, "effects": {"water_color": "#102030"}}))]).unwrap());
        let at = was.iter().position(|b| b.0 == "minecraft:swampland").unwrap();
        assert_eq!((list[at].2, list[at].3, list[at].4, &list[at].5), (0.0, 0xa5102030, true, &was[at].5));
        let dry = read(&with_own(&[], &[new(serde_json::json!({"has_precipitation": false}))]).unwrap());
        assert_eq!((dry[at].2, dry[at].3, dry[at].4), (was[at].2, was[at].3, false));
        for (i, b) in was.iter().enumerate().filter(|(i, _)| *i != at) {
            assert!(list[i] == *b && dry[i] == *b, "{}", b.0);
        }
        // Each of Java's biomes is one there, but for the void and the four that are one End.
        let none: Vec<&str> = blocks::registry().biomes.iter().map(|b| b.0).filter(|java| named(java).is_none()).collect();
        assert_eq!(none.len(), 5, "{none:?}");
        for theirs in blocks::registry().biomes.iter().filter_map(|b| named(b.0)) {
            assert!(was.iter().any(|b| b.0.strip_prefix("minecraft:") == Some(theirs)), "{theirs}");
        }
    }
}
