//! Superflat worlds as vanilla describes them: `FlatLevelGeneratorSettings` (layers, biome,
//! lakes, features, structure overrides). A new flat world takes them from the
//! `generator_settings` setting (vanilla's generator-settings), parsed the way vanilla's codec
//! does it, errors and half-good settings included; after that they live in the world's
//! world_gen_settings.dat. Every chunk of a flat world starts as the template made here.

use super::chunk::{self, Blocks, Chunk, BLOCK_MIN_BITS};
use super::dim::Dim;
use crate::data::blocks::registry;
use crate::data::generated as ids;
use crate::nbt::{Compound, Tag};
use serde_json::Value;

/// `DimensionType.Y_SIZE`: the most a layer (and all layers together) may be high.
const Y_SIZE: i64 = 4064;

#[derive(Clone, Debug, PartialEq)]
pub struct FlatSettings {
    /// Structure sets that may generate (None: all of them, vanilla's "no overrides").
    /// A tag is kept as "#namespace:path".
    pub structure_overrides: Option<Vec<String>>,
    /// Bottom up: (height, block id such as "minecraft:stone").
    pub layers: Vec<(u32, String)>,
    pub lakes: bool,
    pub features: bool,
    /// Biome id, such as "minecraft:plains".
    pub biome: String,
}

/// What reading generator-settings gave: the settings (None when vanilla falls back to its
/// default flat preset) and the error lines vanilla logs, in its order.
pub struct Parsed {
    pub settings: Option<FlatSettings>,
    pub errors: Vec<String>,
}

impl FlatSettings {
    /// `FlatLevelGeneratorSettings.getDefault`: bedrock, two dirt, grass, plains, with
    /// strongholds and villages.
    pub fn default_preset() -> FlatSettings {
        FlatSettings {
            structure_overrides: Some(vec!["minecraft:strongholds".into(), "minecraft:villages".into()]),
            layers: vec![(1, "minecraft:bedrock".into()), (2, "minecraft:dirt".into()), (1, "minecraft:grass_block".into())],
            lakes: false,
            features: false,
            biome: "minecraft:plains".into(),
        }
    }

    /// `FlatLevelGeneratorSettings.CODEC.parse(...).resultOrPartial(LOGGER::error)` on the
    /// generator-settings object of server.properties.
    pub fn from_json(v: &Value) -> Parsed {
        let mut errors = Vec::new();
        let Some(obj) = v.as_object() else {
            return Parsed { settings: None, errors: vec![format!("Not a JSON object: {}", gson(v))] };
        };
        let field = |k: &str| obj.get(k).filter(|v| !v.is_null());
        // Fields in the codec's order. A record's errors come out last field first (DFU
        // appends each later error in front of the earlier ones).
        let overrides = field("structure_overrides").and_then(structure_overrides);
        let layers: Res<Vec<(u32, String)>> = match field("layers") {
            None => (None, Some(format!("No key layers in MapLike[{}]", gson(v)))),
            Some(Value::Array(items)) => {
                let mut ok = Vec::new();
                let mut errs = Vec::new();
                for item in items {
                    match layer(item) {
                        Ok(l) => ok.push(l),
                        Err(e) => errs.push(e),
                    }
                }
                (Some(ok), join_rev(errs))
            }
            Some(other) => (None, Some(format!("Not a json array: {}", gson(other)))),
        };
        let lakes = flag(field("lakes"));
        let features = flag(field("features"));
        let biome = field("biome").and_then(Value::as_str).and_then(valid_id).filter(|b| registry().biome(b).is_some());
        let error = join_rev([layers.1, lakes.1, features.1].into_iter().flatten().collect());
        let Some(layers) = layers.0 else {
            errors.extend(error);
            return Parsed { settings: None, errors };
        };
        // The constructor runs on the (partial) result.
        let biome = biome.unwrap_or_else(|| {
            errors.push("Unknown biome, defaulting to plains".into());
            "minecraft:plains".into()
        });
        let settings = FlatSettings { structure_overrides: overrides, layers, lakes: lakes.0.unwrap_or(false), features: features.0.unwrap_or(false), biome };
        // validateHeight, flat-mapped onto the result: its error goes after the others.
        let total: i64 = settings.layers.iter().map(|l| l.0 as i64).sum();
        let height_error = (total > Y_SIZE).then(|| format!("Sum of layer heights is > {Y_SIZE}"));
        errors.extend(join([error, height_error].into_iter().flatten().collect()));
        Parsed { settings: Some(settings), errors }
    }

