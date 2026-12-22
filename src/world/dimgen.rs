//! What fills each dimension with terrain (vanilla `LevelStem`): the entry in the world's
//! saved settings, or a data pack's `dimension/<id>.json`, which always wins
//! (`WorldDimensions.bake`); and what a new world gets from its level type, a world preset
//! (`worldgen/world_preset`), vanilla's or a data pack's.

use super::dim::Dim;
use super::flat::FlatSettings;
use super::worldgen::biome::{self, Source};
use super::worldgen::terrain::Generator;
use crate::data::items::datapack_json;
use crate::data::start_files::{self, full};
use crate::nbt::{Compound, Tag};
use serde_json::{Value, json};

/// A dimension's `ChunkGenerator`.
pub enum Terrain {
    Noise(Noise),
    Flat(FlatSettings),
    /// `DebugLevelSource`: every block state side by side.
    Debug,
}

/// `NoiseBasedChunkGenerator`: noise settings (an id, or the settings themselves) and biomes.
#[derive(Clone)]
pub struct Noise {
    pub settings: Value,
    pub source: Source,
}

impl Noise {
    /// The noise settings' id without `minecraft:`, for the log.
    pub fn name(&self) -> &str {
        self.settings.as_str().map_or("(settings of its own)", |s| s.strip_prefix("minecraft:").unwrap_or(s))
    }

    pub fn generator(&self, seed: i64, d: Dim) -> Result<Generator, String> {
        let mut g = Generator::with_settings(&self.settings, self.source.clone(), seed, d.min_y(), d.height())?;
        g.added = super::worldgen::feature::added::of(d);
        Ok(g)
    }
}

/// The saved settings as JSON, the form the generation loaders read. A byte is a boolean:
/// nothing in a dimension's settings is a number that small.
fn to_json(t: &Tag) -> Value {
    match t {
        Tag::String(s) => Value::from(s.as_str()),
        Tag::Byte(b) => Value::from(*b != 0),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Value::from(*v),
        Tag::Double(v) => Value::from(*v),
        Tag::List(_, l) => l
            .iter()
            .map(|t| match t {
                // An entry of a list of mixed types is saved in a compound of its own.
                Tag::Compound(c) if c.0.len() == 1 && c.get("").is_some() => to_json(c.get("").unwrap()),
                t => to_json(t),
            })
            .collect(),
        Tag::Compound(c) => Value::Object(c.0.iter().map(|(k, v)| (k.to_string(), to_json(v))).collect()),
        Tag::IntArray(a) => a.iter().copied().map(Value::from).collect(),
        Tag::LongArray(a) => a.iter().copied().map(Value::from).collect(),
        _ => Value::Null,
    }
}

/// A dimension's entry (its type and generator): a data pack's, else the saved one.
fn stem(gen_settings: Option<&Compound>, d: Dim) -> Option<(Value, bool)> {
    let id = d.key().trim_start_matches("minecraft:");
    if let Some(Some(v)) = start_files::get(&format!("dimension/{id}")) {
        return Some(((**v).clone(), true));
    }
    let g = gen_settings?;
    let data = g.compound("data").unwrap_or(g);
    Some((to_json(data.compound("dimensions")?.get(d.key())?), false))
}

/// What makes a dimension's chunks. None: the world's settings do not name the dimension
/// (or there are none: a superflat world of a Flint before those were saved).
pub fn terrain(gen_settings: Option<&Compound>, d: Dim) -> Result<Option<Terrain>, String> {
    match stem(gen_settings, d) {
        Some((v, pack)) => parse_stem(&v, Some(d)).map(Some).map_err(|e| format!("{} ({}): {e}", d.key(), if pack { "from a data pack" } else { "from the world's settings" })),
        None => Ok(None),
    }
}

/// The ids of the dimensions' types, without `minecraft:`.
pub fn type_ids(gen_settings: Option<&Compound>) -> [String; 3] {
    Dim::ALL.map(|d| {
        let id = stem(gen_settings, d).and_then(|(v, _)| v.get("type")?.as_str().map(str::to_string)).unwrap_or_else(|| d.key().into());
        id.strip_prefix("minecraft:").unwrap_or(&id).to_string()
    })
}

/// The world's seed (0 when nothing is saved).
pub fn seed(gen_settings: Option<&Compound>) -> i64 {
    gen_settings.and_then(|g| g.compound("data").unwrap_or(g).int("seed")).unwrap_or(0)
}

