//! Decorated pots, chiseled bookshelves and shelves on the flat test world (grass top at
//! y = -61).

use super::interact_tests::*;
use super::redstone_tests::sim;
use super::update::*;
use super::*;
use crate::game::blockfx::Fx;
use crate::nbt::Tag;

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

/// Right-click the north face of the block at `p` (the front of a block facing north) at
/// `x` from the block's west edge and `y` from its bottom.
fn click_front(s: &mut Sim, id: i32, p: P, x: f32, y: f32) {
    s.use_item_on(id, 0, p[0], p[1], p[2], NORTH, [x, y, 0.0], false);
}

fn inside(s: &Sim, p: P) -> Vec<(&'static str, u8)> {
    s.containers.get(&p).map(|c| c.items.iter().map(|i| if i.is_empty() { ("air", 0) } else { (i.info().name, i.count) }).collect()).unwrap_or_default()
}

fn saved(s: &Sim, p: P) -> crate::nbt::Compound {
    s.world.block_entity(p[0], p[1], p[2]).unwrap_or_default()
}

fn block_actions(evs: &[Arc<Event>]) -> Vec<(u8, u8)> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::BlockAction { action, param, .. } => Some((*action, *param)),
            _ => None,
        })
        .collect()
}

fn bedrock_sounds(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::LevelSound { name, .. } => Some(*name),
            Event::Fx(Fx::BedrockSound { name, .. }) => Some(*name),
            Event::Sound { bedrock, .. } if !bedrock.is_empty() => Some(*bedrock),
            _ => None,
        })
        .collect()
}

fn analog(s: &mut Sim, p: P) -> i32 {
    let st = s.bs(p);
    s.analog_signal(st, p)
}

fn run(s: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        s.run_tick();
        tick_block_entities(s);
    }
}

// ---------- decorated pots ----------

#[test]
fn a_pot_takes_one_kind_of_item_and_wobbles() {
    let (mut s, id, mut rx) = with_player("pot_use", "decorated_pot");
    give(&mut s, id, "stone", 3);
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!(inside(&s, B), [("stone", 1)]);
    assert_eq!(held(&s, id), ("stone", 2));
    let evs = drain(&mut rx);
    assert_eq!(block_actions(&evs), [(1, 0)], "the pot nods");
    assert_eq!(sounds(&evs), ["block.decorated_pot.insert"]);
    assert_eq!(bedrock_sounds(&evs), ["block.decorated_pot.insert"]);
    // Bedrock wobbles the pot from its block actor.
    let wobble = evs.iter().find_map(|e| match &**e {
        Event::Fx(Fx::BlockActor { data, .. }) => data.int("animation"),
        _ => None,
    });
    assert_eq!(wobble, Some(2));
    // Written to the world at once, under `item`.
    assert_eq!(saved(&s, B).compound("item").and_then(|i| i.str("id")), Some("minecraft:stone"));
    assert_eq!(analog(&mut s, B), 1);
    // The same kind stacks up, a pitch higher each time.
    click(&mut s, id, B);
    assert_eq!(inside(&s, B), [("stone", 2)]);
    let pitch = drain(&mut rx).iter().find_map(|e| match &**e {
        Event::Sound { java: "block.decorated_pot.insert", pitch, .. } => Some(*pitch),
        _ => None,
    });
    assert_eq!(pitch, Some(0.7 + 0.5 * (2.0 / 64.0)));
    // Another kind, or an empty hand, makes it shake its head.
    for item in ["dirt", "air"] {
        give(&mut s, id, item, if item == "air" { 0 } else { 5 });
        drain(&mut rx);
        click(&mut s, id, B);
        let evs = drain(&mut rx);
        assert_eq!(block_actions(&evs), [(1, 1)], "{item}");
        assert_eq!(sounds(&evs), ["block.decorated_pot.insert_fail"], "{item}");
        assert_eq!(inside(&s, B), [("stone", 2)]);
    }
    assert_eq!(held(&s, id), ("air", 0));
}

