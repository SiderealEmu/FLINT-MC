//! Checks the data packs' loot tables, item modifiers, predicates and number providers the
//! way vanilla's codecs read them (`RegistryDataLoader.RELOADABLE_REGISTRIES`). A file vanilla
//! can't read fails the whole reload ("Reload failed; keeping old data"); keys vanilla does
//! not know are ignored. The loot code also reads the older names (`functions`,
//! `conditions`, which plugin tables still use), so the checks take those out of pack files.

use crate::game::component_format;
use crate::game::predicate::{self, json_tag};
use serde_json::{Map, Value};

type DR<T> = Result<T, String>;

/// `LootPoolEntries`: the entry types.
const ENTRY_TYPES: [&str; 9] = ["empty", "item", "loot_table", "dynamic", "tag", "slots", "alternatives", "sequence", "group"];

/// `LootItemFunctions`: each function type and the fields it can't do without.
const FUNCTIONS: [(&str, &[&str]); 42] = [
    ("set_count", &["count"]),
    ("set_item", &["item"]),
    ("enchant_with_levels", &["levels"]),
    ("enchant_randomly", &[]),
    ("set_enchantments", &[]),
    ("set_custom_data", &["tag"]),
    ("set_components", &["components"]),
    ("furnace_smelt", &[]),
    ("enchanted_count_increase", &["enchantment", "count"]),
    ("set_damage", &["damage"]),
    ("set_attributes", &["modifiers"]),
    ("set_name", &[]),
    ("exploration_map", &["destination"]),
    ("set_stew_effect", &[]),
    ("copy_name", &["source"]),
    ("set_contents", &["component", "entries"]),
    ("modify_contents", &["component", "modifier"]),
    ("filtered", &["item_filter"]),
    ("limit_count", &["limit"]),
    ("apply_bonus", &["enchantment"]),
    ("set_loot_table", &["loot_table_id"]),
    ("explosion_decay", &[]),
    ("set_lore", &["lore"]),
    ("fill_player_head", &["entity"]),
    ("copy_custom_data", &["source", "ops"]),
    ("copy_state", &["block", "properties"]),
    ("set_banner_pattern", &["patterns", "append"]),
    ("set_potion", &["id"]),
    ("set_random_dyes", &["number_of_dyes"]),
    ("set_random_potion", &[]),
    ("set_instrument", &["options"]),
    ("sequence", &["functions"]),
    ("copy_components", &["source"]),
    ("set_fireworks", &[]),
    ("set_firework_explosion", &[]),
    ("set_book_cover", &[]),
    ("set_written_book_pages", &["pages"]),
    ("set_writable_book_pages", &["pages"]),
    ("toggle_tooltips", &["toggles"]),
    ("set_ominous_bottle_amplifier", &["amplifier"]),
    ("set_custom_model_data", &[]),
    ("discard", &[]),
];

/// Keys the loot code reads that 26.x data packs don't have (vanilla ignores them there).
const OLD_KEYS: [&str; 2] = ["functions", "conditions"];

fn object<'a>(v: &'a mut Value) -> DR<&'a mut Map<String, Value>> {
    let shown = v.to_string();
    v.as_object_mut().ok_or_else(|| format!("Not a JSON object: {shown}"))
}

fn no_key(o: &Map<String, Value>, k: &str) -> String {
    format!("No key {k} in MapLike[{}]", Value::Object(o.clone()))
}

fn strip_old(o: &mut Map<String, Value>) {
    for k in OLD_KEYS {
        o.remove(k);
    }
}

fn ident(v: &Value) -> DR<String> {
    let s = v.as_str().ok_or_else(|| format!("Not a string: {v}"))?;
    crate::command::reader::valid_id(s).ok_or_else(|| format!("Not a valid resource location: {s}"))
}

/// A dispatched `type`, checked against the names of its registry.
fn dispatch<'a>(o: &Map<String, Value>, reg: &str, names: impl IntoIterator<Item = &'a str>) -> DR<&'a str> {
    let id = ident(o.get("type").ok_or_else(|| no_key(o, "type"))?)?;
    let short = id.strip_prefix("minecraft:").unwrap_or("");
    names.into_iter().find(|n| *n == short).ok_or_else(|| format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:{reg}]: {id}"))
}

fn int(o: &Map<String, Value>, k: &str) -> DR<()> {
    match o.get(k) {
        Some(v) if !v.is_i64() => Err(format!("Not a number: {v}")),
        _ => Ok(()),
    }
}

/// `LootItemCondition.CODEC`: a predicate id or an inline condition.
fn condition(v: &Value) -> DR<()> {
    predicate::condition(&json_tag(v)).map(|_| ())
}

fn opt_condition(o: &Map<String, Value>) -> DR<()> {
    o.get("condition").map(condition).transpose().map(|_| ())
}

