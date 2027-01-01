//! Merchant offers: vanilla `MerchantOffer`, `ItemCost` and `MerchantOffers`, and the
//! data-driven trades that make them (26.x data pack folders `trade_set` and
//! `villager_trade`: `TradeSet`, `VillagerTrade`, `TradeCost`). Villagers keep a list of
//! these; the trading screen (menu/work.rs) works on a copy of it.

use super::item::ItemStack;
use super::mob::Mob;
use super::{codec, component_format, enchant, loot};
use crate::data::items;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;

/// The merchant of a trade screen with nobody behind it (a plugin's).
pub const NOBODY: i32 = -1;

/// `ItemCost`: an item, how many, and the components a paid item must have exactly.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Cost {
    pub item: u16,
    pub count: i32,
    /// `DataComponentExactPredicate`, in save form ("minecraft:name" -> value).
    pub components: Option<Box<Compound>>,
}

/// Two values of one component are the same (a potion's contents may be saved as just the
/// potion's id or as a compound holding only that id).
fn same_component(a: &Tag, b: &Tag) -> bool {
    let short = |t: &Tag| match t {
        Tag::Compound(c) if c.0.len() == 1 => c.get("potion").cloned(),
        _ => None,
    };
    a == b || short(a).as_ref() == Some(b) || short(b).as_ref() == Some(a)
}

impl Cost {
    pub fn new(item: u16, count: i32) -> Cost {
        Cost { item, count, components: None }
    }

    /// `ItemCost.itemStack`: the cost as a stack (with its components).
    pub fn stack(&self) -> ItemStack {
        let mut s = ItemStack::new(self.item, self.count.clamp(1, 99) as u8);
        s.components = self.components.clone();
        s
    }

    /// `ItemCost.test`: the right item, with every component the cost asks for.
    pub fn test(&self, s: &ItemStack) -> bool {
        if s.is_empty() || s.id != self.item {
            return false;
        }
        // Plugins' items share a number with a vanilla one, and are not it.
        if (s.components.is_some() || self.components.is_some()) && !s.same_item(&self.stack()) {
            return false;
        }
        self.components
            .as_ref()
            .is_none_or(|c| c.0.iter().all(|(k, v)| s.whole(k.trim_start_matches("minecraft:")).is_some_and(|h| same_component(&h, v))))
    }

    fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::String(format!("minecraft:{}", items::item(self.item).name)));
        c.insert("count", Tag::Int(self.count));
        if let Some(comp) = &self.components {
            c.insert("components", Tag::Compound((**comp).clone()));
        }
        c
    }

    fn from_nbt(c: &Compound) -> Option<Cost> {
        let item = c.str("id").and_then(items::item_id)?;
        let count = c.get("count").and_then(Tag::cut).filter(|n| *n > 0).unwrap_or(1);
        let components = c.compound("components").filter(|c| !c.0.is_empty()).map(|c| Box::new(c.clone()));
        Some(Cost { item, count, components })
    }

    /// `ItemCost.STREAM_CODEC`.
    fn write_java(&self, b: &mut Vec<u8>) {
        b.var(self.item as i32);
        b.var(self.count);
        super::item::write_java_exact(self.components.as_deref(), b);
    }
}

/// `MerchantOffer`.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Offer {
    /// What the merchant wants (`baseCostA`), and the second item some trades want.
    pub buy: Cost,
    pub buy_b: Option<Cost>,
    pub sell: ItemStack,
    pub uses: i32,
    pub max_uses: i32,
    pub reward_exp: bool,
    /// `specialPriceDiff`: reputation and Hero of the Village take this off the price.
    pub special_price: i32,
    pub demand: i32,
    pub price_multiplier: f32,
    pub xp: i32,
}

impl Offer {
    pub fn new(buy: Cost, buy_b: Option<Cost>, sell: ItemStack, max_uses: i32, xp: i32, price_multiplier: f32) -> Offer {
        Offer { buy, buy_b, sell, uses: 0, max_uses, reward_exp: true, special_price: 0, demand: 0, price_multiplier, xp }
    }

    /// `getModifiedCostCount`: the price after demand and special prices, at least one and
    /// at most a stack.
    fn modified_cost(&self) -> i32 {
        let base = self.buy.count;
        let demand = (base.wrapping_mul(self.demand) as f32 * self.price_multiplier).floor().max(0.0) as i64;
        let max = self.buy.stack().max_stack() as i64;
        (base as i64 + demand + self.special_price as i64).clamp(1, max) as i32
    }