#[test]
fn a_full_pot_reads_fifteen_and_takes_no_more() {
    let (mut s, id, mut rx) = with_player("pot_full", "decorated_pot");
    let mut be = crate::nbt::Compound::new();
    be.insert("item", Tag::Compound(stack("ender_pearl", 15).to_nbt()));
    s.world.set_block_entity(B[0], B[1], B[2], "decorated_pot", be);
    assert_eq!(analog(&mut s, B), 14);
    give(&mut s, id, "ender_pearl", 4);
    click(&mut s, id, B);
    assert_eq!(inside(&s, B), [("ender_pearl", 16)]);
    assert_eq!(analog(&mut s, B), 15);
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!(block_actions(&drain(&mut rx)), [(1, 1)]);
    assert_eq!(held(&s, id), ("ender_pearl", 3));
}

#[test]
fn a_creative_player_keeps_what_goes_into_a_pot() {
    let (mut s, id, _rx) = with_player("pot_creative", "decorated_pot");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    give(&mut s, id, "stone", 1);
    click(&mut s, id, B);
    assert_eq!(inside(&s, B), [("stone", 1)]);
    assert_eq!(held(&s, id), ("stone", 1));
}

/// A pot at `B` with two sherds and two plain sides, holding three emeralds.
fn fancy_pot(s: &mut Sim) {
    s.command_setblock(B, "decorated_pot");
    let mut sherds = crate::nbt::Compound::new();
    for (side, item) in [("front", "skull_pottery_sherd"), ("back", "brick"), ("left", "brick"), ("right", "arms_up_pottery_sherd")] {
        sherds.insert(side, Tag::String(format!("minecraft:{item}")));
    }
    let mut be = crate::nbt::Compound::new();
    be.insert("sherds", Tag::Compound(sherds));
    be.insert("item", Tag::Compound(stack("emerald", 3).to_nbt()));
    s.world.set_block_entity(B[0], B[1], B[2], "decorated_pot", be);
}

#[test]
fn a_tool_shatters_a_pot_and_a_hand_takes_it_whole() {
    // A pickaxe: the four sides drop, and what the pot held.
    let (mut s, id, mut rx) = with_player("pot_break", "stone");
    fancy_pot(&mut s);
    give(&mut s, id, "iron_pickaxe", 1);
    drain(&mut rx);
    s.destroy_block(id, B[0], B[1], B[2]);
    assert_eq!(block(&s, B), "air");
    assert_eq!(items_on_ground(&s), [("arms_up_pottery_sherd", 1), ("brick", 1), ("brick", 1), ("emerald", 3), ("skull_pottery_sherd", 1)]);
    // The break everyone sees is of a cracked pot (it shatters).
    let broken = drain(&mut rx).iter().find_map(|e| match &**e {
        Event::BlockBroken { state, .. } => Some(kind::get_bool(*state, "cracked")),
        _ => None,
    });
    assert_eq!(broken, Some(true));
    // A bare hand: the pot drops as an item that remembers its sides.
    let (mut s, id, _rx) = with_player("pot_pick_up", "stone");
    fancy_pot(&mut s);
    s.destroy_block(id, B[0], B[1], B[2]);
    assert_eq!(items_on_ground(&s), [("decorated_pot", 1), ("emerald", 3)]);
    let pot = s.entities.values().find_map(|e| match &e.body {
        Body::Item { stack, .. } if stack.info().name == "decorated_pot" => Some(stack.clone()),
        _ => None,
    });
    let Some(Tag::Compound(sides)) = pot.as_ref().and_then(|p| p.component("pot_decorations")) else { panic!("no sides on {pot:?}") };
    // (An item with its components, as vanilla stores it.)
    assert_eq!(sides.compound("front").and_then(|c| c.str("id")), Some("minecraft:skull_pottery_sherd"));
    // Silk touch keeps a pot whole.
    let (mut s, id, _rx) = with_player("pot_silk", "stone");
    fancy_pot(&mut s);
    let mut pick = stack("iron_pickaxe", 1);
    let mut ench = crate::nbt::Compound::new();
    ench.insert("minecraft:silk_touch", Tag::Int(1));
    pick.set_component("enchantments", Tag::Compound(ench));
    assert_eq!(pick.enchantment("silk_touch"), 1);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, pick);
    s.destroy_block(id, B[0], B[1], B[2]);
    assert_eq!(items_on_ground(&s), [("decorated_pot", 1), ("emerald", 3)]);
}

