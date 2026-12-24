//! Chests that will not open, or are gone while someone looks into them.

use std::sync::Arc;

use super::environment_tests::join;
use super::interact_tests::drain;
use super::redstone_tests::{sim, st, stack};
use super::*;
use crate::nbt::{Compound, Tag};

const AT: [i32; 3] = [2, -60, 0];

/// The overlay messages, the sounds and the blocks' own events among `ev`.
fn told(ev: &[Arc<Event>]) -> (Vec<String>, Vec<&'static str>, Vec<u8>) {
    let (mut texts, mut sounds, mut lids) = (Vec::new(), Vec::new(), Vec::new());
    for e in ev {
        match &**e {
            Event::Message { text, overlay: true } => texts.push(text.to_plain()),
            Event::Sound { java, .. } if java.starts_with("block.chest") => sounds.push(*java),
            Event::BlockAction { param, .. } => lids.push(*param),
            _ => {}
        }
    }
    (texts, sounds, lids)
}

#[test]
fn a_locked_chest_says_so_and_everyone_hears_it() {
    let mut t = sim("chest-locked");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut t, [0.5, -60.0, 2.5]);
    t.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    let mut lock = Compound::new();
    lock.insert("items", Tag::String("minecraft:stick".into()));
    t.load_container(AT);
    t.containers.get_mut(&AT).unwrap().rest.insert("lock", Tag::Compound(lock));
    drain(&mut ra);
    drain(&mut rb);
    t.open_screen(a, MenuKind::Chest(3), AT);
    let seen = drain(&mut ra);
    assert!(!seen.iter().any(|e| matches!(&**e, Event::OpenScreen { .. })));
    assert_eq!(told(&seen), (vec!["Chest is locked!".to_string()], vec!["block.chest.locked"], vec![]));
    assert_eq!(told(&drain(&mut rb)), (vec![], vec!["block.chest.locked"], vec![]));
}

#[test]
fn a_spectator_does_not_set_off_a_chests_loot() {
    let mut t = sim("chest-loot-spectator");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().gamemode = 3;
    t.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    t.load_container(AT);
    t.containers.get_mut(&AT).unwrap().rest.insert("LootTable", Tag::String("minecraft:chests/simple_dungeon".into()));
    drain(&mut ra);
    t.open_screen(a, MenuKind::Chest(3), AT);
    let seen = drain(&mut ra);
    assert!(!seen.iter().any(|e| matches!(&**e, Event::OpenScreen { .. })));
    assert_eq!(told(&seen).0, ["Unable to open. Loot not generated yet."]);
    assert!(t.containers[&AT].rest.str("LootTable").is_some());
}

#[test]
fn a_chest_broken_while_open_does_not_close_its_lid() {
    let mut t = sim("chest-broken-open");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    t.open_screen(a, MenuKind::Chest(3), AT);
    assert_eq!(told(&drain(&mut ra)), (vec![], vec!["block.chest.open"], vec![1]));
    t.destroy_block_world(AT, true, 512);
    t.run(1);
    t.check_screens();
    let seen = drain(&mut ra);
    assert!(seen.iter().any(|e| matches!(&**e, Event::ScreenClosed { .. })));
    assert_eq!(told(&seen), (vec![], vec![], vec![]));
}

/// Whoever comes near while somebody looks into a chest is told that it is open.
#[test]
fn an_open_chest_is_told_again_and_again() {
    let mut t = sim("chest-open-told");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    t.open_screen(a, MenuKind::Chest(3), AT);
    assert_eq!(told(&drain(&mut ra)).2, [1]);
    t.run(12);
    assert_eq!(told(&drain(&mut ra)).2, [1, 1]);
    t.close_screen(a, true);
    assert_eq!(told(&drain(&mut ra)).2, [0]);
    t.run(12);
    assert_eq!(told(&drain(&mut ra)).2, [0], "and once more when it is closed");
}

/// A second click before the first screen has come up opens another one of the same chest: what
/// is in it shows, and what is put in stays.
#[test]
fn a_chest_opened_twice_loses_nothing() {
    let mut s = sim("chest_twice");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    for (n, (b, size)) in [("chest", 27), ("dispenser", 9), ("hopper", 5)].into_iter().enumerate() {
        let at = [2, -60, n as i32];
        s.put_container(at, st(b, &[]), b, size, &[stack("dirt", 2)]);
        drain(&mut rx);
        for _ in 0..2 {
            s.use_item_on(id, 0, at[0], at[1], at[2], 1, [0.5; 3], false);
        }
        assert_eq!(s.players[&id].menu.sources.len(), 1, "{b}");
        s.players.get_mut(&id).unwrap().inv.set(2, stack("stone", 3));
        let window = s.players[&id].menu.window;
        s.handle(ToGame::Click { id, window, state_id: 0, slot: (size + 27 + 2) as i16, button: 0, mode: inventory::mode::QUICK_MOVE });
        s.close_screen(id, false);
        assert_eq!((s.count_of(at, "dirt"), s.count_of(at, "stone")), (2, 3), "{b}");
        assert!(s.players[&id].inv.slots.iter().all(|i| i.is_empty()));
    }
}
