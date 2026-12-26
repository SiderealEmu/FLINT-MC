//! The data pack files plugins bring (`content.world-files` in the plugin API). Each
//! plugin's are a data pack of their own, `plugin/<id>`, right above the vanilla one, so
//! whatever reads data packs reads them too: world generation and dimensions at the start,
//! loot tables, tags, recipes and functions with every `/reload`.
//!
//! They are settled once, before anything reads the packs. Besides whole files a plugin can
//! give merge patches for the files read at the start (`start_files::REGISTRIES`): several
//! plugins then change different parts of the same one.

use crate::memory::Cold;
use crate::plugin::{WorldFile, WorldFileMode};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// What the ids of plugins' packs begin with.
pub const PREFIX: &str = "plugin/";

/// One plugin's files.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginPack {
    /// The pack's id, `plugin/<plugin id>`.
    pub id: String,
    pub name: String,
    /// Whole files, by path below `data/`.
    pub files: BTreeMap<String, Cold>,
    /// Merge patches, in the plugin's order.
    pub merges: Vec<(String, Vec<u8>)>,
    /// What it takes away of the packs below it, as a `pack.mcmeta` says it (only for a data pack that is a plugin).
    pub filter: Option<Value>,
}

impl PluginPack {
    pub fn new(plugin: &str, name: &str, files: Vec<WorldFile>) -> Self {
        let mut p = PluginPack { id: format!("{PREFIX}{plugin}"), name: name.to_string(), files: BTreeMap::new(), merges: Vec::new(), filter: None };
        for f in files {
            match f.mode {
                WorldFileMode::Replace => {
                    p.files.insert(f.path, f.contents.into());
                }
                WorldFileMode::Merge => p.merges.push((f.path, f.contents)),
            }
        }
        p
    }

    /// A file Flint makes for the plugin. A tag's adds to the one the plugin brings itself.
    pub fn add(&mut self, path: String, json: Value) {
        let whole = match self.files.get(&path).and_then(|have| serde_json::from_slice::<Value>(&have.read().ok()?).ok()) {
            Some(Value::Object(mut have)) if path.split('/').nth(1) == Some("tags") => {
                if let (Some(Value::Array(old)), Some(new)) = (have.get_mut("values"), json["values"].as_array()) {
                    old.extend(new.iter().cloned());
                }
                Value::Object(have)
            }
            _ => json,
        };
        self.files.insert(path, whole.to_string().into_bytes().into());
    }

    /// Whether newly made land depends on its files.
    pub fn shapes_land(&self) -> bool {
        let paths = self.files.keys().chain(self.merges.iter().map(|(p, _)| p));
        paths.into_iter().any(|p| matches!(p.split('/').nth(1), Some("worldgen" | "dimension" | "dimension_type" | "structure")))
    }

    /// The plugin's id.
    pub fn plugin(&self) -> &str {
        &self.id[PREFIX.len()..]
    }
}

/// Where plugins' files get in each other's way, for the owner: one line for each two
/// plugins and file. The packs stand in the order they are applied. `goes_with(a, b)`: b
/// says itself that it goes with a, so what it puts in the place of a's is meant.
pub fn clashes(packs: &[PluginPack], goes_with: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for (i, b) in packs.iter().enumerate() {
        for a in packs[..i].iter().filter(|a| !goes_with(a.plugin(), b.plugin())) {
            let (one, two) = (a.plugin(), b.plugin());
            // (Tags add up.)
            for (path, bytes) in b.files.iter().filter(|(p, _)| p.split('/').nth(1) != Some("tags")) {
                if a.files.get(path).is_some_and(|have| have != bytes) {
                    out.push(format!("{one} and {two} both bring a {path}: the one of {two} counts"));
                } else if a.merges.iter().any(|(p, _)| p == path) {
                    out.push(format!("{two} brings a {path} of its own, so what {one} changes in the game's is lost"));
                }
            }
            let mut both: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for (path, pb) in &b.merges {
                for (_, pa) in a.merges.iter().filter(|(p, _)| p == path) {
                    if let (Ok(pa), Ok(pb)) = (serde_json::from_slice(pa), serde_json::from_slice(pb)) {
                        differing(&pa, &pb, &mut String::new(), both.entry(path).or_default());
                    }
                }
            }
            for (path, mut keys) in both.into_iter().filter(|(_, k)| !k.is_empty()) {
                let more = keys.len().saturating_sub(3);
                keys.truncate(3);
                let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                out.push(format!("{one} and {two} both change {}{more} in {path}: what {two} says counts", keys.join(", ")));
            }
        }
    }
    out
}

/// The places two merge patches both set, to different things.
fn differing(a: &Value, b: &Value, at: &mut String, out: &mut Vec<String>) {
    let (Value::Object(x), Value::Object(y)) = (a, b) else {
        if a != b && !out.contains(at) {
            out.push(at.clone());
        }
        return;
    };
    for (k, v) in y {
        if let Some(have) = x.get(k) {
            let len = at.len();
            if len > 0 {
                at.push('.');
            }
            at.push_str(k);
            differing(have, v, at, out);
            at.truncate(len);
        }
    }
}

