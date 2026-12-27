//! Plugins' changes to the game's loot tables (`loot-change` in the plugin API).
//!
//! A change is data, not a call into the plugin: the first time a changed table is rolled,
//! `apply` makes the changed table from the one the game would roll (vanilla's or a data
//! pack's) and keeps it, and the loot code rolls it like any other. So a change reaches
//! every place loot is rolled, mob code included: blocks, mobs, chests, fishing, brushing,
//! bartering, vaults, `/loot`.
//!
//! Changes are fixed while the server runs, like the rest of what plugins add: collected
//! once at start-up. A data pack reload swaps the tables underneath, and the changes are
//! made again on the new ones.

use super::{LootChange, LootEdit, LootPool};
use crate::data::items;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Most changes (tables or folders) all plugins together may make.
const MAX_CHANGES: usize = 1024;
/// Most edits one change may hold.
const MAX_EDITS: usize = 64;
/// Most entries in one pool.
const MAX_ENTRIES: usize = 64;
/// Most rolls of one pool.
const MAX_ROLLS: u32 = 64;
/// Longest pool in JSON.
const MAX_JSON: usize = 64 * 1024;

/// Which tables a change is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Tables {
    /// One table, by its full id (`minecraft:entities/zombie`).
    One(String),
    /// Every table whose id starts with this (`minecraft:chests/`).
    Folder(String),
}

impl Tables {
    fn covers(&self, id: &str) -> bool {
        match self {
            Tables::One(t) => t == id,
            Tables::Folder(f) => id.starts_with(f.as_str()),
        }
    }
}

/// One checked edit.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Clear,
    /// Full vanilla item ids (`minecraft:rotten_flesh`).
    Remove(Vec<String>),
    /// A pool in the data pack's form; its items may be plugin items, which `apply` turns
    /// into the stacks they are made of.
    Add(Value),
}

/// A plugin's change that passed the checks.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub plugin: String,
    pub tables: Tables,
    pub edits: Vec<Edit>,
}

static CHANGES: OnceLock<Vec<Change>> = OnceLock::new();

#[cfg(test)]
thread_local! {
    static IN_TEST: std::cell::Cell<Option<&'static [Change]>> = const { std::cell::Cell::new(None) };
}

/// The plugins' loot changes (none before start-up has collected them).
pub fn get() -> &'static [Change] {
    #[cfg(test)]
    if let Some(r) = IN_TEST.with(|t| t.get()) {
        return r;
    }
    CHANGES.get().map_or(&[], |v| v.as_slice())
}

/// Make these the server's loot changes (once, at start-up). False when there were some
/// already.
pub fn install(changes: Vec<Change>) -> bool {
    CHANGES.set(changes).is_ok()
}

/// Use these changes on this thread, for a test.
#[cfg(test)]
pub fn use_in_test(changes: Vec<Change>) {
    let leaked: &'static [Change] = Box::leak(changes.into_boxed_slice());
    IN_TEST.with(|t| t.set(Some(leaked)));
}

/// A table's full id: `blocks/stone` and `minecraft:blocks/stone` are the same table.
fn full_id(name: &str) -> String {
    if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") }
}

/// Whether a plugin changes a table.
pub fn changes(name: &str) -> bool {
    let changes = get();
    !changes.is_empty() && changes.iter().any(|c| c.tables.covers(&full_id(name)))
}

/// A table with every change for it made, in order.
pub fn changed(name: &str, table: &Value) -> Value {
    let (id, mut t) = (full_id(name), table.clone());
    if !t.is_object() {
        return t;
    }
    for c in get().iter().filter(|c| c.tables.covers(&id)) {
        for e in &c.edits {
            let pools = t.as_object_mut().unwrap().entry("pools").or_insert_with(|| json!([]));
            if !pools.is_array() {
                *pools = json!([]);
            }
            let pools = pools.as_array_mut().unwrap();
            match e {
                Edit::Clear => pools.clear(),
                Edit::Remove(items) => {
                    for p in pools.iter_mut() {
                        if let Some(entries) = p.get_mut("entries").and_then(Value::as_array_mut) {
                            remove_entries(entries, items);
                        }
                    }
                }
                Edit::Add(pool) => {
                    let mut pool = pool.clone();
                    if let Some(entries) = pool.get_mut("entries").and_then(Value::as_array_mut) {
                        plugin_stacks(entries);
                    }
                    pools.push(pool);
                }
            }
        }
    }
    t
}

