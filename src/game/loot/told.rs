//! What a loot table can give, told without rolling it, for those who show it: each item with how
//! likely it is, how many come at once and what has to hold for it.
//!
//! The numbers are worked out from the table as it is written: by hand or with a tool without
//! enchantments, without luck, by somebody for whom all holds that is asked for.

use super::*;
use std::collections::BTreeMap;

/// Tables in tables are followed this deep.
const DEPTH: usize = 8;
/// A number that can be more than this many different ones is told by its ends.
const SPREAD: i64 = 1000;
/// Modifiers that do the same to every stack: what they make of an item is shown.
const PLAIN: [&str; 13] = [
    "set_components",
    "set_potion",
    "set_name",
    "set_lore",
    "set_custom_data",
    "set_banner_pattern",
    "set_book_cover",
    "set_custom_model_data",
    "set_fireworks",
    "set_firework_explosion",
    "set_written_book_pages",
    "set_writable_book_pages",
    "set_item",
];

/// Something a table can give.
#[derive(Clone, Debug)]
pub struct Line {
    /// One of it.
    pub item: ItemStack,
    /// How many come at once, if any do.
    pub least: i32,
    pub most: i32,
    /// How likely one roll of the table gives any, 0 to 1.
    pub chance: f64,
    /// What else has to hold.
    pub asks: Vec<Asks>,
}

/// A condition that is not a matter of chance.
#[derive(Clone, Debug, PartialEq)]
pub struct Asks {
    /// Its kind (`minecraft:killed_by_player`), or the predicate it names
    /// (`minecraft:tool/can_silk_touch`).
    pub name: String,
    /// It must not hold.
    pub not: bool,
    /// The condition as the table has it.
    pub json: String,
}

/// What a table can give, in the table's order; None when there is no such table.
pub fn lines(table: &str) -> Option<Vec<Line>> {
    let mut inside = Vec::new();
    let found = named(table, &mut inside)?;
    let line = |s: Sort| Line { least: s.count.least().max(1), most: s.count.most().max(1), item: s.item, chance: s.chance.min(1.0), asks: s.asks };
    Some(found.into_iter().filter(|s| s.chance > 0.0).map(line).collect())
}

/// What a condition (one, a list, or a predicate's id) asks for that is not a matter of chance.
pub fn asks_of(condition: &Value) -> Vec<Asks> {
    all_of(condition).asks
}

/// What a number can be, and how likely each value is.
#[derive(Clone, Debug)]
struct Spread(BTreeMap<i32, f64>);

impl Spread {
    fn is(n: i32) -> Spread {
        Spread(BTreeMap::from([(n, 1.0)]))
    }

    fn least(&self) -> i32 {
        self.0.keys().next().copied().unwrap_or(0)
    }

    fn most(&self) -> i32 {
        self.0.keys().next_back().copied().unwrap_or(0)
    }

    fn mean(&self) -> f64 {
        self.0.iter().map(|(&n, p)| n as f64 * p).sum()
    }

    fn of(n: &Int) -> Spread {
        match n {
            Int::Is(n) => Spread::is(*n),
            Int::Between(b) => {
                let (lo, hi) = (Spread::of(&b.0).least(), Spread::of(&b.1).most());
                let many = (hi as i64 - lo as i64 + 1).max(1);
                match many {
                    1 => Spread::is(lo),
                    2..=SPREAD => Spread((lo..=hi).map(|n| (n, 1.0 / many as f64)).collect()),
                    _ => Spread(BTreeMap::from([(lo, 0.5), (hi, 0.5)])),
                }
            }
            Int::Sum(l) => l.iter().fold(Spread::is(0), |all, n| all.plus(&Spread::of(n))),
            Int::Binomial(b) => Spread::tries(Spread::of(&b.0).most(), chance_of(&b.1)),
            Int::Other(_) => Spread::is(1),
        }
    }

    /// How many of `n` tries come off.
    fn tries(n: i32, p: f64) -> Spread {
        let one = Spread(BTreeMap::from([(0, 1.0 - p), (1, p)]));
        (0..n.clamp(0, 256)).fold(Spread::is(0), |all, _| all.plus(&one)).without_none()
    }