fn int_provider(v: &Value) -> DR<()> {
    predicate::int_provider(&json_tag(v)).map(|_| ())
}

fn float_provider(v: &Value) -> DR<()> {
    predicate::float_provider(&json_tag(v)).map(|_| ())
}

/// A registry id that must name something already loaded (`exists`).
fn reference(v: &Value, reg: &str, exists: impl Fn(&str) -> bool) -> DR<()> {
    let id = ident(v)?;
    if exists(&id) { Ok(()) } else { Err(format!("Failed to get element {id} from registry minecraft:{reg}")) }
}

fn item(v: &Value) -> DR<()> {
    let id = ident(v)?;
    if predicate::element_exists("item", &id) { Ok(()) } else { Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {id}")) }
}

/// `RegistryCodecs.holderSet`: `"#tag"`, a list, or one element (`one` checks an element).
fn holder_set(v: &mut Value, reg: &str, one: &dyn Fn(&mut Value) -> DR<()>) -> DR<()> {
    if let Some(tag) = v.as_str().and_then(|s| s.strip_prefix('#')) {
        let id = crate::command::reader::valid_id(tag).ok_or_else(|| format!("Not a valid resource location: {tag}"))?;
        return match predicate::tag_members(reg, &id) {
            Some(_) => Ok(()),
            None => Err(format!("Missing tag: '{id}' in 'minecraft:{reg}'")),
        };
    }
    match v {
        Value::Array(list) => list.iter_mut().try_for_each(one),
        other => one(other),
    }
}

fn loot_table_exists(id: &str) -> bool {
    crate::game::loot::exists("loot_table", id)
}

fn item_modifier_exists(id: &str) -> bool {
    crate::game::loot::exists("item_modifier", id)
}

/// `LootTable.DIRECT_CODEC`.
pub(super) fn loot_table(v: &mut Value) -> DR<()> {
    let o = object(v)?;
    strip_old(o);
    // `type` is read leniently: an unknown one is the default.
    if let Some(r) = o.get("random_sequence") {
        ident(r)?;
    }
    if let Some(m) = o.get_mut("modifier") {
        modifier(m)?;
    }
    match o.get_mut("pools") {
        None => Ok(()),
        Some(Value::Array(pools)) => pools.iter_mut().try_for_each(pool),
        Some(other) => Err(format!("Not a list: {other}")),
    }
}

/// `LootPool.CODEC`.
fn pool(v: &mut Value) -> DR<()> {
    let o = object(v)?;
    strip_old(o);
    int_provider(o.get("rolls").ok_or_else(|| no_key(o, "rolls"))?)?;
    if let Some(b) = o.get("bonus_rolls") {
        float_provider(b)?;
    }
    opt_condition(o)?;
    if let Some(m) = o.get_mut("modifier") {
        modifier(m)?;
    }
    let entries = match o.get_mut("entries") {
        Some(Value::Array(e)) => e,
        Some(other) => return Err(format!("Not a list: {other}")),
        None => return Err(no_key(o, "entries")),
    };
    entries.iter_mut().try_for_each(entry)
}

/// `LootPoolEntries.CODEC`.
fn entry(v: &mut Value) -> DR<()> {
    let o = object(v)?;
    strip_old(o);
    let ty = dispatch(o, "loot_pool_entry_type", ENTRY_TYPES)?;
    opt_condition(o)?;
    if let Some(m) = o.get_mut("modifier") {
        modifier(m)?;
    }
    if !matches!(ty, "alternatives" | "sequence" | "group") {
        int(o, "weight")?;
        int(o, "quality")?;
    }
    match ty {
        "item" => item(o.get("name").ok_or_else(|| no_key(o, "name"))?),
        "dynamic" => ident(o.get("name").ok_or_else(|| no_key(o, "name"))?).map(|_| ()),
        "slots" => o.get("slot_source").map(|_| ()).ok_or_else(|| no_key(o, "slot_source")),
        "loot_table" => {
            let missing = no_key(o, "value");
            let value = o.get_mut("value").ok_or(missing)?;
            holder_set(value, "loot_table", &|t| if t.is_object() { loot_table(t) } else { reference(t, "loot_table", loot_table_exists) })
        }
        "tag" => {
            let missing = no_key(o, "items");
            let items = o.get_mut("items").ok_or(missing)?;
            holder_set(items, "item", &|i| item(i))
        }
        "alternatives" | "sequence" | "group" => match o.get_mut("children") {
            None => Ok(()),
            Some(Value::Array(c)) => c.iter_mut().try_for_each(entry),
            Some(other) => Err(format!("Not a list: {other}")),
        },
        _ => Ok(()),
    }
}

/// `LootItemFunctions.CODEC`: an item modifier id, one function, or a list of them (each an
/// id or a function).
fn modifier(v: &mut Value) -> DR<()> {
    match v {
        Value::String(_) => reference(v, "item_modifier", item_modifier_exists),
        Value::Array(list) => list.iter_mut().try_for_each(|f| if f.is_string() { reference(f, "item_modifier", item_modifier_exists) } else { function(f) }),
        other => function(other),
    }
}

/// `LootItemFunctions.TYPED_CODEC`: one function (an item modifier file is one of these).
pub(super) fn function(v: &mut Value) -> DR<()> {
    let o = object(v)?;
    o.remove("conditions");
    let ty = dispatch(o, "loot_function_type", FUNCTIONS.iter().map(|f| f.0))?;
    opt_condition(o)?;
    let needs = FUNCTIONS.iter().find(|f| f.0 == ty).map(|f| f.1).unwrap_or(&[]);
    for k in needs {
        if !o.contains_key(*k) {
            return Err(no_key(o, k));
        }
    }
    let enchantment = |v: &Value| reference(v, "enchantment", |id| predicate::element_exists("enchantment", id));
    match ty {
        "set_count" => int_provider(&o["count"]),
        "set_damage" => float_provider(&o["damage"]),
        "set_item" => item(&o["item"]),
        "set_components" => component_format::patch(&json_tag(&o["components"])).result().map(|_| ()),
        "set_name" => o.get("name").map_or(Ok(()), |name| component_format::text(&json_tag(name)).result().map(|_| ())),
        "set_lore" => component_format::component("lore", &json_tag(&o["lore"])).result().map(|_| ()),
        "apply_bonus" => enchantment(&o["enchantment"]),
        "enchanted_count_increase" => enchantment(&o["enchantment"]).and_then(|_| int_provider(&o["count"])),
        "copy_state" => reference(&o["block"], "block", |id| predicate::element_exists("block", id)),
        "sequence" => match o.get_mut("functions") {
            Some(Value::Array(list)) => list.iter_mut().try_for_each(|f| if f.is_string() { reference(f, "item_modifier", item_modifier_exists) } else { function(f) }),
            Some(other) => Err(format!("Not a list: {other}")),
            None => Ok(()),
        },
        "filtered" => predicate::item_pred(&json_tag(&o["item_filter"])).map(|_| ()).and_then(|_| ["on_pass", "on_fail"].iter().try_for_each(|k| o.get_mut(*k).map(modifier).transpose().map(|_| ()))),
        "modify_contents" => modifier(o.get_mut("modifier").expect("checked above")),
        _ => Ok(()),
    }
}

/// A file of one of `predicate::PACK_DIRS` (the registry is the folder).
pub(super) fn registry_file(dir: &str, v: &Value) -> DR<()> {
    let t = json_tag(v);
    match dir {
        "predicate" => predicate::direct_condition(&t).map(|_| ()),
        "context_int_provider" => predicate::direct_int(&t).map(|_| ()),
        "context_float_provider" => predicate::direct_float(&t).map(|_| ()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vanilla_loot_tables_pass() {
        let mut checked = 0;
        for path in crate::data::items::datapack_list("loot_table/") {
            let mut v = crate::data::items::datapack_json(path).unwrap();
            loot_table(&mut v).unwrap_or_else(|e| panic!("{path}: {e}"));
            checked += 1;
        }
        assert!(checked > 1000, "{checked}");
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
        for mut b in bad {
            let shown = b.to_string();
            assert!(loot_table(&mut b).is_err(), "{shown}");
        }
        // Unknown keys and an unknown table type are fine; old key names go.
        let mut ok = json!({"type": "minecraft:nonsense", "whatever": 1, "pools": [{"rolls": 1, "conditions": [{"condition": "minecraft:random_chance", "chance": 0.0}],
            "entries": [{"type": "minecraft:item", "name": "minecraft:stick", "unknown_key": 5, "functions": [{"function": "minecraft:set_count", "count": 9}]}]}]});
        loot_table(&mut ok).unwrap();
        assert!(ok["pools"][0].get("conditions").is_none() && ok["pools"][0]["entries"][0].get("functions").is_none());
        // An item modifier file is one function: not a list, not an old-style object.
        assert!(function(&mut json!([{"type": "minecraft:set_count", "count": 2}])).is_err());
        assert!(function(&mut json!({"function": "minecraft:set_count", "count": 2})).is_err());
        function(&mut json!({"type": "minecraft:sequence", "functions": [{"type": "minecraft:set_count", "count": 2}, {"type": "minecraft:set_name", "name": "Packed"}]})).unwrap();
        assert!(registry_file("predicate", &json!({"condition": "minecraft:random_chance", "chance": 0.5})).is_err());
        registry_file("predicate", &json!({"type": "minecraft:random_chance", "chance": 0.5})).unwrap();
    }
}