/// The item an `item` entry gives, as a full id.
fn entry_item(e: &Value) -> Option<String> {
    let ty = e.get("type")?.as_str()?;
    if ty != "minecraft:item" && ty != "item" {
        return None;
    }
    Some(full_id(e.get("name")?.as_str()?))
}

/// Take out the entries giving these items, in groups of entries too.
fn remove_entries(entries: &mut Vec<Value>, items: &[String]) {
    entries.retain(|e| entry_item(e).is_none_or(|i| !items.contains(&i)));
    for e in entries.iter_mut() {
        if let Some(children) = e.get_mut("children").and_then(Value::as_array_mut) {
            remove_entries(children, items);
        }
    }
}

/// Plugin items in a pool's entries become the stacks they are made of (the carrier item
/// with the plugin item's components), the plugin entry's own weight, conditions and
/// functions kept.
fn plugin_stacks(entries: &mut [Value]) {
    let Some(reg) = super::content::get() else { return };
    for e in entries.iter_mut() {
        if let Some(children) = e.get_mut("children").and_then(Value::as_array_mut) {
            plugin_stacks(children);
        }
        let Some(id) = entry_item(e) else { continue };
        if id.starts_with("minecraft:") || reg.item(&id).is_none() {
            continue;
        }
        let base = reg.loot_entry(&id);
        let Some(obj) = e.as_object_mut() else { continue };
        obj.insert("name".into(), base["name"].clone());
        let mut functions = base["functions"].as_array().cloned().unwrap_or_default();
        functions.extend(obj.get("functions").and_then(Value::as_array).cloned().unwrap_or_default());
        obj.insert("functions".into(), functions.into());
    }
}

/// The same for a table in a data pack's file, before it is checked: a file may name plugins' items as it does the game's.
pub fn name_own_items(table: &mut Value) {
    fn named(reg: &super::content::Registry, all: &mut [Value]) {
        for e in all {
            if let Some(children) = e.get_mut("children").and_then(Value::as_array_mut) {
                named(reg, children);
            }
            let Some(id) = entry_item(e).filter(|id| reg.item(id).is_some()) else { continue };
            let base = reg.loot_entry(&id);
            let mut steps = vec![json!({ "type": "minecraft:set_components", "components": base["functions"][0]["components"] })];
            match e.get_mut("modifier").map(Value::take) {
                Some(Value::Array(more)) => steps.extend(more),
                Some(one) => steps.push(one),
                None => {}
            }
            e["name"] = base["name"].clone();
            e["modifier"] = steps.into();
        }
    }
    let Some(reg) = super::content::get() else { return };
    for pool in table.get_mut("pools").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(entries) = pool.get_mut("entries").and_then(Value::as_array_mut) {
            named(reg, entries);
        }
    }
}

/// The same in a file of what merchants sell (`villager_trade`): what they give and want.
pub fn name_own_goods(trade: &mut Value) {
    let Some(reg) = super::content::get() else { return };
    for part in ["gives", "wants", "additional_wants"] {
        let Some(stack) = trade.get_mut(part).and_then(Value::as_object_mut) else { continue };
        let Some(id) = stack.get("id").and_then(Value::as_str).filter(|id| reg.item(id).is_some()) else { continue };
        let base = reg.loot_entry(id);
        let mut components = base["functions"][0]["components"].clone();
        if let (Some(all), Some(more)) = (components.as_object_mut(), stack.get("components").and_then(Value::as_object)) {
            all.extend(more.clone());
        }
        stack.insert("id".into(), base["name"].clone());
        stack.insert("components".into(), components);
    }
    for other in trade.get_mut(crate::game::trade::ONE_OF).and_then(Value::as_array_mut).into_iter().flatten() {
        name_own_goods(other);
    }
}

/// A vanilla item by its full id (`minecraft:stick`), not air.
fn vanilla_item(name: &str) -> Option<u16> {
    let n = name.strip_prefix("minecraft:")?;
    items::item_id(n).filter(|&id| id != 0 && n != "air")
}

/// How many of an item stack together, if it is an item: vanilla's or a plugin's.
fn stack_size(name: &str, plugin_items: &[(String, u8)]) -> Option<u8> {
    match vanilla_item(name) {
        Some(id) => Some(items::item(id).max_stack.max(1)),
        None => plugin_items.iter().find(|(id, _)| id == name).map(|(_, n)| *n),
    }
}

