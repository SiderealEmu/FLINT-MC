//! Enchantments: the data-pack definitions (costs, weights, which items they fit, which
//! exclude each other), vanilla's enchanting-table selection (`EnchantmentHelper`) with
//! Java's random number generator so the same seed gives the same offers as vanilla, and
//! helpers to read and write an item's enchantments.

use super::item::ItemStack;
use crate::data::reloaded::Reloaded;
use crate::data::items::{self, tags};
use crate::nbt::{Compound, Tag};
use crate::text::Text;

/// Which items an enchantment applies to: an item tag or a list of items.
enum ItemSet {
    Tag(&'static items::Bits),
    Items(Vec<u16>),
}

impl ItemSet {
    fn parse(v: Option<&serde_json::Value>) -> Option<ItemSet> {
        match v? {
            serde_json::Value::String(s) if s.starts_with('#') => tags().item(s).map(ItemSet::Tag),
            serde_json::Value::String(s) => Some(ItemSet::Items(items::item_id(s.strip_prefix("minecraft:").unwrap_or(s)).into_iter().collect())),
            serde_json::Value::Array(a) => Some(ItemSet::Items(
                a.iter().filter_map(|x| x.as_str()).filter_map(|s| items::item_id(s.strip_prefix("minecraft:").unwrap_or(s))).collect(),
            )),
            _ => None,
        }
    }

    fn contains(&self, id: u16) -> bool {
        match self {
            ItemSet::Tag(b) => b.contains(id),
            ItemSet::Items(v) => v.contains(&id),
        }
    }
}

pub struct Ench {
    /// Name without the namespace ("sharpness").
    pub key: &'static str,
    /// Java network id (registry order).
    pub id: u16,
    pub max_level: u8,
    pub weight: u16,
    pub anvil_cost: u16,
    min_cost: (i32, i32),
    max_cost: (i32, i32),
    supported: ItemSet,
    primary: Option<ItemSet>,
    exclusive: Vec<u16>,
    /// What a data pack or a plugin calls it.
    own_name: Option<serde_json::Value>,
}

impl Ench {
    /// What it is called.
    pub fn name(&self) -> Text {
        // A data pack's enchantment names itself.
        self.own_name.as_ref().map(super::component_format::file_text).unwrap_or_else(|| Text::key(&format!("enchantment.minecraft.{}", self.key)))
    }

    /// Vanilla `Enchantment.getFullname`.
    pub fn full_name(&self, level: i32) -> Text {
        let mut name = self.name();
        if !matches!(&name.0, crate::nbt::Tag::Compound(c) if c.get("color").is_some()) {
            name = name.color(if is_curse(self.id) { "red" } else { "gray" });
        }
        if level != 1 || self.max_level != 1 {
            name = name.append(Text::plain(" ")).append(Text::key(&format!("enchantment.level.{level}")));
        }
        name
    }

    pub fn min_cost(&self, level: i32) -> i32 {
        self.min_cost.0 + self.min_cost.1 * (level - 1)
    }

    pub fn max_cost(&self, level: i32) -> i32 {
        self.max_cost.0 + self.max_cost.1 * (level - 1)
    }

    /// `Enchantment.canEnchant` / `isSupportedItem`, of a stack's `enchants_as`.
    pub fn supports(&self, item: u16) -> bool {
        self.supported.contains(item)
    }

    /// `isPrimaryItem`: what the enchanting table offers it for.
    pub fn primary(&self, item: u16) -> bool {
        self.supports(item) && self.primary.as_ref().is_none_or(|p| p.contains(item))
    }

    /// Whether a stack takes it. (Plugins' items are told apart by more than their number.)
    pub fn fits(&self, s: &ItemStack) -> bool {
        self.supports(s.enchants_as()) || self.is_new() && crate::plugin::enchants::fits(self.key, s, false)
    }

    /// Whether the enchanting table offers it for a stack.
    pub fn fits_at_table(&self, s: &ItemStack) -> bool {
        self.primary(s.enchants_as()) || self.is_new() && crate::plugin::enchants::fits(self.key, s, true)
    }