    fn without_none(mut self) -> Spread {
        self.0.retain(|_, p| *p > 0.0);
        self
    }

    fn plus(&self, other: &Spread) -> Spread {
        if self.0.len() as i64 * other.0.len() as i64 > SPREAD * 64 {
            return Spread(BTreeMap::from([(self.least().saturating_add(other.least()), 0.5), (self.most().saturating_add(other.most()), 0.5)]));
        }
        let mut sum = BTreeMap::new();
        for (a, p) in &self.0 {
            for (b, q) in &other.0 {
                *sum.entry(a.saturating_add(*b)).or_insert(0.0) += p * q;
            }
        }
        Spread(sum)
    }

    fn clamped(self, lo: i32, hi: i32) -> Spread {
        let mut out = BTreeMap::new();
        for (n, p) in self.0 {
            *out.entry(n.max(lo).min(hi)).or_insert(0.0) += p;
        }
        Spread(out)
    }

    /// This, or with a chance of `p` the other.
    fn or(self, other: Spread, p: f64) -> Spread {
        let mut out: BTreeMap<i32, f64> = self.0.into_iter().map(|(n, q)| (n, q * (1.0 - p))).collect();
        for (n, q) in other.0 {
            *out.entry(n).or_insert(0.0) += q * p;
        }
        Spread(out)
    }

    /// How likely it is 1 or more, and what it is then.
    fn some(mut self) -> (f64, Spread) {
        self.0.retain(|&n, p| n > 0 && *p > 0.0);
        let any: f64 = self.0.values().sum();
        self.0.values_mut().for_each(|p| *p /= any);
        (any, self)
    }
}

/// A chance as it is on average.
fn chance_of(f: &Float) -> f64 {
    fn mean(f: &Float) -> f64 {
        match f {
            Float::Is(n) => *n as f64,
            Float::Between(b) => (mean(&b.0) + mean(&b.1)) / 2.0,
            Float::Sum(l) => l.iter().map(mean).sum(),
            Float::Int(i) => Spread::of(i).mean(),
            Float::Other(_) => 1.0,
        }
    }
    mean(f).clamp(0.0, 1.0)
}

/// An item on its way out of the table.
#[derive(Clone)]
struct Sort {
    item: ItemStack,
    count: Spread,
    chance: f64,
    asks: Vec<Asks>,
}

/// An entry that can be picked.
struct Choice {
    weight: f64,
    chance: f64,
    asks: Vec<Asks>,
    gives: Vec<Sort>,
    /// Which child of which `alternatives` it comes from: there is only one of those at a time.
    forks: Forks,
}

type Forks = Vec<(usize, usize)>;

impl Choice {
    fn goes_with(&self, other: &Choice) -> bool {
        !self.forks.iter().any(|(fork, child)| other.forks.iter().any(|(f, c)| f == fork && c != child))
    }
}

/// What has to hold to get somewhere: how likely it is as far as it is a matter of chance, and the
/// rest.
#[derive(Clone)]
struct Way {
    chance: f64,
    asks: Vec<Asks>,
}

impl Way {
    const OPEN: Way = Way { chance: 1.0, asks: Vec::new() };

    fn and(mut self, other: Way) -> Way {
        self.chance *= other.chance;
        for a in other.asks {
            if !self.asks.contains(&a) {
                self.asks.push(a);
            }
        }
        self
    }

    /// The `condition` and `conditions` of a pool, an entry or a modifier.
    fn to(v: &Value) -> Way {
        all_of(&v["condition"]).and(all_of(&v["conditions"]))
    }
}

/// One condition, a list of them or the ones a #tag names, which all have to hold.
fn all_of(v: &Value) -> Way {
    match v {
        Value::Null => Way::OPEN,
        Value::Array(l) => l.iter().fold(Way::OPEN, |way, c| way.and(all_of(c))),
        Value::String(tag) if tag.starts_with('#') => {
            let ids = registry_tag("predicate", &tag[1..]).unwrap_or_default();
            ids.into_iter().fold(Way::OPEN, |way, id| way.and(all_of(&Value::String(id))))
        }
        c => one(c),
    }
}