#[test]
fn a_pot_placed_from_its_item_has_its_sides() {
    let (mut s, id, _rx) = with_player("pot_place", "stone");
    let mut pot = stack("decorated_pot", 1);
    let mut sides = crate::nbt::Compound::new();
    sides.insert("front", Tag::String("minecraft:angler_pottery_sherd".into()));
    pot.set_component("pot_decorations", Tag::Compound(sides));
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, pot);
    click(&mut s, id, B);
    let at: P = [B[0], B[1] + 1, B[2]];
    assert!(block(&s, at).starts_with("decorated_pot["), "{}", block(&s, at));
    // Saved as vanilla writes an item (`{id: ...}`).
    assert_eq!(saved(&s, at).compound("sherds").and_then(|c| c.compound("front")).and_then(|c| c.str("id")), Some("minecraft:angler_pottery_sherd"));
    // Bedrock lists back, left, right, front; plain sides are bricks.
    let actor = crate::world::encode::bedrock_block_actor(at[0], at[1], at[2], s.bs(at), Some(&saved(&s, at))).unwrap();
    assert_eq!(actor.str("id"), Some("DecoratedPot"));
    let names: Vec<&str> = actor.list("sherds").unwrap().iter().filter_map(|t| if let Tag::String(n) = t { Some(n.as_str()) } else { None }).collect();
    assert_eq!(names, ["minecraft:brick", "minecraft:brick", "minecraft:brick", "minecraft:angler_pottery_sherd"]);
    assert!(crate::game::blockfx::in_bedrock_chunk(&actor));
}

#[test]
fn hoppers_fill_and_empty_a_pot() {
    let mut s = sim("pot_hopper");
    s.command_setblock([0, -58, 0], "hopper[facing=down]");
    s.command_setblock([0, -59, 0], "decorated_pot");
    let pot: P = [0, -59, 0];
    let top = s.hopper_inv([0, -58, 0]).unwrap();
    s.inv_put(&top, 0, stack("stone", 3));
    s.inv_put(&top, 1, stack("dirt", 2));
    run(&mut s, 60);
    // The pot takes one kind: the dirt stays in the hopper.
    assert_eq!(inside(&s, pot), [("stone", 3)]);
    assert_eq!(s.inv_get(&top, 1).count, 2);
    assert_eq!(analog(&mut s, pot), 1);
    // A hopper below empties it again.
    s.command_setblock([0, -60, 0], "hopper[facing=down]");
    run(&mut s, 60);
    let low = s.hopper_inv([0, -60, 0]).unwrap();
    assert_eq!((s.inv_get(&low, 0).info().name, s.inv_get(&low, 0).count), ("stone", 3));
    // The pot empty, the dirt followed.
    assert_eq!(s.inv_get(&low, 1).count + inside(&s, pot)[0].1 + s.inv_get(&top, 1).count, 2);
    assert!(s.inv_get(&top, 1).count < 2);
    assert_eq!(analog(&mut s, pot), if inside(&s, pot)[0].1 > 0 { 1 } else { 0 });
}

#[test]
fn a_pot_replaced_or_blown_away_spills() {
    // `destroyBlock` (a piston, `/setblock destroy`): the stack spills, also when nobody
    // had touched the pot.
    let mut s = sim("pot_destroy");
    fancy_pot(&mut s);
    assert!(s.containers.get(&B).is_none());
    s.destroy_block_world(B, true, UPDATE_LIMIT);
    assert_eq!(items_on_ground(&s), [("decorated_pot", 1), ("emerald", 3)]);
    assert!(s.containers.get(&B).is_none() && s.world.block_entity(B[0], B[1], B[2]).is_none());
    // A change that skips such effects (`/setblock replace`) spills nothing.
    let mut s = sim("pot_replace");
    fancy_pot(&mut s);
    s.command_setblock(B, "stone");
    assert_eq!(items_on_ground(&s), []);
    assert!(s.containers.get(&B).is_none());
}

