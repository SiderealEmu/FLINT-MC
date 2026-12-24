//! What the server fills registries with, as it went to clients before 1.20.5: all of it in
//! one tag, and not by the names of a pack that both sides have. It is made of today's data
//! pack, in the words of then.

use super::{Tables, V1_20_2};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::structure::template::json_to_nbt;

const LISTS: [&str; 6] = ["worldgen/biome", "chat_type", "trim_pattern", "trim_material", "dimension_type", "damage_type"];

/// The registries of a version, by name.
pub fn all(t: &'static Tables) -> Compound {
    let mut out = Compound::new();
    for registry in LISTS {
        let Some(n) = t.numbers(registry) else { continue };
        let ours = crate::data::java_registry(registry);
        let mut l = Vec::new();
        for (i, &from) in n.back.iter().enumerate() {
            let Some(name) = ours.get(from as usize) else { continue };
            let Some(v) = element(t, registry, name) else { continue };
            l.push(Tag::Compound(Compound(vec![("name".into(), string(format!("minecraft:{name}"))), ("id".into(), Tag::Int(i as i32)), ("element".into(), Tag::Compound(v))])));
        }
        let key = format!("minecraft:{registry}");
        out.insert(key.clone(), Tag::Compound(Compound(vec![("type".into(), string(key)), ("value".into(), Tag::List(10, l))])));
    }
    out
}

fn string(s: impl Into<String>) -> Tag {
    Tag::String(s.into())
}

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// One entry of a registry.
pub fn element(t: &'static Tables, registry: &str, name: &str) -> Option<Compound> {
    let v = crate::vanilla::datapack().get(&format!("{registry}/{name}"))?;
    let Tag::Compound(mut c) = json_to_nbt(&serde_json::from_slice(&v).ok()?) else { return None };
    match registry {
        "worldgen/biome" => return Some(biome(name, &c)),
        "dimension_type" => dimension(name, &mut c),
        "trim_material" => {
            let (index, of) = MATERIALS.iter().find(|m| m.0 == name).map(|m| (m.1, m.2))?;
            let asset = c.remove("palette_id").and_then(|p| p.as_str().and_then(|p| p.rsplit('/').next()).map(str::to_string)).unwrap_or(name.into());
            if matches!(name, "iron" | "gold" | "diamond" | "netherite") {
                c.insert("override_armor_materials", Tag::Compound(Compound(vec![(name.into(), string(format!("{asset}_darker")))])));
            }
            c.insert("asset_name", string(asset));
            c.insert("ingredient", string(format!("minecraft:{of}")));
            c.insert("item_model_index", Tag::Float(index));
        }
        "trim_pattern" => {
            c.insert("template_item", string(format!("minecraft:{name}_armor_trim_smithing_template")));
            if t.protocol < V1_20_2 {
                c.remove("decal");
            }
        }
        _ => {}
    }
    if let Some(d) = c.remove("description") {
        let mut d = d;
        super::text::turn(t, &mut d);
        c.insert("description", d);
    }
    Some(c)
}

/// The metals and stones of trims: where their looks stood among those of an armour's item,
/// and what they are put on with.
const MATERIALS: [(&str, f32, &str); 10] = [
    ("quartz", 0.1, "quartz"), ("iron", 0.2, "iron_ingot"), ("netherite", 0.3, "netherite_ingot"), ("redstone", 0.4, "redstone"), ("copper", 0.5, "copper_ingot"),
    ("gold", 0.6, "gold_ingot"), ("emerald", 0.7, "emerald"), ("diamond", 0.8, "diamond"), ("lapis", 0.9, "lapis_lazuli"), ("amethyst", 1.0, "amethyst_shard"),
];

fn dimension(name: &str, c: &mut Compound) {
    let nether = name == "the_nether";
    let end = name == "the_end";
    let light = c.get("ambient_light").cloned();
    ["attributes", "timelines", "default_clock", "has_ender_dragon_fight", "has_fixed_time", "skybox", "cardinal_light"].iter().for_each(|k| drop(c.remove(k)));
    // (The End is lit by what it is there.)
    c.insert("ambient_light", light.filter(|_| !end).unwrap_or(Tag::Float(0.0)));
    c.insert("effects", string(if nether || end { format!("minecraft:{name}") } else { "minecraft:overworld".into() }));
    if nether || end {
        c.insert("fixed_time", Tag::Long(if nether { 18000 } else { 6000 }));
    }
    for (k, v) in [
        ("natural", !nether && !end), ("bed_works", !nether && !end), ("has_raids", !nether), ("has_skylight", !nether && !end), ("piglin_safe", nether),
        ("respawn_anchor_works", nether), ("ultrawarm", nether),
    ] {
        c.insert(k, Tag::Byte(v as i8));
    }
    // (Where monsters come is the server's matter.)
    c.insert("monster_spawn_light_level", Tag::Int(if nether { 7 } else { 0 }));
}