fn one(c: &Value) -> Way {
    let asks = |name: &str, not: bool, c: &Value| Way { chance: 1.0, asks: vec![Asks { name: full(name), not, json: c.to_string() }] };
    let luck = |chance: f64| Way { chance: chance.clamp(0.0, 1.0), asks: Vec::new() };
    if let Value::String(name) = c {
        return asks(name, false, c);
    }
    let ty = c["type"].as_str().or(c["condition"].as_str()).unwrap_or("");
    match strip(ty) {
        "survives_explosion" => Way::OPEN,
        "random_chance" => luck(chance_of(&Float::of(&c["chance"]))),
        "random_chance_with_enchanted_bonus" => luck(chance_of(&Float::of(&c["unenchanted_chance"]))),
        "table_bonus" => luck(arr(&c["chances"]).first().and_then(Value::as_f64).unwrap_or(0.0)),
        "all_of" => all_of(&c["terms"]),
        "any_of" | "alternative" => {
            let terms: Vec<Way> = arr(&c["terms"]).iter().map(all_of).collect();
            let missed: f64 = terms.iter().filter(|t| t.asks.is_empty()).map(|t| 1.0 - t.chance).product();
            if missed <= 0.0 || terms.iter().all(|t| t.asks.is_empty()) { luck(1.0 - missed) } else { asks(ty, false, c) }
        }
        "inverted" => {
            let mut term = all_of(&c["term"]);
            match &mut term.asks[..] {
                [] => luck(1.0 - term.chance),
                [one] if term.chance >= 1.0 => {
                    one.not = !one.not;
                    term
                }
                _ => asks("all_of", true, &c["term"]),
            }
        }
        _ => asks(ty, false, c),
    }
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// What the table of this name gives, or all that a #tag names. One that is being looked at
/// already gives nothing.
fn named(name: &str, inside: &mut Vec<String>) -> Option<Vec<Sort>> {
    if let Some(tag) = name.strip_prefix('#') {
        let ids = registry_tag("loot_table", tag).unwrap_or_default();
        return Some(ids.iter().filter_map(|id| named(id, inside)).flatten().collect());
    }
    let id = strip(name).to_string();
    if inside.len() >= DEPTH || inside.contains(&id) {
        return Some(Vec::new());
    }
    let table = load("loot_table", name)?;
    inside.push(id);
    let found = written(&table, inside);
    inside.pop();
    Some(found)
}

/// What a table gives that is written out.
fn written(t: &Value, inside: &mut Vec<String>) -> Vec<Sort> {
    let mut out: Vec<Sort> = Vec::new();
    for pool in arr(&t["pools"]) {
        let way = Way::to(pool);
        let rolls = Spread::of(&Int::of(&pool["rolls"]));
        let mut choices = Vec::new();
        for e in arr(&pool["entries"]) {
            entry(e, Way::OPEN, &Forks::new(), inside, &mut choices);
        }
        // (Itself, and as many of the others as are there.)
        let there = |c: &Choice| choices.iter().filter(|o| o.goes_with(c)).map(|o| o.weight * o.chance).sum::<f64>();
        let among: Vec<f64> = choices.iter().map(|c| c.weight + there(c) - c.weight * c.chance).collect();
        for (c, among) in choices.into_iter().zip(among) {
            let picked = if among > 0.0 { c.chance * c.weight / among } else { 0.0 };
            for sort in c.gives {
                let Some(sort) = through(pool, sort).and_then(|s| through(t, s)) else { continue };
                let (any, count) = sort.count.some();
                let once = (picked * sort.chance * any).min(1.0);
                let chance: f64 = rolls.0.iter().map(|(&n, p)| p * (1.0 - (1.0 - once).powi(n.max(0)))).sum();
                let asks =
                    Way { chance: 1.0, asks: way.asks.clone() }.and(Way { chance: 1.0, asks: c.asks.clone() }).and(Way { chance: 1.0, asks: sort.asks }).asks;
                out.push(Sort { item: sort.item, count, chance: way.chance * chance, asks });
            }
        }
    }
    out
}

/// The choices an entry is: itself, one of its children, each thing in its tag. Returns how likely
/// it is one at all, as far as that is a matter of chance; none where it is not.
fn entry(e: &Value, before: Way, forks: &Forks, inside: &mut Vec<String>, out: &mut Vec<Choice>) -> Option<f64> {
    let own = Way::to(e);
    let known = own.asks.is_empty().then_some(own.chance);
    let way = before.and(own);
    let expand = e["expand"].as_bool() == Some(true);
    let mut leaf = |gives: Vec<Sort>| {
        let gives = gives.into_iter().filter_map(|s| through(e, s)).collect();
        let weight = e["weight"].as_f64().unwrap_or(1.0).max(0.0);
        out.push(Choice { weight, chance: way.chance, asks: way.asks.clone(), gives, forks: forks.clone() });
    };
    let sort = |i: u16| Sort { item: ItemStack::new(i, 1), count: Spread::is(1), chance: 1.0, asks: Vec::new() };
    match strip(e["type"].as_str().unwrap_or("")) {
        "alternatives" => {
            // The first that fits: each is told as if those before it had not.
            // (The number of choices before it tells this fork from the others beside it, and how
            // deep it is from those around it.)
            let fork = out.len() * 64 + forks.len();
            let mut left = 1.0;
            for (n, child) in arr(&e["children"]).iter().enumerate() {
                if left <= 0.0 {
                    break;
                }
                let forks = forks.iter().copied().chain([(fork, n)]).collect();
                let come = entry(child, Way { chance: way.chance * left, asks: way.asks.clone() }, &forks, inside, out);
                left *= 1.0 - come.unwrap_or(0.0);
            }
        }
        "group" => arr(&e["children"]).iter().for_each(|child| {
            entry(child, way.clone(), forks, inside, out);
        }),
        "sequence" => {
            let mut way = way;
            for child in arr(&e["children"]) {
                entry(child, way.clone(), forks, inside, out);
                way = way.and(Way::to(child));
            }
        }
        "item" => match e["name"].as_str().and_then(items::item_id) {
            Some(i) => leaf(vec![sort(i)]),
            None => leaf(Vec::new()),
        },
        "tag" if expand => tag_members(e).into_iter().for_each(|i| leaf(vec![sort(i)])),
        "tag" => leaf(tag_members(e).into_iter().map(sort).collect()),
        "loot_table" => {
            let tables: Vec<Value> = match &e["value"] {
                Value::Array(l) => l.clone(),
                Value::String(tag) if tag.starts_with('#') => {
                    registry_tag("loot_table", &tag[1..]).unwrap_or_default().into_iter().map(Value::String).collect()
                }
                one => vec![one.clone()],
            };
            let mut gives = |t: &Value| match t {
                Value::String(name) => named(name, inside).unwrap_or_default(),
                t => written(t, inside),
            };
            if expand {
                tables.iter().for_each(|t| leaf(gives(t)));
            } else {
                leaf(tables.iter().flat_map(gives).collect());
            }
        }
        _ => leaf(Vec::new()),
    }
    known
}

/// An item after the modifiers of a table, a pool or an entry; None when they drop it.
fn through(of: &Value, sort: Sort) -> Option<Sort> {
    [&of["modifier"], &of["functions"]].into_iter().try_fold(sort, |s, m| modified(m, s, 0))
}

fn modified(m: &Value, mut s: Sort, depth: usize) -> Option<Sort> {
    match m {
        Value::Null => return Some(s),
        Value::Array(l) => return l.iter().try_fold(s, |s, m| modified(m, s, depth)),
        Value::String(name) => {
            let file = load("item_modifier", name).filter(|_| depth < DEPTH);
            return match file {
                Some(m) => modified(&m, s, depth + 1),
                None => Some(s),
            };
        }
        _ => {}
    }
    let when = Way::to(m);
    let always = when.asks.is_empty() && when.chance >= 1.0;
    let ty = strip(m["type"].as_str().or(m["function"].as_str()).unwrap_or(""));
    // One that is not always done leaves both as they can be.
    let part = if when.asks.is_empty() { when.chance } else { 0.5 };
    let counted = match ty {
        "set_count" => {
            let count = Spread::of(&Int::of(&m["count"]));
            if m["add"].as_bool() == Some(true) { s.count.plus(&count) } else { count }
        }
        "limit_count" => {
            let bound = |k: &str| m["limit"].get(k).map(|v| Spread::of(&Int::of(v)));
            let fixed = m["limit"].is_number().then(|| Spread::of(&Int::of(&m["limit"])));
            let lo = fixed.clone().or_else(|| bound("min")).map_or(i32::MIN, |b| b.least());
            let hi = fixed.or_else(|| bound("max")).map_or(i32::MAX, |b| b.most());
            s.count.clone().clamped(lo, hi)
        }
        "apply_bonus" if strip(m["formula"].as_str().unwrap_or("")) == "binomial_with_bonus_count" => {
            let p = &m["parameters"];
            let extra = p["extra"].as_i64().unwrap_or(0).clamp(0, 256) as i32;
            s.count.plus(&Spread::tries(extra, p["probability"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0)))
        }
        "sequence" if always => return modified(&m["functions"], s, depth + 1).filter(|_| depth < DEPTH),
        "discard" if always => return None,
        // Some make another item of it.
        "enchant_randomly" | "enchant_with_levels" | "set_enchantments" if always && s.item.info().name == "book" => {
            s.item.id = items::item_id("minecraft:enchanted_book").unwrap_or(s.item.id);
            return Some(s);
        }
        "exploration_map" if always && s.item.info().name == "map" => {
            s.item.id = items::item_id("minecraft:filled_map").unwrap_or(s.item.id);
            return Some(s);
        }
        _ if always && PLAIN.contains(&ty) => {
            s.item = Modifier::of(m).apply(&Ctx { random: Rand::seeded(1), ..Default::default() }, s.item);
            return (!s.item.is_empty()).then_some(s);
        }
        _ => return Some(s),
    };
    s.count = if always { counted } else { s.count.or(counted, part) };
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn told(table: Value) -> Vec<(String, i32, i32, f64, Vec<String>)> {
        let mut inside = Vec::new();
        written(&table, &mut inside).into_iter().map(short).collect()
    }

    fn short(s: Sort) -> (String, i32, i32, f64, Vec<String>) {
        let asks = s.asks.iter().map(|a| format!("{}{}", if a.not { "!" } else { "" }, strip(&a.name))).collect();
        (s.item.info().name.to_string(), s.count.least(), s.count.most(), (s.chance * 1000.0).round() / 1000.0, asks)
    }

    fn vanilla(table: &str) -> Vec<(String, i32, i32, f64, Vec<String>)> {
        let line = |l: Line| {
            (
                l.item.info().name.to_string(),
                l.least,
                l.most,
                (l.chance * 1000.0).round() / 1000.0,
                l.asks.iter().map(|a| format!("{}{}", if a.not { "!" } else { "" }, strip(&a.name))).collect(),
            )
        };
        lines(table).unwrap_or_else(|| panic!("{table}")).into_iter().map(line).collect()
    }

    #[test]
    fn chances_are_worked_out() {
        let item = |name: &str, more: Value| {
            let mut e = json!({ "type": "minecraft:item", "name": name });
            e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            e
        };
        // One of three by weight, twice: 1 - (3/4)^2.
        let t = json!({ "pools": [{ "rolls": 2, "entries": [
            item("minecraft:stick", json!({ "weight": 1 })),
            item("minecraft:stone", json!({ "weight": 2, "modifier": { "type": "minecraft:set_count", "count": { "type": "minecraft:uniform", "min": 0, "max": 3 } } })),
            { "type": "minecraft:empty" },
        ] }] });
        // (A stone comes in 3 of 4 cases: 1 - (1 - 0.5 * 0.75)^2.)
        assert_eq!(told(t), [("stick".into(), 1, 1, 0.438, vec![]), ("stone".into(), 1, 3, 0.609, vec![])]);
        // Chance on the way in, and what is asked for.
        let t = json!({ "pools": [{ "rolls": { "type": "minecraft:uniform", "min": 0, "max": 1 }, "condition": { "type": "minecraft:killed_by_player" }, "entries": [
            item("minecraft:stick", json!({ "condition": [{ "type": "minecraft:random_chance", "chance": 0.5 }, { "type": "minecraft:survives_explosion" }] })),
        ] }] });
        assert_eq!(told(t), [("stick".into(), 1, 1, 0.25, vec!["killed_by_player".into()])]);
        // The second of two alternatives comes when the first does not.
        let t = json!({ "pools": [{ "rolls": 1, "entries": [{ "type": "minecraft:alternatives", "children": [
            item("minecraft:flint", json!({ "condition": { "type": "minecraft:table_bonus", "enchantment": "minecraft:fortune", "chances": [0.1, 1.0] } })),
            item("minecraft:gravel", json!({})),
            item("minecraft:stick", json!({})),
        ] }] }] });
        assert_eq!(told(t), [("flint".into(), 1, 1, 0.1, vec![]), ("gravel".into(), 1, 1, 0.9, vec![])]);
        // A thing that must not hold, and a count that is another when something does.
        let t = json!({ "pools": [{ "rolls": 1, "entries": [item("minecraft:stick", json!({
            "condition": { "type": "minecraft:inverted", "term": "minecraft:tool/can_silk_touch" },
            "modifier": [{ "type": "minecraft:set_count", "count": 2, "condition": { "type": "minecraft:match_block", "block": "minecraft:stone" } }],
        }))] }] });
        assert_eq!(told(t), [("stick".into(), 1, 2, 1.0, vec!["!tool/can_silk_touch".into()])]);
        assert!(told(json!({})).is_empty());
    }

    #[test]
    fn the_games_tables_are_told() {
        let one = |name: &str, least: i32, most: i32, chance: f64, asks: &[&str]| {
            (name.to_string(), least, most, chance, asks.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(vanilla("minecraft:blocks/stone"), [one("stone", 1, 1, 1.0, &["tool/can_silk_touch"]), one("cobblestone", 1, 1, 1.0, &[])]);
        assert_eq!(vanilla("blocks/gravel")[1..], [one("flint", 1, 1, 0.1, &[]), one("gravel", 1, 1, 0.9, &[])]);
        let zombie = vanilla("minecraft:entities/zombie");
        assert_eq!(zombie[0], one("rotten_flesh", 1, 2, 0.667, &[]));
        assert!(zombie.iter().any(|l| l.0 == "iron_ingot" && l.4.contains(&"killed_by_player".to_string()) && l.3 < 0.02), "{zombie:?}");
        assert_eq!(lines("minecraft:nothing_such").map(|l| l.len()), None);
        // Every table can be told, and all numbers make sense.
        let mut empty = 0;
        for id in ids("loot_table") {
            let all = lines(&id).unwrap();
            empty += all.is_empty() as usize;
            for l in &all {
                assert!(l.chance > 0.0 && l.chance <= 1.0 && l.least >= 1 && l.most >= l.least && !l.item.is_empty(), "{id}: {l:?}");
            }
        }
        assert!(empty < 60, "{empty} tables give nothing");
    }

    /// The chances told are those that rolls have.
    #[test]
    fn what_is_told_is_what_comes() {
        for table in [
            "minecraft:chests/simple_dungeon",
            "minecraft:chests/village/village_weaponsmith",
            "minecraft:gameplay/piglin_bartering",
            "minecraft:entities/witch",
        ] {
            const ROLLS: usize = 4000;
            let mut had: BTreeMap<u16, usize> = BTreeMap::new();
            for seed in 0..ROLLS {
                let mut got: Vec<u16> = roll(table, &Ctx { random: Rand::seeded(seed as i64 + 1), ..Default::default() }).iter().map(|s| s.id).collect();
                got.sort_unstable();
                got.dedup();
                got.into_iter().for_each(|i| *had.entry(i).or_default() += 1);
            }
            let mut told: BTreeMap<u16, f64> = BTreeMap::new();
            for l in lines(table).unwrap() {
                let missed = told.entry(l.item.id).or_insert(1.0);
                *missed *= 1.0 - l.chance;
            }
            for (item, missed) in &told {
                let is = *had.get(item).unwrap_or(&0) as f64 / ROLLS as f64;
                assert!((is - (1.0 - missed)).abs() < 0.04, "{table}: {} is told {:.3} and came {is:.3}", items::ITEMS[*item as usize].name, 1.0 - missed);
            }
            assert!(had.keys().all(|i| told.contains_key(i)), "{table}");
        }
    }
}
