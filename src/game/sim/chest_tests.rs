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

/// Between a chest's end and that of its screen nothing is put into it.
#[test]
fn clicks_in_a_chest_that_is_gone_do_nothing() {
    let mut s = sim("chest_gone_click");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    s.open_screen(id, MenuKind::Chest(3), AT);
    s.players.get_mut(&id).unwrap().inv.set(2, stack("stone", 3));
    s.command_setblock(AT, "air");
    let window = s.players[&id].menu.window;
    s.handle(ToGame::Click { id, window, state_id: 0, slot: 56, button: 0, mode: inventory::mode::QUICK_MOVE });
    assert_eq!(s.players[&id].inv.slots[2].count, 3);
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

#[test]
fn a_late_click_is_put_right_at_once() {
    let mut t = sim("click-late");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    t.players.get_mut(&a).unwrap().inv.set(inventory::FEET, stack("iron_boots", 1));
    t.run_tick();
    drain(&mut ra);
    let state = t.players.get_mut(&a).unwrap().inv.state(0);
    // Slots that are not there are nothing to click on, however late the click is.
    t.take(ToGame::Click { id: a, window: 0, state_id: state + 9, slot: 60, button: 0, mode: 0 });
    assert!(drain(&mut ra).is_empty());
    // The whole inventory comes before the screen opens that does not show the boots.
    t.take(ToGame::Click { id: a, window: 0, state_id: state + 9, slot: 20, button: 0, mode: 0 });
    t.open_screen(a, MenuKind::Chest(3), AT);
    let seen = drain(&mut ra);
    let all = seen.iter().position(|e| matches!(&**e, Event::Inventory { slots, cursor: Some(_), .. } if slots.len() == inventory::SIZE));
    let opened = seen.iter().position(|e| matches!(&**e, Event::OpenScreen { .. }));
    assert!(all.unwrap() < opened.unwrap());
}

#[test]
fn a_furnace_tells_its_numbers_again_with_its_slots() {
    let mut t = sim("click-late-furnace");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.put_container(AT, st("furnace", &[]), "furnace", 3, &[]);
    t.open_screen(a, MenuKind::Furnace, AT);
    t.run_tick();
    drain(&mut ra);
    let window = t.players[&a].menu.window;
    t.take(ToGame::Click { id: a, window, state_id: 99, slot: 5, button: 0, mode: 0 });
    let seen = drain(&mut ra);
    assert!(seen.iter().any(|e| matches!(&**e, Event::ScreenContent { .. })));
    assert!(seen.iter().any(|e| matches!(&**e, Event::ScreenData { changed: 15, .. })));
}

#[test]
fn a_spectator_reads_a_lecterns_book() {
    let mut t = sim("lectern-spectator");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().gamemode = 3;
    t.put_container(AT, st("lectern", &[("has_book", "true")]), "lectern", 1, &[stack("written_book", 1)]);
    drain(&mut ra);
    t.take(ToGame::UseItemOn { id: a, hand: 0, x: AT[0], y: AT[1], z: AT[2], face: 1, cursor: [0.5; 3], sneaking: false, seq: 1 });
    let seen = drain(&mut ra);
    assert!(seen.iter().any(|e| matches!(&**e, Event::Fx(crate::game::blockfx::Fx::OpenLectern { .. }))));
    // While it is open the inventory's screen is not: clicks meant for that one do nothing.
    t.players.get_mut(&a).unwrap().gamemode = 0;
    t.players.get_mut(&a).unwrap().inv.set(0, stack("stone", 1));
    let state = t.players.get_mut(&a).unwrap().inv.state(0);
    t.take(ToGame::Click { id: a, window: 0, state_id: state, slot: 36, button: 0, mode: 0 });
    assert!(t.players[&a].inv.cursor.is_empty());
}

/// The stacks lying about.
fn lying(t: &Sim) -> Vec<(&'static str, u8)> {
    let mut all: Vec<_> = t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some((stack.info().name, stack.count)) } else { None }).collect();
    all.sort_unstable();
    all
}