    /// Whether a data pack or a plugin brought it.
    fn is_new(&self) -> bool {
        self.key.contains(':')
    }
}

/// Every enchantment, indexed by Java network id.
pub fn all() -> &'static [Ench] {
    static E: Reloaded<Vec<Ench>> = Reloaded::new();
    E.get_or_init(|| {
        let names = crate::data::java_registry("enchantment");
        let mut out: Vec<Ench> = Vec::with_capacity(names.len());
        let mut exclusive_raw: Vec<Option<serde_json::Value>> = Vec::new();
        for (i, &name) in names.iter().enumerate() {
            let key = name.strip_prefix("minecraft:").unwrap_or(name);
            let j = items::datapack_json(&format!("enchantment/{key}")).unwrap_or_default();
            let cost = |k: &str| {
                let c = &j[k];
                (c["base"].as_i64().unwrap_or(1) as i32, c["per_level_above_first"].as_i64().unwrap_or(0) as i32)
            };
            out.push(Ench {
                key,
                id: i as u16,
                max_level: j["max_level"].as_u64().unwrap_or(1).clamp(1, 255) as u8,
                weight: j["weight"].as_u64().unwrap_or(1) as u16,
                anvil_cost: j["anvil_cost"].as_u64().unwrap_or(1) as u16,
                min_cost: cost("min_cost"),
                max_cost: cost("max_cost"),
                supported: ItemSet::parse(j.get("supported_items")).unwrap_or(ItemSet::Items(Vec::new())),
                primary: ItemSet::parse(j.get("primary_items")),
                exclusive: Vec::new(),
                own_name: j.get("description").filter(|_| crate::data::start_files::has(&format!("enchantment/{key}"))).cloned(),
            });
            exclusive_raw.push(j.get("exclusive_set").cloned());
        }
        let ids: Vec<&str> = out.iter().map(|e| e.key).collect();
        for (e, raw) in out.iter_mut().zip(exclusive_raw) {
            e.exclusive = match raw {
                Some(serde_json::Value::String(s)) => resolve(&s, &ids),
                Some(serde_json::Value::Array(a)) => a.iter().filter_map(|x| x.as_str()).flat_map(|s| resolve(s, &ids)).collect(),
                _ => Vec::new(),
            };
        }
        out
    })
}

/// A `#tag` or a single enchantment id, as network ids in tag order.
fn resolve(s: &str, ids: &[&str]) -> Vec<u16> {
    let strip = |x: &str| x.strip_prefix("minecraft:").unwrap_or(x).to_string();
    match s.strip_prefix('#') {
        Some(t) => {
            let mut out = Vec::new();
            tag_into(&strip(t), ids, &mut out, 0);
            out
        }
        None => ids.iter().position(|&k| k == strip(s)).map(|i| vec![i as u16]).unwrap_or_default(),
    }
}

fn tag_into(name: &str, ids: &[&str], out: &mut Vec<u16>, depth: u8) {
    if depth > 8 {
        return;
    }
    let Some(j) = items::datapack_json(&format!("tags/enchantment/{name}")) else { return };
    for v in j["values"].as_array().into_iter().flatten() {
        let s = match v {
            serde_json::Value::String(s) => s.as_str(),
            serde_json::Value::Object(o) => o.get("id").and_then(|x| x.as_str()).unwrap_or(""),
            _ => "",
        };
        if let Some(t) = s.strip_prefix('#') {
            tag_into(t.strip_prefix("minecraft:").unwrap_or(t), ids, out, depth + 1);
        } else if let Some(i) = ids.iter().position(|&k| k == s.strip_prefix("minecraft:").unwrap_or(s)) {
            if !out.contains(&(i as u16)) {
                out.push(i as u16);
            }
        }
    }
}

/// An enchantment tag ("in_enchanting_table", "curse"...) as network ids, in tag order.
pub fn tag(name: &str) -> &'static [u16] {
    static T: Reloaded<std::sync::Mutex<std::collections::HashMap<String, &'static [u16]>>> = Reloaded::new();
    let m = T.get_or_init(Default::default);
    let mut g = m.lock().unwrap();
    if let Some(v) = g.get(name) {
        return v;
    }
    let ids: Vec<&str> = all().iter().map(|e| e.key).collect();
    let v: &'static [u16] = Box::leak(resolve(&format!("#{name}"), &ids).into_boxed_slice());
    g.insert(name.to_string(), v);
    v
}

pub fn by_key(key: &str) -> Option<&'static Ench> {
    let k = key.strip_prefix("minecraft:").unwrap_or(key);
    all().iter().find(|e| e.key == k)
}