/// The number of a colour, `#rrggbb` today.
fn color(v: &Tag) -> Option<Tag> {
    match v {
        Tag::String(s) => i32::from_str_radix(s.strip_prefix('#')?, 16).ok().map(Tag::Int),
        v => v.as_i64().map(|n| Tag::Int(n as i32)),
    }
}

/// `OverworldBiomes.calculateSkyColor`: the blue of the sky by how warm it is.
fn sky(temperature: f32) -> i32 {
    let f = (temperature / 3.0).clamp(-1.0, 1.0);
    let (h, s, v) = (0.622_222_24 - f * 0.05, 0.5 + f * 0.1, 1.0f32);
    let i = (h * 6.0) as i32 % 6;
    let f = h * 6.0 - i as f32;
    let (p, q, u) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match i {
        0 => (v, u, p),
        1 => (q, v, p),
        2 => (p, v, u),
        3 => (p, q, v),
        4 => (u, p, v),
        _ => (v, p, q),
    };
    let c = |f: f32| ((f * 255.0) as i32).clamp(0, 255);
    c(r) << 16 | c(g) << 8 | c(b)
}

fn biome(name: &str, now: &Compound) -> Compound {
    let mut c = Compound::new();
    for k in ["has_precipitation", "temperature", "temperature_modifier", "downfall"] {
        if let Some(v) = now.get(k) {
            c.insert(k, v.clone());
        }
    }
    let empty = Compound::new();
    let attributes = now.compound("attributes").unwrap_or(&empty);
    let effects = now.compound("effects").unwrap_or(&empty);
    let mut e = Compound::new();
    let end = matches!(name, "the_end" | "end_highlands" | "end_midlands" | "end_barrens" | "small_end_islands");
    // The End's fog was made darker by the client.
    let fog = if end { Some(Tag::Int(0xa0_80a0)) } else { attributes.get("minecraft:visual/fog_color").and_then(color) };
    e.insert("fog_color", fog.unwrap_or(Tag::Int(0xc0_d8ff)));
    e.insert("sky_color", attributes.get("minecraft:visual/sky_color").and_then(color).unwrap_or_else(|| Tag::Int(sky(now.float("temperature").unwrap_or(0.8) as f32))));
    e.insert("water_color", effects.get("water_color").and_then(color).unwrap_or(Tag::Int(0x3f_76e4)));
    e.insert("water_fog_color", attributes.get("minecraft:visual/water_fog_color").and_then(color).unwrap_or(Tag::Int(0x05_0533)));
    for k in ["foliage_color", "grass_color"] {
        if let Some(v) = effects.get(k).and_then(color) {
            e.insert(k, v);
        }
    }
    if let Some(v) = effects.get("grass_color_modifier") {
        e.insert("grass_color_modifier", v.clone());
    }
    let sounds = attributes.compound("minecraft:audio/ambient_sounds").unwrap_or(&empty);
    let mood = sounds.get("mood").cloned().unwrap_or_else(|| {
        Tag::Compound(Compound(vec![("sound".into(), string("minecraft:ambient.cave")), ("tick_delay".into(), Tag::Int(6000)), ("block_search_extent".into(), Tag::Int(8)), ("offset".into(), Tag::Double(2.0))]))
    });
    e.insert("mood_sound", mood);
    for (k, then) in [("loop", "ambient_sound"), ("additions", "additions_sound")] {
        if let Some(v) = sounds.get(k) {
            e.insert(then, v.clone());
        }
    }
    if let Some(m) = attributes.compound("minecraft:audio/background_music").and_then(|m| m.compound("default")).filter(|m| m.str("sound") != Some("minecraft:music.game")) {
        let mut m = m.clone();
        if m.get("replace_current_music").is_none() {
            m.insert("replace_current_music", Tag::Byte(0));
        }
        e.insert("music", Tag::Compound(m));
    }
    let particles = attributes.get("minecraft:visual/ambient_particles").map(|p| p.as_compound().and_then(|p| p.list("argument")).or(p.as_list()).unwrap_or_default());
    if let Some(p) = particles.and_then(|l| l.first()).and_then(Tag::as_compound) {
        if let (Some(what), Some(often)) = (p.get("particle"), p.get("probability")) {
            e.insert("particle", Tag::Compound(Compound(vec![("options".into(), what.clone()), ("probability".into(), often.clone())])));
        }
    }
    c.insert("effects", Tag::Compound(e));
    c
}