/// Three coal on the cursor and a stick in the grid beside the inventory.
fn hands_full(t: &mut Sim, id: i32) {
    let inv = &mut t.players.get_mut(&id).unwrap().inv;
    inv.set_cursor(stack("coal", 3));
    inv.set(inventory::CRAFT, stack("stick", 1));
}

#[test]
fn the_cursor_waits_under_another_screen() {
    let mut t = sim("cursor-aside");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.put_container(AT, st("chest", &[]), "chest", 27, &[stack("stone", 4)]);
    hands_full(&mut t, a);
    t.run_tick();
    drain(&mut ra);
    t.open_screen(a, MenuKind::Chest(3), AT);
    let seen = drain(&mut ra);
    assert!(seen.iter().any(|e| matches!(&**e, Event::ScreenContent { cursor, .. } if cursor.is_empty())));
    // What is taken in the chest is another matter.
    let p = t.players.get_mut(&a).unwrap();
    let (window, state_id) = (p.menu.window, p.inv.state(p.menu.window));
    t.take(ToGame::Click { id: a, window, state_id, slot: 0, button: 0, mode: 0 });
    assert_eq!(t.players[&a].inv.cursor.count, 4);
    t.take(ToGame::CloseScreen { id: a });
    let inv = &t.players[&a].inv;
    assert_eq!((inv.slots[0].info().name, inv.slots[0].count), ("stone", 4));
    assert_eq!((inv.cursor.info().name, inv.cursor.count, inv.slots[inventory::CRAFT].info().name), ("coal", 3, "stick"));
    t.take(ToGame::CloseScreen { id: a });
    let inv = &t.players[&a].inv;
    assert!(inv.cursor.is_empty() && inv.slots[inventory::CRAFT].is_empty());
    assert_eq!((inv.slots[1].info().name, inv.slots[2].info().name), ("coal", "stick"));
    assert!(lying(&t).is_empty());
}

#[test]
fn the_cursor_falls_with_the_body() {
    let mut t = sim("cursor-death");
    t.s.keep_inventory = true;
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().gamemode = 0;
    t.put_container(AT, st("chest", &[]), "chest", 27, &[]);
    t.players.get_mut(&a).unwrap().inv.set(8, stack("bread", 1));
    hands_full(&mut t, a);
    t.open_screen(a, MenuKind::Chest(3), AT);
    t.players.get_mut(&a).unwrap().inv.set_cursor(stack("stone", 7));
    drain(&mut ra);
    t.hurt(a, 1000.0, DamageKind::Generic, None, 0.0);
    assert!(t.players[&a].dead);
    // The chest stays open until the body goes, a second later, and nobody is told that it closes.
    for _ in 0..18 {
        t.run_tick();
    }
    assert!(lying(&t).is_empty() && t.players[&a].menu.kind == MenuKind::Chest(3));
    for _ in 0..3 {
        t.run_tick();
    }
    assert_eq!(lying(&t), [("coal", 3), ("stick", 1), ("stone", 7)]);
    assert!(!drain(&mut ra).iter().any(|e| matches!(&**e, Event::ScreenClosed { .. })));
    t.respawn(a);
    // The new body counts its screens from the start.
    assert_eq!(t.players.get_mut(&a).unwrap().next_window(), 1);
    let inv = &t.players[&a].inv;
    assert!(inv.cursor.is_empty() && inv.slots[..inventory::SIZE].iter().filter(|s| !s.is_empty()).count() == 1);
    assert_eq!(lying(&t).len(), 3);
}