    /// `getBaseCostA`.
    pub fn base_cost_a(&self) -> ItemStack {
        self.buy.stack()
    }

    /// `getCostA`: the first item at today's price.
    pub fn cost_a(&self) -> ItemStack {
        self.buy.stack().with_count(self.modified_cost() as u8)
    }

    /// `getCostB`.
    pub fn cost_b(&self) -> ItemStack {
        self.buy_b.as_ref().map_or(ItemStack::EMPTY, Cost::stack)
    }

    /// `updateDemand`: more trades than are left raise the price, fewer lower it. (One that never
    /// runs out is not in demand.)
    pub fn update_demand(&mut self) {
        if self.max_uses != i32::MAX {
            self.demand = self.demand.wrapping_add(self.uses.wrapping_sub(self.max_uses.wrapping_sub(self.uses)));
        }
    }

    pub fn out_of_stock(&self) -> bool {
        self.uses >= self.max_uses
    }

    pub fn needs_restock(&self) -> bool {
        self.uses > 0
    }

    /// `satisfiedBy`: the two payment stacks pay for this offer.
    pub fn satisfied_by(&self, a: &ItemStack, b: &ItemStack) -> bool {
        if !self.buy.test(a) || (a.count as i32) < self.modified_cost() {
            return false;
        }
        match &self.buy_b {
            None => b.is_empty(),
            Some(c) => c.test(b) && b.count as i32 >= c.count,
        }
    }

    /// `take`: pay for the offer out of the two stacks.
    pub fn take(&self, a: &mut ItemStack, b: &mut ItemStack) -> bool {
        if !self.satisfied_by(a, b) {
            return false;
        }
        a.shrink(self.cost_a().count);
        let cb = self.cost_b();
        if !cb.is_empty() {
            b.shrink(cb.count);
        }
        true
    }

    /// `MerchantOffer.CODEC`.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("buy", Tag::Compound(self.buy.to_nbt()));
        if let Some(b) = &self.buy_b {
            c.insert("buyB", Tag::Compound(b.to_nbt()));
        }
        c.insert("sell", Tag::Compound(self.sell.to_nbt()));
        // The rest only where it is not what an offer without it has.
        let mut int = |k: &str, v: i32, default: i32| {
            if v != default {
                c.insert(k, Tag::Int(v));
            }
        };
        int("uses", self.uses, 0);
        int("maxUses", self.max_uses, 4);
        int("specialPrice", self.special_price, 0);
        int("demand", self.demand, 0);
        int("xp", self.xp, 1);
        if !self.reward_exp {
            c.insert("rewardExp", Tag::Byte(0));
        }
        if self.price_multiplier != 0.0 {
            c.insert("priceMultiplier", Tag::Float(self.price_multiplier));
        }
        c
    }

    pub fn from_nbt(c: &Compound) -> Option<Offer> {
        let buy = Cost::from_nbt(c.compound("buy")?)?;
        let sell = ItemStack::from_nbt(c.compound("sell")?);
        if sell.is_empty() {
            return None;
        }
        Some(Offer {
            buy,
            buy_b: c.compound("buyB").and_then(Cost::from_nbt),
            sell,
            uses: c.whole("uses").unwrap_or(0) as i32,
            max_uses: c.whole("maxUses").unwrap_or(4) as i32,
            reward_exp: c.float("rewardExp").is_none_or(|v| v != 0.0),
            special_price: c.whole("specialPrice").unwrap_or(0) as i32,
            demand: c.whole("demand").unwrap_or(0) as i32,
            price_multiplier: c.float("priceMultiplier").unwrap_or(0.0) as f32,
            xp: c.whole("xp").unwrap_or(1) as i32,
        })
    }

    /// `MerchantOffer.writeToStream`.
    fn write_java(&self, b: &mut Vec<u8>) {
        self.buy.write_java(b);
        self.sell.write_java(b);
        match &self.buy_b {
            Some(c) => {
                b.push(1);
                c.write_java(b);
            }
            None => b.push(0),
        }
        b.push(self.out_of_stock() as u8);
        for v in [self.uses, self.max_uses, self.xp, self.special_price] {
            b.extend_from_slice(&v.to_be_bytes());
        }
        b.extend_from_slice(&self.price_multiplier.to_be_bytes());
        b.extend_from_slice(&self.demand.to_be_bytes());
    }
}

