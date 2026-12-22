//! The data pack files plugins bring (`content.world-files` in the plugin API). Each
//! plugin's are a data pack of their own, `plugin/<id>`, right above the vanilla one, so
//! whatever reads data packs reads them too: world generation and dimensions at the start,
//! loot tables, tags, recipes and functions with every `/reload`.
//!
//! They are settled once, before anything reads the packs. Besides whole files a plugin can
//! give merge patches for the files read at the start (`start_files::REGISTRIES`): several
//! plugins then change different parts of the same one.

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
    pub files: BTreeMap<String, Vec<u8>>,
    /// Merge patches, in the plugin's order.
    pub merges: Vec<(String, Vec<u8>)>,
}

impl PluginPack {
    pub fn new(plugin: &str, name: &str, files: Vec<WorldFile>) -> Self {
        let mut p = PluginPack { id: format!("{PREFIX}{plugin}"), name: name.to_string(), files: BTreeMap::new(), merges: Vec::new() };
        for f in files {
            match f.mode {
                WorldFileMode::Replace => {
                    p.files.insert(f.path, f.contents);
                }
                WorldFileMode::Merge => p.merges.push((f.path, f.contents)),
            }
        }
        p
    }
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