// ---------- chiseled bookshelves ----------

#[test]
fn the_front_of_a_bookshelf_has_six_slots() {
    use super::interact::hit_slot;
    let r = registry();
    let north = r.state("chiseled_bookshelf", |k| (k == "facing").then_some("north")).unwrap();
    // Seen from the front: the top row left to right, then the bottom row. Facing north,
    // the viewer's left is east.
    assert_eq!(hit_slot(north, NORTH, [0.9, 0.9, 0.0], 2, 3), Some(0));
    assert_eq!(hit_slot(north, NORTH, [0.5, 0.9, 0.0], 2, 3), Some(1));
    assert_eq!(hit_slot(north, NORTH, [0.1, 0.9, 0.0], 2, 3), Some(2));
    assert_eq!(hit_slot(north, NORTH, [0.9, 0.1, 0.0], 2, 3), Some(3));
    assert_eq!(hit_slot(north, NORTH, [0.0, 0.0, 0.0], 2, 3), Some(5));
    // Only the front has slots.
    for face in [0, 1, 3, 4, 5] {
        assert_eq!(hit_slot(north, face, [0.5, 0.5, 0.5], 2, 3), None);
    }
    let east = r.with_prop(north, "facing", "east");
    assert_eq!(hit_slot(east, 5, [1.0, 0.9, 0.9], 2, 3), Some(0));
    assert_eq!(hit_slot(east, 5, [1.0, 0.2, 0.1], 2, 3), Some(5));
    let south = r.with_prop(north, "facing", "south");
    assert_eq!(hit_slot(south, 3, [0.1, 0.9, 1.0], 2, 3), Some(0));
    let west = r.with_prop(north, "facing", "west");
    assert_eq!(hit_slot(west, 4, [0.0, 0.9, 0.1], 2, 3), Some(0));
    // A shelf: one row of three.
    assert_eq!(hit_slot(north, NORTH, [0.5, 0.1, 0.0], 1, 3), Some(1));
}

#[test]
fn books_go_into_a_bookshelf_slot_and_come_out() {
    let (mut s, id, mut rx) = with_player("bookshelf_use", "chiseled_bookshelf[facing=north]");
    give(&mut s, id, "book", 3);
    drain(&mut rx);
    // The middle of the top row.
    click_front(&mut s, id, B, 0.5, 0.9);
    assert_eq!(s.prop(B, "slot_1_occupied"), "true");
    assert_eq!(inside(&s, B)[1], ("book", 1));
    assert_eq!(held(&s, id), ("book", 2));
    let evs = drain(&mut rx);
    assert_eq!(sounds(&evs), ["block.chiseled_bookshelf.insert"]);
    assert_eq!(bedrock_sounds(&evs), ["insert"]);
    assert_eq!(analog(&mut s, B), 2);
    assert_eq!(saved(&s, B).int("last_interacted_slot"), Some(1));
    assert_eq!(saved(&s, B).list("Items").map(|l| l.len()), Some(1));
    // A filled slot gives its book back, whatever the hand holds.
    click_front(&mut s, id, B, 0.5, 0.9);
    assert_eq!(s.prop(B, "slot_1_occupied"), "false");
    assert_eq!(held(&s, id), ("book", 3));
    assert_eq!(sounds(&drain(&mut rx)), ["block.chiseled_bookshelf.pickup"]);
    // The comparator still reads the slot touched last.
    assert_eq!(analog(&mut s, B), 2);
    // The last slot, with an enchanted book.
    give(&mut s, id, "enchanted_book", 1);
    click_front(&mut s, id, B, 0.1, 0.1);
    assert_eq!(s.prop(B, "slot_5_occupied"), "true");
    assert_eq!(sounds(&drain(&mut rx)), ["block.chiseled_bookshelf.insert.enchanted"]);
    assert_eq!(analog(&mut s, B), 6);
    assert_eq!(held(&s, id), ("air", 0));
    // An empty hand on an empty slot does nothing; on the book, it takes it.
    click_front(&mut s, id, B, 0.9, 0.9);
    assert_eq!(analog(&mut s, B), 6);
    click_front(&mut s, id, B, 0.1, 0.1);
    assert_eq!(held(&s, id), ("enchanted_book", 1));
    assert_eq!(sounds(&drain(&mut rx)), ["block.chiseled_bookshelf.pickup.enchanted"]);
}