pub fn is_curse(id: u16) -> bool {
    tag("curse").contains(&id)
}

/// `Enchantment.areCompatible`.
pub fn compatible(a: u16, b: u16) -> bool {
    let e = all();
    a != b && !e[a as usize].exclusive.contains(&b) && !e[b as usize].exclusive.contains(&a)
}

// ---------- an item's enchantments ----------

/// The component an item keeps its enchantments in (`EnchantmentHelper.getComponentType`).
pub fn component_of(s: &ItemStack) -> &'static str {
    if s.info().name == "enchanted_book" { "stored_enchantments" } else { "enchantments" }
}

/// Enchantments in a component, as (network id, level), in saved order.
pub fn read(s: &ItemStack, component: &str) -> Vec<(u16, i32)> {
    let Some(Tag::Compound(c)) = s.component(component) else { return Vec::new() };
    let levels = c.compound("levels").unwrap_or(c);
    levels.0.iter().filter_map(|(k, v)| Some((by_key(k)?.id, v.as_i64()?.clamp(1, 255) as i32))).collect()
}

/// `EnchantmentHelper.getItemEnchantmentLevel`, of vanilla's enchantments and data packs'.
pub fn level(s: &ItemStack, key: &str) -> i32 {
    fn plain(k: &str) -> &str {
        k.strip_prefix("minecraft:").unwrap_or(k)
    }
    // (Asked at every drop of a block, so nothing is put together: `read(s, "enchantments")`.)
    let Some(Tag::Compound(c)) = s.component("enchantments") else { return 0 };
    let levels = c.compound("levels").unwrap_or(c);
    let found = levels.0.iter().find_map(|(k, v)| v.as_i64().filter(|_| plain(k) == plain(key)));
    found.filter(|_| by_key(key).is_some()).map_or(0, |l| l.clamp(1, 255) as i32)
}

/// `getEnchantmentsForCrafting`: the item's own enchantments (stored ones for a book).
pub fn for_crafting(s: &ItemStack) -> Vec<(u16, i32)> {
    read(s, component_of(s))
}

/// Replace an item's enchantments in a component (an empty list removes it).
pub fn write(s: &mut ItemStack, component: &str, list: &[(u16, i32)]) {
    if list.is_empty() {
        s.remove_component(component);
        return;
    }
    let e = all();
    let mut c = Compound::new();
    for &(id, lvl) in list {
        c.insert(crate::data::start_files::full(e[id as usize].key), Tag::Int(lvl.clamp(1, 255)));
    }
    s.set_component(component, Tag::Compound(c));
}

/// `EnchantmentHelper.hasAnyEnchantments`.
pub fn has_any(s: &ItemStack) -> bool {
    !read(s, "enchantments").is_empty() || !read(s, "stored_enchantments").is_empty()
}

/// `ItemStack.isEnchantable`: enchantable and not enchanted yet.
pub fn is_enchantable(s: &ItemStack) -> bool {
    s.enchantability() > 0 && read(s, "enchantments").is_empty()
}

/// `ItemStack.enchant`: add an enchantment, keeping the higher level.
pub fn upgrade(list: &mut Vec<(u16, i32)>, id: u16, level: i32) {
    if level <= 0 {
        return;
    }
    match list.iter_mut().find(|(e, _)| *e == id) {
        Some((_, l)) => *l = (*l).max(level),
        None => list.push((id, level)),
    }
}

// ---------- Java's random number generator ----------

/// `java.util.Random` / vanilla's `LegacyRandomSource`.
#[derive(Clone, Debug)]
pub struct JavaRandom(u64);

impl Default for JavaRandom {
    fn default() -> JavaRandom {
        JavaRandom::new(0)
    }
}

impl JavaRandom {
    /// `Entity.setSynchronizedRandomSeed`: what the server and every client draw alike for an
    /// entity in this tick.
    pub fn synced(uuid: uuid::Uuid, game_time: u64) -> JavaRandom {
        JavaRandom::new(uuid.as_u128() as u64 as i64 ^ game_time as i64)
    }