/// `MerchantOffers.getRecipeFor`: the offer the two stacks pay for (the selected one only,
/// when a trade is selected).
pub fn recipe_for(offers: &[Offer], a: &ItemStack, b: &ItemStack, hint: i32) -> Option<usize> {
    if hint > 0 && (hint as usize) < offers.len() {
        let i = hint as usize;
        return offers[i].satisfied_by(a, b).then_some(i);
    }
    offers.iter().position(|o| o.satisfied_by(a, b))
}

/// `MerchantOffers.CODEC`: {Recipes: [...]}.
pub fn offers_to_nbt(offers: &[Offer]) -> Compound {
    let mut c = Compound::new();
    // (No trades, no list: `optionalFieldOf`.)
    if !offers.is_empty() {
        c.insert("Recipes", Tag::List(10, offers.iter().map(|o| Tag::Compound(o.to_nbt())).collect()));
    }
    c
}

/// Offers in save form; broken ones are left out.
pub fn offers_from_nbt(c: &Compound) -> Vec<Offer> {
    match c.get("Recipes") {
        Some(Tag::List(_, l)) => l.iter().filter_map(|t| if let Tag::Compound(c) = t { Offer::from_nbt(c) } else { None }).collect(),
        _ => Vec::new(),
    }
}

/// `ClientboundMerchantOffersPacket`'s body after the container id.
pub fn write_java_offers(offers: &[Offer], level: i32, xp: i32, show_progress: bool, can_restock: bool, b: &mut Vec<u8>) {
    b.var(offers.len() as i32);
    for o in offers {
        o.write_java(b);
    }
    b.var(level);
    b.var(xp);
    b.push(show_progress as u8);
    b.push(can_restock as u8);
}

// ---------------------------------------------------------------- the data pack's trades

/// `ItemStackTemplate`: {id, count, components} in JSON. Nothing where there cannot be such a stack.
fn template(v: &Value) -> ItemStack {
    let Some(id) = v["id"].as_str().and_then(items::item_id) else { return ItemStack::EMPTY };
    let patch = (!v["components"].is_null()).then(|| codec::of_json(|| component_format::patch_of(&v["components"])));
    super::recipe::made(id, v["count"].as_u64().unwrap_or(1).clamp(1, 99) as u8, None, patch.as_ref())
}

/// `TradeCost.toItemCost`: the count drawn, plus what the given item adds, kept within a
/// stack (zero makes no offer).
fn trade_cost(v: &Value, ctx: &loot::Ctx, additional: i32) -> Option<Cost> {
    let item = v["id"].as_str().and_then(items::item_id)?;
    let count = if v["count"].is_null() { 1 } else { loot::int_value(&v["count"], ctx) };
    let components = Some(Box::new(codec::of_json(|| component_format::patch_of(&v["components"])))).filter(|c| !c.0.is_empty());
    let one = Cost { item, count: 1, components };
    // (How many of a plugin's item make a stack is one of its components.)
    let own = one.components.is_some().then(|| one.stack()).filter(|s| crate::plugin::content::item_id_of(s).is_some());
    let max = own.map_or(items::item(item).max_stack, |s| s.max_stack()) as i64;
    Some(Cost { count: i64::from(count.wrapping_add(additional)).clamp(0, max) as i32, ..one })
}

/// The parts of a trade that the loot code uses, as vanilla's codecs read them: the numbers in an item's data are
/// of the smallest kind that holds them.
pub fn as_read(t: &mut Value) {
    use super::{loot_format::{A_CONDITION, A_MODIFIER}, predicate::{json_tag, tag_json}};
    for (field, format) in [("merchant_predicate", &A_CONDITION), ("given_item_modifier", &A_MODIFIER)] {
        let Some(v) = t.get_mut(field).filter(|v| !v.is_null()) else { continue };
        if let Ok(read) = codec::of_json(|| codec::read(format, &json_tag(v))).result() {
            *v = tag_json(&read);
        }
    }
    t.get_mut(ONE_OF).and_then(Value::as_array_mut).into_iter().flatten().for_each(as_read);
}

