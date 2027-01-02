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

/// Where the generator of a plugin's world names the only structure sets it has.
pub const SETS: &str = "flint:structure_sets";

/// A dimension's `ChunkGenerator`.
pub enum Terrain {
    Noise(Noise),
    Flat(FlatSettings),
    /// `DebugLevelSource`: every block state side by side.
    Debug,
    /// A plugin makes it.
    Own(super::worldgen::own::Plan),
}

/// `NoiseBasedChunkGenerator`: noise settings (an id, or the settings themselves) and biomes.
#[derive(Clone)]
pub struct Noise {
    pub settings: Value,
    pub source: Source,
    /// Of all structure sets, only these (`flint:structure_sets`: a world of a plugin's).
    pub sets: Option<Vec<String>>,
}

impl Noise {
    /// The noise settings' id without `minecraft:`, for the log.
    pub fn name(&self) -> &str {
        self.settings.as_str().map_or("(settings of its own)", |s| s.strip_prefix("minecraft:").unwrap_or(s))
    }

    pub fn generator(&self, seed: i64, d: Dim) -> Result<Generator, String> {
        let source = self.source.clone().shared(d.key(), seed);
        let mut g = Generator::with_settings(&self.settings, source, seed, d.min_y(), d.height())?;
        g.added = super::worldgen::feature::added::of(d);
        if let Some(sets) = &self.sets {
            g.only_structures(sets);
        }
        Ok(g)
    }
}

/// The saved settings as JSON, the form the generation loaders read. A byte is a boolean:
/// nothing in a dimension's settings is a number that small.
pub(crate) fn to_json(t: &Tag) -> Value {
    match t {
        Tag::String(s) => Value::from(s.as_str()),
        Tag::Byte(b) => Value::from(*b != 0),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Value::from(*v),
        Tag::Double(v) => Value::from(*v),
        Tag::List(_, l) => l.iter().map(to_json).collect(),
        Tag::Compound(c) => Value::Object(c.0.iter().map(|(k, v)| (k.to_string(), to_json(v))).collect()),
        Tag::IntArray(a) => a.iter().copied().map(Value::from).collect(),
        Tag::LongArray(a) => a.iter().copied().map(Value::from).collect(),
        _ => Value::Null,
    }
}

/// A dimension's entry (its type and generator): a data pack's, else the saved one.
pub(super) fn stem(gen_settings: Option<&Compound>, key: &str) -> Option<(Value, bool)> {
    let id = key.strip_prefix("minecraft:").unwrap_or(key);
    if let Some(Some(v)) = start_files::get(&format!("dimension/{id}")) {
        return Some((v, true));
    }
    let g = gen_settings?;
    let data = g.compound("data").unwrap_or(g);
    let mut v = to_json(data.compound("dimensions")?.get(key)?);
    let patches = start_files::patches(&format!("dimension/{id}"));
    if !patches.is_empty() && takes_patches(&v) {
        patches.iter().for_each(|p| crate::game::plugin_packs::merge(&mut v, p));
        return Some((v, true));
    }
    Some((v, false))
}

/// Whether plugins may change a saved dimension: one of noise with its biomes laid out by
/// climate, or the End's. Superflat and debug worlds stay what they are, and so does a world
/// made to have a single biome.
fn takes_patches(stem: &Value) -> bool {
    let is = |p: &str, of: &[&str]| stem.pointer(p).and_then(Value::as_str).is_some_and(|t| of.contains(&t.strip_prefix("minecraft:").unwrap_or(t)));
    is("/generator/type", &["noise"]) && !is("/generator/biome_source/type", &["fixed", "checkerboard"])
}

/// What makes a dimension's chunks. None: the world's settings do not name the dimension
/// (or there are none: a superflat world of a Flint before those were saved).
pub fn terrain(gen_settings: Option<&Compound>, d: Dim) -> Result<Option<Terrain>, String> {
    match stem(gen_settings, d.key()) {
        Some((v, pack)) => parse_stem(&v).map(Some).map_err(|e| format!("{} ({}): {e}", d.key(), if pack { "from a data pack or plugin" } else { "from the world's settings" })),
        None => Ok(None),
    }
}

/// A dimension the world is made of.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Listed {
    /// With its namespace.
    pub key: String,
    /// The dimension type's id, without `minecraft:`.
    pub type_id: String,
    #[serde(with = "crate::link::wire::json")]
    pub ty: Value,
    /// False for one of vanilla's three the world was made without.
    pub there: bool,
    /// For one a plugin made: which of all it made (`Made::number`); else 0.
    pub made: u64,
}

/// The world's dimensions (`WorldDimensions.bake`): those of its saved settings and those of
/// data packs, vanilla's three first. (Vanilla keeps the others in no order at all; here they
/// go by id.)
pub fn list(gen_settings: Option<&Compound>) -> Result<Vec<Listed>, String> {
    let vanilla = [Dim::Overworld, Dim::Nether, Dim::End].map(Dim::key);
    let saved = gen_settings.and_then(|g| g.compound("data").unwrap_or(g).compound("dimensions"));
    let mut others: Vec<String> = saved.iter().flat_map(|c| c.0.iter().map(|(k, _)| full(k))).chain(start_files::ids("dimension").map(full)).collect();
    others.retain(|k| !vanilla.contains(&k.as_str()));
    others.sort();
    others.dedup();
    vanilla
        .iter()
        .map(|k| k.to_string())
        .chain(others)
        .map(|key| {
            let stem = stem(gen_settings, &key);
            // Worlds of a Flint before the settings were saved have vanilla's three.
            let there = stem.is_some() || saved.is_none();
            let id = match stem.as_ref().map(|(v, _)| v.get("type")) {
                Some(Some(Value::String(id))) => id.clone(),
                // Vanilla reads one written out here, and then cannot tell clients of it.
                Some(Some(Value::Object(_))) => return Err(format!("{key}: a dimension type has to be named, not written out")),
                Some(_) => return Err(format!("{key}: no dimension type")),
                None => key.clone(),
            };
            let type_id = id.strip_prefix("minecraft:").unwrap_or(&id).to_string();
            let ty = datapack_json(&format!("dimension_type/{type_id}")).ok_or_else(|| format!("{key}: unknown dimension type {id}"))?;
            Ok(Listed { key, type_id, ty, there, made: 0 })
        })
        .collect()
}

