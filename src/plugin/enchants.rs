//! Enchantments of plugins' own (`content.enchantments` in the plugin API).
//!
//! The game reads enchantments from data packs, so a plugin's become files of its pack: the
//! enchantment itself, a tag of the items that take it, one of the enchantments it does not go
//! together with, and its place in the game's tags that say where enchantments turn up. From
//! there on they are what any data pack's are, on both editions.
//!
//! Only plugins' items need more: they share one item of the game's, which no tag can tell
//! apart. Which of them an enchantment fits is kept here, and `Ench::fits` asks.

use super::{AttributeChange, CustomEnchantment, EnchantmentFound, EquipmentSlot};
use crate::data::items;
use crate::game::item::ItemStack;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The most enchantments one plugin can have.
const MOST: usize = 256;

/// Which of plugins' items an enchantment of theirs fits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fits {
    /// The enchantment's id, `runes:ember`.
    pub id: String,
    /// Plugins' items, and tags (with their `#`), in which such items can be too.
    takes: Vec<String>,
    /// Of those the ones an enchanting table gives it to (None: all).
    at_table: Option<Vec<String>>,
}

static FITS: OnceLock<BTreeMap<String, Fits>> = OnceLock::new();

/// Settle them, once, before anybody asks.
pub fn install(list: Vec<Fits>) {
    if !list.is_empty() && FITS.set(list.into_iter().map(|f| (f.id.clone(), f)).collect()).is_err() {
        log::error!("the plugins' enchantments were already in place");
    }
}

/// Whether they are the ones the server started with.
pub fn same(list: &[Fits]) -> bool {
    let have = FITS.get();
    have.map_or(0, BTreeMap::len) == list.len() && list.iter().all(|f| have.is_some_and(|h| h.get(&f.id) == Some(f)))
}

/// Whether an enchantment (`runes:ember`) is for this item of a plugin's own, at an enchanting
/// table or at all.
pub fn fits(enchantment: &str, s: &ItemStack, at_table: bool) -> bool {
    let (Some(f), Some(own)) = (FITS.get().and_then(|f| f.get(enchantment)), super::content::item_id_of(s)) else { return false };
    let among = |list: &[String]| list.iter().any(|x| x == own || x.starts_with('#') && s.in_tag(x));
    among(&f.takes) && (!at_table || f.at_table.as_deref().is_none_or(among))
}

/// The data pack files that make one plugin's enchantments, by their paths. `notes` gets a line
/// for each one that is left out. Nobody finds those of a plugin that does not `run`, and they
/// do nothing, but what has them keeps them. `has_tag`: whether there is such an item tag.
pub fn files(
    plugin: &str,
    list: Vec<CustomEnchantment>,
    names: &super::languages::Names,
    run: bool,
    has_tag: impl Fn(&str) -> bool,
    notes: &mut Vec<String>,
) -> (Vec<(String, Value)>, Vec<Fits>) {
    let mut files: Vec<(String, Value)> = Vec::new();
    let mut fits: Vec<Fits> = Vec::new();
    let mut found: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    if list.len() > MOST {
        notes.push(format!("{plugin} has {} enchantments: only the first {MOST} count", list.len()));
    }
    for e in list.into_iter().take(MOST) {
        let id = format!("{plugin}:{}", e.name);
        if let Some(why) = problem(&e, &has_tag).or_else(|| fits.iter().any(|f| f.id == id).then(|| "there is another one of that name".into())) {
            notes.push(format!("the enchantment {id} is left out: {why}"));
            continue;
        }
        let (takes, own) = items_of(plugin, &e.name, "enchantable", &e.fits, &mut files);
        let table = e.at_table.as_ref().map(|t| items_of(plugin, &e.name, "at_enchanting_table", t, &mut files));
        let cost = |more: u16| json!({"base": e.cost as i64 + more as i64, "per_level_above_first": e.cost_per_level});
        let slots: Vec<&str> = if e.works_in.is_empty() { vec!["any"] } else { e.works_in.iter().map(|s| slot(*s)).collect() };
        let mut j = json!({
            "description": names.shown_json("enchantment", &id, &e.display_name),
            "supported_items": takes,
            "weight": e.weight,
            "max_level": e.max_level,
            "min_cost": cost(0),
            "max_cost": cost(e.cost_span),
            "anvil_cost": e.anvil_cost,
            "slots": slots,
        });
        if let Some((primary, _)) = &table {
            j["primary_items"] = primary.clone();
        }
        if !e.excludes.is_empty() {
            // (What is not there, of a plugin that is not, is nobody's concern.)
            for x in e.excludes.iter().map(|x| namespaced(x)) {
                if x.strip_prefix("minecraft:").is_some_and(|name| items::datapack_json(&format!("enchantment/{name}")).is_none()) {
                    notes.push(format!("the enchantment {id} does not go together with one that is not there: {}", super::near::of("enchantment", &x, "enchantment")));
                }
            }
            let values: Vec<Value> = e.excludes.iter().map(|x| json!({"id": namespaced(x), "required": false})).collect();
            files.push((format!("{plugin}/tags/enchantment/not_with/{}.json", e.name), json!({"values": values})));
            j["exclusive_set"] = json!(format!("#{plugin}:not_with/{}", e.name));
        }
        if run {
            let effects = effects(&id, &e);
            if !effects.is_empty() {
                j["effects"] = Value::Object(effects);
            }
        }
        for tag in tags(&e, run) {
            found.entry(tag).or_default().push(id.clone());
        }
        files.push((format!("{plugin}/enchantment/{}.json", e.name), j));
        fits.push(Fits { id, takes: own, at_table: table.map(|t| t.1) });
    }
    files.extend(found.into_iter().map(|(tag, ids)| (format!("minecraft/tags/enchantment/{tag}.json"), json!({"values": ids}))));
    (files, fits)
}