/// `VillagerTrade.getOffer`: one trade's offer, or None when the merchant does not qualify
/// or the item modifiers or prices rule it out.
pub fn roll_trade(t: &Value, ctx: &loot::Ctx) -> Option<Offer> {
    // Flint's own: one of these is drawn in its place, for each merchant anew.
    if let Some(others) = t[ONE_OF].as_array() {
        let mut others: Vec<&Value> = others.iter().collect();
        while !others.is_empty() {
            let drawn = others.remove(ctx.random.below(others.len()));
            if let Some(offer) = roll_trade(drawn, ctx).filter(|o| !o.sell.is_empty()) {
                return Some(offer);
            }
        }
        return None;
    }
    if !t["merchant_predicate"].is_null() && !loot::test_condition(&t["merchant_predicate"], ctx) {
        return None;
    }
    // (Larger than a stack it is nothing: such an offer is drawn, but nobody is shown it, `roll_group`.)
    let mut result = template(&t["gives"]);
    if !t["given_item_modifier"].is_null() {
        result = loot::Modifier::of(&t["given_item_modifier"]).apply(ctx, result);
        if result.is_empty() {
            return None;
        }
    }
    let mut additional = 0;
    if let Some(v) = result.component("additional_trade_cost").and_then(Tag::as_i64) {
        additional = v as i32;
        result.remove_component("additional_trade_cost");
    }
    if !t["double_trade_price_enchantments"].is_null() {
        let doubled = of_set("enchantment", &t["double_trade_price_enchantments"]);
        let stored = enchant::read(&result, "stored_enchantments");
        let all = enchant::all();
        if stored.iter().any(|(id, _)| doubled.iter().any(|d| d == all[*id as usize].key)) {
            additional = additional.wrapping_mul(2);
        }
    }
    let buy = trade_cost(&t["wants"], ctx, additional).filter(|c| c.count >= 1)?;
    let buy_b = match &t["additional_wants"] {
        Value::Null => None,
        v => Some(trade_cost(v, ctx, 0).filter(|c| c.count >= 1)?),
    };
    let int = |k: &str, default: i32| if t[k].is_null() { default } else { loot::int_value(&t[k], ctx) };
    let max_uses = int("max_uses", 4).max(1);
    let xp = int("xp", 1).max(0);
    let discount = if t["reputation_discount"].is_null() { 0.0 } else { loot::float_value(&t["reputation_discount"], ctx) }.max(0.0);
    let mut offer = Offer::new(buy, buy_b, result, max_uses, xp, discount);
    offer.reward_exp = t[REWARD] != Value::Bool(false);
    Some(offer)
}

/// What Flint's own words in these files are, which other servers pass over: a trade that is one of
/// several, whether it gives the player experience, a set that is drawn from several groups, and
/// whether a mob of a plugin's own gets new goods when it has sold out.
pub const ONE_OF: &str = "flint:one_of";
pub const REWARD: &str = "flint:reward_experience";
pub const GROUPS: &str = "flint:groups";
pub const RESTOCKS: &str = "flint:restocks";

/// The groups a trade set is drawn from, one after the other: usually it is one itself.
fn groups_of(ts: &Value) -> &[Value] {
    ts[GROUPS].as_array().map_or(std::slice::from_ref(ts), Vec::as_slice)
}

/// The trades a trade set, or a group of it, is drawn from.
fn drawn_from(ts: &Value) -> Vec<String> {
    of_set("villager_trade", &ts["trades"])
}

/// What a set of a registry's entries holds: a tag, one entry or a list of them.
fn of_set(registry: &str, set: &Value) -> Vec<String> {
    match set {
        Value::String(s) => loot::registry_ids(registry, s),
        Value::Array(l) => l.iter().filter_map(|v| v.as_str()).map(|s| s.strip_prefix("minecraft:").unwrap_or(s).to_string()).collect(),
        _ => Vec::new(),
    }
}

/// `AbstractVillager.addOffersFromTradeSet`: draw a trade set's offers ("farmer/level_1")
/// onto the list. Without duplicates (the vanilla sets) a trade is drawn at most once.
/// Everything is drawn from the set's random sequence, in vanilla's order.
pub fn roll_set(set: &str, ctx: &loot::Ctx, offers: &mut Vec<Offer>) {
    let Some(ts) = loot::json("trade_set", set) else { return };
    ctx.random.begin(&ts);
    for group in groups_of(&ts) {
        roll_group(group, ctx, offers);
    }
}