/// The world's seed (0 when nothing is saved).
pub fn seed(gen_settings: Option<&Compound>) -> i64 {
    gen_settings.and_then(|g| g.compound("data").unwrap_or(g).long("seed")).unwrap_or(0)
}

/// `LevelStem.CODEC`.
pub fn parse_stem(v: &Value) -> Result<Terrain, String> {
    match v.get("type").ok_or("no dimension type")? {
        Value::String(id) if datapack_json(&format!("dimension_type/{}", id.strip_prefix("minecraft:").unwrap_or(id))).is_none() => return Err(format!("unknown dimension type {id}")),
        Value::String(_) | Value::Object(_) => {}
        _ => return Err("bad dimension type".into()),
    }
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
            let source = Source::parse(g.get("biome_source").ok_or("noise generator without a biome source")?)?;
            let sets = g.get(SETS).and_then(Value::as_array).map(|l| l.iter().filter_map(|s| s.as_str().map(String::from)).collect());
            Ok(Terrain::Noise(Noise { settings: settings.clone(), source, sets }))
        }
        "flat" => {
            let parsed = FlatSettings::from_json(g.get("settings").ok_or("flat generator without settings")?);
            let wrong: Vec<&str> = parsed.errors.iter().map(String::as_str).filter(|e| *e != super::flat::PLAINS).collect();
            match (parsed.settings, wrong.is_empty()) {
                (Some(s), true) => Ok(Terrain::Flat(s)),
                (_, _) => Err(wrong.join("; ")),
            }
        }
        "debug" => Ok(Terrain::Debug),
        "flint:plugin" => super::worldgen::own::Plan::parse(g).map(Terrain::Own),
        t => Err(format!("unknown generator type {t}")),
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
        // Without settings of its own a superflat world takes the default without a word. ("{}" is
        // what flint.toml says for that. Vanilla complains of it.)
        if generator_settings.is_some_and(|g| *g != empty) {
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
        parse_stem(stem).map_err(|e| format!("{k}: {e}"))?;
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
    /// A flat dimension of a data pack without a biome has plains.
    #[test]
    fn a_flat_dimension_needs_no_biome() {
        let stem = |settings: Value| parse_stem(&json!({"type": "minecraft:overworld", "generator": {"type": "minecraft:flat", "settings": settings}}));
        let flat = |t: Terrain| matches!(t, Terrain::Flat(f) if f.biome == "minecraft:plains" && f.layers.is_empty());
        assert!(stem(json!({"layers": [], "structure_overrides": []})).is_ok_and(flat));
        assert!(stem(json!({"layers": [], "biome": "nobody:knows"})).is_ok_and(flat));
        assert_eq!(stem(json!({"layers": 5})).err().as_deref(), Some("Not a json array: 5"));
    }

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
            for d in [Dim::Overworld, Dim::Nether, Dim::End] {
                let got = match terrain(Some(&ws), d).unwrap().unwrap() {
                    Terrain::Noise(n) => n.name().to_string(),
                    Terrain::Flat(_) => "flat".into(),
                    Terrain::Debug => "debug".into(),
                    Terrain::Own(_) => "own".into(),
                };
                let want = match d {
                    Dim::Overworld => want,
                    _ if id == "flat_all_dimensions" => "flat",
                    Dim::Nether => "nether",
                    _ => "end",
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

    #[test]
    fn dimension_types() {
        let mut t: Value = datapack_json("dimension_type/overworld").unwrap();
        assert_eq!(super::super::dim::build_range(&t), Ok((-64, 384)));
        t["height"] = json!(512);
        assert_eq!(super::super::dim::build_range(&t), Ok((-64, 512)));
    }

    /// The dimensions of a world: vanilla's three first, then the others by id, and without
    /// those a world preset leaves out.
    #[test]
    fn dimensions_in_order() {
        let list = |dims: &[&str]| {
            let mut all = new_dimensions("normal", None).unwrap();
            let nether = all.get("minecraft:the_nether").unwrap().clone();
            all.0.retain(|(k, _)| dims.contains(&&**k));
            for k in dims.iter().filter(|k| !k.starts_with("minecraft:")) {
                all.insert(*k, nether.clone());
            }
            let mut ws = Compound::new();
            ws.insert("dimensions", Tag::Compound(all));
            super::list(Some(&ws)).unwrap().into_iter().map(|l| (l.key, l.type_id, l.there)).collect::<Vec<_>>()
        };
        let o = |k: &str, t: &str, there: bool| (k.to_string(), t.to_string(), there);
        assert_eq!(
            list(&["z:a", "a:b/c", "minecraft:the_end", "minecraft:overworld", "minecraft:the_nether"]),
            [o("minecraft:overworld", "overworld", true), o("minecraft:the_nether", "the_nether", true), o("minecraft:the_end", "the_end", true), o("a:b/c", "the_nether", true), o("z:a", "the_nether", true)]
        );
        assert_eq!(list(&["minecraft:overworld"]), [o("minecraft:overworld", "overworld", true), o("minecraft:the_nether", "the_nether", false), o("minecraft:the_end", "the_end", false)]);
        assert!(super::list(None).unwrap().iter().all(|l| l.there));
    }
}
