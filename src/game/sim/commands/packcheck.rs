//! Checks the data packs' loot tables, item modifiers, slot sources, predicates and number
//! providers the way vanilla's codecs read them (`RegistryDataLoader.RELOADABLE_REGISTRIES`). A
//! file vanilla can't read fails the whole reload ("Reload failed; keeping old data"); keys
//! vanilla does not know are ignored: the older names that the loot code also reads
//! (`functions`, `conditions`, which plugin tables still use) are not there afterwards.

use crate::game::codec::{self, C};
use crate::game::{advancement_format, loot_format, recipe_format};
use crate::game::predicate::{self, json_tag, tag_json};
use crate::nbt::Tag;
use serde_json::Value;

/// A file of one of the registries that `/reload` reads (the registry is the folder), as it is
/// used: with what vanilla knows of it only. What it names of these registries goes to `names`.
pub(super) fn file(dir: &str, v: &Value, names: &mut codec::Named) -> Result<Value, String> {
    let t = json_tag(v);
    let mut own = codec::Named::new();
    let mut read = codec::quietly(|| read(dir, &t, &mut own));
    if read.err.is_some() {
        // Once more for the message.
        read = self::read(dir, &t, &mut own);
    }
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

fn read(dir: &str, t: &Tag, own: &mut codec::Named) -> codec::Read {
    let format = C::Own(match dir {
        "advancement" => advancement_format::advancement,
        "recipe" => recipe_format::recipe,
        "loot_table" => loot_format::table,
        "item_modifier" => loot_format::function,
        "slot_source" => loot_format::slot_source,
        "predicate" => loot_format::condition,
        "context_int_provider" => loot_format::int_provider,
        "context_float_provider" => loot_format::float_provider,
        _ => |t| codec::Read::ok(t.clone()),
    });
    codec::loading(own, || codec::of_json(|| codec::read(&format, t)))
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

    /// A number in a file does not say what kind it is: in the data of an item it is of the
    /// smallest kind that holds it, unless the data is written as a string.
    #[test]
    fn numbers_of_item_data_are_as_small_as_they_can_be() {
        let given = json!({"a": 1000, "b": 70000, "c": 5000000000i64, "d": 0.1, "e": 1.5, "f": true, "g": [1, 300], "h": [], "i": -129, "j": 2.0});
        let small = "{a:1000s,b:70000,c:5000000000L,d:0.1d,e:1.5f,f:1b,g:[1b,300s],h:[],i:-129s,j:2b}";
        let shown = |t: Option<&Tag>| crate::command::snbt::to_snbt(t.expect("no data"));
        let modifier = |tag: Value| json_tag(&file("item_modifier", &json!({"type": "set_custom_data", "tag": tag})).unwrap());
        assert_eq!(shown(modifier(given.clone()).as_compound().unwrap().get("tag")), small);
        assert_eq!(shown(modifier(json!("{a:1,b:2.0}")).as_compound().unwrap().get("tag")), "{a:1,b:2.0d}");
        let recipe = json!({"type": "crafting_shapeless", "ingredients": ["stick"], "result": {"id": "stick", "components": {"custom_data": given}}});
        let recipe = json_tag(&file("recipe", &recipe).unwrap());
        let made = recipe.as_compound().unwrap().compound("result").unwrap().compound("components").unwrap();
        assert_eq!(shown(made.get("minecraft:custom_data")), small);
        // An advancement's icon, and what its criteria ask of an item.
        let ask = |more: Value| {
            let item = json!({"items": "stick", "components": {"custom_data": more}});
            let look = json!({"icon": {"id": "stick", "components": {"custom_data": more}}, "title": "", "description": "", "background": "a"});
            let bag = json!({"trigger": "inventory_changed", "conditions": {"items": [item]}});
            let hit = json!({"trigger": "player_hurt_entity", "conditions": {"damage": {"source_entity": {"equipment": {"mainhand": item}}}}});
            json_tag(&file("advancement", &json!({"display": look, "criteria": {"bag": bag, "hit": hit}})).unwrap())
        };
        for (more, kept) in [(given.clone(), small), (json!("{a:1,b:2.0}"), "{a:1,b:2.0d}")] {
            let read = crate::command::snbt::to_snbt(&ask(more));
            assert_eq!(read.matches(&format!("\"minecraft:custom_data\":{kept}")).count(), 3, "{read}");
        }
    }

    /// Real packs have them: a field that is `null` is not there, anything else is a mistake.
    #[test]
    fn nulls_in_files() {
        let told = |dir: &str, v: Value| file(dir, &v).err().unwrap_or_default();
        let read = file("advancement", &json!({"parent": null, "display": null, "criteria": {"a": {"trigger": "tick", "conditions": {"player": null}}}})).unwrap();
        assert_eq!(read.to_string().matches("null").count(), 0, "{read}");
        assert_eq!(told("recipe", Value::Null), "Not a JSON object: null");
        assert_eq!(told("advancement", json!({"criteria": {"a": null}})), "Not a JSON object: null missed input: {\"a\":null}; Advancement criteria cannot be empty");
        let unmet = "Advancement completion requirements did not exactly match specified criteria. Missing: [a]. Unknown: []";
        assert_eq!(told("advancement", json!({"criteria": {"a": {"trigger": "tick"}}, "requirements": [null]})), format!("Not a json array: null; {unmet}"));
        assert_eq!(told("advancement", json!({"criteria": {"a": {"trigger": "tick"}}, "requirements": [[null]]})), format!("Not a string: null; {unmet}"));
        assert!(told("loot_table", json!({"pools": [{"rolls": null, "entries": []}]})).starts_with("No key rolls in MapLike[{\"entries\":[],\"rolls\":null}]"));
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
    fn vanilla_recipes_pass() {
        let (mut checked, mut kinds) = (0, std::collections::BTreeSet::new());
        for path in crate::data::items::datapack_list("recipe/") {
            let v = crate::data::items::datapack_json(path).unwrap();
            let read = file("recipe", &v).unwrap_or_else(|e| panic!("{path}: {e}"));
            // The game can use it, and it is the same as in the dump.
            let Tag::Compound(c) = json_tag(&read) else { panic!("{path}") };
            assert!(crate::game::recipe::parse_recipe(&c).is_some(), "{path}");
            kinds.insert(read["type"].as_str().unwrap().to_string());
            checked += 1;
        }
        assert!(checked > 1000 && kinds.len() == recipe_format::KINDS.len(), "{checked} {kinds:?}");
    }

    #[test]
    fn broken_recipes_fail_like_vanilla() {
        let told = |v: Value| file("recipe", &v).err().unwrap_or_default();
        let shaped = |pattern: Value, key: Value| told(json!({"type": "crafting_shaped", "pattern": pattern, "key": key, "result": "bowl"}));
        assert_eq!(shaped(json!([" a", " a"]), json!({"a": "#planks"})), "");
        assert_eq!(shaped(json!(["ab"]), json!({"a": "stick"})), "Pattern references symbol 'b' but it's not defined in the key");
        assert_eq!(shaped(json!(["a"]), json!({"a": "stick", "b": "stone", "c": "dirt"})), "Key defines symbols that aren't used in pattern: {b, c}");
        assert_eq!(shaped(json!(["a", 7]), json!({"a": "stick", "b": "stone"})), "Not a string: 7; Key defines symbols that aren't used in pattern: {b}");
        assert_eq!(shaped(json!(["aa", "a"]), json!({"a": "stick"})), "Invalid pattern: each row must be the same width");
        assert_eq!(shaped(json!(["a"]), json!({"a": []})), "Map entry 'a' : List must have contents");
        assert_eq!(told(json!({"type": "nope"})), "Unknown registry key in ResourceKey[minecraft:root / minecraft:recipe_serializer]: minecraft:nope");
        assert_eq!(told(json!({"type": "stonecutting", "ingredient": "stick"})), "No key result in MapLike[{\"ingredient\":\"stick\",\"type\":\"stonecutting\"}]");
        let count = |n: Value| told(json!({"type": "crafting_transmute", "input": "stick", "material": "stone", "material_count": n, "result": "bowl"}));
        assert_eq!(count(json!({"min": 2, "max": 8})), "");
        assert_eq!(count(json!({"min": 2})), "Range must be within [1..8], but was [2..+∞)");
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
