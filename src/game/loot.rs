//! Loot tables (vanilla 26.x data-pack format), evaluated straight from the embedded JSON.
//!
//! Tables are parsed on first use and cached. Block breaking is rare next to everything
//! else a server does, so evaluating the JSON tree directly is cheap enough and keeps the
//! exact vanilla semantics in one readable place.

use super::item::ItemStack;
use crate::data::{blocks, items};
use crate::nbt::{Compound, Tag};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// What a loot roll knows about its situation.
#[derive(Default)]
pub struct Ctx<'a> {
    pub tool: Option<&'a ItemStack>,
    pub block_state: Option<u16>,
    /// Set when the loot comes from an explosion (blocks then may not survive).
    pub explosion_radius: Option<f32>,
    pub killed_by_player: bool,
    /// Looting level of the killer's weapon, for entity loot.
    pub looting: u8,
    /// Where the loot is generated (chest loot: exploration maps search from here).
    pub origin: Option<[f64; 3]>,
    /// The broken block's block entity (vanilla form), for `copy_components`.
    pub block_entity: Option<&'a Compound>,
}

fn cache() -> &'static Mutex<HashMap<String, Option<Arc<Value>>>> {
    static C: OnceLock<Mutex<HashMap<String, Option<Arc<Value>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load(kind: &str, name: &str) -> Option<Arc<Value>> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let key = format!("{kind}/{name}");
    let mut c = cache().lock();
    c.entry(key.clone()).or_insert_with(|| items::datapack_json(&key).map(Arc::new)).clone()
}

/// Roll a loot table ("blocks/stone", "entities/zombie"...). Unknown tables drop nothing.
pub fn roll(table: &str, ctx: &Ctx) -> Vec<ItemStack> {
    let mut out = Vec::new();
    if let Some(t) = load("loot_table", table) {
        roll_table(&t, ctx, &mut out, 0);
    }
    out
}

/// What a block drops when broken (with `tool`, or by hand).
pub fn block_drops(state: u16, tool: Option<&ItemStack>) -> Vec<ItemStack> {
    block_drops_with(state, tool, None)
}

/// What a block drops when broken, knowing its block entity (names, shulker contents).
pub fn block_drops_with(state: u16, tool: Option<&ItemStack>, block_entity: Option<&Compound>) -> Vec<ItemStack> {
    let reg = blocks::registry();
    let table = items::block_extra(reg.block_index(state)).loot;
    if table.is_empty() {
        return Vec::new();
    }
    roll(table, &Ctx { tool, block_state: Some(state), block_entity, ..Default::default() })
}

/// Vanilla `LootTable.fill`: rolled items go to random empty slots, stacks split up to
/// spread over the free room.
pub fn fill(slots: &mut [ItemStack], rolled: Vec<ItemStack>) {
    let mut free: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].is_empty()).collect();
    fastrand::shuffle(&mut free);
    let (mut items, mut split): (Vec<ItemStack>, Vec<ItemStack>) = rolled.into_iter().filter(|s| !s.is_empty()).partition(|s| s.count <= 1);
    // `shuffleAndSplitItems`: halve random stacks while there are more free slots than items.
    while free.len() > items.len() + split.len() && !split.is_empty() {
        let i = fastrand::usize(..split.len());
        let mut s = split.swap_remove(i);
        let half = fastrand::u8(1..=s.count / 2);
        let part = s.split(half);
        for t in [s, part] {
            if t.count > 1 && fastrand::bool() {
                split.push(t);
            } else {
                items.push(t);
            }
        }
    }
    items.extend(split);
    fastrand::shuffle(&mut items);
    for s in items {
        let Some(i) = free.pop() else { break };
        slots[i] = s;
    }
}

