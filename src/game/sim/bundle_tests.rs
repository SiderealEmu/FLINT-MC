//! Bundles in a player's inventory screen and in the hand.

use super::environment_tests::join;
use super::explosion::Interaction;
use super::interact_tests::*;
use super::redstone_tests::sim;
use super::*;
use crate::game::blockfx::Act;
use crate::game::menu::bundle;

/// The inventory screen's slot of hotbar slot `n`.
const HOTBAR: i16 = 36;

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

fn filled(stacks: &[(&str, u8)]) -> ItemStack {
    let mut b = stack("bundle", 1);
    let stacks: Vec<ItemStack> = stacks.iter().map(|&(n, c)| stack(n, c)).collect();
    bundle::set_items(&mut b, &stacks);
    b
}

fn inside(b: &ItemStack) -> Vec<(&'static str, u8)> {
    bundle::items(b).iter().map(|s| (s.info().name, s.count)).collect()
}

fn click_slot(s: &mut Sim, id: i32, slot: i16, button: u8) {
    let state_id = s.players[&id].inv.state_id;
    s.handle(ToGame::Click { id, window: 0, state_id, slot, button, mode: inventory::mode::PICKUP });
}

fn put(s: &mut Sim, id: i32, hotbar: usize, st: ItemStack) {
    s.players.get_mut(&id).unwrap().inv.set(hotbar, st);
}

fn cursor(s: &mut Sim, id: i32, st: ItemStack) {
    s.players.get_mut(&id).unwrap().inv.set_cursor(st);
}

fn two_players(name: &str) -> (super::redstone_tests::TestSim, i32, Rx, Rx) {
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_, other) = join(&mut s, [2.5, -60.0, 0.5]);
    survival(&mut s, id);
    (s, id, rx, other)
}

#[test]
fn an_item_on_the_cursor_goes_into_the_bundle_it_is_clicked_on() {
    let (mut s, id, mut rx, mut other) = two_players("bundle_insert");
    put(&mut s, id, 0, stack("bundle", 1));
    cursor(&mut s, id, stack("stone", 10));
    drain(&mut rx);
    drain(&mut other);
    click_slot(&mut s, id, HOTBAR, 0);
    let p = &s.players[&id];
    assert!(p.inv.cursor.is_empty());
    assert_eq!(inside(&p.inv.slots[0]), [("stone", 10)]);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.insert"], "the others hear it");
    assert!(sounds(&drain(&mut rx)).is_empty(), "the player's own client plays it");
    // More than fits: the rest stays on the cursor.
    cursor(&mut s, id, stack("ender_pearl", 16));
    click_slot(&mut s, id, HOTBAR, 0);
    let p = &s.players[&id];
    assert_eq!((p.inv.cursor.info().name, p.inv.cursor.count), ("ender_pearl", 3));
    assert_eq!(inside(&p.inv.slots[0]), [("ender_pearl", 13), ("stone", 10)]);
    // Nothing fits any more: the bundle refuses.
    drain(&mut other);
    click_slot(&mut s, id, HOTBAR, 0);
    assert_eq!(s.players[&id].inv.cursor.count, 3);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.insert_fail"]);
    // A right click with an item in hand is no bundle click: the two swap.
    click_slot(&mut s, id, HOTBAR, 1);
    let p = &s.players[&id];
    assert_eq!(p.inv.slots[0].info().name, "ender_pearl");
    assert!(bundle::is_bundle(&p.inv.cursor));
}

