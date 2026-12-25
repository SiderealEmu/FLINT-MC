//! Clicks in Java's recipe book (vanilla `ServerPlaceRecipe`).

use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::sim;
use super::*;
use crate::game::recipe::recipes;

/// A recipe clicked, once or for as many as there are.
fn click(s: &mut Sim, id: i32, recipe: &str, max: bool) {
    let r = recipes().by_key[&format!("minecraft:{recipe}")];
    s.players.get_mut(&id).unwrap().book.known.insert(r);
    let (window, display) = (s.players[&id].menu.window, recipes().displays_of(r)[0]);
    s.handle(ToGame::PlaceRecipe { id, window, display, max });
}

fn put(s: &mut Sim, id: i32, slot: usize, item: &str, n: u8) {
    s.players.get_mut(&id).unwrap().inv.set(slot, ItemStack::new(items::item_id(item).unwrap(), n));
}

fn words(l: &[ItemStack]) -> Vec<(&'static str, u8)> {
    l.iter().filter(|s| !s.is_empty()).map(|s| (s.info().name, s.count)).collect()
}

#[test]
fn a_hint_leaves_nothing_to_take() {
    let mut s = sim("recipe_book_hint");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.command_setblock([2, -60, 0], "crafting_table");
    s.use_item_on(id, 0, 2, -60, 0, 1, [0.5, 1.0, 0.5], false);
    put(&mut s, id, 3, "copper_block", 5);
    click(&mut s, id, "copper_ingot", true);
    let own = |s: &Sim| words(&s.players[&id].menu.own);
    assert_eq!(own(&s), [("copper_block", 5), ("copper_ingot", 9)]);
    // One more than is there of each does not work: all stays as it is.
    click(&mut s, id, "copper_ingot", false);
    assert_eq!(own(&s), [("copper_block", 5), ("copper_ingot", 9)]);
    // A recipe that lacks everything clears the grid, and with it what could be made.
    drain(&mut rx);
    click(&mut s, id, "ladder", false);
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::GhostRecipe { .. })));
    assert_eq!(own(&s), []);
    assert_eq!(words(&s.players[&id].inv.slots), [("copper_block", 5)]);
}

#[test]
fn recipes_go_where_the_client_asks() {
    let mut s = sim("recipe_book_places");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    // Too wide for the small grid: laid out as far as it goes (clients offer none).
    put(&mut s, id, 0, "stone", 3);
    click(&mut s, id, "stone_slab", false);
    assert_eq!(words(&s.players[&id].inv.slots[inventory::CRAFT..inventory::RESULT]), [("stone", 1); 3]);
    // Something for a smoker in a blast furnace.
    s.command_setblock([2, -60, 0], "blast_furnace");
    s.use_item_on(id, 0, 2, -60, 0, 1, [0.5, 1.0, 0.5], false);
    put(&mut s, id, 1, "beef", 7);
    click(&mut s, id, "cooked_beef_from_smoking", true);
    assert_eq!(words(&s.stored([2, -60, 0]).unwrap().items), [("beef", 7)]);
}

/// The input is taken out before the recipe is laid out, so it cooks from the beginning.
#[test]
fn a_recipe_from_the_book_starts_a_furnace_anew() {
    let at = [2, -60, 0];
    let mut s = sim("recipe_book_furnace");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.command_setblock(at, "furnace");
    s.use_item_on(id, 0, 2, -60, 0, 1, [0.5, 1.0, 0.5], false);
    let cooks = |s: &Sim| match &s.containers[&at].machine {
        Some(crate::game::machine::Machine::Furnace(f)) => (f.cook_timer, f.cook_total),
        _ => panic!("no furnace"),
    };
    assert_eq!(cooks(&s), (0, 0));
    // Nothing to lay out: the furnace knows how long nothing would take all the same.
    click(&mut s, id, "copper_ingot_from_smelting_raw_copper", false);
    assert_eq!(cooks(&s), (0, 200));
    put(&mut s, id, 1, "raw_copper", 7);
    click(&mut s, id, "copper_ingot_from_smelting_raw_copper", false);
    if let Some(crate::game::machine::Machine::Furnace(f)) = &mut s.containers.get_mut(&at).unwrap().machine {
        f.cook_timer = 90;
    }
    click(&mut s, id, "copper_ingot_from_smelting_raw_copper", false);
    assert_eq!((cooks(&s), s.containers[&at].items[0].count), ((0, 200), 2));
}

/// Whoever drops what they hold has taken it off their screen already (`ServerPlayer.drop`).
#[test]
fn a_drop_is_not_told_to_who_drops() {
    let mut s = sim("drop_told");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    let mut many = ItemStack::new(items::item_id("stick").unwrap(), 99);
    many.set_component("max_stack_size", crate::nbt::Tag::Int(99));
    s.players.get_mut(&id).unwrap().inv.set(0, many);
    s.run_tick();
    drain(&mut rx);
    for (all, left) in [(false, 98), (true, 0)] {
        s.handle(ToGame::DropHeld { id, all });
        assert_eq!(s.players[&id].inv.slots[0].count, left);
        assert!(!drain(&mut rx).iter().any(|e| matches!(&**e, Event::Inventory { .. })));
    }
}

/// `handleSetCreativeModeSlot`: the client knows what it put there and is not told; a changed
/// grid makes something else; a stack that is too big is none; twenty a second may be thrown.
#[test]
fn creative_slots_are_believed() {
    let mut s = sim("creative_slots");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let stack = |item: &str, n: u8| ItemStack::new(items::item_id(item).unwrap(), n);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.run_tick();
    drain(&mut rx);
    s.handle(ToGame::CreativeSet { id, slot: Some(3), item: stack("stone", 64) });
    s.handle(ToGame::CreativeSet { id, slot: Some(4), item: stack("egg", 64) });
    s.run_tick();
    assert_eq!(words(&s.players[&id].inv.slots), [("stone", 64)]);
    assert!(!drain(&mut rx).iter().any(|e| matches!(&**e, Event::Inventory { .. })));
    // What a log makes is news.
    s.handle(ToGame::CreativeSet { id, slot: Some(inventory::CRAFT as u8), item: stack("oak_log", 1) });
    s.run_tick();
    let told: Vec<usize> = drain(&mut rx)
        .iter()
        .filter_map(|e| match &**e {
            Event::Inventory { slots, .. } => Some(slots.iter().map(|(i, _)| *i as usize).collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(told, [inventory::RESULT]);
    for _ in 0..200 {
        s.handle(ToGame::CreativeSet { id, slot: None, item: stack("stone", 1) });
    }
    assert_eq!(decor_tests::items(&s, "stone"), 74);
}

/// Recipes are what vanilla's advancements for them give, once: `/recipe take` is not undone by the
/// next plank in the bag, but an advancement taken away can be earned, and paid, again.
#[test]
fn recipes_taken_away_stay_away() {
    let mut s = sim("recipe_book_taken");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.adv_join(id);
    let name = s.players[&id].snap.name.clone();
    let knows = |s: &Sim| s.players[&id].book.known.contains(&recipes().by_key["minecraft:stick"]);
    let mut planks = |s: &mut Sim, slot| {
        put(s, id, slot, "oak_planks", 1);
        s.tell_inventory(id);
        knows(s)
    };
    assert!(planks(&mut s, 1), "learned with the first planks");
    s.console_command(&format!("recipe take {name} *"), false);
    assert!(!planks(&mut s, 2), "the advancement is there already");
    s.console_command(&format!("advancement revoke {name} only minecraft:recipes/misc/stick"), false);
    assert!(planks(&mut s, 3));
}