/// Items as an enchantment's file has them, and those of them only `Fits` can tell apart. Items
/// and tags do not go together in one list there, so a tag of its own holds them.
fn items_of(plugin: &str, name: &str, what: &str, list: &[String], files: &mut Vec<(String, Value)>) -> (Value, Vec<String>) {
    let (own, vanilla): (Vec<String>, Vec<String>) = list.iter().map(|x| namespaced(x)).partition(|x| !x.starts_with('#') && !x.starts_with("minecraft:"));
    let own = own.into_iter().chain(vanilla.iter().filter(|x| x.starts_with('#')).cloned()).collect();
    if vanilla.is_empty() {
        return (json!([]), own);
    }
    files.push((format!("{plugin}/tags/item/{what}/{name}.json"), json!({"values": vanilla})));
    (json!(format!("#{plugin}:{what}/{name}")), own)
}

/// The game's tags it goes into.
fn tags(e: &CustomEnchantment, run: bool) -> Vec<&'static str> {
    let f = if run { e.found } else { EnchantmentFound::empty() };
    let mut out = Vec::new();
    let mut when = |yes: bool, tag: &'static str| {
        if yes {
            out.push(tag);
        }
    };
    when(f.contains(EnchantmentFound::TABLE), "in_enchanting_table");
    when(f.contains(EnchantmentFound::LOOT), "on_random_loot");
    when(f.contains(EnchantmentFound::TRADES), "tradeable");
    when(f.contains(EnchantmentFound::TRADES) && !f.contains(EnchantmentFound::TABLE), "double_trade_price");
    when(f.contains(EnchantmentFound::GEAR), "on_mob_spawn_equipment");
    when(f.contains(EnchantmentFound::GEAR), "on_traded_equipment");
    when(e.curse, "curse");
    out
}