#[test]
fn a_right_click_takes_the_first_or_the_selected_stack_out() {
    let (mut s, id, _rx, mut other) = two_players("bundle_remove");
    put(&mut s, id, 0, filled(&[("stone", 3), ("dirt", 2), ("stick", 1)]));
    drain(&mut other);
    click_slot(&mut s, id, HOTBAR, 1);
    let p = &s.players[&id];
    assert_eq!((p.inv.cursor.info().name, p.inv.cursor.count), ("stone", 3));
    assert_eq!(inside(&p.inv.slots[0]), [("dirt", 2), ("stick", 1)]);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.remove_one"]);
    // Scrolling to the stick and right-clicking takes the stick.
    cursor(&mut s, id, ItemStack::EMPTY);
    s.handle(ToGame::Act { id, act: Act::BundleSelect { slot: HOTBAR as i32, index: 1 } });
    assert_eq!(s.players[&id].menu.bundle_sel, Some((36, 1)));
    click_slot(&mut s, id, HOTBAR, 1);
    let p = &s.players[&id];
    assert_eq!(p.inv.cursor.info().name, "stick");
    assert_eq!(p.menu.bundle_sel, None, "taking a stack clears the selection");
    // The last one out leaves a bundle like a new one.
    cursor(&mut s, id, ItemStack::EMPTY);
    click_slot(&mut s, id, HOTBAR, 1);
    assert_eq!(s.players[&id].inv.slots[0], stack("bundle", 1));
    // An empty bundle gives nothing and makes no sound.
    cursor(&mut s, id, ItemStack::EMPTY);
    drain(&mut other);
    click_slot(&mut s, id, HOTBAR, 1);
    assert!(s.players[&id].inv.cursor.is_empty());
    assert!(sounds(&drain(&mut other)).is_empty());
    // A selection is dropped when the bundle is picked up with a left click.
    put(&mut s, id, 0, filled(&[("stone", 3), ("dirt", 2)]));
    s.handle(ToGame::Act { id, act: Act::BundleSelect { slot: HOTBAR as i32, index: 1 } });
    click_slot(&mut s, id, HOTBAR, 0);
    assert_eq!(s.players[&id].menu.bundle_sel, None);
    assert!(bundle::is_bundle(&s.players[&id].inv.cursor));
}

#[test]
fn a_bundle_on_the_cursor_picks_up_and_puts_down() {
    let (mut s, id, _rx, mut other) = two_players("bundle_carried");
    put(&mut s, id, 0, stack("stone", 64));
    put(&mut s, id, 1, stack("dirt", 5));
    cursor(&mut s, id, stack("bundle", 1));
    drain(&mut other);
    // Left click on a filled slot: the slot's items go in.
    click_slot(&mut s, id, HOTBAR + 1, 0);
    let p = &s.players[&id];
    assert!(p.inv.slots[1].is_empty());
    assert_eq!(inside(&p.inv.cursor), [("dirt", 5)]);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.insert"]);
    // Only what fits leaves a slot.
    click_slot(&mut s, id, HOTBAR, 0);
    let p = &s.players[&id];
    assert_eq!(p.inv.slots[0].count, 5);
    assert_eq!(inside(&p.inv.cursor), [("stone", 59), ("dirt", 5)]);
    drain(&mut other);
    click_slot(&mut s, id, HOTBAR, 0);
    assert_eq!(s.players[&id].inv.slots[0].count, 5);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.insert_fail"]);
    // Right click on an empty slot: the first stack goes down.
    drain(&mut other);
    click_slot(&mut s, id, HOTBAR + 2, 1);
    let p = &s.players[&id];
    assert_eq!((p.inv.slots[2].info().name, p.inv.slots[2].count), ("stone", 59));
    assert_eq!(inside(&p.inv.cursor), [("dirt", 5)]);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.remove_one"]);
    // A slot that does not take the item gives it back: a helmet slot and dirt.
    click_slot(&mut s, id, 5, 1);
    let p = &s.players[&id];
    assert_eq!(inside(&p.inv.cursor), [("dirt", 5)]);
    // A left click on an empty slot is an ordinary click: the bundle is put down.
    click_slot(&mut s, id, HOTBAR + 3, 0);
    let p = &s.players[&id];
    assert!(p.inv.cursor.is_empty());
    assert_eq!(inside(&p.inv.slots[3]), [("dirt", 5)]);
}

#[test]
fn bundles_nest_and_shulker_boxes_stay_out() {
    let (mut s, id, _rx, _other) = two_players("bundle_nest");
    put(&mut s, id, 0, stack("bundle", 1));
    cursor(&mut s, id, filled(&[("stone", 32)]));
    // The bundle on the cursor swallows the empty one in the slot.
    click_slot(&mut s, id, HOTBAR, 0);
    let p = &s.players[&id];
    assert!(p.inv.slots[0].is_empty());
    assert_eq!(inside(&p.inv.cursor), [("bundle", 1), ("stone", 32)]);
    assert_eq!(bundle::fullness(&p.inv.cursor), 0.5 + 1.0 / 16.0);
    put(&mut s, id, 1, stack("shulker_box", 1));
    click_slot(&mut s, id, HOTBAR + 1, 0);
    let p = &s.players[&id];
    assert_eq!(p.inv.slots[1].info().name, "shulker_box");
    assert_eq!(inside(&p.inv.cursor).len(), 2);
}