fn item_problem(name: &str, plugin_items: &[(String, u8)]) -> Option<String> {
    stack_size(name, plugin_items).is_none().then(|| super::near::not_item(format!("\"{name}\" is not an item (a vanilla item is minecraft:<name>, a plugin item <plugin>:<name>)"), name))
}

/// A table id or folder as the plugin wrote it, if it is one.
fn tables(name: &str) -> Result<Tables, String> {
    let bad = || format!("\"{name}\" is not a loot table (such as minecraft:entities/zombie) or a folder of them (minecraft:chests/*)");
    let (body, folder) = match name.strip_suffix("/*") {
        Some(b) => (b, true),
        None => (name, false),
    };
    let id = full_id(body);
    let (ns, path) = id.split_once(':').ok_or_else(bad)?;
    let ok =
        |s: &str, extra: &[u8]| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b) || extra.contains(&b));
    if !ok(ns, b"") || !ok(path, b"/") || path.starts_with('/') || path.ends_with('/') || path.contains("//") {
        return Err(bad());
    }
    Ok(if folder { Tables::Folder(format!("{id}/")) } else { Tables::One(id) })
}

/// A structured pool in the data pack's form.
fn pool_json(p: &LootPool) -> Value {
    let rolls = if p.min_rolls == p.max_rolls {
        json!(p.min_rolls as f64)
    } else {
        json!({ "type": "minecraft:uniform", "min": p.min_rolls as f64, "max": p.max_rolls as f64 })
    };
    let entries: Vec<Value> = p
        .entries
        .iter()
        .map(|e| {
            let mut entry = json!({ "type": "minecraft:item", "name": e.item, "weight": e.weight });
            if (e.min_count, e.max_count) != (1, 1) {
                let count = if e.min_count == e.max_count {
                    json!(e.min_count as f64)
                } else {
                    json!({ "type": "minecraft:uniform", "min": e.min_count as f64, "max": e.max_count as f64 })
                };
                entry["functions"] = json!([{ "function": "minecraft:set_count", "count": count, "add": false }]);
            }
            entry
        })
        .collect();
    let mut conditions = Vec::new();
    if p.chance < 1.0 {
        conditions.push(json!({ "condition": "minecraft:random_chance", "chance": p.chance }));
    }
    if p.killed_by_player {
        conditions.push(json!({ "condition": "minecraft:killed_by_player" }));
    }
    let mut pool = json!({ "rolls": rolls, "bonus_rolls": 0.0, "entries": entries });
    if !conditions.is_empty() {
        pool["conditions"] = conditions.into();
    }
    pool
}

fn pool_problem(p: &LootPool, plugin_items: &[(String, u8)]) -> Option<String> {
    if p.min_rolls > p.max_rolls || p.max_rolls > MAX_ROLLS {
        return Some(format!("a pool's rolls must be from 0 to {MAX_ROLLS}, the least first"));
    }
    if p.entries.is_empty() || p.entries.len() > MAX_ENTRIES {
        return Some(format!("a pool must have 1 to {MAX_ENTRIES} entries"));
    }
    if !p.chance.is_finite() || !(0.0..=1.0).contains(&p.chance) {
        return Some("a pool's chance must be from 0 to 1".into());
    }
    for e in &p.entries {
        if let Some(why) = item_problem(&e.item, plugin_items) {
            return Some(why);
        }
        if e.weight == 0 || e.weight > 100_000 {
            return Some(format!("the weight of {} must be from 1 to 100000", e.item));
        }
        let most = stack_size(&e.item, plugin_items).unwrap_or(1);
        if e.min_count == 0 || e.min_count > e.max_count || e.max_count > most {
            return Some(format!("the count of {} must be from 1 to {most}, the least first", e.item));
        }
    }
    None
}

/// What is wrong with a pool in JSON, if anything, and the pool.
fn json_pool(text: &str, plugin_items: &[(String, u8)]) -> Result<Value, String> {
    if text.len() > MAX_JSON {
        return Err(format!("a pool in JSON may be at most {} KiB", MAX_JSON / 1024));
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("its pool is not JSON: {e}"))?;
    if !v.is_object() || v.get("rolls").is_none() || !v.get("entries").is_some_and(Value::is_array) {
        return Err("a pool in JSON is an object with \"rolls\" and \"entries\", as data packs write them".into());
    }
    fn items_in(entries: &[Value], out: &mut Vec<String>) {
        for e in entries {
            if let Some(i) = entry_item(e) {
                out.push(i);
            }
            if let Some(c) = e.get("children").and_then(Value::as_array) {
                items_in(c, out);
            }
        }
    }
    let mut names = Vec::new();
    items_in(v["entries"].as_array().unwrap(), &mut names);
    if let Some(why) = names.iter().find_map(|n| item_problem(n, plugin_items)) {
        return Err(why);
    }
    Ok(v)
}

