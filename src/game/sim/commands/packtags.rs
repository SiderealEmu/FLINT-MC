//! Data pack tags (vanilla `TagLoader`): every pack's `tags/<registry>/<path>.json` for the
//! same tag merges in pack order (the vanilla pack's own file included), a file with
//! `"replace": true` drops what came before it, and a tag with a missing required entry
//! is left out. The result goes to `items::replace_datapack_overlay`, so every reader of
//! tag files sees it, and the block and item tags are rebuilt from it. Function tags are
//! the function library's own (functions.rs).

use crate::data::items::{self, Overlay};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// A tag file's path below `tags/` as (registry, path): `worldgen/biome/is_ocean` is
/// (`worldgen/biome`, `is_ocean`), `block/mineable/axe` is (`block`, `mineable/axe`).
pub(super) fn split(rest: &str) -> Option<(&str, &str)> {
    let cut = if rest.starts_with("worldgen/") { rest.match_indices('/').nth(1)?.0 } else { rest.find('/')? };
    let (reg, path) = (&rest[..cut], &rest[cut + 1..]);
    (!path.is_empty()).then_some((reg, path))
}

/// The overlay path of a tag: vanilla's own path for `minecraft:`, else with the namespace.
fn key(reg: &str, ns: &str, path: &str) -> String {
    if ns == "minecraft" { format!("tags/{reg}/{path}") } else { format!("tags/{reg}/{ns}:{path}") }
}

/// Registries whose elements Flint can check by id (others take any id).
fn checked_element(reg: &str, id: &str) -> Option<bool> {
    matches!(reg, "block" | "item" | "entity_type" | "fluid" | "mob_effect" | "worldgen/biome" | "enchantment" | "damage_type")
        .then(|| crate::game::predicate::element_exists(reg, id))
}

/// A file of the vanilla data pack itself (not what the installed packs made of it).
fn vanilla_json(path: &str) -> Option<Value> {
    serde_json::from_slice(&crate::vanilla::datapack().get(path)?).ok()
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// Merge the packs' tag files. `files`: (registry, "ns:path") -> the files in pack order,
/// each with its pack's position in the selection; `vanilla_at`: the vanilla pack's position.
pub(super) fn merge(files: BTreeMap<(String, String), Vec<(usize, Value)>>, vanilla_at: Option<usize>) -> Overlay {
    let mut merged: BTreeMap<(String, String), Vec<Value>> = BTreeMap::new();
    for ((reg, id), mut list) in files {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
        if let (Some(at), "minecraft") = (vanilla_at, ns) {
            if let Some(v) = vanilla_json(&format!("tags/{reg}/{path}")) {
                list.push((at, v));
                list.sort_by_key(|(i, _)| *i);
            }
        }
        let mut values = Vec::new();
        for (_, f) in list {
            if f.get("replace").and_then(Value::as_bool) == Some(true) {
                values.clear();
            }
            values.extend(f.get("values").and_then(Value::as_array).into_iter().flatten().cloned());
        }
        merged.insert((reg, id), values);
    }

    // A tag loads when each required entry does: an element the registry has, or a tag that
    // loads (vanilla's, or one merged here).
    let mut ok: HashMap<(String, String), bool> = HashMap::new();
    fn loads(reg: &str, id: &str, merged: &BTreeMap<(String, String), Vec<Value>>, ok: &mut HashMap<(String, String), bool>, depth: u8, missing: &mut Vec<String>) -> bool {
        let k = (reg.to_string(), id.to_string());
        if let Some(&b) = ok.get(&k) {
            return b;
        }
        let Some(values) = merged.get(&k) else {
            // Not touched by a pack: vanilla's tag, if it has one.
            return id.strip_prefix("minecraft:").is_some_and(|p| vanilla_json(&format!("tags/{reg}/{p}")).is_some());
        };
        if depth > 32 {
            return false;
        }
        ok.insert(k.clone(), true); // a cycle counts as loaded while it is being walked
        let mut good = true;
        for v in values {
            let (s, required) = match v {
                Value::String(s) => (s.as_str(), true),
                Value::Object(o) => (o.get("id").and_then(Value::as_str).unwrap_or(""), o.get("required").and_then(Value::as_bool).unwrap_or(true)),
                _ => ("", true),
            };
            let found = match s.strip_prefix('#') {
                Some(t) => loads(reg, &full(t), merged, ok, depth + 1, &mut Vec::new()),
                None => checked_element(reg, &full(s)) != Some(false) && !s.is_empty(),
            };
            if !found && required {
                missing.push(s.to_string());
                good = false;
            }
        }
        ok.insert(k, good);
        good
    }
    let mut out = Overlay::new();
    for (reg, id) in merged.keys() {
        let mut missing = Vec::new();
        let good = loads(reg, id, &merged, &mut ok, 0, &mut missing);
        if !good && !missing.is_empty() {
            log::error!("Couldn't load tag {id} as it is missing following references: {}", missing.join(", "));
        }
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let value = good.then(|| Arc::new(serde_json::json!({ "values": merged[&(reg.clone(), id.clone())] })));
        out.insert(key(reg, ns, path), value);
    }
    out
}

/// Put an overlay in place: the tag files, the block and item tags built from them, and no
/// tag lookups remembered from before. Returns the overlay it replaces.
pub(super) fn install(overlay: Overlay) -> Overlay {
    let mut extra: Vec<(&str, String)> = Vec::new();
    let mut touched = false;
    for k in overlay.keys() {
        for reg in ["block", "item"] {
            if let Some(name) = k.strip_prefix("tags/").and_then(|r| r.strip_prefix(reg)).and_then(|r| r.strip_prefix('/')) {
                touched = true;
                if name.contains(':') {
                    extra.push((reg, name.to_string()));
                }
            }
        }
    }
    extra.sort();
    let old = items::replace_datapack_overlay(overlay);
    items::rebuild_tags(touched, &extra);
    crate::game::predicate::clear_tag_cache();
    old
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_split_into_registry_and_tag() {
        assert_eq!(split("block/mineable/axe"), Some(("block", "mineable/axe")));
        assert_eq!(split("worldgen/biome/is_ocean"), Some(("worldgen/biome", "is_ocean")));
        assert_eq!(split("block"), None);
    }

    #[test]
    fn tags_merge_replace_and_fail_like_vanilla() {
        let mut files = BTreeMap::new();
        files.insert(("block".to_string(), "minecraft:wool".to_string()), vec![(1, json!({"values": ["minecraft:stone"]}))]);
        files.insert(("block".to_string(), "minecraft:flowers".to_string()), vec![(1, json!({"replace": true, "values": ["minecraft:stone"]}))]);
        files.insert(("block".to_string(), "t:mix".to_string()), vec![(1, json!({"values": ["minecraft:dirt", "#minecraft:wool", {"id": "minecraft:nope", "required": false}]}))]);
        files.insert(("block".to_string(), "t:bad".to_string()), vec![(1, json!({"values": ["minecraft:not_a_block"]}))]);
        files.insert(("block".to_string(), "t:uses_bad".to_string()), vec![(1, json!({"values": ["#t:bad"]}))]);
        let o = merge(files, Some(0));
        let values = |k: &str| o[k].as_ref().map(|v| v["values"].as_array().unwrap().len());
        assert_eq!(values("tags/block/wool"), Some(17), "vanilla's sixteen wools and stone");
        assert_eq!(values("tags/block/flowers"), Some(1));
        assert_eq!(values("tags/block/t:mix"), Some(3));
        assert_eq!(values("tags/block/t:bad"), None);
        assert_eq!(values("tags/block/t:uses_bad"), None);
    }
}