    /// The settings of a flat generator as saved in world_gen_settings.dat. Lenient: an
    /// unknown block drops its layer, an unknown biome becomes plains.
    pub fn from_nbt(c: &Compound) -> FlatSettings {
        let r = registry();
        let mut layers = Vec::new();
        for l in c.list("layers").unwrap_or(&[]) {
            let Some(l) = l.as_compound() else { continue };
            let (Some(h), Some(b)) = (l.int("height"), l.str("block")) else { continue };
            match valid_id(b).filter(|b| r.block(b).is_some()) {
                Some(b) => layers.push((h.clamp(0, Y_SIZE) as u32, b)),
                None => log::warn!("superflat layer of unknown block {b} left out"),
            }
        }
        let biome = c.str("biome").and_then(valid_id).filter(|b| r.biome(b).is_some()).unwrap_or_else(|| "minecraft:plains".into());
        let structure_overrides = match c.get("structure_overrides") {
            Some(Tag::String(s)) => Some(vec![s.clone()]),
            Some(Tag::List(_, l)) => Some(l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect()),
            _ => None,
        };
        let flag = |k: &str| c.get(k).and_then(Tag::as_i64).is_some_and(|v| v != 0);
        FlatSettings { structure_overrides, layers, lakes: flag("lakes"), features: flag("features"), biome }
    }

    /// The flat settings of a world's saved generator settings (world_gen_settings.dat, or
    /// level.dat's WorldGenSettings), if its overworld is superflat.
    pub fn of_world(gen_settings: &Compound) -> Option<FlatSettings> {
        let data = gen_settings.compound("data").unwrap_or(gen_settings);
        let g = data.compound("dimensions")?.compound("minecraft:overworld")?.compound("generator")?;
        (g.str("type")? == "minecraft:flat").then(|| FlatSettings::from_nbt(g.compound("settings").unwrap_or(&Compound::new())))
    }

    /// The settings compound vanilla's codec writes.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        match &self.structure_overrides {
            // A one-element set is written as the bare id, like vanilla's holder set codec.
            Some(v) if v.len() == 1 => c.insert("structure_overrides", Tag::String(v[0].clone())),
            Some(v) => c.insert("structure_overrides", Tag::List(8, v.iter().map(|s| Tag::String(s.clone())).collect())),
            None => {}
        }
        let layers = self
            .layers
            .iter()
            .map(|(h, b)| {
                let mut l = Compound::new();
                l.insert("height", Tag::Int(*h as i32));
                l.insert("block", Tag::String(b.clone()));
                Tag::Compound(l)
            })
            .collect();
        c.insert("layers", Tag::List(10, layers));
        c.insert("lakes", Tag::Byte(self.lakes as i8));
        c.insert("features", Tag::Byte(self.features as i8));
        c.insert("biome", Tag::String(self.biome.clone()));
        let mut t = Tag::Compound(c);
        crate::nbt::java_map_order(&mut t);
        match t {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        }
    }

    /// Every layer block, bottom up (`getLayers`).
    pub fn states(&self) -> Vec<u16> {
        let r = registry();
        let mut out = Vec::new();
        for (h, b) in &self.layers {
            let s = r.block(b).map_or(ids::AIR, |d| d.default);
            out.extend(std::iter::repeat_n(s, *h as usize));
        }
        out
    }

    /// The chunk every chunk of the world starts as (`FlatLevelSource.buildTerrain` and the
    /// fill-layer features of non-blocking layers, which put the same blocks in place).
    pub fn template(&self, d: Dim) -> Chunk {
        let r = registry();
        let biome = r.biome(&self.biome).or_else(|| r.biome("plains")).unwrap_or(0);
        let mut c = Chunk::empty_in(biome, d);
        let states = self.states();
        for sy in d.section_range() {
            let from = (sy - d.first_section()) * 16;
            let rows: Vec<u16> = (0..16).map(|y| states.get(from + y).copied().unwrap_or(ids::AIR)).collect();
            if rows.iter().all(|&s| s == ids::AIR) {
                continue;
            }
            // Palette in order of first appearance, bottom up, as vanilla saves it.
            let mut pal: Vec<u16> = Vec::new();
            let idx: Vec<u16> = rows
                .iter()
                .flat_map(|&s| {
                    let i = pal.iter().position(|&p| p == s).unwrap_or_else(|| {
                        pal.push(s);
                        pal.len() - 1
                    }) as u16;
                    std::iter::repeat_n(i, 256)
                })
                .collect();
            let section = &mut c.sections[sy];
            section.blocks = if pal.len() == 1 { Blocks::Single(pal[0]) } else { Blocks::from_compact(pal, Some(idx), BLOCK_MIN_BITS) };
            section.recount();
        }
        c.extra.insert("status", Tag::String("minecraft:full".into()));
        c.recompute_heightmaps();
        super::light::relight_chunk_standalone(&mut c);
        c
    }

    /// The world's generator (vanilla `FlatLevelSource`) for structures, lakes and features.
    pub fn generator(&self, seed: i64, d: Dim) -> Result<crate::world::worldgen::terrain::Generator, String> {
        let r = registry();
        let layers = self.states();
        let biome = r.biome(&self.biome).or_else(|| r.biome("plains")).unwrap_or(0);
        let spec = crate::world::worldgen::terrain::FlatSpec { layers: &layers, biome, structure_overrides: self.structure_overrides.as_deref(), lakes: self.lakes, features: self.features };
        let mut g = crate::world::worldgen::terrain::Generator::flat(&spec, seed, d.min_y(), d.height())?;
        // Superflat land has no features unless the world's settings ask for the biome's.
        if self.features {
            g.added = crate::world::worldgen::feature::added::of(d);
        }
        Ok(g)
    }

    /// Layers stacked (`getLayers().size()`).
    pub fn layer_count(&self) -> i64 {
        self.layers.iter().map(|l| l.0 as i64).sum()
    }

    /// `MinecraftServer.setInitialSpawn` in a flat world: every column is the same, so the
    /// first one of chunk 0 0 decides (`PlayerSpawnFinder.getLevelRespawnPos`); with no dry
    /// ground to stand on, the middle of chunk 0 0 at `getSpawnHeight`.
    pub fn spawn(&self, template: &Chunk) -> [i32; 3] {
        match super::respawn_pos_in(template, 0, 0) {
            Some((x, y, z)) => [x, y, z],
            None => [8, template.dim.min_y() + self.layer_count().min(template.dim.height() as i64) as i32, 8],
        }
    }
}