    pub fn new(seed: i64) -> JavaRandom {
        let mut r = JavaRandom(0);
        r.set_seed(seed);
        r
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.0 = (seed as u64 ^ 0x5DEECE66D) & ((1 << 48) - 1);
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i64 as i32
    }

    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if bound & (bound - 1) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }

    pub fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }

    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * (1.0 / (1 << 24) as f32)
    }
}

/// What loot and enchanting draw from: a seed's own generator or one of the world's random
/// sequences.
pub trait Draw {
    fn below(&mut self, bound: i32) -> i32;
    fn float(&mut self) -> f32;
    fn flip(&mut self) -> bool;
}

impl Draw for JavaRandom {
    fn below(&mut self, bound: i32) -> i32 {
        self.next_int(bound)
    }
    fn float(&mut self) -> f32 {
        self.next_float()
    }
    fn flip(&mut self) -> bool {
        self.next_bool()
    }
}

impl Draw for crate::world::worldgen::rand::Random {
    fn below(&mut self, bound: i32) -> i32 {
        if bound <= 0 { 0 } else { self.next_int_bound(bound) }
    }
    fn float(&mut self) -> f32 {
        self.next_float()
    }
    fn flip(&mut self) -> bool {
        self.next_bool()
    }
}

// ---------- the enchanting table ----------

/// `EnchantmentHelper.getEnchantmentCost`.
pub fn table_cost(rng: &mut JavaRandom, slot: usize, bookcases: i32, item: &ItemStack) -> i32 {
    if item.enchantability() == 0 {
        return 0;
    }
    let b = bookcases.min(15);
    let selected = rng.next_int(8) + 1 + (b >> 1) + rng.next_int(b + 1);
    match slot {
        0 => (selected / 3).max(1),
        1 => selected * 2 / 3 + 1,
        _ => selected.max(b * 2),
    }
}

/// `getAvailableEnchantmentResults`: the highest level of each enchantment that `value`
/// reaches.
pub fn available(value: i32, item: &ItemStack, pool: &[u16]) -> Vec<(u16, i32)> {
    let book = item.info().name == "book";
    let e = all();
    let mut out = Vec::new();
    for &id in pool {
        let en = &e[id as usize];
        if !book && !en.fits_at_table(item) {
            continue;
        }
        for level in (1..=en.max_level as i32).rev() {
            if value >= en.min_cost(level) && value <= en.max_cost(level) {
                out.push((id, level));
                break;
            }
        }
    }
    out
}

/// `WeightedRandom.getRandomItem` over enchantment weights.
fn weighted(rng: &mut dyn Draw, list: &[(u16, i32)]) -> Option<(u16, i32)> {
    let e = all();
    let total: i32 = list.iter().map(|&(id, _)| e[id as usize].weight as i32).sum();
    if total <= 0 {
        return None;
    }
    let mut r = rng.below(total);
    for &x in list {
        r -= e[x.0 as usize].weight as i32;
        if r < 0 {
            return Some(x);
        }
    }
    None
}

/// `EnchantmentHelper.selectEnchantment`.
pub fn select(rng: &mut dyn Draw, item: &ItemStack, cost: i32, pool: &[u16]) -> Vec<(u16, i32)> {
    let value = item.enchantability();
    let mut out = Vec::new();
    if value == 0 {
        return out;
    }
    let mut cost = cost + 1 + rng.below(value / 4 + 1) + rng.below(value / 4 + 1);
    let span = (rng.float() + rng.float() - 1.0) * 0.15;
    cost = ((cost as f32 + cost as f32 * span).round() as i64).clamp(1, i32::MAX as i64) as i32;
    let mut list = available(cost, item, pool);
    if list.is_empty() {
        return out;
    }
    if let Some(x) = weighted(rng, &list) {
        out.push(x);
    }
    while rng.below(50) <= cost {
        if let Some(&(last, _)) = out.last() {
            list.retain(|&(id, _)| compatible(last, id));
        }
        if list.is_empty() {
            break;
        }
        if let Some(x) = weighted(rng, &list) {
            out.push(x);
        }
        cost /= 2;
    }
    out
}

/// What the table offers for each of its three buttons (vanilla `EnchantmentMenu`):
/// costs, then the clue (enchantment id, -1 for none) and its level.
pub struct Offers {
    pub costs: [i32; 3],
    pub clue: [i32; 3],
    pub level: [i32; 3],
}

