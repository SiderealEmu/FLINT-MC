//! Where things come from: what the loot tables can give and what traders sell, for plugins that
//! show it or look it up (`server.loot-of`, `server.loot-with`, `server.known-trades`).

use super::recipes::full_id;
use super::{KnownTrade, LootCondition, LootLine, content};
use crate::game::api_stack;
use crate::game::loot::{self, told};
use crate::game::trade;
use parking_lot::Mutex;
use std::collections::HashMap;

/// Every loot table: the game's, those of data packs and those of plugins' blocks.
pub fn tables() -> Vec<String> {
    let mut all = loot::ids("loot_table");
    all.extend(content::get().into_iter().flat_map(|c| c.loot_tables().map(str::to_string)));
    all.sort();
    all.dedup();
    all
}

pub fn lines(table: &str) -> Option<Vec<LootLine>> {
    let table = &*super::own_names::loot_table(table);
    let line = |l: told::Line| {
        let item = api_stack(&l.item)?;
        Some(LootLine { item, least: l.least as u32, most: l.most as u32, chance: l.chance as f32, conditions: conditions(l.asks) })
    };
    Some(told::lines(table)?.into_iter().filter_map(line).collect())
}

fn conditions(asks: Vec<told::Asks>) -> Vec<LootCondition> {
    asks.into_iter().map(|a| LootCondition { name: a.name, not: a.not, json: a.json }).collect()
}

/// Which tables give each item, by what plugins call it.
type Index = HashMap<String, Vec<String>>;

/// The tables that can give an item. All are looked through once, and again when a data pack has
/// changed them.
pub fn tables_with(item: &str) -> Vec<String> {
    static INDEX: Mutex<Option<(loot::Age, Index)>> = Mutex::new(None);
    let now = loot::Age::now();
    let mut index = INDEX.lock();
    if index.as_ref().is_none_or(|(made, _)| *made != now) {
        let mut found = Index::new();
        for table in tables() {
            for line in lines(&table).unwrap_or_default() {
                let of = found.entry(line.item.id).or_default();
                if of.last() != Some(&table) {
                    of.push(table.clone());
                }
            }
        }
        *index = Some((now, found));
    }
    index.as_ref().and_then(|(_, found)| found.get(&full_id(&super::own_names::item(item)))).cloned().unwrap_or_default()
}

pub fn json(table: &str) -> Option<String> {
    loot::json("loot_table", &super::own_names::loot_table(table)).map(|t| t.to_string())
}

/// The trades of a kind of trader, or all there are.
pub fn trades(trader: Option<&str>) -> Vec<KnownTrade> {
    let trader = trader.map(full_id);
    let one = |t: trade::Known| {
        Some(KnownTrade {
            wants: api_stack(&t.wants)?,
            also: t.also.as_ref().and_then(api_stack),
            gives: api_stack(&t.gives)?,
            id: t.id,
            trader: t.trader,
            level: t.level,
            chance: t.chance as f32,
            wants_most: t.wants_most as u32,
            max_uses: t.max_uses as u32,
            villager_experience: t.xp as u32,
            conditions: conditions(t.asks),
        })
    };
    trade::known(trader.as_deref()).into_iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_found_by_what_they_give() {
        let _content = content::tests::with_test_blocks();
        let all = tables();
        assert!(all.len() > 1400 && all.is_sorted() && all.iter().any(|t| t == "minecraft:entities/zombie"));
        let disc = tables_with("music_disc_otherside");
        assert!(disc.iter().any(|t| t == "minecraft:chests/simple_dungeon"), "{disc:?}");
        assert!(tables_with("minecraft:bedrock").is_empty() && tables_with("gems:nothing").is_empty());
        // A plugin's block gives itself, and its table is one like any other.
        let c = content::get().unwrap();
        let table = c.loot_tables().next().unwrap();
        let line = &lines(table).unwrap()[0];
        assert!(tables_with(&line.item.id).iter().any(|t| t == table), "{table}: {line:?}");
        assert!(json(table).unwrap().contains("pools") && json("no:such").is_none() && lines("no:such").is_none());
    }

    #[test]
    fn trades_are_told_by_trader_and_level() {
        let farmer = trades(Some("farmer"));
        let wheat = farmer.iter().find(|t| t.id == "minecraft:farmer/1/wheat_emerald").unwrap();
        assert_eq!((wheat.wants.id.as_str(), wheat.wants.count, wheat.wants_most, wheat.gives.id.as_str()), ("minecraft:wheat", 20, 20, "minecraft:emerald"));
        assert_eq!(
            (wheat.trader.as_str(), wheat.level, wheat.max_uses, wheat.villager_experience, wheat.also.is_some()),
            ("minecraft:farmer", 1, 16, 2, false)
        );
        // Two of the five of the first level.
        assert!((wheat.chance - 0.4).abs() < 0.001 && wheat.conditions.is_empty(), "{}", wheat.chance);
        assert!(farmer.is_sorted_by_key(|t| t.level) && farmer.iter().any(|t| t.level == 5));
        // An enchanted book has another price each time, and no enchantment on what is shown.
        let books = trades(Some("minecraft:librarian"));
        let book = books.iter().find(|t| t.gives.id == "minecraft:enchanted_book").unwrap();
        assert!(book.wants.id == "minecraft:emerald" && (book.wants.count as u32) < 12 && book.wants_most > 40, "{} to {}", book.wants.count, book.wants_most);
        assert!(book.gives.enchantments.is_empty() && book.also.as_ref().unwrap().id == "minecraft:book");
        // Where a cartographer comes from.
        let maps = trades(Some("minecraft:cartographer"));
        let map = maps.iter().find(|t| !t.conditions.is_empty()).unwrap();
        assert!(
            map.conditions[0].name == "minecraft:entity_properties" && map.conditions[0].json.contains("minecraft:villager/variant"),
            "{}",
            map.conditions[0].json
        );
        let all = trades(None);
        assert!(all.len() > 200 && all.iter().any(|t| t.trader == "minecraft:wandering_trader" && t.level == 0));
        assert!(all.iter().all(|t| t.chance > 0.0 && t.chance <= 1.0 && t.wants_most >= t.wants.count as u32));
        assert!(trades(Some("gems:jeweller")).is_empty());
    }
}