/// `LevelStem.CODEC`. `d`: the dimension it is for, whose fixed properties its dimension
/// type has to have.
pub fn parse_stem(v: &Value, d: Option<Dim>) -> Result<Terrain, String> {
    check_type(v.get("type").ok_or("no dimension type")?, d)?;
    let g = v.get("generator").ok_or("no generator")?;
    let ty = g.get("type").and_then(|t| t.as_str()).ok_or("generator without a type")?;
    match ty.strip_prefix("minecraft:").unwrap_or(ty) {
        "noise" => {
            let settings = g.get("settings").ok_or("noise generator without settings")?;
            if let Some(id) = settings.as_str() {
                if datapack_json(&format!("worldgen/noise_settings/{}", id.strip_prefix("minecraft:").unwrap_or(id))).is_none() {
                    return Err(format!("unknown noise settings {id}"));
                }
            }
            Ok(Terrain::Noise(Noise { settings: settings.clone(), source: Source::parse(g.get("biome_source").ok_or("noise generator without a biome source")?)? }))
        }
        "flat" => {
            let parsed = FlatSettings::from_json(g.get("settings").ok_or("flat generator without settings")?);
            match (parsed.settings, parsed.errors.is_empty()) {
                (Some(s), true) => Ok(Terrain::Flat(s)),
                (_, _) => Err(parsed.errors.join("; ")),
            }
        }
        "debug" => Ok(Terrain::Debug),
        t => Err(format!("unknown generator type {t}")),
    }
}

/// A dimension type's properties Flint has built in for the dimension (`Dim`).
const FIXED: [&str; 4] = ["min_y", "height", "has_skylight", "has_ender_dragon_fight"];

/// The dimension type of a dimension has to agree with vanilla's in what Flint cannot
/// change yet (its height, sky light and dragon fight).
fn check_type(ty: &Value, d: Option<Dim>) -> Result<(), String> {
    let json = match ty {
        Value::String(id) => datapack_json(&format!("dimension_type/{}", id.strip_prefix("minecraft:").unwrap_or(id))).ok_or_else(|| format!("unknown dimension type {id}"))?,
        // Vanilla reads one written out here, and then cannot tell clients of it.
        Value::Object(_) if d.is_some() => return Err("a dimension type has to be named, not written out".into()),
        Value::Object(_) => ty.clone(),
        _ => return Err("bad dimension type".into()),
    };
    let Some(d) = d else { return Ok(()) };
    fixed_like(&json, d)
}

/// Whether a dimension type has what is built in for a dimension.
fn fixed_like(json: &Value, d: Dim) -> Result<(), String> {
    let vanilla = crate::vanilla::datapack().get(&format!("dimension_type/{}", d.key().trim_start_matches("minecraft:")));
    let vanilla: Value = vanilla.and_then(|b| serde_json::from_slice(&b).ok()).ok_or("no vanilla dimension type")?;
    for k in FIXED {
        let (a, b) = (json.get(k), vanilla.get(k));
        let same = match (a, b) {
            (Some(a), Some(b)) => a == b || a.as_f64().is_some() && a.as_f64() == b.as_f64(),
            (None, None) => true,
            _ => false,
        };
        if !same {
            let show = |v: Option<&Value>| v.map_or("nothing".to_string(), |v| v.to_string());
            return Err(format!("its dimension type has {k} {}, and Flint can only make {} with {}", show(a), d.key(), show(b)));
        }
    }
    Ok(())
}

