//! What a Java player's game works out by itself when they click in a screen (`game/hashed.rs`).

use super::interact_tests::*;
use super::*;
use crate::command::args::item_stack;
use crate::game::hashed::{Guess, Hashed};
use crate::net::buf::Reader;

/// Items as vanilla 26.4.1 tells of them (tools/parity/HashItems.java).
const ITEMS: &str = include_str!("../hashed_items.txt");

#[test]
fn stacks_are_hashed_as_vanilla_does() {
    let mut wrong = Vec::new();
    for line in ITEMS.lines() {
        let (item, hex) = line.split_once('\t').unwrap();
        let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let theirs = Hashed::read(&mut Reader::new(&bytes)).unwrap();
        let stack = item_stack(item).unwrap_or_else(|e| panic!("{item}: {e:?}"));
        if !theirs.is(&stack) {
            wrong.push(format!("{item}\n  {theirs:?}\n  {:?}\n  {:?}", Hashed::of(&stack), stack.components));
        }
        let mut b = Vec::new();
        theirs.write(&mut b);
        assert_eq!(Hashed::read(&mut Reader::new(&b)).unwrap(), theirs);
        assert!(!theirs.is(&ItemStack::EMPTY) && !theirs.is(&stack.with_count(stack.count + 1)) && !Hashed::default().is(&stack));
    }
    assert!(wrong.is_empty(), "{} are not the same:\n{}", wrong.len(), wrong.join("\n"));
}

fn slots_told(evs: &[Arc<Event>]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::ScreenContent { .. } => Some("all".to_string()),
            Event::ScreenSlots { slots, .. } => Some(slots.iter().map(|(i, s)| format!("screen {i}: {}", s.count)).collect::<Vec<_>>().join(", ")),
            Event::Inventory { slots, cursor, .. } => {
                let mut l: Vec<_> = slots.iter().map(|(i, s)| format!("own {i}: {}", s.count)).collect();
                l.extend(cursor.iter().map(|s| format!("cursor: {}", s.count)));
                Some(l.join(", "))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn who_guessed_right_is_told_nothing() {
    let (mut s, id, mut rx) = with_player("guess", "chest");
    let dirt = |n: u8| ItemStack::new(items::item_id("dirt").unwrap(), n);
    let put = |s: &mut Sim, i: usize, item: ItemStack| {
        let c = s.containers.get_mut(&B).unwrap();
        c.items[i] = item;
        c.version += 1;
    };
    click(&mut s, id, B);
    put(&mut s, 3, dirt(20));
    s.run_tick();
    drain(&mut rx);
    let mut go = |s: &mut Sim, slot: i16, button: u8, mode: u8, slots: &[(i16, u8)], cursor: u8| {
        let p = s.players.get_mut(&id).unwrap();
        let window = p.menu.window;
        let state_id = p.inv.state(window);
        let guess = Guess { slots: slots.iter().map(|&(i, n)| (i, Hashed::of(&dirt(n)))).collect(), cursor: Hashed::of(&dirt(cursor)) };
        s.handle(ToGame::Guess { id, guess: Box::new(guess) });
        s.handle(ToGame::Click { id, window, state_id, slot, button, mode });
        s.run_tick();
        slots_told(&drain(&mut rx))
    };
    // Taken up, half laid down in the own slots, dragged over two more.
    assert_eq!(go(&mut s, 3, 0, mode::PICKUP, &[(3, 0)], 20), [""; 0]);
    assert_eq!(go(&mut s, 30, 1, mode::PICKUP, &[(30, 1)], 19), [""; 0]);
    assert_eq!(go(&mut s, -999, 0, mode::QUICK_CRAFT, &[], 19), [""; 0]);
    assert_eq!(go(&mut s, 5, 1, mode::QUICK_CRAFT, &[], 19), [""; 0]);
    assert_eq!(go(&mut s, 31, 1, mode::QUICK_CRAFT, &[], 19), [""; 0]);
    assert_eq!(go(&mut s, -999, 2, mode::QUICK_CRAFT, &[(5, 9), (31, 9)], 1), [""; 0]);
    // A slot that is not named, one that is wrong, and one where nothing happened.
    assert_eq!(go(&mut s, 5, 0, mode::PICKUP, &[], 1), ["screen 5: 10", "cursor: 0"]);
    assert_eq!(go(&mut s, 5, 0, mode::PICKUP, &[(5, 1), (7, 3)], 10), ["screen 5: 0, 7: 0".replace(", 7", ", screen 7")]);
    // Someone else takes something meanwhile: only that is told, and the count goes on.
    put(&mut s, 8, dirt(2));
    assert_eq!(go(&mut s, 5, 0, mode::PICKUP, &[(5, 10)], 0), ["screen 8: 2"]);
    // A click from before that news gets everything.
    let window = s.players[&id].menu.window;
    let state_id = s.players[&id].inv.state_id - 1;
    s.handle(ToGame::Guess { id, guess: Default::default() });
    s.handle(ToGame::Click { id, window, state_id, slot: 5, button: 0, mode: mode::PICKUP });
    assert_eq!(slots_told(&drain(&mut rx)), ["all"]);
}

#[test]
fn each_screen_has_its_own_count() {
    let (mut s, id, _rx) = with_player("guess_count", "chest");
    s.run_tick();
    let before = s.players[&id].inv.state_id;
    click(&mut s, id, B);
    let p = s.players.get_mut(&id).unwrap();
    assert_eq!((p.inv.state(p.menu.window), p.inv.next_state(p.menu.window)), (1, 2));
    s.handle(ToGame::CloseScreen { id });
    let p = s.players.get_mut(&id).unwrap();
    assert_eq!((p.menu.window, p.inv.state(0)), (0, before));
}