#[test]
fn other_items_and_other_sides_pass_a_bookshelf() {
    let (mut s, id, _rx) = with_player("bookshelf_pass", "chiseled_bookshelf[facing=north]");
    // The front takes every main-hand click, also one it does nothing with.
    give(&mut s, id, "stone", 2);
    click_front(&mut s, id, B, 0.5, 0.9);
    assert_eq!(block(&s, [B[0], B[1], B[2] - 1]), "air");
    assert_eq!(inside(&s, B).iter().filter(|i| i.0 != "air").count(), 0);
    // The other sides pass: a block goes on top.
    click(&mut s, id, B);
    assert_eq!(block(&s, [B[0], B[1] + 1, B[2]]), "stone");
    assert_eq!(held(&s, id), ("stone", 1));
    // A book against a side is not shelved (books are no blocks: nothing happens).
    give(&mut s, id, "book", 1);
    s.use_item_on(id, 0, B[0], B[1], B[2], 3, [0.5, 0.5, 1.0], false);
    assert_eq!(held(&s, id), ("book", 1));
    assert!(!block(&s, B).contains("=true"));
}

#[test]
fn hoppers_shelve_books_and_take_them_back() {
    let mut s = sim("bookshelf_hopper");
    s.command_setblock([0, -58, 0], "hopper[facing=down]");
    s.command_setblock([0, -59, 0], "chiseled_bookshelf[facing=north]");
    let shelf: P = [0, -59, 0];
    let top = s.hopper_inv([0, -58, 0]).unwrap();
    s.inv_put(&top, 0, stack("stone", 1));
    s.inv_put(&top, 1, stack("book", 2));
    run(&mut s, 40);
    // One book a slot; the stone never goes in.
    assert_eq!(&inside(&s, shelf)[..3], [("book", 1), ("book", 1), ("air", 0)]);
    assert_eq!(block(&s, shelf).matches("=true").count(), 2);
    assert_eq!(s.inv_get(&top, 0).info().name, "stone");
    assert_eq!(analog(&mut s, shelf), 2);
    s.command_setblock([0, -60, 0], "hopper[facing=down]");
    run(&mut s, 40);
    assert_eq!(block(&s, shelf).matches("=true").count(), 0);
    let low = s.hopper_inv([0, -60, 0]).unwrap();
    assert_eq!((s.inv_get(&low, 0).info().name, s.inv_get(&low, 0).count), ("book", 2));
    assert_eq!(analog(&mut s, shelf), 2, "the second slot was emptied last");
}

#[test]
fn a_broken_bookshelf_drops_its_books() {
    let (mut s, id, _rx) = with_player("bookshelf_break", "chiseled_bookshelf[facing=north]");
    give(&mut s, id, "book", 2);
    click_front(&mut s, id, B, 0.9, 0.9);
    click_front(&mut s, id, B, 0.1, 0.1);
    give(&mut s, id, "air", 0);
    s.destroy_block(id, B[0], B[1], B[2]);
    // Without silk touch the shelf itself drops nothing.
    assert_eq!(items_on_ground(&s), [("book", 1), ("book", 1)]);
    assert!(s.containers.get(&B).is_none());
}

// ---------- shelves ----------

fn be_events(evs: &[Arc<Event>]) -> usize {
    evs.iter().filter(|e| matches!(&***e, Event::BlockEntityData { ty: "shelf", .. })).count()
}