/// An item component as a block entity holds it (vanilla `collectImplicitComponents`).
fn block_entity_component(be: &Compound, name: &str) -> Option<Tag> {
    Some(match name {
        "custom_name" => be.get("CustomName")?.clone(),
        "lock" => be.get("lock")?.clone(),
        "container" => super::container::items_to_component(&super::container::read_items(be.list("Items"), 27))?,
        "container_loot" => {
            let mut c = Compound::new();
            c.insert("loot_table", be.get("LootTable")?.clone());
            if let Some(seed) = be.get("LootTableSeed") {
                c.insert("seed", seed.clone());
            }
            Tag::Compound(c)
        }
        "banner_patterns" => be.get("patterns")?.clone(),
        "pot_decorations" => be.get("sherds")?.clone(),
        "bees" => be.get("bees")?.clone(),
        "note_block_sound" => be.get("note_block_sound")?.clone(),
        "profile" => be.get("profile")?.clone(),
        "item_name" => be.get("item_name")?.clone(),
        _ => return None,
    })
}

fn roll_table(t: &Value, ctx: &Ctx, out: &mut Vec<ItemStack>, depth: u8) {
    if depth > 8 {
        return;
    }
    let start = out.len();
    for pool in arr(&t["pools"]) {
        if !conditions(pool, ctx) {
            continue;
        }
        let pstart = out.len();
        let rolls = number(&pool["rolls"], ctx).max(0.0).floor() as u32;
        for _ in 0..rolls.min(64) {
            roll_pool(pool, ctx, out, depth);
        }
        apply_modifiers(&pool["modifier"], ctx, out, pstart);
        apply_modifiers(&pool["functions"], ctx, out, pstart);
    }
    apply_modifiers(&t["modifier"], ctx, out, start);
    apply_modifiers(&t["functions"], ctx, out, start);
}

/// One roll of a pool: expand composite entries, then pick one by weight.
fn roll_pool(pool: &Value, ctx: &Ctx, out: &mut Vec<ItemStack>, depth: u8) {
    let mut cands: Vec<&Value> = Vec::new();
    for e in arr(&pool["entries"]) {
        expand(e, ctx, &mut cands);
    }
    if cands.is_empty() {
        return;
    }
    let pick = if cands.len() == 1 {
        cands[0]
    } else {
        let w: Vec<u32> = cands.iter().map(|e| e["weight"].as_u64().unwrap_or(1).max(0) as u32).collect();
        let total: u32 = w.iter().sum();
        if total == 0 {
            return;
        }
        let mut r = fastrand::u32(0..total);
        let mut chosen = cands[0];
        for (e, &wi) in cands.iter().zip(&w) {
            if r < wi {
                chosen = e;
                break;
            }
            r -= wi;
        }
        chosen
    };
    produce(pick, ctx, out, depth);
}

/// Vanilla `LootPoolEntryContainer.expand`: returns false when the entry's conditions fail.
fn expand<'a>(e: &'a Value, ctx: &Ctx, cands: &mut Vec<&'a Value>) -> bool {
    if !conditions(e, ctx) {
        return false;
    }
    match strip(e["type"].as_str().unwrap_or("")) {
        "alternatives" => {
            for c in arr(&e["children"]) {
                if expand(c, ctx, cands) {
                    return true;
                }
            }
            false
        }
        "group" => {
            for c in arr(&e["children"]) {
                expand(c, ctx, cands);
            }
            true
        }
        "sequence" => {
            for c in arr(&e["children"]) {
                if !expand(c, ctx, cands) {
                    return false;
                }
            }
            true
        }
        "tag" if e["expand"].as_bool() == Some(true) => {
            // Each item in the tag is its own candidate: handled in produce by picking one.
            cands.push(e);
            true
        }
        _ => {
            cands.push(e);
            true
        }
    }
}