#[test]
fn using_a_bundle_throws_its_stacks_out_one_by_one() {
    let (mut s, id, mut rx, mut other) = two_players("bundle_use");
    put(&mut s, id, 0, filled(&[("stone", 3), ("dirt", 2), ("stick", 1)]));
    drain(&mut rx);
    drain(&mut other);
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_some());
    s.tick += 1;
    s.bundle_use_tick(id);
    assert_eq!(items_on_ground(&s), [("stone", 3)], "the first stack flies in the player's next tick");
    assert_eq!(inside(s.players[&id].inv.held()), [("dirt", 2), ("stick", 1)]);
    assert_eq!(sounds(&drain(&mut rx)), ["item.bundle.drop_contents"]);
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.remove_one", "item.bundle.drop_contents"]);
    // Nothing more for twelve ticks, then one every other tick.
    for _ in 0..11 {
        s.tick += 1;
        s.bundle_use_tick(id);
    }
    assert_eq!(items_on_ground(&s).len(), 1);
    s.tick += 1;
    s.bundle_use_tick(id);
    assert_eq!(items_on_ground(&s), [("dirt", 2), ("stone", 3)]);
    s.tick += 1;
    s.bundle_use_tick(id);
    assert_eq!(items_on_ground(&s).len(), 2);
    s.tick += 1;
    s.bundle_use_tick(id);
    assert_eq!(items_on_ground(&s).len(), 3);
    assert_eq!(*s.players[&id].inv.held(), stack("bundle", 1));
    let used = crate::game::stats::Stat::item(crate::game::stats::USED, items::item_id("bundle").unwrap());
    assert_eq!(s.stat_value(id, used), 3);
    // The use ends by itself after ten seconds.
    s.tick += 200;
    s.bundle_use_tick(id);
    assert!(s.players[&id].using.is_none());
    // An empty bundle is still "used", and throws nothing.
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_some());
    assert_eq!(items_on_ground(&s).len(), 3);
}

#[test]
fn a_destroyed_bundle_leaves_its_contents() {
    let mut s = sim("bundle_destroyed");
    s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: filled(&[("stone", 3), ("dirt", 2)]), pickup_delay: 0 });
    s.spawn_entity([8.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("stick", 1), pickup_delay: 0 });
    s.explode([0.5, -59.5, 0.5], 4.0, false, Interaction::None, None, None);
    assert_eq!(items_on_ground(&s), [("dirt", 2), ("stick", 1), ("stone", 3)], "the bundle is gone, what it held is not");
}

/// One Bedrock item stack request; true when the game accepted it.
fn request(s: &mut Sim, id: i32, rx: &mut Rx, action: inventory::StackAction) -> bool {
    drain(rx);
    s.handle(ToGame::StackRequest { id, req: 7, actions: vec![action] });
    drain(rx).iter().any(|e| matches!(&**e, Event::StackResponse { req: 7, ok: true, .. }))
}