fn roll_group(ts: &Value, ctx: &loot::Ctx, offers: &mut Vec<Offer>) {
    let n = loot::int_value(&ts["amount"], ctx);
    let mut pool = drawn_from(ts);
    let duplicates = ts["allow_duplicates"].as_bool() == Some(true);
    let mut found = 0;
    while found < n && !pool.is_empty() {
        let roll = ctx.random.below(pool.len());
        let offer = loot::json("villager_trade", &pool[roll]).and_then(|t| roll_trade(&t, ctx));
        match offer {
            Some(o) => {
                if !o.sell.is_empty() {
                    offers.push(o);
                }
                found += 1;
                if !duplicates {
                    pool.remove(roll);
                }
            }
            None => {
                pool.remove(roll);
            }
        }
    }
}

/// A trade that villagers of a profession or wandering traders may make, for those who show it.
#[derive(Clone)]
pub struct Known {
    /// `minecraft:farmer/1/wheat_emerald`
    pub id: String,
    /// The profession, or `minecraft:wandering_trader`.
    pub trader: String,
    /// The villager's level it comes with; 0 where there are no levels.
    pub level: u8,
    /// How likely it is among those that are drawn for a trader.
    pub chance: f64,
    /// Its price, and the most it can be.
    pub wants: ItemStack,
    pub wants_most: i32,
    pub also: Option<ItemStack>,
    pub gives: ItemStack,
    pub max_uses: i32,
    pub xp: i32,
    /// What has to hold for the trader.
    pub asks: Vec<loot::told::Asks>,
}

/// The trades of one trader, or all there are: by trader, level and id. Each set is worked out once,
/// and again when a data pack has changed any.
pub fn known(trader: Option<&str>) -> Vec<Known> {
    static KEPT: Mutex<Option<(loot::Age, HashMap<String, Vec<Known>>)>> = Mutex::new(None);
    let now = loot::Age::now();
    let mut kept = KEPT.lock();
    if kept.as_ref().is_some_and(|(made, _)| *made != now) {
        *kept = None;
    }
    let (_, sets) = kept.get_or_insert_with(|| (now, HashMap::new()));
    let mut all = Vec::new();
    for set in loot::ids("trade_set") {
        let (of, part) = set.rsplit_once('/').unwrap_or((&set, ""));
        if trader.is_some_and(|t| t != of) {
            continue;
        }
        if !sets.contains_key(&set) {
            sets.insert(set.clone(), told_set(&set, of, part));
        }
        all.extend_from_slice(&sets[&set]);
    }
    all
}

/// The trades of one set: whose it is and which part of theirs.
fn told_set(set: &str, of: &str, part: &str) -> Vec<Known> {
    let Some(ts) = loot::json("trade_set", set) else { return Vec::new() };
    let ctx = loot::Ctx { random: loot::Rand::seeded(1), ..Default::default() };
    let level = part.strip_prefix("level_").and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut all = Vec::new();
    for group in groups_of(&ts) {
        let pool = drawn_from(group);
        let chance = (loot::int_value(&group["amount"], &ctx).max(0) as f64 / pool.len().max(1) as f64).min(1.0);
        all.extend(pool.iter().filter_map(|id| told(id, of, level, chance)));
    }
    all
}

/// Whether a trade is the same each time: nothing is done to its goods, and none of its numbers is
/// drawn (those are objects).
fn is_fixed(t: &Value) -> bool {
    let count = |k: &str| &t[k]["count"];
    t[ONE_OF].is_null()
        && t["given_item_modifier"].is_null()
        && [count("wants"), count("additional_wants"), &t["max_uses"], &t["xp"]].iter().all(|v| !v.is_object())
}

/// One trade as it is told: what its price and its goods are in a number of tries.
fn told(id: &str, trader: &str, level: u8, chance: f64) -> Option<Known> {
    const TRIES: i64 = 48;
    let t = loot::json("villager_trade", id)?;
    let asks = loot::told::asks_of(&t["merchant_predicate"]);
    // (Whom it is for is told, not asked.)
    let mut any = (*t).clone();
    any["merchant_predicate"] = Value::Null;
    let offers = |t: &Value, tries: i64| -> Vec<Offer> {
        (1..=tries).filter_map(|seed| roll_trade(t, &loot::Ctx { additional_cost: true, random: loot::Rand::seeded(seed), ..Default::default() })).filter(|o| !o.sell.is_empty()).collect()
    };
    let mut made = offers(&any, if is_fixed(&t) { 1 } else { TRIES });
    if made.is_empty() {
        // One that has to look around in the world first, as the maps do.
        any["given_item_modifier"] = Value::Null;
        made = offers(&any, 1);
    }
    let first = made.first()?;
    let prices = made.iter().map(|o| o.cost_a().count as i32);
    // (Goods that are others each time are told as they are before that.)
    let gives = if made.iter().all(|o| o.sell == first.sell) { first.sell.clone() } else { template(&t["gives"]) };
    Some(Known {
        id: if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") },
        trader: trader.to_string(),
        level,
        chance,
        wants: first.buy.stack().with_count(prices.clone().min()?.clamp(1, 99) as u8),
        wants_most: prices.max()?,
        also: first.buy_b.as_ref().map(Cost::stack),
        gives,
        max_uses: first.max_uses,
        xp: first.xp,
        asks,
    })
}