fn produce(e: &Value, ctx: &Ctx, out: &mut Vec<ItemStack>, depth: u8) {
    let start = out.len();
    match strip(e["type"].as_str().unwrap_or("")) {
        "item" => {
            if let Some(id) = e["name"].as_str().and_then(items::item_id) {
                out.push(ItemStack::new(id, 1));
            }
        }
        "loot_table" => match &e["value"] {
            Value::String(name) => {
                if let Some(t) = load("loot_table", name) {
                    roll_table(&t, ctx, out, depth + 1);
                }
            }
            inline @ Value::Object(_) => roll_table(inline, ctx, out, depth + 1),
            _ => {}
        },
        "tag" => {
            let tag = e["name"].as_str().unwrap_or("");
            let members: Vec<u16> = (0..items::ITEMS.len() as u16).filter(|&i| item_in_tag(i, tag)).collect();
            if e["expand"].as_bool() == Some(true) {
                if !members.is_empty() {
                    out.push(ItemStack::new(members[fastrand::usize(0..members.len())], 1));
                }
            } else {
                out.extend(members.into_iter().map(|i| ItemStack::new(i, 1)));
            }
        }
        _ => {} // empty, dynamic (block entity contents: not modelled yet)
    }
    apply_modifiers(&e["modifier"], ctx, out, start);
    apply_modifiers(&e["functions"], ctx, out, start);
}

// ---------- conditions ----------

/// The entry's `condition` (one or a list) / `conditions` all hold.
fn conditions(v: &Value, ctx: &Ctx) -> bool {
    [&v["condition"], &v["conditions"]].into_iter().all(|c| match c {
        Value::Null => true,
        Value::Array(l) => l.iter().all(|c| condition(c, ctx)),
        c => condition(c, ctx),
    })
}

fn condition(c: &Value, ctx: &Ctx) -> bool {
    let c = match c {
        // A reference to a predicate file, e.g. "minecraft:tool/can_silk_touch".
        Value::String(name) => return load("predicate", name).is_some_and(|p| condition(&p, ctx)),
        Value::Array(l) => return l.iter().all(|c| condition(c, ctx)),
        c => c,
    };
    let ty = c["type"].as_str().or(c["condition"].as_str()).unwrap_or("");
    match strip(ty) {
        "survives_explosion" => ctx.explosion_radius.is_none_or(|r| fastrand::f32() <= 1.0 / r.max(1.0)),
        "match_block" | "block_state_property" => {
            let Some(state) = ctx.block_state else { return false };
            let reg = blocks::registry();
            let block = reg.block_index(state);
            let names = &c["blocks"];
            let name_ok = match names {
                Value::Null => c["block"].as_str().is_none_or(|b| block_is(block, b)),
                Value::String(s) => block_is(block, s),
                Value::Array(l) => l.iter().filter_map(|b| b.as_str()).any(|b| block_is(block, b)),
                _ => false,
            };
            name_ok && state_matches(state, &c["state"]) && state_matches(state, &c["properties"])
        }
        "match_tool" => tool_matches(ctx.tool, &c["predicate"]),
        "any_of" | "alternative" => arr(&c["terms"]).iter().any(|t| condition(t, ctx)),
        "all_of" => arr(&c["terms"]).iter().all(|t| condition(t, ctx)),
        "inverted" => !condition(&c["term"], ctx),
        "table_bonus" => {
            let lvl = ctx.tool.map_or(0, |t| t.enchantment(strip(c["enchantment"].as_str().unwrap_or("")))) as usize;
            let ch = arr(&c["chances"]);
            let p = ch.get(lvl.min(ch.len().saturating_sub(1))).and_then(|v| v.as_f64()).unwrap_or(0.0);
            fastrand::f64() < p
        }
        "random_chance" => fastrand::f32() < number(&c["chance"], ctx),
        "random_chance_with_enchanted_bonus" => {
            let lvl = ctx.looting as f32;
            let p = if lvl > 0.0 { level_based(&c["enchanted_chance"], lvl) } else { number(&c["unenchanted_chance"], ctx) };
            fastrand::f32() < p
        }
        "killed_by_player" => ctx.killed_by_player,
        "value_check" => {
            let v = number(&c["value"], ctx);
            range_ok(v as f64, &c["range"])
        }
        // Entity, damage, location, weather and time checks need a world context the block
        // and entity drop paths do not provide yet; they fail closed like a missing entity.
        _ => false,
    }
}