/// Its effects as a data pack has them: what the plugin wrote, and its attributes.
fn effects(id: &str, e: &CustomEnchantment) -> serde_json::Map<String, Value> {
    let mut all = e.effects.as_deref().and_then(|t| serde_json::from_str::<Value>(t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if e.attributes.is_empty() {
        return all;
    }
    // (The file may have the key with or without the game's name in front.)
    let mut list = ["minecraft:attributes", "attributes"].iter().find_map(|k| all.remove(*k)).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let (plugin, name) = id.split_once(':').unwrap_or(("", id));
    for (i, a) in e.attributes.iter().enumerate() {
        list.push(json!({
            // Two changes to one attribute are told apart by this.
            "id": format!("{plugin}:enchantment.{name}.{i}"),
            "attribute": namespaced(&a.attribute),
            "operation": match a.change {
                AttributeChange::Add => "add_value",
                AttributeChange::AddShare => "add_multiplied_base",
                AttributeChange::Multiply => "add_multiplied_total",
            },
            "amount": {"type": "minecraft:linear", "base": a.amount, "per_level_above_first": a.per_level},
        }));
    }
    all.insert("minecraft:attributes".into(), Value::Array(list));
    all
}

fn slot(s: EquipmentSlot) -> &'static str {
    match s {
        EquipmentSlot::MainHand => "mainhand",
        EquipmentSlot::OffHand => "offhand",
        EquipmentSlot::Feet => "feet",
        EquipmentSlot::Legs => "legs",
        EquipmentSlot::Chest => "chest",
        EquipmentSlot::Head => "head",
    }
}

/// `sharpness` as `minecraft:sharpness`, `#swords` as `#minecraft:swords`.
fn namespaced(id: &str) -> String {
    let (hash, name) = id.strip_prefix('#').map_or(("", id), |n| ("#", n));
    if name.contains(':') { id.to_string() } else { format!("{hash}minecraft:{name}") }
}

/// What is wrong with an enchantment, if anything.
fn problem(e: &CustomEnchantment, has_tag: impl Fn(&str) -> bool) -> Option<String> {
    let good_name = !e.name.is_empty() && e.name.len() <= 64 && e.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let valid = |id: &str| crate::command::reader::valid_id(id.trim_start_matches('#')).is_some();
    let bad_item = |x: &String| {
        let x = namespaced(x);
        if !valid(&x) {
            return Some(format!("\"{x}\" is no id"));
        }
        if x.starts_with('#') {
            return (!has_tag(&x)).then(|| format!("there is no item tag {x}"));
        }
        // (Plugins' items are only known later, and one may be there only with another plugin.)
        let vanilla = x.strip_prefix("minecraft:")?;
        items::item_id(vanilla).is_none_or(|i| i == 0).then(|| {
            // (`sword` is no item: all swords are `#minecraft:swords`.)
            let all = [format!("#minecraft:enchantable/{vanilla}"), format!("#minecraft:{vanilla}s"), format!("#minecraft:{vanilla}")].into_iter().find(|tag| has_tag(tag));
            let why = format!("there is no item {x}");
            all.map_or_else(|| super::near::not_item(why.clone(), &x), |tag| format!("{why}: did you mean {tag}?"))
        })
    };
    if !good_name {
        return Some("its name must be 1 to 64 lowercase letters, digits and _".into());
    }
    if e.display_name.trim().is_empty() || e.display_name.chars().count() > 64 {
        return Some("the name players see must be 1 to 64 characters".into());
    }
    if e.max_level == 0 {
        return Some("its highest level must be 1 or more".into());
    }
    if !(1..=1024).contains(&e.weight) {
        return Some(format!("its weight is {}, not 1 to 1024", e.weight));
    }
    if e.fits.is_empty() || e.fits.len() > 256 || e.at_table.as_ref().is_some_and(|t| t.len() > 256) {
        return Some("it must fit 1 to 256 items or tags".into());
    }
    if let Some(why) = e.fits.iter().chain(e.at_table.iter().flatten()).find_map(bad_item) {
        return Some(why);
    }
    if let Some(x) = e.excludes.iter().find(|x| !valid(&namespaced(x))) {
        return Some(format!("\"{x}\", with which it does not go together, is no id"));
    }
    for a in &e.attributes {
        if super::mobs::attribute(&a.attribute).is_none() {
            return Some(super::near::attribute(&a.attribute));
        }
        if !a.amount.is_finite() || !a.per_level.is_finite() {
            return Some(format!("by how much it changes {} is no number", a.attribute));
        }
    }
    if let Some(text) = &e.effects {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(_)) => {}
            Ok(_) => return Some("its effects are no JSON object ({...})".into()),
            Err(err) => return Some(format!("its effects are no JSON: {err}")),
        }
    }
    None
}
