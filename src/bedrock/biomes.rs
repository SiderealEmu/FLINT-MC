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
    with_own(&own().collect::<Vec<_>>()).expect("the recorded biome list is whole")
}

struct Own {
    name: String,
    /// The biome whose tags it has: itself, but for a look of one.
    of: String,
    id: i16,
    json: Value,
}

/// The packs' new biomes, and the looks biomes can take on. (What a pack changes in a vanilla biome is up to the game's own
/// definition of it, which goes by the biome's id.)
fn own() -> impl Iterator<Item = Own> {
    blocks::registry().biomes.iter().filter(|b| b.1 >= blocks::FIRST_BEDROCK_PACK_BIOME).filter_map(|&(name, id)| {
        let json = start_files::get(&format!("worldgen/biome/{name}"))??;
        Some(Own { name: start_files::full(name), of: start_files::full(name), id, json })
    }).chain(biome_looks::files().iter().enumerate().map(|(i, l)| Own { name: l.id.clone(), of: start_files::full(&l.of), id: biome_looks::bedrock_id(i), json: l.json.clone() }))
}

fn with_own(own: &[Own]) -> Option<Vec<u8>> {
    let mut r = Reader::new(VANILLA);
    let count = r.uvar().ok()?;
    let defs = r.take(r.remaining()).ok()?;
    let mut r = Reader::new(defs);
    for _ in 0..count {
        r.take(FIXED).ok()?;
        if r.bool().ok()? {
            let n = r.uvar().ok()? as usize;
            r.take(n * 2).ok()?;
        }
        if r.bool().ok()? {
            return None; // chunk generation: vanilla sends none
        }
    }
    let vanilla = &defs[..defs.len() - r.remaining()];
    let mut strings: Vec<String> = Vec::new();
    for _ in 0..r.uvar().ok()? {
        strings.push(r.str(1 << 15).ok()?.to_string());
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
    out.extend_from_slice(vanilla);
    for b in own {
        let num = |k: &str, d: f64| b.json.get(k).and_then(Value::as_f64).unwrap_or(d) as f32;
        let temperature = num("temperature", 0.5);
        let rain = b.json.get("has_precipitation").and_then(Value::as_bool).unwrap_or(true);
        out.u16_le(index(&b.name));
        out.u16_le(b.id as u16);
        out.f32_le(temperature);
        out.f32_le(num("downfall", 0.5));
        out.f32_le(if rain && temperature < 0.15 { 1.0 } else { 0.0 }); // snow on leaves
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
        let list = read(&with_own(&[Own { name: "pack:ice".into(), of: "pack:ice".into(), id: 30000, json: json.clone() }]).unwrap());
        assert_eq!(list.len(), 91);
        assert_eq!(list[..90], read(VANILLA)[..]);
        let tags = ["overworld", "animal", "monster"].map(String::from).to_vec();
        assert_eq!(list[90], ("pack:ice".into(), 30000, 0.05, 0xa5102030, true, tags));
    }
}