fn block_is(block: u16, name: &str) -> bool {
    if let Some(tag) = name.strip_prefix('#') {
        return items::tags().block(tag).is_some_and(|b| b.contains(block));
    }
    let reg = blocks::registry();
    reg.block(name).is_some_and(|b| reg.block_index(b.default) == block)
}

fn item_in_tag(item: u16, tag: &str) -> bool {
    items::tags().item(tag).is_some_and(|b| b.contains(item))
}

fn item_is(item: u16, name: &str) -> bool {
    match name.strip_prefix('#') {
        Some(tag) => item_in_tag(item, tag),
        None => items::item_id(name) == Some(item),
    }
}

fn state_matches(state: u16, props: &Value) -> bool {
    let Value::Object(m) = props else { return true };
    let reg = blocks::registry();
    m.iter().all(|(k, want)| {
        let Some(have) = reg.prop(state, k) else { return false };
        match want {
            Value::String(s) => have == s,
            Value::Number(n) => have == n.to_string(),
            Value::Bool(b) => have == b.to_string(),
            Value::Object(_) => have.parse::<f64>().is_ok_and(|v| range_ok(v, want)),
            _ => false,
        }
    })
}

fn tool_matches(tool: Option<&ItemStack>, p: &Value) -> bool {
    let Some(t) = tool.filter(|t| !t.is_empty()) else { return false };
    let items_ok = match &p["items"] {
        Value::Null => true,
        Value::String(s) => item_is(t.id, s),
        Value::Array(l) => l.iter().filter_map(|v| v.as_str()).any(|s| item_is(t.id, s)),
        _ => false,
    };
    if !items_ok || !range_ok(t.count as f64, &p["count"]) {
        return false;
    }
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        for want in arr(&p["predicates"][key]) {
            let names: Vec<&str> = match &want["enchantments"] {
                Value::String(s) => vec![s.as_str()],
                Value::Array(l) => l.iter().filter_map(|v| v.as_str()).collect(),
                _ => vec![],
            };
            let ok = names.iter().any(|n| {
                let lvl = t.enchantment(strip(n));
                lvl > 0 && range_ok(lvl as f64, &want["levels"])
            });
            if !ok {
                return false;
            }
        }
    }
    true
}

fn range_ok(v: f64, r: &Value) -> bool {
    match r {
        Value::Null => true,
        Value::Number(n) => n.as_f64() == Some(v),
        Value::Object(m) => m.get("min").and_then(|x| x.as_f64()).is_none_or(|mn| v >= mn) && m.get("max").and_then(|x| x.as_f64()).is_none_or(|mx| v <= mx),
        _ => true,
    }
}

// ---------- numbers ----------

fn number(v: &Value, ctx: &Ctx) -> f32 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::Object(m) => {
            let ty = m.get("type").and_then(|t| t.as_str()).map(strip);
            match ty {
                Some("constant") => number(&v["value"], ctx),
                Some("binomial") => {
                    let n = number(&v["n"], ctx).max(0.0) as u32;
                    let p = number(&v["p"], ctx);
                    (0..n.min(1024)).filter(|_| fastrand::f32() < p).count() as f32
                }
                Some("uniform") | None => {
                    let (lo, hi) = (number(&v["min"], ctx), number(&v["max"], ctx));
                    if hi <= lo { lo } else { lo + fastrand::f32() * (hi - lo) }
                }
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}

fn int_range(v: &Value, ctx: &Ctx) -> i32 {
    // Integer providers round uniform draws down to whole numbers within [min, max].
    match v {
        Value::Object(m) if m.get("type").and_then(|t| t.as_str()).map(strip).is_none_or(|t| t == "uniform") && m.contains_key("min") => {
            let (lo, hi) = (number(&v["min"], ctx).round() as i32, number(&v["max"], ctx).round() as i32);
            if hi <= lo { lo } else { fastrand::i32(lo..=hi) }
        }
        _ => number(v, ctx).round() as i32,
    }
}

/// Enchantment level-based value: `{"type":"linear","base":..,"per_level_above_first":..}`.
fn level_based(v: &Value, lvl: f32) -> f32 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::Object(m) => match m.get("type").and_then(|t| t.as_str()).map(strip) {
            Some("linear") => {
                let base = v["base"].as_f64().unwrap_or(0.0) as f32;
                base + v["per_level_above_first"].as_f64().unwrap_or(0.0) as f32 * (lvl - 1.0)
            }
            _ => 0.0,
        },
        _ => 0.0,
    }
}