/// A codec result: the (partial) value and the error message.
type Res<T> = (Option<T>, Option<String>);

fn join(errs: Vec<String>) -> Option<String> {
    (!errs.is_empty()).then(|| errs.join("; "))
}

fn join_rev(mut errs: Vec<String>) -> Option<String> {
    errs.reverse();
    join(errs)
}

/// `optionalAlwaysPresentFieldOf(Codec.BOOL, k, false)`.
fn flag(v: Option<&Value>) -> Res<bool> {
    match v {
        None => (Some(false), None),
        Some(Value::Bool(b)) => (Some(*b), None),
        Some(other) => (Some(false), Some(format!("Not a boolean: {}", gson(other)))),
    }
}

/// `FlatLayerInfo.CODEC`: a layer, or the error that drops it.
fn layer(v: &Value) -> Result<(u32, String), String> {
    let Some(o) = v.as_object() else {
        return Err(format!("Not a JSON object: {}", gson(v)));
    };
    let field = |k: &str| o.get(k).filter(|v| !v.is_null());
    let height: Result<u32, String> = match field("height") {
        None => Err(format!("No key height in MapLike[{}]", gson(v))),
        Some(Value::Number(n)) => {
            let h = int_value(n);
            if (0..=Y_SIZE).contains(&(h as i64)) { Ok(h as u32) } else { Err(format!("Value {h} outside of range [0:{Y_SIZE}]")) }
        }
        Some(other) => Err(format!("Not a number: {}", gson(other))),
    };
    let block: Result<String, String> = match field("block") {
        None => Err(format!("No key block in MapLike[{}]", gson(v))),
        Some(Value::String(s)) => match id_error(s) {
            Some(e) => Err(format!("Not a valid resource location: {s} {e}")),
            None => {
                let id = valid_id(s).unwrap_or_default();
                if registry().block(&id).is_some() { Ok(id) } else { Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: {id}")) }
            }
        },
        Some(other) => Err(format!("Not a string: {}", gson(other))),
    };
    match (height, block) {
        (Ok(h), Ok(b)) => Ok((h, b)),
        (h, b) => Err(join_rev([h.err(), b.err()].into_iter().flatten().collect()).unwrap_or_default()),
    }
}

/// The lenient `structure_overrides` field: a known structure set, a list of them, or a
/// tag; anything else leaves the field out (no overrides).
fn structure_overrides(v: &Value) -> Option<Vec<String>> {
    let known = |s: &str| -> Option<String> {
        let id = valid_id(s)?;
        let path = id.strip_prefix("minecraft:").unwrap_or(&id);
        crate::data::items::datapack_list("worldgen/structure_set/").any(|p| p.trim_end_matches(".json") == format!("worldgen/structure_set/{path}")).then_some(id)
    };
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => {
                let id = valid_id(tag)?;
                let path = id.strip_prefix("minecraft:").unwrap_or(&id);
                crate::data::items::datapack_list("tags/worldgen/structure_set/")
                    .any(|p| p.trim_end_matches(".json") == format!("tags/worldgen/structure_set/{path}"))
                    .then(|| vec![format!("#{id}")])
            }
            None => Some(vec![known(s)?]),
        },
        Value::Array(items) => items.iter().map(|i| known(i.as_str()?)).collect(),
        _ => None,
    }
}

