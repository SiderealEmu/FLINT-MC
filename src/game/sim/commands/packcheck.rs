//! Checks the data packs' loot tables, item modifiers, slot sources, predicates and number
//! providers the way vanilla's codecs read them (`RegistryDataLoader.RELOADABLE_REGISTRIES`). A
//! file vanilla can't read fails the whole reload ("Reload failed; keeping old data"); keys
//! vanilla does not know are ignored: the older names that the loot code also reads
//! (`functions`, `conditions`, which plugin tables still use) are not there afterwards.

use crate::game::{advancement_format, codec, loot_format};
use crate::game::predicate::{self, json_tag, tag_json};
use serde_json::Value;

/// A file of one of the registries that `/reload` reads (the registry is the folder), as it is
/// used: with what vanilla knows of it only. What it names of these registries goes to `names`.
pub(super) fn file(dir: &str, v: &Value, names: &mut codec::Named) -> Result<Value, String> {
    let t = json_tag(v);
    let mut own = codec::Named::new();
    let read = codec::loading(&mut own, || codec::of_json(|| match dir {
        "advancement" => advancement_format::advancement(&t),
        "loot_table" => loot_format::table(&t),
        "item_modifier" => loot_format::function(&t),
        "slot_source" => loot_format::slot_source(&t),
        "predicate" => loot_format::condition(&t),
        "context_int_provider" => loot_format::int_provider(&t),
        "context_float_provider" => loot_format::float_provider(&t),
        _ => codec::Read::ok(t.clone()),
    }));
    let missing = !codec::unbound(&own, |_, _| false).is_empty();
    names.append(&mut own);
    let t = read.result()?;
    if missing {
        return Ok(tag_json(&t));
    }
    // (Commands use these in another form.)
    let plain = predicate::plain(&t);
    match dir {
        "predicate" => predicate::direct_condition(&plain).map(|_| ())?,
        "context_int_provider" => predicate::direct_int(&plain).map(|_| ())?,
        "context_float_provider" => predicate::direct_float(&plain).map(|_| ())?,
        _ => {}
    }
    Ok(tag_json(&t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(dir: &str, v: &Value) -> Result<Value, String> {
        let mut names = codec::Named::new();
        let read = super::file(dir, v, &mut names)?;
        codec::unbound(&names, |_, _| false).into_iter().next().map_or(Ok(read), |(_, e)| Err(e))
    }

    #[test]
    fn vanilla_loot_tables_pass() {
        let mut checked = 0;
        for path in crate::data::items::datapack_list("loot_table/") {
            let v = crate::data::items::datapack_json(path).unwrap();
            file("loot_table", &v).unwrap_or_else(|e| panic!("{path}: {e}"));
            checked += 1;
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn vanilla_advancements_pass() {
        let mut checked = 0;
        for path in crate::data::items::datapack_list("advancement/") {
            let v = crate::data::items::datapack_json(path).unwrap();
            file("advancement", &v).unwrap_or_else(|e| panic!("{path}: {e}"));
            checked += 1;
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn broken_advancements_fail_like_vanilla() {
        let tick = json!({"a": {"trigger": "tick"}});
        let with = |k: &str, v: Value| json!({"criteria": tick, k: v});
        let told = |v: Value| file("advancement", &v).err().unwrap_or_default();
        assert_eq!(told(json!({"criteria": tick})), "");
        assert_eq!(told(json!({"criteria": {}})), "Advancement criteria cannot be empty");
        assert_eq!(
            told(with("requirements", json!([["b"]]))),
            "Advancement completion requirements did not exactly match specified criteria. Missing: [a]. Unknown: [b]"
        );
        assert_eq!(told(with("rewards", json!({"experience": "a"}))), "Not a number: \"a\"");
        assert_eq!(
            told(json!({"criteria": {"a": {"trigger": "channeled_lightning", "conditions": {"victims": {}}}}})),
            "Not a json array: {} missed input: {\"a\":{\"conditions\":{\"victims\":{}},\"trigger\":\"channeled_lightning\"}}"
        );
        // What it names of the files read with it is looked for when all are there.
        assert_eq!(
            told(with("rewards", json!({"loot": ["t:none", "s:none", "t:also", "minecraft:chests/igloo_chest"]}))),
            "Unbound values in registry ResourceKey[minecraft:root / minecraft:loot_table]: [t:also, s:none, t:none]"
        );
        assert_eq!(told(with("rewards", json!({"loot": "#t:none"}))), "Unbound tags in registry ResourceKey[minecraft:root / minecraft:loot_table]: [t:none]");
        assert_eq!(told(with("rewards", json!({"loot": [{"pools": []}], "recipes": ["t:none"]}))), "");
    }

    #[test]
    fn broken_files_fail_like_vanilla() {
        let bad = [
            json!({"pools": "nope"}),
            json!({"pools": [{"entries": [{"type": "minecraft:item", "name": "minecraft:stick"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:not_an_item"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:nonsense"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:stick", "modifier": {"function": "minecraft:set_count", "count": 2}}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:stick", "modifier": "x:nothere"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:stick", "modifier": {"type": "minecraft:set_count"}}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:loot_table", "value": "x:missing"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:tag", "items": "#x:missing"}]}]}),
            json!({"pools": [{"rolls": 1, "condition": "x:missing", "entries": []}]}),
            json!({"pools": [{"rolls": 1, "condition": {"type": "minecraft:random_chance"}, "entries": []}]}),
        ];
        for b in bad {
            assert!(file("loot_table", &b).is_err(), "{b}");
        }
        // Unknown keys and an unknown table type are fine; old key names go.
        let ok = json!({"type": "minecraft:nonsense", "whatever": 1, "pools": [{"rolls": 1, "conditions": [{"condition": "minecraft:random_chance", "chance": 0.0}],
            "entries": [{"type": "minecraft:item", "name": "minecraft:stick", "unknown_key": 5, "functions": [{"function": "minecraft:set_count", "count": 9}]}]}]});
        let ok = file("loot_table", &ok).unwrap();
        assert!(ok["pools"][0].get("conditions").is_none() && ok["pools"][0]["entries"][0].get("functions").is_none());
        // An item modifier file is one function: not a list, not an old-style object.
        assert!(file("item_modifier", &json!([{"type": "minecraft:set_count", "count": 2}])).is_err());
        assert!(file("item_modifier", &json!({"function": "minecraft:set_count", "count": 2})).is_err());
        file("item_modifier", &json!({"type": "minecraft:sequence", "functions": [{"type": "minecraft:set_count", "count": 2}, {"type": "minecraft:set_name", "name": "Packed"}]})).unwrap();
        assert!(file("predicate", &json!({"condition": "minecraft:random_chance", "chance": 0.5})).is_err());
        file("predicate", &json!({"type": "minecraft:random_chance", "chance": 0.5})).unwrap();
    }
}