/// Check a data pack's file for one of the dimension types the three dimensions use.
pub fn check_dimension_type(id: &str, v: &Value) -> Result<(), String> {
    match Dim::from_key(id) {
        Some(d) => fixed_like(v, d),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------- new worlds

/// The preset vanilla makes of the `level-type` setting: its id without `minecraft:`.
/// One there is none of gives the normal world, with a warning.
pub fn preset_id(level_type: &str) -> String {
    let t = level_type.trim().to_lowercase();
    let id = t.strip_prefix("minecraft:").unwrap_or(&t);
    if datapack_json(&format!("worldgen/world_preset/{id}")).is_some() {
        return id.to_string();
    }
    log::warn!("Failed to parse level-type {level_type}, defaulting to minecraft:normal");
    "normal".into()
}

/// The `dimensions` a new world of a preset is made with (`WorldDimensionData.create`), as
/// they are saved: the preset's own, a superflat one's overworld by `generator_settings`.
pub fn new_dimensions(preset: &str, generator_settings: Option<&Value>) -> Result<Compound, String> {
    let j = datapack_json(&format!("worldgen/world_preset/{preset}")).ok_or_else(|| format!("no world preset {}", full(preset)))?;
    let mut dims = j.get("dimensions").cloned().ok_or("a world preset without dimensions")?;
    if dims.get("minecraft:overworld").is_none() {
        // The codec takes ids without a namespace too.
        let o = dims.as_object_mut().and_then(|o| o.remove("overworld")).ok_or_else(|| format!("world preset {}: Missing overworld dimension", full(preset)))?;
        dims["minecraft:overworld"] = o;
    }
    let mut out = match super::worldgen::structure::template::json_to_nbt(&dims) {
        Tag::Compound(c) => c,
        _ => return Err("bad world preset".into()),
    };
    if preset == "flat" {
        let empty = json!({});
        let parsed = FlatSettings::from_json(generator_settings.unwrap_or(&empty));
        // Without settings of its own a superflat world takes the default without a word.
        if generator_settings.is_some() {
            for e in &parsed.errors {
                log::error!("{e}");
            }
        }
        if let (Some(f), Some(Tag::Compound(ow))) = (parsed.settings, out.get_mut("minecraft:overworld")) {
            let mut g = Compound::new();
            g.insert("settings", Tag::Compound(f.to_nbt()));
            g.insert("type", Tag::String("minecraft:flat".into()));
            ow.insert("generator", Tag::Compound(g));
        }
    }
    Ok(out)
}

/// Check a data pack's world preset (for `check_packs`).
pub fn check_preset(v: &Value) -> Result<(), String> {
    let dims = v.get("dimensions").and_then(|d| d.as_object()).ok_or("No key dimensions")?;
    if !dims.keys().any(|k| full(k) == "minecraft:overworld") {
        return Err("Missing overworld dimension".into());
    }
    for (k, stem) in dims {
        parse_stem(stem, None).map_err(|e| format!("{k}: {e}"))?;
    }
    Ok(())
}

/// Check a data pack's biome parameter list.
pub fn check_parameter_list(v: &Value) -> Result<(), String> {
    let p = v.get("preset").and_then(|p| p.as_str()).ok_or("No key preset")?;
    biome::preset(p).map(|_| ()).ok_or_else(|| format!("Unknown preset: {}", full(p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every vanilla world preset reads, and gives the overworld it should.
    #[test]
    fn vanilla_presets() {
        for (id, want) in [
            ("normal", "overworld"),
            ("amplified", "amplified"),
            ("large_biomes", "large_biomes"),
            ("single_biome_surface", "overworld"),
            ("flat", "flat"),
            ("flat_all_dimensions", "flat"),
            ("debug_all_block_states", "debug"),
        ] {
            assert_eq!(preset_id(&format!("minecraft:{id}")), id);
            let dims = new_dimensions(id, None).unwrap();
            let mut ws = Compound::new();
            ws.insert("dimensions", Tag::Compound(dims));
            ws.insert("seed", Tag::Long(5));
            assert_eq!(seed(Some(&ws)), 5);
            for d in Dim::ALL {
                let got = match terrain(Some(&ws), d).unwrap().unwrap() {
                    Terrain::Noise(n) => n.name().to_string(),
                    Terrain::Flat(_) => "flat".into(),
                    Terrain::Debug => "debug".into(),
                };
                let want = match d {
                    Dim::Overworld => want,
                    _ if id == "flat_all_dimensions" => "flat",
                    Dim::Nether => "nether",
                    Dim::End => "end",
                };
                assert_eq!(got, want, "{id} {}", d.key());
            }
        }
        assert_eq!(preset_id("FLAT"), "flat");
        assert_eq!(preset_id("no such thing"), "normal");
        assert_eq!(preset_id("largebiomes"), "normal", "vanilla's old names stopped working");
    }

    #[test]
    fn biome_sources() {
        let r = crate::data::blocks::registry();
        let b = |n: &str| r.biome(n).unwrap();
        let s = Source::parse(&json!({"type": "minecraft:checkerboard", "biomes": ["plains", "minecraft:desert"], "scale": 0})).unwrap();
        assert_eq!(s.possible_biomes(), [b("plains"), b("desert")]);
        let Source::Checkerboard { biomes, shift } = &s else { panic!() };
        assert_eq!((biomes.len(), *shift), (2, 2));
        let s = Source::parse(&json!({"type": "fixed", "biome": "minecraft:desert"})).unwrap();
        assert_eq!(s.possible_biomes(), [b("desert")]);
        let at = |t: f64, off: f64| json!({"temperature": t, "humidity": [-1.0, 1.0], "continentalness": {"min": -1, "max": 1}, "erosion": 0, "depth": 0, "weirdness": 0, "offset": off});
        let list = json!({"type": "minecraft:multi_noise", "biomes": [{"biome": "plains", "parameters": at(-0.5, 0.0)}, {"biome": "desert", "parameters": at(0.5, 0.0)}]});
        let Source::MultiNoise(tree) = Source::parse(&list).unwrap() else { panic!() };
        assert_eq!(tree.find([-4000, 0, 0, 0, 0, 0]), b("plains"));
        assert_eq!(tree.find([4000, 0, 0, 0, 0, 0]), b("desert"));
        let err = |v: Value| Source::parse(&v).err().unwrap();
        assert!(err(json!({"type": "minecraft:multi_noise", "biomes": [{"biome": "plains", "parameters": at(0.0, 0.0)}, {"biome": "desert", "parameters": at(0.0, 0.0)}]})).contains("Entries 0 and 1 overlap"));
        assert!(err(json!({"type": "minecraft:multi_noise", "biomes": []})).contains("List must have contents"));
        assert!(err(json!({"type": "fixed", "biome": "minecraft:nope"})).contains("nope"));
        assert!(err(json!({"type": "minecraft:multi_noise", "preset": "minecraft:nope"})).contains("nope"));
    }

    /// A dimension type that needs what Flint has fixed is refused with the reason.
    #[test]
    fn heights_are_fixed() {
        let mut t: Value = datapack_json("dimension_type/overworld").unwrap();
        assert_eq!(check_dimension_type("overworld", &t), Ok(()));
        t["height"] = json!(512);
        assert!(check_dimension_type("overworld", &t).unwrap_err().contains("height 512"));
        assert_eq!(check_dimension_type("a:b", &t), Ok(()));
    }
}
