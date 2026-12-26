//! What biomes of plugins (and data packs) look and sound like to Bedrock players. A Java
//! client is told all of it by the server. A Bedrock client takes the climate and the water
//! from the list the server sends (`bedrock::biomes`), and everything else from files in a
//! resource pack, by the biome's name: the colours of grass, leaves and sky, the fog, the
//! sounds, the music and the ash in the air. They are made here from the biome's Java file.

use super::content::json;
use super::sounds::Sound;
use crate::data::{biome_looks, start_files};
use serde_json::{Map, Value, json as j};
use std::collections::{BTreeMap, BTreeSet};

/// Where a biome belongs, for what its file leaves open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    Overworld,
    Nether,
    End,
}

/// A biome vanilla does not have, or what is different in one that it has.
pub struct OwnBiome {
    id: String,
    home: Home,
    file: Value,
    /// It is one of vanilla's, and this is Bedrock's name for it.
    vanilla: Option<&'static str>,
}

/// What packs change in the climate, the colours, the fog and the sounds of vanilla's biomes: Java's name of each, and what
/// its file says otherwise than vanilla's. (Bedrock's End is one biome, which goes by Java's `the_end`.)
pub fn changed() -> impl Iterator<Item = (&'static str, Value)> {
    let differs = |now: &Value, was: &Value, keys: &[&str]| -> Map<String, Value> {
        let fields = now.as_object().into_iter().flatten();
        fields.filter(|(k, v)| (keys.is_empty() || keys.contains(&k.as_str())) && was.get(k.as_str()) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    start_files::ids("worldgen/biome").filter_map(move |id| {
        let file = format!("worldgen/biome/{id}");
        let was: Value = serde_json::from_slice(&crate::vanilla::datapack().get(&file)?).ok()?;
        let now = start_files::get(&file)??;
        let mut all = differs(&now, &was, &["temperature", "downfall", "has_precipitation"]);
        for part in ["effects", "attributes"] {
            let of = |v: &Value| v.get(part).cloned().unwrap_or_default();
            let fields = differs(&of(&now), &of(&was), &[]);
            if !fields.is_empty() {
                all.insert(part.into(), fields.into());
            }
        }
        (!all.is_empty()).then(|| (id, all.into()))
    })
}

/// The sounds Bedrock's own files let a biome name (`individual_named_sounds`), without
/// `ambient.`. Any other has to be put among them.
const NAMED: [&str; 18] = [
    "basalt_deltas.additions",
    "basalt_deltas.loop",
    "basalt_deltas.mood",
    "cave",
    "crimson_forest.additions",
    "crimson_forest.loop",
    "crimson_forest.mood",
    "nether_wastes.additions",
    "nether_wastes.loop",
    "nether_wastes.mood",
    "soulsand_valley.additions",
    "soulsand_valley.loop",
    "soulsand_valley.mood",
    "underwater.additions",
    "underwater.loop",
    "warped_forest.additions",
    "warped_forest.loop",
    "warped_forest.mood",
];

/// Java's particles in the air of a biome, Bedrock's name, and how much of it there is on
/// Bedrock for a chance of 1 on Java, going by vanilla's four Nether biomes that have them.
const IN_THE_AIR: [(&str, &str, f64); 4] =
    [("ash", "ash", 8.0), ("white_ash", "white_ash", 17.0), ("crimson_spore", "red_spores", 10.0), ("warped_spore", "blue_spores", 17.5)];

/// Whether there are any. (Asks nothing of the block registry, which is not there yet when
/// the plugins' content is looked through.)
pub fn any() -> bool {
    start_files::added("worldgen/biome/").next().is_some() || !biome_looks::files().is_empty() || looks_changed().next().is_some()
}

/// Those that look or sound otherwise. (Not where an add-on brings Bedrock's files for it, which says so with `flint:bedrock`.)
fn looks_changed() -> impl Iterator<Item = (&'static str, Value)> {
    changed().filter(|(id, v)| {
        let file = || start_files::get(&format!("worldgen/biome/{id}")).flatten();
        v.get("effects").or(v.get("attributes")).is_some() && file().is_some_and(|f| f.get("flint:bedrock").is_none())
    })
}

/// All of them, by id.
pub fn own() -> Vec<OwnBiome> {
    let within = |tag: &str| crate::game::predicate::tag_members("worldgen/biome", &format!("minecraft:{tag}")).unwrap_or_default();
    let mut ids: Vec<&str> = start_files::added("worldgen/biome/").filter_map(|p| p.strip_prefix("worldgen/biome/")).collect();
    let mut others = looks_changed().peekable();
    if ids.is_empty() && biome_looks::files().is_empty() && others.peek().is_none() {
        return Vec::new();
    }
    ids.sort_unstable();
    let (nether, end) = (within("is_nether"), within("is_end"));
    let there = |list: &[_], id: &str| list.iter().any(|b: &String| start_files::full(b) == start_files::full(id));
    let home = |id: &str| match id {
        _ if there(&nether, id) => Home::Nether,
        _ if there(&end, id) => Home::End,
        _ => Home::Overworld,
    };
    let of = |id: &str| Some(OwnBiome { id: start_files::full(id), home: home(id), file: start_files::get(&format!("worldgen/biome/{id}"))??, vanilla: None });
    // (And what biomes can look like for a time.)
    let looks = biome_looks::files().iter().map(|l| OwnBiome { id: l.id.clone(), home: home(&l.of), file: l.json.clone(), vanilla: None });
    let others = others.filter_map(|(id, file)| {
        let theirs = crate::bedrock::biomes::named(id)?;
        Some(OwnBiome { id: start_files::full(theirs), home: home(id), file, vanilla: Some(theirs) })
    });
    ids.into_iter().filter_map(of).chain(looks).chain(others).collect()
}

/// A colour as Java's files write one: `#rrggbb`, a number, or three parts of 1.
fn colour(v: &Value) -> Option<u32> {
    match v {
        Value::String(s) => u32::from_str_radix(s.trim_start_matches('#'), 16).ok().map(|c| c & 0xff_ffff),
        Value::Number(n) => n.as_i64().map(|n| n as u32 & 0xff_ffff),
        Value::Array(a) if a.len() == 3 => a.iter().try_fold(0, |c, p| Some(c << 8 | (p.as_f64()?.clamp(0.0, 1.0) * 255.0) as u32)),
        _ => None,
    }
}

fn hex(c: u32) -> Value {
    format!("#{c:06x}").into()
}

/// A sound's id: the event's name, or a whole one with its range.
fn sound_id(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| v.get("sound_id")?.as_str())
}

impl OwnBiome {
    /// One of `attributes`, if the biome says what it is (and not only how it differs from the
    /// dimension's).
    fn attribute(&self, name: &str) -> Option<&Value> {
        let all = self.file.get("attributes")?;
        let v = all.get(format!("minecraft:{name}")).or_else(|| all.get(name))?;
        match v.get("modifier") {
            Some(m) => matches!(m.as_str(), Some("override" | "append")).then(|| v.get("argument"))?,
            None => Some(v),
        }
    }

    fn effect(&self, name: &str) -> Option<&Value> {
        self.file.get("effects")?.get(name)
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.attribute(name)?.as_f64()
    }

    /// A name no other biome's files have: `wildlands.frozen_steppe`.
    fn key(&self) -> String {
        self.id.replace([':', '/'], ".")
    }

    fn water(&self) -> u32 {
        self.effect("water_color").and_then(colour).unwrap_or(0x3f76e4)
    }

    /// The fog, where it is not Bedrock's usual one.
    fn fog(&self) -> Option<Value> {
        let mut distance = Map::new();
        let (from, to) = (self.number("visual/fog_start_distance"), self.number("visual/fog_end_distance").filter(|e| *e < 1024.0));
        if let Some(c) = self.attribute("visual/fog_color").and_then(colour) {
            let near = |to: f64| j!({ "fog_start": from.unwrap_or(10.0).clamp(0.0, to), "fog_end": to, "fog_color": hex(c), "render_distance_type": "fixed" });
            let air = match (to, self.home) {
                (Some(to), _) => near(to),
                (None, Home::Nether) => near(96.0),
                // Only the edge of what one sees.
                _ => j!({ "fog_start": 0.92, "fog_end": 1.0, "fog_color": hex(c), "render_distance_type": "render" }),
            };
            if self.home != Home::Overworld {
                distance.insert("weather".into(), air.clone());
            }
            distance.insert("air".into(), air);
        }
        // Under water one sees as far as on Java where the biome says how far. Without a word on
        // it the fog there has the water's colour, as in all of Bedrock's biomes.
        let (said, to) = (self.attribute("visual/water_fog_color").and_then(colour), self.number("visual/water_fog_end_distance"));
        if said.is_some() || to.is_some() || self.water() != 0x3f76e4 {
            let c = hex(said.unwrap_or(self.water()));
            let far = to.unwrap_or(if self.home == Home::Overworld { 60.0 } else { 15.0 }).max(1.0);
            distance.insert(
                "water".into(),
                j!({
                    "fog_start": 0.0, "fog_end": far, "fog_color": c, "render_distance_type": "fixed",
                    "transition_fog": {
                        "init_fog": { "fog_start": 0.0, "fog_end": 0.01, "fog_color": c, "render_distance_type": "fixed" },
                        "min_percent": 0.25, "mid_seconds": 5, "mid_percent": 0.6, "max_seconds": 30
                    }
                }),
            );
        }
        (!distance.is_empty()).then(|| {
            j!({ "format_version": "1.16.100", "minecraft:fog_settings": { "description": { "identifier": format!("{}_fog", self.key().replacen('.', ":", 1)) }, "distance": distance } })
        })
    }

    /// The biome's file. `sound` is what a sound is called in Bedrock's files.
    fn look(&self, fog: Option<&Value>, sound: &mut dyn FnMut(&str) -> String) -> Value {
        let mut c = Map::new();
        let mut set = |name: &str, v: Value| {
            c.insert(format!("minecraft:{name}"), v);
        };
        if let Some(sky) = self.attribute("visual/sky_color").and_then(colour) {
            set("sky_color", j!({ "sky_color": hex(sky) }));
        }
        if let Some(id) = fog.and_then(|f| f.pointer("/minecraft:fog_settings/description/identifier")) {
            set("fog_appearance", j!({ "fog_identifier": id }));
        }
        set("water_appearance", j!({ "surface_color": hex(self.water()) }));
        let own = |name: &str| self.effect(name).and_then(colour);
        // What Java does to the grass of a dark forest and of a swamp.
        let grass = match (self.effect("grass_color_modifier").and_then(Value::as_str), own("grass_color")) {
            (Some("swamp"), _) => Some(j!({ "color": { "color_map": "swamp_grass" } })),
            (Some("dark_forest"), Some(c)) => Some(j!({ "color": hex(((c & 0xfe_fefe) + 0x28_340a) >> 1) })),
            (Some("dark_forest"), None) => Some(j!({ "grass_is_shaded": true })),
            (_, c) => c.map(|c| j!({ "color": hex(c) })),
        };
        if let Some(g) = grass {
            set("grass_appearance", g);
        }
        if let Some(c) = own("foliage_color") {
            set("foliage_appearance", j!({ "color": hex(c) }));
        }
        if let Some(c) = own("dry_foliage_color") {
            set("dry_foliage_color", j!({ "color": hex(c) }));
        }
        // How Vibrant Visuals draw a place, which Java has no word for.
        let (air, light) = match self.home {
            Home::Overworld => ("default_atmospherics", "default_lighting"),
            Home::Nether => ("hell_atmospherics", "nether_lighting"),
            Home::End => ("end_atmospherics", "end_lighting"),
        };
        for (what, which) in [("atmosphere", air), ("color_grading", "default_color_grading"), ("lighting", light), ("water", "default_water")] {
            set(&format!("{what}_identifier"), j!({ format!("{what}_identifier"): format!("minecraft:{which}") }));
        }
        let mut heard = Map::new();
        if let Some(a) = self.attribute("audio/ambient_sounds") {
            if let Some(s) = a.get("loop").and_then(sound_id) {
                heard.insert("loop".into(), sound(s).into());
            }
            if let Some(s) = a.get("mood").and_then(|m| sound_id(m.get("sound")?)) {
                heard.insert("mood".into(), sound(s).into());
            }
            let first = a.get("additions").and_then(|a| if a.is_array() { a.get(0) } else { Some(a) });
            if let Some((s, chance)) = first.and_then(|f| Some((sound_id(f.get("sound")?)?, f.get("tick_chance")?.as_f64()?))) {
                heard.insert("addition".into(), j!({ "asset": sound(s), "chance": chance }));
            }
        }
        heard.insert("underwater_addition".into(), j!({ "asset": "ambient.underwater.additions", "chance": 0.01 }));
        heard.insert("underwater_loop".into(), "ambient.underwater.loop".into());
        set("ambient_sounds", heard.into());
        let mut air = Map::new();
        for p in self.attribute("visual/ambient_particles").and_then(Value::as_array).into_iter().flatten() {
            let Some(kind) = p.pointer("/particle/type").and_then(Value::as_str) else { continue };
            let known = IN_THE_AIR.iter().find(|(java, ..)| start_files::full(java) == start_files::full(kind));
            if let (Some((_, name, much)), Some(chance)) = (known, p.get("probability").and_then(Value::as_f64)) {
                air.insert(name.to_string(), ((chance * much * 100.0).round() / 100.0).into());
            }
        }
        if !air.is_empty() {
            set("precipitation", air.into());
        }
        let mut music = Map::new();
        if let Some(m) = self.attribute("audio/background_music") {
            music.insert("music_definition".into(), if track(m).is_some() { self.key().into() } else { "".into() });
        }
        if let Some(v) = self.number("audio/music_volume") {
            music.insert("volume_multiplier".into(), v.clamp(0.0, 1.0).into());
        }
        if !music.is_empty() {
            set("biome_music", music.into());
        }
        // What only Bedrock's files have a word for (`flint:bedrock`, as an add-on's biomes bring it).
        for (name, more) in self.file.get("flint:bedrock").and_then(Value::as_object).into_iter().flatten() {
            crate::game::plugin_packs::merge(c.entry(name.as_str()).or_insert(Value::Null), more);
        }
        j!({ "format_version": "1.21.120", "minecraft:client_biome": { "description": { "identifier": self.id }, "components": c } })
    }

    /// For one of vanilla's: Mojang's own file for Bedrock with what is different in it, and its fog. `made` is what a biome
    /// that says only this much would have, `game` reads Mojang's files.
    fn over(&self, theirs: &str, made: Value, fog: Option<Value>, game: &dyn Fn(&str) -> Option<Value>) -> Option<(Value, Option<Value>)> {
        const ALL: &str = "/minecraft:client_biome/components";
        let mut look = game(&format!("biomes/{theirs}.client_biome.json"))?;
        let has = look.pointer_mut(ALL)?.as_object_mut()?;
        // (Without a word of the biome's own the usual comes out, which is no news.)
        let plain = OwnBiome { id: String::new(), home: self.home, file: Value::Null, vanilla: None }.look(None, &mut |s| s.into());
        let own_fog = has.get("minecraft:fog_appearance").and_then(|f| f.get("fog_identifier")?.as_str()).map(String::from);
        for (name, new) in made.pointer(ALL)?.as_object()? {
            let news = |new: &Value| match new {
                Value::Object(fields) => {
                    let usual = plain.pointer(ALL).and_then(|p| p.get(name));
                    fields.iter().filter(|(k, v)| usual.and_then(|u| u.get(k.as_str())) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect()
                }
                _ => Map::new(),
            };
            let news = news(new);
            if !news.is_empty() {
                crate::game::plugin_packs::merge(has.entry(name.as_str()).or_insert_with(|| j!({})), &news.into());
            }
        }
        // What the fog says nothing of (the air, or the water) stays too.
        let fog = fog.map(|mut fog| {
            let file = own_fog.and_then(|id| game(&format!("fogs/{}_fog_setting.json", id.strip_prefix("minecraft:fog_")?)));
            let theirs = file.as_ref().and_then(|f| f.get("minecraft:fog_settings")?.as_object());
            for (part, all) in theirs.into_iter().flatten().filter(|(part, _)| *part != "description") {
                let mut all = all.clone();
                if let Some(new) = fog["minecraft:fog_settings"].get(part) {
                    crate::game::plugin_packs::merge(&mut all, new);
                }
                fog["minecraft:fog_settings"][part.as_str()] = all;
            }
            if let Some(version) = file.as_ref().and_then(|f| f.get("format_version")) {
                fog["format_version"] = version.clone();
            }
            fog
        });
        Some((look, fog))
    }
}

/// The track of a biome's music: its sound, and the seconds of quiet before it at least and at
/// most.
fn track(music: &Value) -> Option<(&str, u64, u64)> {
    let t = music.get("default").or_else(|| music.get("creative"))?;
    let secs = |k: &str, d: u64| t.get(k).and_then(Value::as_u64).unwrap_or(d) / 20;
    Some((sound_id(t.get("sound")?)?, secs("min_delay", 12_000), secs("max_delay", 24_000)))
}

/// The biomes' files for the Bedrock pack, and the sounds that have to be named for them in the
/// pack's `sounds.json`. A biome that a plugin has brought such a file for itself (`theirs`)
/// has that one.
pub fn bedrock_files(biomes: &[OwnBiome], added: &[Sound], theirs: &BTreeMap<String, Vec<u8>>, files: &mut Vec<(String, Vec<u8>)>) -> Map<String, Value> {
    let named = |path: &str, file: &[u8]| {
        let file: Option<Value> = path.ends_with(".json").then(|| serde_json::from_slice(file).ok())?;
        Some(start_files::full(&file?.pointer("/minecraft:client_biome/description/identifier")?.as_str()?.to_lowercase()))
    };
    let done: BTreeSet<String> = theirs.iter().filter(|(p, _)| p.starts_with("biomes/")).filter_map(|(p, f)| named(p, f)).collect();
    let bedrock = |java: &str| match added.iter().find(|s| s.id == java) {
        Some(own) => own.bedrock.clone(),
        None => crate::bedrock::sounds::bedrock(java).0.to_string(),
    };
    let (mut sounds, mut tracks) = (Map::new(), Map::new());
    for b in biomes.iter().filter(|b| !done.contains(&b.id)) {
        let key = b.key();
        let fog = b.fog();
        let mut sound = |java: &str| {
            let name = bedrock(java);
            if !name.strip_prefix("ambient.").is_some_and(|n| NAMED.contains(&n)) {
                sounds.insert(name.clone(), j!({ "sound": name, "volume": 1.0, "pitch": 1.0 }));
            }
            name
        };
        let mut look = b.look(fog.as_ref(), &mut sound);
        let mut fog = fog;
        if let Some(theirs) = b.vanilla {
            let game = |path: &str| {
                let file = super::addons::game_file(path)?;
                serde_json::from_str(&crate::vanilla::bedrock::without_comments(&String::from_utf8_lossy(&file))).ok()
            };
            let Some(all) = b.over(theirs, look, fog, &game) else { continue };
            (look, fog) = all;
        }
        files.push((format!("biomes/{key}.client_biome.json"), json(look)));
        files.extend(fog.map(|f| (format!("fogs/{key}_fog_setting.json"), json(f))));
        if let Some((sound, min, max)) = b.attribute("audio/background_music").and_then(track) {
            tracks.insert(key, j!({ "event_name": bedrock(sound), "min_delay": min, "max_delay": max.max(min) }));
        }
    }
    if !tracks.is_empty() {
        files.push(("sounds/music_definitions.json".into(), json(tracks.into())));
    }
    sounds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn biome(home: Home, file: Value) -> OwnBiome {
        OwnBiome { id: "moor:old/heath".into(), home, file, vanilla: None }
    }

    fn made(b: OwnBiome) -> (BTreeMap<String, Value>, Map<String, Value>) {
        let mut files = Vec::new();
        let sounds = bedrock_files(&[b], &[], &BTreeMap::new(), &mut files);
        (files.into_iter().map(|(n, f)| (n, serde_json::from_slice(&f).unwrap())).collect(), sounds)
    }

    /// What is changed in one of vanilla's lies in Mojang's own file, and the rest of that stays.
    #[test]
    fn changes_to_vanillas_biomes() {
        let b = OwnBiome {
            id: "minecraft:swampland".into(),
            home: Home::Overworld,
            file: j!({ "temperature": 0.1, "effects": { "grass_color": "#112233" }, "attributes": { "minecraft:visual/fog_color": "#445566" } }),
            vanilla: Some("swampland"),
        };
        let game = |path: &str| match path {
            "biomes/swampland.client_biome.json" => Some(j!({ "format_version": "1.21.120", "minecraft:client_biome": {
                "description": { "identifier": "minecraft:swampland" },
                "components": {
                    "minecraft:water_appearance": { "surface_color": "#4c6559", "surface_opacity": 1.0 },
                    "minecraft:fog_appearance": { "fog_identifier": "minecraft:fog_swampland" },
                    "minecraft:grass_appearance": { "color": { "color_map": "swamp_grass" } }
                }
            } })),
            "fogs/swampland_fog_setting.json" => Some(j!({ "format_version": "1.21.90", "minecraft:fog_settings": {
                "description": { "identifier": "minecraft:fog_swampland" },
                "distance": { "water": { "fog_end": 30.0, "fog_color": "#4c6559" } }, "volumetric": { "density": {} }
            } })),
            _ => None,
        };
        let fog = b.fog();
        let made = b.look(fog.as_ref(), &mut |s| s.into());
        let (look, fog) = b.over("swampland", made, fog, &game).unwrap();
        assert_eq!(
            look["minecraft:client_biome"]["components"],
            j!({
                "minecraft:water_appearance": { "surface_color": "#4c6559", "surface_opacity": 1.0 },
                "minecraft:fog_appearance": { "fog_identifier": "minecraft:swampland_fog" },
                "minecraft:grass_appearance": { "color": "#112233" }
            })
        );
        let fog = &fog.unwrap()["minecraft:fog_settings"];
        assert_eq!((&fog["description"]["identifier"], &fog["volumetric"]), (&j!("minecraft:swampland_fog"), &j!({ "density": {} })));
        assert_eq!((&fog["distance"]["air"]["fog_color"], &fog["distance"]["water"]["fog_end"]), (&j!("#445566"), &j!(30.0)));
        assert!(b.over("swampland", Value::Null, None, &|_| None).is_none(), "without Mojang's file nothing is known");
    }

    const FILE: &str = "biomes/moor.old.heath.client_biome.json";
    const FOG: &str = "fogs/moor.old.heath_fog_setting.json";

    #[test]
    fn colours_sky_and_music_of_an_overworld_biome() {
        let (files, sounds) = made(biome(
            Home::Overworld,
            j!({
                "effects": { "water_color": "#4f8fd6", "grass_color": 0xa8b08a, "foliage_color": "#9aa67c", "dry_foliage_color": "#7b5334" },
                "attributes": {
                    "minecraft:visual/sky_color": "#80a0ff", "minecraft:visual/fog_color": "#c0d8ff",
                    "minecraft:audio/background_music": { "default": { "sound": "minecraft:music.overworld.swamp", "min_delay": 12000, "max_delay": 24000 } }
                }
            }),
        ));
        assert_eq!(files.keys().collect::<Vec<_>>(), [FILE, FOG, "sounds/music_definitions.json"]);
        let b = &files[FILE]["minecraft:client_biome"];
        assert_eq!(b["description"]["identifier"], "moor:old/heath");
        let c = &b["components"];
        assert_eq!(c["minecraft:grass_appearance"], j!({ "color": "#a8b08a" }));
        assert_eq!(c["minecraft:foliage_appearance"], j!({ "color": "#9aa67c" }));
        assert_eq!(c["minecraft:dry_foliage_color"], j!({ "color": "#7b5334" }));
        assert_eq!(c["minecraft:sky_color"], j!({ "sky_color": "#80a0ff" }));
        assert_eq!(c["minecraft:water_appearance"], j!({ "surface_color": "#4f8fd6" }));
        assert_eq!(c["minecraft:lighting_identifier"], j!({ "lighting_identifier": "minecraft:default_lighting" }));
        assert_eq!(c["minecraft:biome_music"], j!({ "music_definition": "moor.old.heath" }));
        assert!(c.get("minecraft:precipitation").is_none());
        assert_eq!(
            files["sounds/music_definitions.json"],
            j!({ "moor.old.heath": { "event_name": "music.game.swamp_music", "min_delay": 600, "max_delay": 1200 } })
        );
        // The fog the file names is there, only at the edge of the view, and under water it has
        // the water's colour.
        let fog = &files[FOG]["minecraft:fog_settings"];
        assert_eq!(c["minecraft:fog_appearance"]["fog_identifier"], fog["description"]["identifier"]);
        assert_eq!(fog["distance"]["air"], j!({ "fog_start": 0.92, "fog_end": 1.0, "fog_color": "#c0d8ff", "render_distance_type": "render" }));
        assert_eq!((&fog["distance"]["water"]["fog_color"], &fog["distance"]["water"]["fog_end"]), (&j!("#4f8fd6"), &j!(60.0)));
        assert!(sounds.is_empty());
    }

    #[test]
    fn what_only_bedrock_has_a_word_for() {
        let (files, _) = made(biome(
            Home::Overworld,
            j!({
                "effects": { "water_color": "#4f8fd6", "grass_color": "#a8b08a" },
                "flint:bedrock": {
                    "minecraft:water_appearance": { "surface_opacity": 0.5 },
                    "minecraft:grass_appearance": { "color": { "color_map": "swamp_grass" } },
                    "minecraft:color_grading_identifier": { "color_grading_identifier": "minecraft:default_color_grading" }
                }
            }),
        ));
        let c = &files[FILE]["minecraft:client_biome"]["components"];
        assert_eq!(c["minecraft:water_appearance"], j!({ "surface_color": "#4f8fd6", "surface_opacity": 0.5 }));
        assert_eq!(c["minecraft:grass_appearance"], j!({ "color": { "color_map": "swamp_grass" } }));
        assert_eq!(c["minecraft:color_grading_identifier"]["color_grading_identifier"], "minecraft:default_color_grading");
    }

    /// Vanilla's crimson forest, written for Java, comes out as Mojang wrote it for Bedrock.
    #[test]
    fn a_nether_biome_as_mojang_has_it() {
        let (files, sounds) = made(biome(
            Home::Nether,
            j!({
                "effects": { "water_color": "#905957" },
                "attributes": {
                    "minecraft:visual/fog_color": "#330303",
                    "minecraft:visual/ambient_particles": { "modifier": "append", "argument": [{ "particle": { "type": "minecraft:crimson_spore" }, "probability": 0.025 }] },
                    "minecraft:audio/ambient_sounds": {
                        "loop": "minecraft:ambient.crimson_forest.loop",
                        "mood": { "sound": "minecraft:ambient.crimson_forest.mood", "tick_delay": 6000, "block_search_extent": 8, "offset": 2.0 },
                        "additions": { "sound": "minecraft:ambient.crimson_forest.additions", "tick_chance": 0.0111 }
                    }
                }
            }),
        ));
        let c = &files[FILE]["minecraft:client_biome"]["components"];
        let heard = j!({
            "loop": "ambient.crimson_forest.loop", "mood": "ambient.crimson_forest.mood",
            "addition": { "asset": "ambient.crimson_forest.additions", "chance": 0.0111 },
            "underwater_addition": { "asset": "ambient.underwater.additions", "chance": 0.01 }, "underwater_loop": "ambient.underwater.loop"
        });
        assert_eq!(c["minecraft:ambient_sounds"], heard);
        assert_eq!(c["minecraft:precipitation"], j!({ "red_spores": 0.25 }));
        assert_eq!(c["minecraft:lighting_identifier"]["lighting_identifier"], "minecraft:nether_lighting");
        assert!(c.get("minecraft:biome_music").is_none(), "the dimension's");
        let air = j!({ "fog_start": 10.0, "fog_end": 96.0, "fog_color": "#330303", "render_distance_type": "fixed" });
        let distance = &files[FOG]["minecraft:fog_settings"]["distance"];
        assert_eq!((&distance["air"], &distance["weather"]), (&air, &air));
        assert_eq!((&distance["water"]["fog_color"], &distance["water"]["fog_end"]), (&j!("#905957"), &j!(15.0)));
        assert!(sounds.is_empty());
    }

    #[test]
    fn what_a_biome_leaves_open_stays_bedrocks() {
        let (files, _) = made(biome(
            Home::Overworld,
            j!({ "effects": { "grass_color_modifier": "dark_forest" }, "attributes": { "minecraft:audio/background_music": {} } }),
        ));
        // no fog of its own, and quiet
        assert_eq!(files.keys().collect::<Vec<_>>(), [FILE]);
        let c = &files[FILE]["minecraft:client_biome"]["components"];
        assert_eq!(c["minecraft:grass_appearance"], j!({ "grass_is_shaded": true }));
        assert_eq!(c["minecraft:biome_music"], j!({ "music_definition": "" }));
        for left in ["sky_color", "fog_appearance", "foliage_appearance", "dry_foliage_color"] {
            assert!(c.get(format!("minecraft:{left}")).is_none(), "{left}");
        }
        // Java's average with 0x28340a.
        let (files, _) = made(biome(Home::Overworld, j!({ "effects": { "grass_color_modifier": "dark_forest", "grass_color": "#80b497" } })));
        assert_eq!(files[FILE]["minecraft:client_biome"]["components"]["minecraft:grass_appearance"], j!({ "color": "#547450" }));
    }

    #[test]
    fn a_plugins_own_sound_is_named_and_its_own_file_kept() {
        let hum = |id: &str| biome(Home::Overworld, j!({ "attributes": { "minecraft:audio/ambient_sounds": { "loop": id } } }));
        let own = super::super::sounds::check(
            vec![(
                "moor".into(),
                super::super::CustomSound {
                    name: "wind".into(),
                    files: vec![super::super::sounds::tests::ogg(2)],
                    subtitle: None,
                    range: None,
                    category: super::super::SoundCategory::Ambient,
                    long: true,
                },
            )],
            &mut Vec::new(),
        );
        let mut files = Vec::new();
        let sounds = bedrock_files(&[hum("moor:wind")], &own, &BTreeMap::new(), &mut files);
        assert_eq!(Value::Object(sounds), j!({ "moor.wind": { "sound": "moor.wind", "volume": 1.0, "pitch": 1.0 } }));
        // The plugin has written the biome's file itself, under another name.
        let theirs =
            BTreeMap::from([("biomes/heath.json".to_string(), json(j!({ "minecraft:client_biome": { "description": { "identifier": "moor:old/heath" } } })))]);
        let mut files = Vec::new();
        assert!(bedrock_files(&[hum("moor:wind")], &own, &theirs, &mut files).is_empty());
        assert!(files.is_empty());
    }
}