#[test]
fn a_shelf_swaps_the_held_stack_with_a_slot() {
    let (mut s, id, mut rx) = with_player("shelf_use", "oak_shelf[facing=north]");
    // Nothing to put down, nothing to take: the click passes.
    click_front(&mut s, id, B, 0.5, 0.5);
    give(&mut s, id, "diamond", 7);
    drain(&mut rx);
    // The whole stack goes onto the left slot (east, seen from the north).
    click_front(&mut s, id, B, 0.9, 0.5);
    assert_eq!(inside(&s, B), [("diamond", 7), ("air", 0), ("air", 0)]);
    assert_eq!(held(&s, id), ("air", 0));
    s.send_block_changes();
    let evs = drain(&mut rx);
    assert_eq!(sounds(&evs), ["block.shelf.place_item"]);
    assert_eq!(bedrock_sounds(&evs), ["place_item"]);
    assert_eq!(be_events(&evs), 1, "everyone near is sent the shelf's items");
    assert_eq!(saved(&s, B).list("Items").map(|l| l.len()), Some(1));
    // Another stack swaps with it.
    give(&mut s, id, "stick", 2);
    click_front(&mut s, id, B, 0.9, 0.5);
    assert_eq!(inside(&s, B)[0], ("stick", 2));
    assert_eq!(held(&s, id), ("diamond", 7));
    assert_eq!(sounds(&drain(&mut rx)), ["block.shelf.single_swap"]);
    // An empty hand takes a stack.
    give(&mut s, id, "air", 0);
    click_front(&mut s, id, B, 0.9, 0.5);
    assert_eq!(held(&s, id), ("stick", 2));
    assert_eq!(sounds(&drain(&mut rx)), ["block.shelf.take_item"]);
    assert_eq!(inside(&s, B), [("air", 0), ("air", 0), ("air", 0)]);
    // The other hand and the other sides leave a shelf alone.
    s.use_item_on(id, 1, B[0], B[1], B[2], NORTH, [0.5, 0.5, 0.0], false);
    click(&mut s, id, B);
    assert_eq!(inside(&s, B), [("air", 0), ("air", 0), ("air", 0)]);
    assert_eq!(held(&s, id), ("stick", 2));
}

#[test]
fn a_creative_player_copies_onto_a_shelf() {
    let (mut s, id, _rx) = with_player("shelf_creative", "oak_shelf[facing=north]");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    give(&mut s, id, "diamond", 1);
    click_front(&mut s, id, B, 0.5, 0.5);
    assert_eq!(inside(&s, B)[1], ("diamond", 1));
    assert_eq!(held(&s, id), ("diamond", 1));
    // A stack on the shelf still swaps.
    give(&mut s, id, "stick", 1);
    click_front(&mut s, id, B, 0.5, 0.5);
    assert_eq!((inside(&s, B)[1], held(&s, id)), (("stick", 1), ("diamond", 1)));
}

#[test]
fn a_comparator_behind_a_shelf_reads_its_slots() {
    let (mut s, id, _rx) = with_player("shelf_comparator", "oak_shelf[facing=north]");
    give(&mut s, id, "diamond", 1);
    click_front(&mut s, id, B, 0.9, 0.5);
    give(&mut s, id, "stick", 1);
    click_front(&mut s, id, B, 0.1, 0.5);
    let st = s.bs(B);
    // A comparator that faces the way the shelf does stands behind it.
    assert_eq!(s.shelf_comparator(st, B, NORTH), 0b101);
    for d in [3, 4, 5] {
        assert_eq!(s.shelf_comparator(st, B, d), 0);
    }
    // Read from the world when the shelf is not live.
    s.store_container(B, true);
    assert_eq!(s.shelf_comparator(st, B, NORTH), 0b101);
    // In the world: a comparator south of the shelf, its input towards it, looks again
    // whenever the shelf changes.
    s.command_setblock([0, -60, 1], "comparator[facing=north]");
    give(&mut s, id, "coal", 1);
    click_front(&mut s, id, B, 0.5, 0.5);
    run(&mut s, 4);
    assert_eq!(s.prop([0, -60, 1], "powered"), "true");
    assert_eq!(saved(&s, [0, -60, 1]).int("OutputSignal"), Some(7));
    // One beside the shelf reads nothing.
    s.command_setblock([1, -60, 0], "comparator[facing=west]");
    give(&mut s, id, "air", 0);
    click_front(&mut s, id, B, 0.5, 0.5);
    run(&mut s, 4);
    assert_eq!(saved(&s, [0, -60, 1]).int("OutputSignal"), Some(5));
    assert_eq!(s.prop([1, -60, 0], "powered"), "false");
}