// ---------- modifiers (loot functions) ----------

fn apply_modifiers(m: &Value, ctx: &Ctx, out: &mut Vec<ItemStack>, start: usize) {
    match m {
        Value::Null => {}
        Value::Array(l) => {
            for f in l {
                apply_modifiers(f, ctx, out, start);
            }
        }
        Value::String(name) => {
            if let Some(f) = load("item_modifier", name) {
                apply_modifiers(&f, ctx, out, start);
            }
        }
        f => {
            if !conditions(f, ctx) {
                return;
            }
            let ty = strip(f["type"].as_str().or(f["function"].as_str()).unwrap_or(""));
            let mut i = start;
            while i < out.len() {
                let keep = modify(ty, f, ctx, &mut out[i]);
                if keep && !out[i].is_empty() {
                    i += 1;
                } else {
                    out.remove(i);
                }
            }
        }
    }
}

/// Apply one function to one stack. False drops the stack.
fn modify(ty: &str, f: &Value, ctx: &Ctx, s: &mut ItemStack) -> bool {
    match ty {
        "set_count" => {
            let n = int_range(&f["count"], ctx);
            let n = if f["add"].as_bool() == Some(true) { s.count as i32 + n } else { n };
            s.count = n.clamp(0, s.max_stack() as i32) as u8;
        }
        "explosion_decay" => {
            if let Some(r) = ctx.explosion_radius {
                let p = 1.0 / r.max(1.0);
                s.count = (0..s.count).filter(|_| fastrand::f32() <= p).count() as u8;
            }
        }
        "apply_bonus" => {
            let lvl = ctx.tool.map_or(0, |t| t.enchantment(strip(f["enchantment"].as_str().unwrap_or("")))) as i32;
            let c = s.count as i32;
            let n = match strip(f["formula"].as_str().unwrap_or("")) {
                "ore_drops" => {
                    if lvl > 0 {
                        c * (fastrand::i32(0..lvl + 2) - 1).max(0) + c
                    } else {
                        c
                    }
                }
                "uniform_bonus_count" => {
                    let m = f["parameters"]["bonusMultiplier"].as_f64().unwrap_or(1.0) as i32;
                    c + fastrand::i32(0..=(m * lvl).max(0))
                }
                "binomial_with_bonus_count" => {
                    let extra = f["parameters"]["extra"].as_i64().unwrap_or(0) as i32;
                    let p = f["parameters"]["probability"].as_f64().unwrap_or(0.5);
                    c + (0..(lvl + extra).max(0)).filter(|_| fastrand::f64() < p).count() as i32
                }
                _ => c,
            };
            s.count = n.clamp(0, s.max_stack() as i32) as u8;
        }
        "limit_count" => {
            let l = &f["limit"];
            let (lo, hi) = match l {
                Value::Number(n) => (0, n.as_i64().unwrap_or(64) as i32),
                _ => (l["min"].as_i64().map_or(0, |v| v as i32), l["max"].as_i64().map_or(i32::MAX, |v| v as i32)),
            };
            s.count = (s.count as i32).clamp(lo, hi).clamp(0, 255) as u8;
        }
        "enchanted_count_increase" | "looting_enchant" => {
            if ctx.looting > 0 {
                let add = (number(&f["count"], ctx) * ctx.looting as f32).round() as i32;
                let lim = f["limit"].as_i64().unwrap_or(0) as i32;
                let mut n = s.count as i32 + add;
                if lim > 0 {
                    n = n.min(lim);
                }
                s.count = n.clamp(0, s.max_stack() as i32) as u8;
            }
        }
        "set_damage" => {
            let max = s.max_damage();
            if max > 0 {
                let frac = number(&f["damage"], ctx);
                let cur = 1.0 - s.damage() as f32 / max as f32;
                let left = if f["add"].as_bool() == Some(true) { cur + frac } else { frac }.clamp(0.0, 1.0);
                s.set_damage(((1.0 - left) * max as f32).floor() as u16);
            }
        }
        "copy_state" => {
            if let Some(state) = ctx.block_state {
                let reg = blocks::registry();
                let mut c = Compound::new();
                for p in arr(&f["properties"]) {
                    if let Some(k) = p.as_str() {
                        if let Some(v) = reg.prop(state, k) {
                            c.insert(k, Tag::String(v.to_string()));
                        }
                    }
                }
                if !c.0.is_empty() {
                    s.set_component("block_state", Tag::Compound(c));
                }
            }
        }
        "copy_components" => {
            if let (Some(be), Some("block_entity")) = (ctx.block_entity, f["source"].as_str()) {
                for n in arr(&f["include"]) {
                    let Some(n) = n.as_str().map(strip) else { continue };
                    if let Some(v) = block_entity_component(be, n) {
                        s.set_component(n, v);
                    }
                }
            }
        }
        // Smelting, random enchantments, names and potions arrive with furnaces and
        // enchanting.
        _ => {}
    }
    true
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a.as_slice())
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> u16 {
        blocks::registry().block(name).unwrap().default
    }
    fn tool(name: &str) -> ItemStack {
        ItemStack::new(items::item_id(name).unwrap(), 1)
    }

    #[test]
    fn block_loot() {
        let stone = block_drops(state("stone"), Some(&tool("wooden_pickaxe")));
        assert_eq!(stone, vec![ItemStack::new(items::item_id("cobblestone").unwrap(), 1)]);
        let ore = block_drops(state("diamond_ore"), Some(&tool("iron_pickaxe")));
        assert_eq!(ore, vec![ItemStack::new(items::item_id("diamond").unwrap(), 1)]);
        // Silk touch keeps the ore block.
        let mut silk = tool("iron_pickaxe");
        let mut e = Compound::new();
        e.insert("minecraft:silk_touch", Tag::Int(1));
        silk.set_component("enchantments", Tag::Compound(e));
        let ore = block_drops(state("diamond_ore"), Some(&silk));
        assert_eq!(ore[0].id, items::item_id("diamond_ore").unwrap());
        // Grown wheat drops wheat plus 1..=4 seeds; young wheat only a seed.
        let reg = blocks::registry();
        let ripe = reg.with_prop(state("wheat"), "age", "7");
        let d = block_drops(ripe, None);
        assert!(d.iter().any(|s| s.id == items::item_id("wheat").unwrap()));
        let young = block_drops(state("wheat"), None);
        assert_eq!(young, vec![ItemStack::new(items::item_id("wheat_seeds").unwrap(), 1)]);
        // Wall torches use the torch table.
        assert_eq!(block_drops(state("wall_torch"), None)[0].id, items::item_id("torch").unwrap());
        // Grass blocks drop dirt; tall grass needs shears or drops seeds sometimes.
        assert_eq!(block_drops(state("grass_block"), None)[0].id, items::item_id("dirt").unwrap());
        assert_eq!(block_drops(state("short_grass"), Some(&tool("shears")))[0].id, items::item_id("short_grass").unwrap());
        // Four candles drop four.
        let c4 = reg.with_prop(state("candle"), "candles", "4");
        assert_eq!(block_drops(c4, None)[0].count, 4);
        // Glass needs silk touch.
        assert!(block_drops(state("glass"), None).is_empty());
    }
}