/// Check what the plugins declared. `plugin_items` are the plugin items that exist (with
/// their stack sizes). A change with something wrong is left out with an error in the log.
pub fn check(declared: Vec<(String, LootChange)>, plugin_items: &[(String, u8)]) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    let vanilla = crate::game::loot::ids("loot_table");
    for (plugin, c) in declared {
        let checked = (|| -> Result<Change, String> {
            let t = tables(&c.table)?;
            if c.edits.is_empty() || c.edits.len() > MAX_EDITS {
                return Err(format!("it must make 1 to {MAX_EDITS} edits"));
            }
            let mut edits = Vec::with_capacity(c.edits.len());
            for e in &c.edits {
                edits.push(match e {
                    LootEdit::Clear => Edit::Clear,
                    LootEdit::RemoveItems(list) => {
                        if let Some(bad) = list.iter().find(|i| vanilla_item(i).is_none()) {
                            return Err(super::near::not_item(format!("\"{bad}\" is not a vanilla item (minecraft:<name>)"), bad));
                        }
                        Edit::Remove(list.clone())
                    }
                    LootEdit::AddPool(p) => {
                        if let Some(why) = pool_problem(p, plugin_items) {
                            return Err(why);
                        }
                        Edit::Add(pool_json(p))
                    }
                    LootEdit::AddJson(text) => Edit::Add(json_pool(text, plugin_items)?),
                });
            }
            Ok(Change { plugin: plugin.clone(), tables: t, edits })
        })();
        match checked {
            Err(why) => log::error!("plugin {plugin}: the change to loot table \"{}\" is left out: {why}", c.table),
            Ok(_) if out.len() >= MAX_CHANGES => {
                log::error!("plugin {plugin}: the change to loot table \"{}\" is left out: plugins may change at most {MAX_CHANGES} tables", c.table)
            }
            Ok(ch) => {
                let known = match &ch.tables {
                    Tables::One(id) => !id.starts_with("minecraft:") || vanilla.binary_search(id).is_ok(),
                    Tables::Folder(f) => !f.starts_with("minecraft:") || vanilla.iter().any(|v| v.starts_with(f.as_str())),
                };
                if !known {
                    log::warn!("plugin {plugin}: the game has no loot table \"{}\" (a data pack may add it)", c.table);
                }
                out.push(ch);
            }
        }
    }
    // In the order of plugin ids, each plugin's own in its order, so that the result does
    // not depend on the order plugins load in.
    out.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loot;
    use crate::plugin::LootEntry;

    fn pool(entries: &[(&str, u32, u8, u8)]) -> LootPool {
        LootPool {
            min_rolls: 1,
            max_rolls: 1,
            entries: entries.iter().map(|&(i, w, a, b)| LootEntry { item: i.into(), weight: w, min_count: a, max_count: b }).collect(),
            chance: 1.0,
            killed_by_player: false,
        }
    }

    fn change(table: &str, edits: Vec<LootEdit>) -> (String, LootChange) {
        ("flint_test".into(), LootChange { table: table.into(), edits })
    }

    fn names(stacks: &[crate::game::ItemStack]) -> Vec<&'static str> {
        let mut v: Vec<&str> = stacks.iter().map(|s| s.info().name).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    #[test]
    fn changes_are_checked() {
        let items = vec![("flint_test:gem".to_string(), 16u8)];
        let bad = [
            change("not a table", vec![LootEdit::Clear]),
            change("minecraft:chests/*/x", vec![LootEdit::Clear]),
            change("minecraft:entities/zombie", vec![]),
            change("minecraft:entities/zombie", vec![LootEdit::RemoveItems(vec!["flint_test:gem".into()])]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(pool(&[]))]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(pool(&[("minecraft:nothing_here", 1, 1, 1)]))]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(pool(&[("flint_test:gem", 1, 1, 17)]))]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(pool(&[("minecraft:stick", 0, 1, 1)]))]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(pool(&[("minecraft:stick", 1, 3, 2)]))]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(LootPool { chance: 1.5, ..pool(&[("minecraft:stick", 1, 1, 1)]) })]),
            change("minecraft:entities/zombie", vec![LootEdit::AddPool(LootPool { max_rolls: 65, ..pool(&[("minecraft:stick", 1, 1, 1)]) })]),
            change("minecraft:entities/zombie", vec![LootEdit::AddJson("{rolls: 1}".into())]),
            change("minecraft:entities/zombie", vec![LootEdit::AddJson(r#"{"entries": []}"#.into())]),
            change(
                "minecraft:entities/zombie",
                vec![LootEdit::AddJson(r#"{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "other:gem"}]}"#.into())],
            ),
        ];
        for (plugin, c) in bad {
            assert!(check(vec![(plugin, c.clone())], &items).is_empty(), "{c:?} is refused");
        }
        let good = vec![
            change("minecraft:chests/*", vec![LootEdit::AddPool(pool(&[("flint_test:gem", 1, 1, 16)]))]),
            change("entities/zombie", vec![LootEdit::RemoveItems(vec!["minecraft:rotten_flesh".into()]), LootEdit::Clear]),
            change(
                "minecraft:gameplay/fishing",
                vec![LootEdit::AddJson(r#"{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "flint_test:gem"}]}"#.into())],
            ),
            ("another".into(), LootChange { table: "flint_test:blocks/glow_stone".into(), edits: vec![LootEdit::Clear] }),
        ];
        let out = check(good, &items);
        assert_eq!(out.len(), 4);
        // By plugin id, each plugin's in its order.
        assert_eq!(out[0].plugin, "another");
        assert_eq!(out[1].tables, Tables::Folder("minecraft:chests/".into()));
        assert_eq!(out[2].tables, Tables::One("minecraft:entities/zombie".into()));
        assert!(out[1].tables.covers("minecraft:chests/village/village_weaponsmith") && !out[1].tables.covers("minecraft:chest"));
    }

    #[test]
    fn changed_tables_roll_like_vanilla_ones() {
        let items: Vec<(String, u8)> = Vec::new();
        use_in_test(check(
            vec![
                // Zombies drop sticks instead of rotten flesh; every chest gives an emerald too.
                change(
                    "minecraft:entities/zombie",
                    vec![LootEdit::RemoveItems(vec!["minecraft:rotten_flesh".into()]), LootEdit::AddPool(pool(&[("minecraft:stick", 1, 2, 2)]))],
                ),
                change("minecraft:chests/*", vec![LootEdit::AddPool(pool(&[("minecraft:emerald", 1, 1, 1)]))]),
                // Stone drops a diamond and nothing else.
                change(
                    "blocks/stone",
                    vec![LootEdit::Clear, LootEdit::AddJson(r#"{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]}"#.into())],
                ),
                // Only when a player killed the cow, and never.
                change("minecraft:entities/cow", vec![LootEdit::AddPool(LootPool { killed_by_player: true, ..pool(&[("minecraft:apple", 1, 1, 1)]) })]),
                change("minecraft:entities/pig", vec![LootEdit::AddPool(LootPool { chance: 0.0, ..pool(&[("minecraft:apple", 1, 1, 1)]) })]),
            ],
            &items,
        ));
        let ctx = loot::Ctx { killed_by_player: true, ..Default::default() };
        for _ in 0..30 {
            let z = loot::roll("entities/zombie", &ctx);
            assert!(!names(&z).contains(&"rotten_flesh"), "{z:?}");
            assert!(z.iter().any(|s| s.info().name == "stick" && s.count == 2), "{z:?}");
            let c = loot::roll("minecraft:chests/simple_dungeon", &loot::Ctx::default());
            assert!(names(&c).contains(&"emerald"), "{c:?}");
            assert!(!names(&loot::roll("entities/pig", &ctx)).contains(&"apple"));
        }
        let stone = crate::data::blocks::registry().block("stone").unwrap().default;
        assert_eq!(names(&loot::block_drops(stone, None)), ["diamond"]);
        assert!(names(&loot::roll("entities/cow", &ctx)).contains(&"apple"));
        assert!(!names(&loot::roll("entities/cow", &loot::Ctx::default())).contains(&"apple"));
        // Other tables are vanilla's.
        let dirt = crate::data::blocks::registry().block("dirt").unwrap().default;
        assert_eq!(names(&loot::block_drops(dirt, None)), ["dirt"]);
        use_in_test(Vec::new());
    }
}