/// Three shelves in a row facing north at x = 0, 1, 2, powered one after the other.
fn powered_row(name: &str) -> (super::redstone_tests::TestSim, i32, Rx) {
    let (mut s, id, rx) = with_player(name, "oak_shelf[facing=north]");
    s.command_setblock([1, -60, 0], "oak_shelf[facing=north]");
    s.command_setblock([2, -60, 0], "oak_shelf[facing=north]");
    for x in 0..3 {
        s.command_setblock([x, -59, 0], "redstone_block");
        run(&mut s, 2);
    }
    (s, id, rx)
}

#[test]
fn powered_shelves_join_into_a_row_of_three() {
    let (mut s, _id, _rx) = powered_row("shelf_row");
    let parts = |s: &Sim| [0, 1, 2].map(|x| (s.prop([x, -60, 0], "powered"), s.prop([x, -60, 0], "side_chain")));
    // Seen from the front (the north) the east end is the left one.
    assert_eq!(parts(&s), [("true", "right"), ("true", "center"), ("true", "left")]);
    assert_eq!(s.shelf_chain([1, -60, 0]), [[2, -60, 0], [1, -60, 0], [0, -60, 0]]);
    // A fourth shelf stays on its own: a row holds three.
    s.command_setblock([3, -60, 0], "oak_shelf[facing=north]");
    s.command_setblock([3, -59, 0], "redstone_block");
    run(&mut s, 2);
    assert_eq!((s.prop([3, -60, 0], "powered"), s.prop([3, -60, 0], "side_chain")), ("true", "unconnected"));
    // The middle one loses power: the row falls apart.
    s.command_setblock([1, -59, 0], "air");
    run(&mut s, 2);
    assert_eq!(parts(&s), [("true", "unconnected"), ("false", "unconnected"), ("true", "unconnected")]);
    // A shelf facing another way never joins.
    let mut s = sim("shelf_row_turned");
    s.command_setblock([0, -60, 0], "oak_shelf[facing=north]");
    s.command_setblock([1, -60, 0], "oak_shelf[facing=south]");
    s.command_setblock([0, -59, 0], "redstone_block");
    s.command_setblock([1, -59, 0], "redstone_block");
    run(&mut s, 2);
    assert_eq!((s.prop([0, -60, 0], "side_chain"), s.prop([1, -60, 0], "side_chain")), ("unconnected", "unconnected"));
}

#[test]
fn a_powered_row_swaps_with_the_hotbar() {
    let (mut s, id, mut rx) = powered_row("shelf_hotbar");
    // The hotbar: nine different stacks.
    let names = ["stone", "dirt", "sand", "gravel", "stick", "coal", "diamond", "emerald", "flint"];
    for (i, n) in names.iter().enumerate() {
        s.players.get_mut(&id).unwrap().inv.set(i, stack(n, i as u8 + 1));
    }
    drain(&mut rx);
    click_front(&mut s, id, [1, -60, 0], 0.5, 0.5);
    // The row's left end (x = 2) takes the first three, and so on.
    assert_eq!(inside(&s, [2, -60, 0]), [("stone", 1), ("dirt", 2), ("sand", 3)]);
    assert_eq!(inside(&s, [1, -60, 0]), [("gravel", 4), ("stick", 5), ("coal", 6)]);
    assert_eq!(inside(&s, [0, -60, 0]), [("diamond", 7), ("emerald", 8), ("flint", 9)]);
    assert!((0..9).all(|i| s.players[&id].inv.slots[i].is_empty()));
    assert_eq!(sounds(&drain(&mut rx)), ["block.shelf.multi_swap"]);
    // Again, and everything is back.
    click_front(&mut s, id, [0, -60, 0], 0.5, 0.5);
    assert_eq!(s.players[&id].inv.slots[8].info().name, "flint");
    assert_eq!(s.players[&id].inv.slots[0].info().name, "stone");
    assert_eq!(inside(&s, [1, -60, 0]), [("air", 0), ("air", 0), ("air", 0)]);
    // Nothing on either side: the click is taken and nothing sounds.
    for i in 0..9 {
        s.players.get_mut(&id).unwrap().inv.set(i, ItemStack::EMPTY);
    }
    drain(&mut rx);
    click_front(&mut s, id, [0, -60, 0], 0.5, 0.5);
    assert!(sounds(&drain(&mut rx)).is_empty());
}