#[test]
fn a_bedrock_request_fills_and_empties_a_bundle() {
    use inventory::ReqSlot::{Cursor, Slot};
    use inventory::StackAction::{BundleIn, BundleOut};
    let (mut s, id, mut rx, mut other) = two_players("bundle_bedrock");
    put(&mut s, id, 0, stack("bundle", 1));
    put(&mut s, id, 1, stack("stone", 20));
    put(&mut s, id, 2, stack("ender_pearl", 5));
    put(&mut s, id, 3, stack("dirt", 64));
    drain(&mut other);
    assert!(request(&mut s, id, &mut rx, BundleIn { count: 20, from: Slot(1), bundle: Slot(0) }));
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.insert"], "Java players near hear it as they would a Java player's click");
    assert!(request(&mut s, id, &mut rx, BundleIn { count: 5, from: Slot(2), bundle: Slot(0) }));
    let p = &s.players[&id];
    assert!(p.inv.slots[1].is_empty() && p.inv.slots[2].is_empty());
    assert_eq!(inside(&p.inv.slots[0]), [("ender_pearl", 5), ("stone", 20)]);
    // 40 of 64 are used: a whole stack of dirt is refused (Bedrock's client asks for what
    // fits), and a refused request changes nothing.
    assert!(!request(&mut s, id, &mut rx, BundleIn { count: 64, from: Slot(3), bundle: Slot(0) }));
    assert_eq!(s.players[&id].inv.slots[3].count, 64);
    assert!(request(&mut s, id, &mut rx, BundleIn { count: 24, from: Slot(3), bundle: Slot(0) }));
    let p = &s.players[&id];
    assert_eq!(p.inv.slots[3].count, 40);
    assert_eq!(inside(&p.inv.slots[0]), [("dirt", 24), ("ender_pearl", 5), ("stone", 20)]);
    // Bedrock counts the stacks from the oldest: 0 stone, 1 pearls, 2 dirt.
    drain(&mut other);
    assert!(request(&mut s, id, &mut rx, BundleOut { count: 24, bundle: Slot(0), slot: 2, to: Cursor }));
    assert_eq!(sounds(&drain(&mut other)), ["item.bundle.remove_one"]);
    let p = &s.players[&id];
    assert_eq!((p.inv.cursor.info().name, p.inv.cursor.count), ("dirt", 24));
    assert_eq!(inside(&p.inv.slots[0]), [("ender_pearl", 5), ("stone", 20)]);
    // Part of a stack may leave (Mojang's Bedrock server allows it).
    assert!(request(&mut s, id, &mut rx, BundleOut { count: 2, bundle: Slot(0), slot: 1, to: Slot(6) }));
    let p = &s.players[&id];
    assert_eq!((p.inv.slots[6].info().name, p.inv.slots[6].count), ("ender_pearl", 2));
    assert_eq!(inside(&p.inv.slots[0]), [("ender_pearl", 3), ("stone", 20)]);
    // More of the same merges onto the stack in the destination.
    assert!(request(&mut s, id, &mut rx, BundleOut { count: 3, bundle: Slot(0), slot: 1, to: Slot(6) }));
    assert_eq!(s.players[&id].inv.slots[6].count, 5);
    // Refused: a stack that is not there, a slot holding something else, a shulker box
    // going in, and a bundle named where none lies.
    assert!(!request(&mut s, id, &mut rx, BundleOut { count: 1, bundle: Slot(0), slot: 3, to: Slot(7) }));
    assert!(!request(&mut s, id, &mut rx, BundleOut { count: 20, bundle: Slot(0), slot: 0, to: Slot(6) }));
    put(&mut s, id, 8, stack("shulker_box", 1));
    assert!(!request(&mut s, id, &mut rx, BundleIn { count: 1, from: Slot(8), bundle: Slot(0) }));
    assert!(!request(&mut s, id, &mut rx, BundleIn { count: 1, from: Slot(3), bundle: Slot(5) }));
    let p = &s.players[&id];
    assert_eq!(inside(&p.inv.slots[0]), [("stone", 20)]);
    assert_eq!(p.inv.slots[8].info().name, "shulker_box");
}

#[test]
fn a_bedrock_player_throws_one_stack_out_per_use() {
    let (mut s, id, mut rx, mut other) = two_players("bundle_bedrock_use");
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    put(&mut s, id, 0, filled(&[("stone", 3), ("dirt", 2)]));
    drain(&mut rx);
    drain(&mut other);
    s.use_item(id, 0);
    // No holding on Bedrock: one stack per use, as Mojang's Bedrock server does.
    assert!(s.players[&id].using.is_none());
    assert_eq!(items_on_ground(&s), [("stone", 3)]);
    for rx in [&mut rx, &mut other] {
        let heard: Vec<&str> = drain(rx).iter().filter_map(|e| if let Event::PlayerSound { name, .. } = &**e { Some(*name) } else { None }).collect();
        assert_eq!(heard, ["bundle.drop_contents"], "Bedrock players, the thrower too, get the player's own sound");
    }
    for _ in 0..40 {
        s.tick += 1;
        s.bundle_use_tick(id);
    }
    assert_eq!(items_on_ground(&s).len(), 1);
    s.use_item(id, 0);
    assert_eq!(items_on_ground(&s).len(), 2);
    assert_eq!(*s.players[&id].inv.held(), stack("bundle", 1));
}