/// The plugins that bring or change a file: an entry of a registry ("worldgen/biome",
/// "gems:cave").
pub fn who_has(reg: &str, id: &str) -> Vec<&'static str> {
    let (ns, name) = id.split_once(':').unwrap_or(("minecraft", id));
    let path = format!("{ns}/{reg}/{name}.json");
    get().iter().filter(|p| p.files.contains_key(&path) || p.merges.iter().any(|(m, _)| *m == path)).map(PluginPack::plugin).collect()
}

static PACKS: OnceLock<Vec<PluginPack>> = OnceLock::new();

/// Settle the plugins' packs, once, before the data packs are read.
pub fn install(packs: Vec<PluginPack>) {
    if PACKS.set(packs).is_err() {
        log::error!("the plugins' data pack files were already in place");
    }
}

/// The plugins' packs, in the order of the plugins.
pub fn get() -> &'static [PluginPack] {
    PACKS.get().map_or(&[], |p| p.as_slice())
}

/// Apply a JSON merge patch (RFC 7396).
pub fn merge(to: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *to = patch.clone();
        return;
    };
    if !to.is_object() {
        *to = Value::Object(Default::default());
    }
    let o = to.as_object_mut().unwrap();
    for (k, v) in p {
        if v.is_null() {
            o.remove(k);
        } else {
            merge(o.entry(k.as_str()).or_insert(Value::Null), v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack(id: &str, whole: &[(&str, Value)], part: &[(&str, Value)]) -> PluginPack {
        let file = |mode| move |(path, v): &(&str, Value)| WorldFile { path: path.to_string(), contents: v.to_string().into_bytes(), mode };
        PluginPack::new(id, id, whole.iter().map(file(WorldFileMode::Replace)).chain(part.iter().map(file(WorldFileMode::Merge))).collect())
    }

    #[test]
    fn owners_hear_of_files_in_each_others_way() {
        const LAND: &str = "minecraft/worldgen/noise_settings/overworld.json";
        const CAVE: &str = "minecraft/worldgen/biome/deep_dark.json";
        const TAG: &str = "minecraft/tags/worldgen/biome/is_forest.json";
        let hills = pack(
            "hills",
            &[(CAVE, json!({"a": 1})), (TAG, json!({"values": ["hills:wood"]}))],
            &[(LAND, json!({"sea_level": 40, "noise_router": {"depth": 1, "erosion": 2}, "gone": null}))],
        );
        // Different parts of a file, the same thing said twice, and tags go together.
        let moors = pack(
            "moors",
            &[(CAVE, json!({"a": 1})), (TAG, json!({"values": ["moors:wood"]}))],
            &[(LAND, json!({"material_rule": {"type": "x"}, "noise_router": {"continents": 1, "erosion": 2}, "gone": null}))],
        );
        assert_eq!(clashes(&[hills.clone(), moors], |_, _| false), Vec::<String>::new());
        let flood =
            pack("flood", &[(CAVE, json!({"a": 2}))], &[(LAND, json!({"sea_level": 100, "noise_router": {"depth": 3, "erosion": 5}, "gone": {"back": 1}}))]);
        assert_eq!(
            clashes(&[hills.clone(), flood.clone()], |_, _| false),
            [
                format!("hills and flood both bring a {CAVE}: the one of flood counts"),
                format!("hills and flood both change gone, noise_router.depth, noise_router.erosion and 1 more in {LAND}: what flood says counts"),
            ]
        );
        // The one that comes after says that it goes with the other: it means to.
        assert_eq!(clashes(&[hills.clone(), flood], |a, b| (a, b) == ("hills", "flood")), Vec::<String>::new());
        let own = pack("own", &[(LAND, json!({"sea_level": 1}))], &[]);
        assert_eq!(
            clashes(&[hills.clone(), own.clone()], |_, _| false),
            [format!("own brings a {LAND} of its own, so what hills changes in the game's is lost")]
        );
        // The other way round, one changes a part of what the other brings.
        assert_eq!(clashes(&[own, hills], |_, _| false), Vec::<String>::new());
    }

    /// The examples of RFC 7396 that say something about objects.
    #[test]
    fn merge_patches() {
        for (mut to, patch, want) in [
            (json!({"a": "b"}), json!({"a": "c"}), json!({"a": "c"})),
            (json!({"a": "b"}), json!({"b": "c"}), json!({"a": "b", "b": "c"})),
            (json!({"a": "b", "b": "c"}), json!({"a": null}), json!({"b": "c"})),
            (json!({"a": ["b"]}), json!({"a": "c"}), json!({"a": "c"})),
            (json!({"a": {"b": "c"}}), json!({"a": {"b": "d", "c": null}}), json!({"a": {"b": "d"}})),
            (json!({"a": [1, 2]}), json!({"a": [3]}), json!({"a": [3]})),
            (json!({"e": 1}), json!({"a": {"bb": {"ccc": null}}}), json!({"e": 1, "a": {"bb": {}}})),
            (json!([1, 2]), json!({"a": "b"}), json!({"a": "b"})),
        ] {
            merge(&mut to, &patch);
            assert_eq!(to, want);
        }
    }
}
