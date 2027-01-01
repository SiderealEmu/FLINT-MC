//! One press of the use button with both hands (sim/press.rs).

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::plugin::runtime_tests;

const ON: P = [8, -60, 10];

fn stack(item: &str, n: i32) -> ItemStack {
    ItemStack::new(crate::data::items::item_id(item).unwrap(), n as _)
}

/// What one press of a game that sends both clicks at a block does: whether a torch out of the off
/// hand stands on it. (The main hand holds `main`, and all is as before afterwards.)
fn press(s: &mut Sim, id: i32, main: &str) -> bool {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.slots[slot] = if main.is_empty() { ItemStack::EMPTY } else { stack(main, 1) };
    p.inv.slots[inventory::OFFHAND] = stack("torch", 2);
    let sneaking = p.env.sneaking;
    for hand in 0..2 {
        let [x, y, z] = ON;
        s.handle(ToGame::UseItemOn { id, hand, x, y, z, face: 1, cursor: [0.5, 1.0, 0.5], sneaking, seq: hand as i32 });
    }
    let up = [ON[0], ON[1] + 1, ON[2]];
    let stands = s.bs(up) == st("torch", &[]);
    let left = s.players[&id].inv.slots[inventory::OFFHAND].count;
    assert_eq!(left as i32, 2 - stands as i32, "a torch is used where one stands");
    s.set_block(up[0], up[1], up[2], 0, true);
    // (The next press comes later.)
    s.handle(ToGame::CloseScreen { id });
    s.tick += 4;
    stands
}

#[test]
fn a_press_ends_with_the_hand_that_did_something() {
    let mut t = sim("press_ends");
    let s = &mut *t;
    let (id, _rx) = join(s, [8.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    for (block, main, torch) in [
        ("stone", "", true),
        ("stone", "stick", true),
        ("crafting_table", "", false),
        ("crafting_table", "stick", false),
        ("barrel", "stick", false),
        ("note_block", "stick", false),
        // (Nothing is left of the press before.)
        ("stone", "stick", true),
    ] {
        s.set_block(ON[0], ON[1], ON[2], st(block, &[]), true);
        assert_eq!(press(s, id, main), torch, "{block}, {main:?} in the main hand");
    }
    // Who sneaks with something in a hand does not mean the block.
    s.set_block(ON[0], ON[1], ON[2], st("crafting_table", &[]), true);
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    assert!(press(s, id, "stick"));
}

#[test]
fn a_creature_that_takes_the_click_ends_the_press() {
    let mut t = sim("press_creature");
    let s = &mut *t;
    let (id, _rx) = join(s, [8.5, -60.0, 8.5]);
    let cow = s.summon_nbt("cow", [8.5, -60.0, 10.5], &nbt("{NoAI:1b}")).unwrap();
    let p = s.players.get_mut(&id).unwrap();
    p.snap.edition = Edition::Bedrock;
    let slot = p.inv.selected;
    p.inv.slots[inventory::OFFHAND] = stack("wheat", 2);
    p.inv.slots[slot] = stack("bucket", 1);
    let press = |s: &mut Sim| {
        for hand in 0..2 {
            s.handle(ToGame::InteractEntity { id, target: cow, hand, at: [0.0, 0.8, 0.0] });
        }
        s.tick += 4;
        s.players[&id].inv.slots[inventory::OFFHAND].count
    };
    assert_eq!(press(s), 2, "it was milked");
    s.players.get_mut(&id).unwrap().inv.slots[slot] = stack("stick", 1);
    assert_eq!(press(s), 1, "a stick is nothing to a cow, wheat is");
}

/// A plugin's answer to the main hand is one neither game knows of: here somebody sits down on a
/// stair with a torch in the other hand.
#[test]
fn a_plugin_that_takes_the_click_ends_the_press() {
    let mut t = sim("press_plugin");
    let Some(rt) = runtime_tests::load("press_plugin", &["lounge"]) else { return };
    let s = &mut *t;
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let stairs = st("oak_stairs", &[("half", "bottom"), ("facing", "north")]);
    for edition in [Edition::Java, Edition::Bedrock] {
        let (id, _rx) = join(s, [8.5, -60.0, 8.5]);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        s.set_block(ON[0], ON[1], ON[2], st("stone", &[]), true);
        assert!(press(s, id, ""), "{edition:?}: nobody sits on stone");
        s.set_block(ON[0], ON[1], ON[2], stairs, true);
        let [x, y, z] = ON;
        s.players.get_mut(&id).unwrap().inv.slots[inventory::OFFHAND] = stack("torch", 2);
        for hand in 0..2 {
            s.handle(ToGame::UseItemOn { id, hand, x, y, z, face: 3, cursor: [0.5, 0.5, 1.0], sneaking: false, seq: 0 });
        }
        assert_eq!(s.players[&id].inv.slots[inventory::OFFHAND].count, 2, "{edition:?}");
        s.players.remove(&id);
    }
}