#[test]
fn a_lone_powered_shelf_swaps_the_last_three_hotbar_slots() {
    let (mut s, id, _rx) = with_player("shelf_alone", "oak_shelf[facing=north]");
    s.command_setblock([0, -59, 0], "redstone_block");
    run(&mut s, 2);
    assert_eq!(s.prop(B, "powered"), "true");
    for i in 0..9 {
        s.players.get_mut(&id).unwrap().inv.set(i, stack("stick", i as u8 + 1));
    }
    click_front(&mut s, id, B, 0.5, 0.5);
    assert_eq!(inside(&s, B), [("stick", 7), ("stick", 8), ("stick", 9)]);
    assert!(s.players[&id].inv.slots[6].is_empty() && s.players[&id].inv.slots[5].count == 6);
}

#[test]
fn a_shelf_placed_next_to_power_starts_powered() {
    let (mut s, id, _rx) = with_player("shelf_place", "redstone_block");
    give(&mut s, id, "oak_shelf", 1);
    // Against the north side of the redstone block.
    s.use_item_on(id, 0, B[0], B[1], B[2], NORTH, [0.5, 0.5, 0.0], false);
    let at: P = [B[0], B[1], B[2] - 1];
    assert!(block(&s, at).starts_with("oak_shelf["), "{}", block(&s, at));
    assert_eq!(s.prop(at, "powered"), "true");
}

#[test]
fn hoppers_reach_a_shelf_and_a_broken_one_spills() {
    let mut s = sim("shelf_hopper");
    s.command_setblock([0, -58, 0], "hopper[facing=down]");
    s.command_setblock([0, -59, 0], "oak_shelf[facing=north]");
    let shelf: P = [0, -59, 0];
    let top = s.hopper_inv([0, -58, 0]).unwrap();
    s.inv_put(&top, 0, stack("stone", 2));
    s.inv_put(&top, 1, stack("book", 1));
    run(&mut s, 40);
    assert_eq!(inside(&s, shelf), [("stone", 2), ("book", 1), ("air", 0)]);
    // Bedrock is told the three stacks in order.
    let actor = crate::world::encode::bedrock_block_actor(0, -59, 0, s.bs(shelf), Some(&saved(&s, shelf))).unwrap();
    assert_eq!(actor.str("id"), Some("Shelf"));
    let names: Vec<&str> = actor.list("Items").unwrap().iter().filter_map(|t| if let Tag::Compound(c) = t { c.str("Name") } else { None }).collect();
    assert_eq!(names, ["minecraft:stone", "minecraft:book", ""]);
    s.destroy_block_world(shelf, true, UPDATE_LIMIT);
    assert_eq!(items_on_ground(&s), [("book", 1), ("oak_shelf", 1), ("stone", 2)]);
}

/// Java clients keep what they knew of a block entity until told otherwise: a plain campfire in
/// the place of one with food is told to be empty.
#[test]
fn a_block_set_anew_loses_its_old_look() {
    let mut s = sim("block_set_anew");
    let (_id, mut rx) = super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
    for (p, name) in [([2, -60, 0], "oak_shelf"), ([3, -60, 0], "campfire"), ([4, -60, 0], "decorated_pot"), ([5, -60, 0], "white_banner")] {
        let block = registry().block(name).unwrap().default;
        drain(&mut rx);
        s.set_block_flags(p, block, fl::ALL);
        s.run(1);
        let told: Vec<_> = drain(&mut rx).iter().filter_map(|e| if let Event::BlockEntityData { data, .. } = &**e { data.get("Items").is_none_or(|i| matches!(i, Tag::List(_, l) if l.is_empty())).then_some(()) } else { None }).collect();
        assert_eq!(told.len(), 1, "{name}");
    }
}