/// `Identifier`'s parse error for a bad id, None for a good one.
fn id_error(s: &str) -> Option<String> {
    let (ns, path) = match s.split_once(':') {
        Some((n, p)) => (n, p),
        None => ("", s),
    };
    if !ns.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-')) {
        return Some(format!("Non [a-z0-9_.-] character in namespace of location: {s}"));
    }
    if !path.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/')) {
        return Some(format!("Non [a-z0-9/._-] character in path of location: {s}"));
    }
    None
}

/// The full id ("minecraft:" added), None when it is not a valid id.
fn valid_id(s: &str) -> Option<String> {
    crate::command::reader::valid_id(s)
}

/// Java's `Number.intValue` of a JSON number as Gson reads it.
fn int_value(n: &serde_json::Number) -> i32 {
    if let Some(i) = n.as_i64() {
        i as i32
    } else if let Some(u) = n.as_u64() {
        u as i32
    } else {
        let f = n.as_f64().unwrap_or(0.0).trunc();
        if f.abs() < 9.2e18 { (f as i64) as i32 } else { 0 }
    }
}

fn gson(v: &Value) -> String {
    crate::management::gson(v)
}

/// The template's layer states as `FlatLevelSource.getBaseColumn` sees them once the
/// generation settings are made: layers that do not block motion count as air.
pub fn base_column(template: &Chunk) -> Vec<u16> {
    (template.dim.min_y()..template.dim.max_y()).map(|y| template.at(0, y, 0)).map(|s| if chunk::motion_blocking(s) { s } else { ids::AIR }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Parsed {
        FlatSettings::from_json(&serde_json::from_str(s).unwrap())
    }

    #[test]
    fn errors_come_out_like_vanilla() {
        // Each expectation is what a vanilla 26.4.1 server logged for that generator-settings.
        let p = parse("{}");
        assert!(p.settings.is_none());
        assert_eq!(p.errors, ["No key layers in MapLike[{}]"]);
        let p = parse(r#"{"layers":[{"block":"minecraft:nope","height":1}],"lakes":"x","features":"y","biome":"minecraft:plains"}"#);
        assert_eq!(p.errors, [r#"Not a boolean: "y"; Not a boolean: "x"; Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: minecraft:nope"#]);
        assert_eq!(p.settings.unwrap().layers, []);
        let p = parse(r#"{"layers":[{"block":"minecraft:nope","height":9999}],"biome":"minecraft:plains"}"#);
        assert_eq!(p.errors, ["Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: minecraft:nope; Value 9999 outside of range [0:4064]"]);
        let p = parse(r#"{"layers":[{"height":1},{"block":"minecraft:stone"},{"block":"minecraft:dirt","height":1}],"biome":"minecraft:plains","features":1}"#);
        assert_eq!(p.errors, [r#"Not a boolean: 1; No key height in MapLike[{"block":"minecraft:stone"}]; No key block in MapLike[{"height":1}]"#]);
        assert_eq!(p.settings.unwrap().layers, [(1, "minecraft:dirt".to_string())]);
        let p = parse(r#"{"lakes":"x"}"#);
        assert!(p.settings.is_none());
        assert_eq!(p.errors, [r#"Not a boolean: "x"; No key layers in MapLike[{"lakes":"x"}]"#]);
        let p = parse(r#"{"layers":[{"block":"minecraft:stone","height":4064},{"block":"minecraft:dirt","height":1},{"block":"minecraft:nope","height":1}]}"#);
        assert_eq!(
            p.errors,
            ["Unknown biome, defaulting to plains", "Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: minecraft:nope; Sum of layer heights is > 4064"]
        );
        assert_eq!(p.settings.unwrap().layer_count(), 4065);
        let p = parse(r#"{"layers":[{"block":5,"height":"a"},7],"biome":3}"#);
        assert_eq!(p.errors, ["Unknown biome, defaulting to plains", r#"Not a JSON object: 7; Not a string: 5; Not a number: "a""#]);
        let p = parse(r#"{"layers":{"a":1}}"#);
        assert!(p.settings.is_none());
        assert_eq!(p.errors, [r#"Not a json array: {"a":1}"#]);
        let p = parse(r#"{"layers":[{"block":"minecraft:oak_stairs[facing=east]","height":1}],"biome":"minecraft:plains"}"#);
        assert_eq!(
            p.errors,
            ["Not a valid resource location: minecraft:oak_stairs[facing=east] Non [a-z0-9/._-] character in path of location: minecraft:oak_stairs[facing=east]"]
        );
        let p = parse(r#"{"layers":[{"block":"stone","height":2}],"biome":"nope:x"}"#);
        assert_eq!(p.errors, ["Unknown biome, defaulting to plains"]);
        assert_eq!(p.settings.unwrap().layers, [(2, "minecraft:stone".to_string())]);
    }

    #[test]
    fn settings_are_saved_like_vanilla() {
        let p = parse(r#"{"layers":[{"block":"minecraft:stone","height":1}],"biome":"minecraft:plains","structure_overrides":["minecraft:villages"],"lakes":true,"features":true}"#);
        assert!(p.errors.is_empty());
        let c = p.settings.unwrap().to_nbt();
        assert_eq!(c.str("structure_overrides"), Some("minecraft:villages"));
        assert_eq!(c.get("lakes").and_then(Tag::as_i64), Some(1));
        // Unknown sets or tags leave the overrides out without a word.
        for s in [r##""#minecraft:nope""##, r#"["minecraft:nope"]"#, "5"] {
            let p = parse(&format!(r#"{{"layers":[],"biome":"minecraft:plains","structure_overrides":{s}}}"#));
            assert!(p.errors.is_empty(), "{s}");
            assert_eq!(p.settings.as_ref().unwrap().structure_overrides, None, "{s}");
        }
        let p = parse(r#"{"layers":[],"biome":"minecraft:plains","structure_overrides":["minecraft:villages","minecraft:strongholds"]}"#);
        let s = p.settings.unwrap();
        assert!(matches!(s.to_nbt().get("structure_overrides"), Some(Tag::List(_, l)) if l.len() == 2));
        assert_eq!(FlatSettings::from_nbt(&s.to_nbt()), s);
        let d = FlatSettings::default_preset();
        assert_eq!(FlatSettings::from_nbt(&d.to_nbt()), d);
    }

    #[test]
    fn templates_and_spawns_match_vanilla() {
        // The default preset is the template Flint always had.
        let d = FlatSettings::default_preset();
        let t = d.template(Dim::Overworld);
        let old = chunk::flat_template();
        for y in 0..16 {
            assert_eq!(t.get(0, y, 0), old.get(0, y, 0));
        }
        assert_eq!(t.sections[0].blocks.compact(), old.sections[0].blocks.compact());
        assert_eq!(d.spawn(&t), [0, -60, 0]);
        // Spawn points a vanilla server picked for these settings.
        let spawn = |s: &str| {
            let f = parse(s).settings.unwrap();
            f.spawn(&f.template(Dim::Overworld))
        };
        assert_eq!(spawn(r#"{"layers":[{"block":"minecraft:stone","height":3},{"block":"minecraft:sand","height":2},{"block":"minecraft:torch","height":1}],"biome":"minecraft:desert"}"#), [0, -59, 0]);
        assert_eq!(spawn(r#"{"layers":[],"biome":"minecraft:the_void"}"#), [8, -64, 8]);
        assert_eq!(
            spawn(r#"{"layers":[{"block":"minecraft:oak_stairs","height":1},{"block":"minecraft:chest","height":1},{"block":"minecraft:snow","height":1}],"biome":"minecraft:plains","structure_overrides":[]}"#),
            [8, -61, 8]
        );
        assert_eq!(spawn(r#"{"layers":[{"block":"minecraft:stone","height":4000},{"block":"minecraft:dirt","height":100}],"biome":"minecraft:plains"}"#), [0, 320, 0]);
        let t = parse(r#"{"layers":[{"block":"minecraft:stone","height":3},{"block":"minecraft:sand","height":2},{"block":"minecraft:torch","height":1}],"biome":"minecraft:desert"}"#)
            .settings
            .unwrap()
            .template(Dim::Overworld);
        assert_eq!(t.sections[0].blocks.compact().0.len(), 4);
        assert_eq!(registry().biomes[t.biome(0, 36, 0) as usize].0, "desert");
        let col = base_column(&t);
        assert_eq!(col[5], ids::AIR, "a torch layer is air to structures");
        assert_eq!(col[4], registry().block("sand").unwrap().default);
    }
}