#[test]
fn the_cursor_falls_when_a_player_leaves() {
    let threads = tokio::runtime::Runtime::new().unwrap();
    let _in = threads.enter();
    let mut t = sim("cursor-leave");
    let (a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    hands_full(&mut t, a);
    t.leave(a);
    assert_eq!(lying(&t), [("coal", 3), ("stick", 1)]);
}

#[test]
fn a_lectern_stays_open_over_the_dead() {
    let mut t = sim("lectern-death");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().gamemode = 0;
    t.console_command("setblock 2 -60 0 lectern[has_book=true]{Book:{id:\"writable_book\",components:{writable_book_content:{pages:[\"1\"]}}}}", false);
    t.take(ToGame::UseItemOn { id: a, hand: 0, x: AT[0], y: AT[1], z: AT[2], face: 1, cursor: [0.5; 3], sneaking: false, seq: 1 });
    assert!(t.reads_lectern(a));
    t.hurt(a, 1000.0, DamageKind::Generic, None, 0.0);
    assert!(t.players[&a].dead);
    for _ in 0..10 {
        t.run_tick();
        assert!(t.reads_lectern(a));
    }
    for _ in 0..12 {
        t.run_tick();
    }
    assert!(!t.reads_lectern(a) && !drain(&mut ra).iter().any(|e| matches!(&**e, Event::ScreenClosed { .. })));
}

#[test]
fn an_ender_chest_clicked_twice_shuts_its_lid() {
    let mut t = sim("ender-twice");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.set_block(AT[0], AT[1], AT[2], st("ender_chest", &[]), false);
    let click = || ToGame::UseItemOn { id: a, hand: 0, x: AT[0], y: AT[1], z: AT[2], face: 1, cursor: [0.5; 3], sneaking: false, seq: 1 };
    let lids = |ev: &[Arc<Event>]| ev.iter().filter_map(|e| if let Event::Sound { java, .. } = &**e { java.strip_prefix("block.ender_chest.") } else { None }).collect::<Vec<_>>();
    // Spectators cannot look into it.
    t.players.get_mut(&a).unwrap().gamemode = 3;
    t.take(click());
    assert_eq!(t.players[&a].menu.kind, MenuKind::Inventory);
    t.players.get_mut(&a).unwrap().gamemode = 0;
    t.take(click());
    assert_eq!(lids(&drain(&mut ra)), ["open"]);
    t.take(click());
    assert_eq!(lids(&drain(&mut ra)), ["close"]);
    t.run_tick();
    assert_eq!(t.players[&a].menu.kind, MenuKind::EnderChest);
    t.take(ToGame::CloseScreen { id: a });
    assert!(lids(&drain(&mut ra)).is_empty());
}

/// Bedrock hears lids as they move, measured on BDS 1.26.71 (tools/bedrock_diff script `lids`):
/// ticks between opening and closing, and the ticks until it is heard closing.
#[test]
fn bedrock_hears_a_lid_when_it_is_down() {
    let slow = [(7, None), (11, Some(3)), (14, Some(6)), (19, Some(11))];
    let quick = [(1, None), (3, None), (5, Some(2)), (7, Some(4)), (11, Some(6)), (19, Some(6))];
    for (block, sounds, cases) in [("chest", ["chest.open", "chest.closed"], &quick[..]), ("barrel", ["block.barrel.open", "block.barrel.close"], &quick), ("shulker_box", ["shulkerbox.open", "shulkerbox.closed"], &slow)] {
        for &(ticks, closing) in cases {
            let mut t = sim("lids-heard");
            let (_a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
            t.set_block(AT[0], AT[1], AT[2], st(block, &[]), true);
            drain(&mut ra);
            let mut heard = Vec::new();
            t.lid(AT, 1, None);
            for tick in 1..=ticks + 25 {
                t.tick_heard_lids();
                heard.extend(drain(&mut ra).iter().filter_map(|e| if let Event::LevelSound { name, .. } = &**e { Some((tick, *name)) } else { None }));
                if tick == ticks {
                    t.lid(AT, -1, None);
                }
            }
            let want: Vec<_> = [Some((2, sounds[0])), closing.map(|c| (ticks + c, sounds[1]))].into_iter().flatten().collect();
            assert_eq!(heard, want, "{block} open for {ticks} ticks");
            assert!(t.bx.heard_lids.is_empty());
        }
    }
    // Taken away while it closes: nothing more is heard.
    let mut t = sim("lids-gone");
    let (_a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.set_block(AT[0], AT[1], AT[2], st("chest", &[]), true);
    t.lid(AT, 1, None);
    (0..15).for_each(|_| t.tick_heard_lids());
    t.lid(AT, -1, None);
    t.set_block(AT[0], AT[1], AT[2], 0, true);
    drain(&mut ra);
    (0..10).for_each(|_| t.tick_heard_lids());
    assert!(!drain(&mut ra).iter().any(|e| matches!(&**e, Event::LevelSound { .. })) && t.bx.heard_lids.is_empty());
}