pub fn offers(seed: i32, bookcases: i32, item: &ItemStack) -> Offers {
    let mut o = Offers { costs: [0; 3], clue: [-1; 3], level: [-1; 3] };
    if !is_enchantable(item) {
        return o;
    }
    let mut rng = JavaRandom::new(seed as i64);
    for i in 0..3 {
        o.costs[i] = table_cost(&mut rng, i, bookcases, item);
        if o.costs[i] < i as i32 + 1 {
            o.costs[i] = 0;
        }
    }
    for i in 0..3 {
        if o.costs[i] > 0 {
            // Vanilla reseeds the same generator for the list and keeps drawing from it for
            // the clue.
            let list = table_list_with(&mut rng, seed, item, i, o.costs[i]);
            if !list.is_empty() {
                let (id, lvl) = list[rng.next_int(list.len() as i32) as usize];
                o.clue[i] = id as i32;
                o.level[i] = lvl;
            }
        }
    }
    o
}

/// `EnchantmentMenu.getEnchantmentList`: what a button gives.
pub fn table_list(seed: i32, item: &ItemStack, slot: usize, cost: i32) -> Vec<(u16, i32)> {
    table_list_with(&mut JavaRandom::new(0), seed, item, slot, cost)
}

fn table_list_with(rng: &mut JavaRandom, seed: i32, item: &ItemStack, slot: usize, cost: i32) -> Vec<(u16, i32)> {
    rng.set_seed(seed as i64 + slot as i64);
    let mut list = select(rng, item, cost, tag("in_enchanting_table"));
    if item.info().name == "book" && list.len() > 1 {
        let i = rng.next_int(list.len() as i32) as usize;
        list.remove(i);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_java() {
        // Values printed by java.util.Random.
        let mut r = JavaRandom::new(42);
        assert_eq!([r.next_int(10), r.next_int(10), r.next_int(10)], [0, 3, 8]);
        let mut r = JavaRandom::new(42);
        assert!((r.next_float() - 0.727_563_7).abs() < 1e-6);
        let mut r = JavaRandom::new(-7);
        assert_eq!([r.next_int(1000), r.next_int(16), r.next_int(7)], [662, 14, 4]);
    }

    /// Offers for a few items, seeds and bookshelf counts, in the format of
    /// tools/validator/EnchCheck.java (`cargo test enchant_dump -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn enchant_dump() {
        for name in ["diamond_sword", "book", "iron_pickaxe", "bow", "golden_helmet", "fishing_rod", "trident", "mace"] {
            let it = ItemStack::new(items::item_id(name).unwrap(), 1);
            for seed in [0, 12345, -987654, 42, 7777777] {
                for books in [0, 7, 15] {
                    let o = offers(seed, books, &it);
                    let mut line = format!("{name} {seed} {books} {:?} {:?} {:?}", o.costs, o.clue, o.level);
                    for i in 0..3 {
                        if o.costs[i] > 0 {
                            let l = table_list(seed, &it, i, o.costs[i]);
                            line += &format!(" {:?}", l.iter().map(|&(e, l)| (e as i32, l)).collect::<Vec<_>>());
                        }
                    }
                    println!("{line}");
                }
            }
        }
    }

    #[test]
    fn enchantment_data() {
        let sharp = by_key("sharpness").unwrap();
        assert_eq!((sharp.max_level, sharp.weight, sharp.min_cost(1), sharp.max_cost(5)), (5, 10, 1, 65));
        let smite = by_key("smite").unwrap();
        assert!(!compatible(sharp.id, smite.id));
        let unbreaking = by_key("unbreaking").unwrap();
        assert!(compatible(sharp.id, unbreaking.id));
        assert!(is_curse(by_key("binding_curse").unwrap().id));
        assert!(tag("in_enchanting_table").contains(&sharp.id) && !tag("in_enchanting_table").contains(&by_key("mending").unwrap().id));
        let sword = ItemStack::new(items::item_id("diamond_sword").unwrap(), 1);
        assert!(sharp.primary(sword.id) && !by_key("efficiency").unwrap().primary(sword.id));
        // A sword at a full table gets three offers, the last costing 30 levels.
        let o = offers(12345, 15, &sword);
        assert_eq!(o.costs[2], 30);
        assert!(o.costs.iter().all(|&c| c > 0) && o.clue.iter().all(|&c| c >= 0));
    }
}