/// `VillagerProfession.getTrades`: the trade set of a profession's level, if it has one.
pub fn profession_set(profession: &str, level: i32) -> Option<String> {
    let set = format!("{profession}/level_{level}");
    loot::exists("trade_set", &set).then_some(set)
}

/// The trade set of a level of a plugin's own mob: `trade_set/<its name>/level_1.json` in the
/// plugin's name. A mob made like a villager or a wandering trader that has one for the first level
/// sells what stands there, whatever its profession.
pub fn own_set(m: &Mob, level: i32) -> Option<String> {
    m.own.and_then(|own| profession_set(&own.id, level))
}

/// How many levels of goods a mob of a plugin's own has in its files; None: it sells what the game's do.
pub fn own_levels(id: &str) -> Option<i32> {
    let levels = (1..=5).take_while(|&level| profession_set(id, level).is_some()).count();
    (levels > 0).then_some(levels as i32)
}

/// Whether a mob sells what its plugin's files say.
pub fn has_own(m: &Mob) -> bool {
    own_set(m, 1).is_some()
}

/// Whether one that does gets new goods when it has sold out: by itself, for it has no workplace.
pub fn own_restocks(m: &Mob) -> bool {
    own_set(m, 1).and_then(|set| loot::json("trade_set", &set)).is_some_and(|ts| ts[RESTOCKS] != Value::Bool(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> u16 {
        items::item_id(name).unwrap()
    }

    /// Those that are told after one try are the same in every other.
    #[test]
    fn fixed_trades_are_the_same_each_time() {
        let mut fixed = 0;
        for id in loot::ids("villager_trade") {
            let mut t = (*loot::json("villager_trade", &id).unwrap()).clone();
            t["merchant_predicate"] = Value::Null;
            if !is_fixed(&t) {
                continue;
            }
            fixed += 1;
            let made = |seed| roll_trade(&t, &loot::Ctx { additional_cost: true, random: loot::Rand::seeded(seed), ..Default::default() }).unwrap();
            let first = made(1);
            for o in (2..12).map(made) {
                assert!(o.sell == first.sell && (o.cost_a().count, o.max_uses, o.xp) == (first.cost_a().count, first.max_uses, first.xp), "{id}");
            }
        }
        assert!(fixed > 150, "{fixed}");
    }

    #[test]
    fn prices_follow_demand_and_special_prices() {
        let mut o = Offer::new(Cost::new(item("wheat"), 20), None, ItemStack::new(item("emerald"), 1), 16, 2, 0.05);
        assert_eq!(o.cost_a().count, 20);
        // 16 trades of 16 on a day raise the demand by 16, the price by floor(20 * 16 * 0.05).
        o.uses = 16;
        o.update_demand();
        assert_eq!(o.demand, 16);
        assert_eq!(o.cost_a().count, 36);
        o.special_price = -40;
        assert_eq!(o.cost_a().count, 1);
        // Never more than a stack.
        o.special_price = 100;
        assert_eq!(o.cost_a().count, 64);
        // Demand never lowers the price below the base.
        o.special_price = 0;
        o.demand = -50;
        assert_eq!(o.cost_a().count, 20);
    }

    #[test]
    fn offers_take_their_price_and_keep_through_a_save() {
        let o = Offer::new(Cost::new(item("emerald"), 3), Some(Cost::new(item("book"), 1)), ItemStack::new(item("bookshelf"), 1), 12, 5, 0.2);
        let (mut a, mut b) = (ItemStack::new(item("emerald"), 5), ItemStack::new(item("book"), 2));
        assert!(!o.satisfied_by(&a, &ItemStack::EMPTY));
        assert!(o.take(&mut a, &mut b));
        assert_eq!((a.count, b.count), (2, 1));
        assert!(!o.take(&mut a, &mut b));
        let back = offers_from_nbt(&offers_to_nbt(std::slice::from_ref(&o)));
        assert_eq!(back, vec![o]);
    }

    #[test]
    fn trade_sets_come_from_the_data_pack() {
        let ctx = loot::Ctx { additional_cost: true, ..Default::default() };
        for p in [
            "armorer",
            "butcher",
            "cartographer",
            "cleric",
            "farmer",
            "fisherman",
            "fletcher",
            "leatherworker",
            "librarian",
            "mason",
            "shepherd",
            "toolsmith",
            "weaponsmith",
        ] {
            for level in 1..=5 {
                let set = profession_set(p, level).unwrap_or_else(|| panic!("{p} level {level}"));
                let mut offers = Vec::new();
                roll_set(&set, &ctx, &mut offers);
                // Cartographers' explorer maps need a world to search (none here), and some
                // trades are only for some villager types.
                assert!(offers.len() <= 2, "{set}: {offers:?}");
                if p != "cartographer" {
                    assert!(!offers.is_empty(), "{set}");
                }
                for o in &offers {
                    assert!(o.buy.count >= 1 && o.max_uses >= 1, "{set}: {o:?}");
                    assert!(o.sell.component("additional_trade_cost").is_none());
                }
            }
        }
        assert!(profession_set("nitwit", 1).is_none());
        // Farmers start with two of: wheat, potatoes, carrots, beetroots for an emerald, or bread.
        let mut offers = Vec::new();
        roll_set("farmer/level_1", &ctx, &mut offers);
        assert_eq!(offers.len(), 2);
        assert_ne!(offers[0], offers[1]);
    }

    #[test]
    fn a_trade_can_be_one_of_several_and_a_set_have_groups() {
        let trade = |gives: &str| serde_json::json!({ "wants": { "id": "minecraft:emerald" }, "gives": { "id": gives } });
        let mut t = trade("minecraft:stick");
        t[ONE_OF] = serde_json::json!([trade("minecraft:apple"), trade("minecraft:bread"), trade("minecraft:no_such_thing")]);
        t["max_uses"] = 1.into();
        let ctx = loot::Ctx { random: loot::Rand::seeded(5), ..Default::default() };
        let drawn: std::collections::BTreeSet<u16> = (0..60).map(|_| roll_trade(&t, &ctx).unwrap().sell.id).collect();
        assert_eq!(drawn, [item("apple"), item("bread")].into(), "each of them, and never what others see in its place");

        let set = serde_json::json!({ "amount": 0, "trades": [], GROUPS: [
            { "amount": 1, "trades": ["farmer/1/wheat_emerald"] },
            { "amount": 2, "trades": "#minecraft:farmer/level_2" },
        ] });
        let mut offers = Vec::new();
        for group in groups_of(&set) {
            roll_group(group, &ctx, &mut offers);
        }
        assert_eq!(offers.len(), 3);
        assert_eq!((offers[0].buy.item, offers[0].sell.id), (item("wheat"), item("emerald")));

        // What never runs out never costs more.
        t = trade("minecraft:stick");
        t["max_uses"] = i32::MAX.into();
        t[REWARD] = false.into();
        let mut o = roll_trade(&t, &ctx).unwrap();
        (o.uses, o.price_multiplier) = (500, 0.2);
        o.update_demand();
        assert_eq!((o.demand, o.cost_a().count, o.reward_exp), (0, 1, false));
    }

    /// Files name plugins' items by their ids.
    #[test]
    fn plugins_goods_are_bought_and_sold() {
        use crate::plugin::content::{self, Declared, Registry, check, item_id_of};
        let items = vec![("cool".to_string(), crate::plugin::CustomItem { max_stack: 16, ..content::tests::item("reed", "Reed") })];
        let _content = content::tests::with_content(Registry::build(check(Declared { items, ..Default::default() }), 900).unwrap());
        let reeds = |count: u8| serde_json::json!({ "id": "cool:reed", "count": count });
        let mut t = serde_json::json!({ "wants": reeds(12), "additional_wants": { "id": "minecraft:stick" }, "gives": reeds(3) });
        t["gives"]["components"] = serde_json::json!({ "minecraft:rarity": "epic" });
        t[ONE_OF] = serde_json::json!([t.clone()]);
        crate::plugin::loot::name_own_goods(&mut t);
        let o = roll_trade(&t, &loot::Ctx::default()).unwrap();
        let price = o.cost_a();
        assert_eq!((o.buy.count, o.sell.count), (12, 3));
        assert_eq!((item_id_of(&price), item_id_of(&o.sell)), (Some("cool:reed"), Some("cool:reed")));
        assert!(o.sell.component("rarity").is_some());
        assert!(o.buy.test(&price) && !o.buy.test(&ItemStack::new(price.id, 12)), "a plain one of the item that carries it is not it");
        // No more than a stack of them.
        t[ONE_OF][0]["wants"]["count"] = 40.into();
        assert_eq!(roll_trade(&t, &loot::Ctx::default()).unwrap().buy.count, 16);
    }

    /// More than a stack is nothing at all (such an offer is drawn, but not made), and enchantments that double
    /// a price may be named one by one as well as by a tag.
    #[test]
    fn odd_trades_are_worked_out_as_in_vanilla() {
        let mut t = serde_json::json!({"wants": {"id": "emerald", "count": 3}, "gives": {"id": "iron_sword", "count": 2}});
        assert!(roll_trade(&t, &loot::Ctx::default()).unwrap().sell.is_empty());
        let mut offers = Vec::new();
        roll_group(&serde_json::json!({"trades": ["farmer/1/wheat_emerald"], "amount": 1}), &loot::Ctx::default(), &mut offers);
        assert_eq!(offers.len(), 1);
        t["gives"] = serde_json::json!({"id": "book"});
        t["given_item_modifier"] = serde_json::json!({"type": "enchant_randomly", "options": "mending", "include_additional_cost_component": true});
        let mut price = |doubled: Value| {
            t["double_trade_price_enchantments"] = doubled;
            let o = roll_trade(&t, &loot::Ctx { additional_cost: true, random: loot::Rand::seeded(3), ..Default::default() }).unwrap();
            assert_eq!(o.sell.component("additional_trade_cost"), None);
            o.buy.count
        };
        let added = price(serde_json::json!(["sharpness"])) - 3;
        assert!((5..=19).contains(&added), "{added}");
        for doubled in [serde_json::json!(["sharpness", "minecraft:mending"]), "mending".into(), "#treasure".into()] {
            assert_eq!(price(doubled), 3 + 2 * added);
        }
    }

    /// A number in the data that a modifier gives is as small as it can be, as in the item itself.
    #[test]
    fn data_given_by_a_modifier_is_as_vanilla_reads_it() {
        let data = serde_json::json!({"a": 9, "b": 0.5});
        let mut t = serde_json::json!({
            "wants": {"id": "emerald"},
            "gives": {"id": "stone", "components": {"custom_data": data}},
            "given_item_modifier": [{"type": "set_count", "count": 2}, {"type": "set_custom_data", "tag": {"c": 300}}],
        });
        as_read(&mut t);
        let sold = roll_trade(&t, &loot::Ctx::default()).unwrap().sell;
        assert_eq!(sold.count, 2);
        assert_eq!(crate::command::snbt::to_snbt(sold.component("custom_data").unwrap()), "{a:9b,b:0.5f,c:300s}");
        // A modifier that nobody can read is left as it is.
        let mut wrong = serde_json::json!({"given_item_modifier": {"type": "no_such"}});
        as_read(&mut wrong);
        assert_eq!(wrong["given_item_modifier"]["type"], "no_such");
    }

    #[test]
    fn enchanted_books_cost_more_for_better_enchantments() {
        let t = loot::json("villager_trade", "librarian/2/emerald_and_book_enchanted_book").unwrap();
        let ctx = loot::Ctx { additional_cost: true, ..Default::default() };
        for _ in 0..50 {
            let o = roll_trade(&t, &ctx).unwrap();
            assert_eq!(items::item(o.sell.id).name, "enchanted_book");
            let (id, level) = enchant::read(&o.sell, "stored_enchantments")[0];
            let key = enchant::all()[id as usize].key;
            // 2 + [0, 5 + 10 * level) + 3 * level, doubled for treasure-like ones (mending...).
            let lo = 2 + 3 * level;
            let hi = lo + 4 + 10 * level;
            let doubled = loot::registry_ids("enchantment", "#minecraft:double_trade_price").iter().any(|d| d == key);
            let (lo, hi) = if doubled { (lo * 2, hi * 2) } else { (lo, hi) };
            assert!((lo.min(64)..=hi.min(64)).contains(&o.buy.count), "{key} {level}: {}", o.buy.count);
            assert_eq!(o.cost_b().id, item("book"));
        }
    }
}
