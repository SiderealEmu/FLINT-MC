//! Item menus players can put items into (`plugin_slots.rs`), as the example plugin `menus` has
//! them: a backpack, a gilding bench, a donation box and what was donated.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::inventory::{ReqSlot, StackAction, mode};
use crate::nbt::Tag;
use crate::plugin::{self as pl, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with one player and the example menus (None: the example plugins are not built).
fn shown(name: &str) -> Option<(TestSim, i32, Rx)> {
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rt = pl::runtime_tests::load(name, &["menus"])?;
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some((s, id, rx))
}

fn put(s: &mut Sim, id: i32, slot: usize, item: &str, n: u8) {
    let stack = ItemStack::new(items::item_id(item).unwrap(), n);
    s.players.get_mut(&id).unwrap().inv.set(slot, stack);
}

fn click(s: &mut Sim, id: i32, slot: i16, button: u8, mode: u8) {
    let (window, state_id) = (s.players[&id].menu.window, s.players[&id].inv.state_id);
    s.handle(ToGame::Click { id, window, state_id, slot, button, mode });
}

/// A Bedrock player's request, and whether it was taken.
fn ask(s: &mut Sim, id: i32, rx: &mut Rx, action: StackAction) -> bool {
    while rx.try_recv().is_ok() {}
    s.handle(ToGame::StackRequest { id, req: 1, actions: vec![action] });
    std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::StackResponse { ok, .. } = &*e { Some(*ok) } else { None }).unwrap()
}

fn short(s: &ItemStack) -> String {
    if s.is_empty() { "-".into() } else { format!("{} {}", s.info().name, s.count) }
}

/// What is in the open slots of a player's screen, without the empty ones.
fn open(s: &Sim, id: i32) -> Vec<String> {
    s.open_items(id).iter().filter(|(_, i)| !i.is_empty()).map(|(n, i)| format!("{n}: {}", short(i))).collect()
}

/// What a player carries, the stack on the cursor last.
fn carried(s: &Sim, id: i32) -> Vec<String> {
    let inv = &s.players[&id].inv;
    inv.slots.iter().chain([&inv.cursor]).filter(|i| !i.is_empty()).map(short).collect()
}

fn stash(s: &mut Sim, name: &str) -> Vec<String> {
    s.stash_items("menus", name).unwrap().iter().map(|i| format!("{}: {} {}", i.slot, i.item.id, i.item.count)).collect()
}

/// The first slot of the hotbar on a screen with this many rows.
const fn hotbar(rows: i16) -> i16 {
    rows * 9 + 27
}

/// A backpack is a chest that belongs to nobody but the plugin: it is saved, and comes back as it
/// was.
#[test]
fn a_backpack_keeps_what_is_put_in() {
    let Some((mut s, id, mut rx)) = shown("slots-backpack") else { return };
    let name = s.players[&id].snap.uuid.to_string();
    put(&mut s, id, 0, "diamond", 5);
    put(&mut s, id, 1, "iron_sword", 1);
    s.player_command(id, "backpack");
    assert!(s.plugin_menu_open(id));
    // Shift-clicked in, clicked in, half of it taken out again.
    click(&mut s, id, hotbar(3), 0, mode::QUICK_MOVE);
    assert_eq!((open(&s, id), carried(&s, id)), (vec!["0: diamond 5".to_string()], vec!["iron_sword 1".to_string()]));
    click(&mut s, id, hotbar(3) + 1, 0, mode::PICKUP);
    click(&mut s, id, 26, 0, mode::PICKUP);
    click(&mut s, id, 0, 1, mode::PICKUP);
    assert_eq!(open(&s, id), ["0: diamond 2", "26: iron_sword 1"]);
    assert_eq!(carried(&s, id), ["diamond 3"]);
    click(&mut s, id, 5, 1, mode::PICKUP);
    // What is left on the cursor stays with the player.
    s.handle(ToGame::CloseScreen { id });
    assert!(s.plugin_menu(id).is_none());
    assert_eq!(carried(&s, id), ["diamond 2"]);
    let kept = ["0: minecraft:diamond 2", "5: minecraft:diamond 1", "26: minecraft:iron_sword 1"];
    assert_eq!(stash(&mut s, &name), kept);
    assert_eq!(s.stashes("menus"), [name.as_str()]);
    assert!(s.stashes("other").is_empty() && s.stash_items("other", &name).unwrap().is_empty(), "one plugin's are not another's");

    // It is in a file of its own, and read from there.
    s.save_stashes(true);
    s.plugins.stashes = Default::default();
    assert_eq!(s.stashes("menus"), [name.as_str()]);
    assert_eq!(stash(&mut s, &name), kept);

    // Both editions' clients move the same things: Bedrock's asks for them one by one.
    s.player_command(id, "backpack");
    assert!(ask(&mut s, id, &mut rx, StackAction::Move { count: 1, from: ReqSlot::Menu(0), to: ReqSlot::Menu(5) }));
    assert!(ask(&mut s, id, &mut rx, StackAction::Move { count: 1, from: ReqSlot::Menu(26), to: ReqSlot::Slot(8) }));
    assert!(!ask(&mut s, id, &mut rx, StackAction::Move { count: 1, from: ReqSlot::Slot(8), to: ReqSlot::Menu(27) }), "there is no such slot");
    assert_eq!(open(&s, id), ["0: diamond 1", "5: diamond 2"]);

    // The plugin changes it from outside, and the player sees it.
    let bread = pl::ItemStack { id: "minecraft:bread".into(), count: 70, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    assert_eq!(s.add_to_stash("menus", &name, 3, bread).unwrap().map(|i| i.count), None);
    s.set_stash_item("menus", &name, 0, None).unwrap();
    assert!(s.set_stash_item("menus", &name, 54, None).is_err());
    while rx.try_recv().is_ok() {}
    s.flush();
    let sent = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| {
        if let Event::ScreenSlots { slots, .. } = &*e { Some(slots.iter().map(|(i, s)| format!("{i}: {}", short(s))).collect::<Vec<_>>()) } else { None }
    });
    assert_eq!(sent.unwrap(), ["0: -", "1: bread 64", "2: bread 6"]);
    assert!(s.stash_items("menus", "../level").is_err());

    // Thrown away, it is gone from the screen and the disk too.
    assert_eq!(s.remove_stash("menus", &name), Ok(true));
    assert!(s.plugin_menu(id).is_none() && s.stashes("menus").is_empty());
    assert_eq!(s.remove_stash("menus", &name), Ok(false));
}

/// Two players at one stash see and move the same items.
#[test]
fn a_stash_is_the_same_for_all_who_look() {
    let Some((mut s, a, _rx)) = shown("slots-donations") else { return };
    let (b, mut brx) = join(&mut s, [2.5, -60.0, 0.5]);
    // What is in the donation box when it closes is the plugin's.
    put(&mut s, a, 0, "gold_ingot", 9);
    put(&mut s, a, 1, "bread", 3);
    s.player_command(a, "donate");
    click(&mut s, a, hotbar(1), 0, mode::QUICK_MOVE);
    click(&mut s, a, hotbar(1) + 1, 0, mode::QUICK_MOVE);
    assert_eq!((open(&s, a), carried(&s, a).len()), (vec!["0: gold_ingot 9".to_string(), "1: bread 3".to_string()], 0));
    s.handle(ToGame::CloseScreen { id: a });
    assert!(carried(&s, a).is_empty());
    assert_eq!(stash(&mut s, "donations"), ["0: minecraft:gold_ingot 9", "1: minecraft:bread 3"]);

    // Everybody may take from it, nobody may put back.
    s.player_command(a, "donations");
    s.player_command(b, "donations");
    s.flush();
    while brx.try_recv().is_ok() {}
    click(&mut s, a, 0, 1, mode::PICKUP);
    assert_eq!(carried(&s, a), ["gold_ingot 9"], "always the whole stack");
    s.flush();
    let sent = std::iter::from_fn(|| brx.try_recv().ok())
        .any(|e| matches!(&*e, Event::ScreenSlots { slots, .. } if slots.len() == 1 && slots[0].0 == 0 && slots[0].1.is_empty()));
    assert!(sent, "the other one sees it go");
    click(&mut s, a, 0, 0, mode::PICKUP);
    click(&mut s, a, 1, 0, mode::PICKUP);
    assert_eq!((open(&s, b), carried(&s, a)), (vec!["1: bread 3".to_string()], vec!["gold_ingot 9".to_string()]));
    assert!(!ask(&mut s, b, &mut brx, StackAction::Move { count: 1, from: ReqSlot::Menu(1), to: ReqSlot::Slot(0) }), "a part of it");
    assert!(ask(&mut s, b, &mut brx, StackAction::Move { count: 3, from: ReqSlot::Menu(1), to: ReqSlot::Slot(0) }));
    assert_eq!((open(&s, a).len(), carried(&s, b)), (0, vec!["bread 3".to_string()]));

    // A shift-click with room for a part of it: the rest falls at their feet. Without any room
    // it stays where it is.
    let gold = |n| pl::ItemStack { id: "minecraft:gold_ingot".into(), count: n, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    s.handle(ToGame::CloseScreen { id: a });
    for slot in 0..36 {
        put(&mut s, a, slot, "stone", 64);
    }
    s.set_stash_item("menus", "donations", 7, Some(gold(8))).unwrap();
    s.player_command(a, "donations");
    click(&mut s, a, 7, 0, mode::QUICK_MOVE);
    assert_eq!((open(&s, a), s.entities.len()), (vec!["7: gold_ingot 8".to_string()], 0));
    put(&mut s, a, 20, "gold_ingot", 60);
    click(&mut s, a, 7, 0, mode::QUICK_MOVE);
    assert_eq!((open(&s, a).len(), short(&s.players[&a].inv.slots[20])), (0, "gold_ingot 64".to_string()));
    let fell: Vec<String> = s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(short(stack)) } else { None }).collect();
    assert_eq!(fell, ["gold_ingot 4"]);

    // The plugins stop while a box is open: what is in there is the player's again.
    s.player_command(b, "donate");
    click(&mut s, b, hotbar(1), 0, mode::QUICK_MOVE);
    assert!(carried(&s, b).is_empty());
    s.plugin_screens_clear();
    assert_eq!(carried(&s, b), ["bread 3"]);
}

/// How many stashes would be written if this player left, and which players with them.
fn with(s: &mut Sim, player: uuid::Uuid) -> (usize, Vec<uuid::Uuid>) {
    let all = &mut s.plugins.stashes;
    all.left(player);
    let (stashes, players) = all.due();
    all.stays(player);
    (stashes.len(), players.into_iter().collect())
}

/// This player puts a stone into a stash.
fn put_in(s: &mut Sim, name: &str, player: uuid::Uuid) {
    let n = s.plugins.stashes.open(&s.world.dir, "menus", name).unwrap();
    let mut all = s.plugins.stashes.items(n).to_vec();
    *all.iter_mut().find(|i| i.is_empty()).unwrap() = ItemStack::new(items::item_id("stone").unwrap(), 1);
    s.plugins.stashes.moved(n, &all, player);
}

/// When somebody leaves, the stashes they had their hands in are written, and with them who else put something
/// in: a crash right after it must not give them that back and leave it in there too.
#[test]
fn who_filled_a_stash_is_saved_with_it() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let Some((mut s, a, _rx)) = shown("slots-together") else { return };
    let (b, _brx) = join(&mut s, [2.5, -60.0, 0.5]);
    let uuid = s.players[&b].snap.uuid;
    put(&mut s, b, 0, "diamond", 5);
    s.save_player(&s.players[&b], true);
    let (dir, path) = (s.world.dir.clone(), player::data_path(&s.world.dir, &uuid));
    let has = || player::read_file(&path).unwrap().list("Inventory").map_or(0, <[_]>::len);
    assert_eq!(has(), 1);
    s.player_command(b, "backpack");
    click(&mut s, b, hotbar(3), 0, mode::QUICK_MOVE);
    assert_eq!((has(), with(&mut s, uuid)), (1, (1, vec![uuid])));

    // (The other one had it open too.)
    let other = s.players[&a].snap.uuid;
    put_in(&mut s, &uuid.to_string(), other);
    s.handle(ToGame::Leave { id: a });
    assert_eq!(with(&mut s, uuid), (0, vec![uuid]));
    let file = dir.join(format!("data/flint/stashes/menus/{uuid}.dat"));
    let written = (0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        file.exists() && has() == 0
    });
    assert!(written, "both");
}

/// The same when a plugin moves it: it takes something from a player and puts it into a stash.
#[test]
fn whom_a_plugin_took_it_from_is_saved_with_it() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let Some((mut s, a, _rx)) = shown("slots-plugin-together") else { return };
    let (b, _brx) = join(&mut s, [2.5, -60.0, 0.5]);
    let uuid = s.players[&b].snap.uuid;
    put(&mut s, b, 0, "diamond", 5);
    s.save_player(&s.players[&b], true);
    let (dir, path) = (s.world.dir.clone(), player::data_path(&s.world.dir, &uuid));
    let has = || player::read_file(&path).unwrap().list("Inventory").map_or(0, <[_]>::len);

    // What is done to a player alone has nothing to do with stashes.
    let item = s.inventory(b)[0].clone();
    s.set_slot(b, 0, None).unwrap();
    assert_eq!(with(&mut s, uuid), (0, vec![uuid]));
    s.set_stash_item("menus", "worn", 0, item).unwrap();
    assert_eq!((has(), with(&mut s, uuid)), (1, (1, vec![uuid])));

    s.set_slot(a, 5, None).unwrap();
    s.handle(ToGame::Leave { id: a });
    assert_eq!(with(&mut s, uuid), (0, vec![uuid]));
    let file = dir.join("data/flint/stashes/menus/worn.dat");
    let written = (0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        file.exists() && has() == 0
    });
    assert!(written, "both");
}

/// Whichever call it takes it with. And a stash that is thrown away is on the disk until whoever got what was in
/// it is saved.
#[test]
fn nothing_a_plugin_moves_is_lost_or_there_twice() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let Some((mut s, a, _rx)) = shown("slots-plugin-ways") else { return };
    let (b, _brx) = join(&mut s, [2.5, -60.0, 0.5]);
    let uuid = s.players[&b].snap.uuid;
    let bread = pl::ItemStack { id: "minecraft:bread".into(), count: 5, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    type Way = fn(&mut Sim, i32);
    let ways: [Way; 4] = [
        |s, b| assert_eq!(s.take_item(b, "minecraft:bread", 9), 5),
        |s, b| s.set_inventory(b, &[]).unwrap(),
        |s, b| s.set_slot(b, 0, None).unwrap(),
        |s, b| s.set_ender_slot(b, 0, None).unwrap(),
    ];
    for (n, take) in ways.into_iter().enumerate() {
        put(&mut s, b, 0, "bread", 5);
        take(&mut s, b);
        s.set_stash_item("menus", "pack", n as _, Some(bread.clone())).unwrap();
        assert_eq!(with(&mut s, uuid).0, 1, "way {n}");
        s.save_stashes(true);
        assert_eq!(with(&mut s, uuid).0, 0);
    }
    assert_eq!(s.take_item(b, "minecraft:stone", 1), 0);
    s.set_stash_item("menus", "pack", 9, Some(bread.clone())).unwrap();
    assert_eq!(with(&mut s, uuid).0, 0, "nothing was theirs");
    s.save_stashes(true);

    let file = s.world.dir.join("data/flint/stashes/menus/pack.dat");
    s.give_item(b, &bread).unwrap();
    assert_eq!((s.remove_stash("menus", "pack"), s.stashes("menus").len(), file.exists()), (Ok(true), 0, true));
    assert!(s.stash_items("menus", "pack").unwrap().is_empty());
    assert_eq!(with(&mut s, uuid), (1, vec![uuid]));
    s.handle(ToGame::Leave { id: a });
    assert!(file.exists(), "they have nothing to do with it");
    s.save_stashes(true);
    assert!(!file.exists());
}

/// What one who leaves had nothing to do with waits until the land is saved: a plugin may have picked it up.
/// What hangs together with theirs over others does not.
#[test]
fn who_leaves_has_only_their_own_stashes_written() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let Some((mut s, a, _rx)) = shown("slots-own") else { return };
    let (b, _brx) = join(&mut s, [2.5, -60.0, 0.5]);
    let (c, _crx) = join(&mut s, [2.5, -60.0, 1.5]);
    let [ua, ub, uc] = [a, b, c].map(|p| s.players[&p].snap.uuid);
    let bread = pl::ItemStack { id: "minecraft:bread".into(), count: 5, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    let there = |s: &Sim| ["picked", "one", "two", "three"].map(|n| s.world.dir.join(format!("data/flint/stashes/menus/{n}.dat")).exists());
    s.set_stash_item("menus", "picked", 0, Some(bread)).unwrap();
    for (name, by) in [("one", ua), ("one", ub), ("two", ub), ("three", uc)] {
        put_in(&mut s, name, by);
    }
    assert_eq!(with(&mut s, uc), (1, vec![uc]));
    let mut both = vec![ua, ub];
    both.sort();
    assert_eq!(with(&mut s, ua), (2, both));
    s.handle(ToGame::Leave { id: a });
    assert!((0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        there(&s) == [false, true, true, false]
    }));

    // While some are being written, who leaves has theirs written after that.
    s.plugins.stashes.pretend_to_write(true);
    s.handle(ToGame::Leave { id: c });
    assert!(!s.plugins.stashes.are_due() && !there(&s)[3]);
    s.plugins.stashes.pretend_to_write(false);
    assert!(s.plugins.stashes.are_due());
    s.save_due_stashes();
    assert!((0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        there(&s) == [false, true, true, true]
    }));
    s.save_stashes(true);
    assert_eq!(there(&s), [true; 4]);
}

/// Pictures for menus, of a plugin each and with a layer.
fn pictures(of: &[(&str, &str, u8)]) -> impl Drop + use<> {
    use crate::plugin::content::{Declared, Registry, check, tests::with_content};
    let picture = |&(plugin, name, layer): &(&str, &str, u8)| {
        let mut image = crate::skin::image::Image::new(4, 4);
        image.set(3, 0, [9, 9, 9, 255]);
        (plugin.to_string(), pl::MenuPicture { name: name.into(), texture: image.encode_png(), left: 0, top: 0, layer })
    };
    with_content(Registry::build(check(Declared { menu_pictures: of.iter().map(picture).collect(), ..Default::default() }), 900).unwrap())
}

/// A workbench of a plugin's own: what goes in, what comes out and what it costs.
#[test]
fn a_workbench_of_a_plugins_own() {
    let Some((mut s, id, mut rx)) = shown("slots-gild") else { return };
    let _pictures = pictures(&[("menus", "bench", 0)]);
    put(&mut s, id, 0, "iron_sword", 1);
    put(&mut s, id, 1, "gold_ingot", 5);
    put(&mut s, id, 2, "stone", 8);
    put(&mut s, id, 3, "diamond_sword", 1);
    put(&mut s, id, 4, "gray_stained_glass_pane", 2);
    s.player_command(id, "gild");
    let bar = hotbar(3);
    // Each slot takes what it is for; the others take nothing.
    for (slot, item) in [(bar + 2, "stone 8"), (bar + 4, "gray_stained_glass_pane 2")] {
        click(&mut s, id, slot, 0, mode::PICKUP);
        for i in [0, 11, 13, 15] {
            click(&mut s, id, i, 0, mode::PICKUP);
            assert_eq!(short(&s.players[&id].inv.cursor), item, "slot {i}");
        }
        click(&mut s, id, slot, 0, mode::PICKUP);
    }
    // (A shift-click moves it about in the inventory at most.)
    click(&mut s, id, bar + 4, 0, mode::QUICK_MOVE);
    assert!(open(&s, id).is_empty());
    click(&mut s, id, bar, 0, mode::QUICK_MOVE);
    s.plugin_tick();
    assert_eq!(open(&s, id), ["11: iron_sword 1"], "without gold there is nothing to take");
    click(&mut s, id, bar + 1, 0, mode::QUICK_MOVE);
    assert_eq!(open(&s, id), ["11: iron_sword 1", "13: gold_ingot 5"]);
    s.plugin_tick();
    assert_eq!(open(&s, id), ["11: iron_sword 1", "13: gold_ingot 5", "15: iron_sword 1"]);

    // Another sword on the bench in the same tick: what lies there to take is not for that one.
    click(&mut s, id, bar + 3, 0, mode::PICKUP);
    click(&mut s, id, 11, 0, mode::PICKUP);
    click(&mut s, id, bar, 0, mode::PICKUP);
    click(&mut s, id, 15, 0, mode::PICKUP);
    assert!(s.players[&id].inv.cursor.is_empty());
    assert_eq!(open(&s, id), ["11: diamond_sword 1", "13: gold_ingot 5", "15: iron_sword 1"]);
    s.plugin_tick();
    assert_eq!(open(&s, id), ["11: diamond_sword 1", "13: gold_ingot 5", "15: diamond_sword 1"]);
    assert!(!ask(&mut s, id, &mut rx, StackAction::Move { count: 1, from: ReqSlot::Menu(0), to: ReqSlot::Cursor }), "nothing lies there");
    assert!(!ask(&mut s, id, &mut rx, StackAction::Move { count: 1, from: ReqSlot::Slot(0), to: ReqSlot::Menu(15) }), "nothing goes in there");

    // Taken, it costs the sword and four ingots.
    click(&mut s, id, 15, 0, mode::PICKUP);
    let got = s.players[&id].inv.cursor.clone();
    assert_eq!(plugins::api_stack(&got).unwrap().name.as_deref(), Some("§6Gilded diamond sword"));
    s.plugin_tick();
    assert_eq!(open(&s, id), ["13: gold_ingot 1"]);
    click(&mut s, id, bar + 3, 0, mode::PICKUP);

    // Closed, what lies on the bench goes back.
    s.handle(ToGame::CloseScreen { id });
    let mut all = carried(&s, id);
    all.sort();
    assert_eq!(all, ["diamond_sword 1", "gold_ingot 1", "gray_stained_glass_pane 2", "iron_sword 1", "stone 8"]);
}

/// A Bedrock game picks the place for a quick move itself: the first free one, or one with room.
/// What that does not take goes where it belongs, and the game is told that its guess was wrong.
#[test]
fn what_a_quick_move_on_bedrock_gets_wrong_goes_where_it_belongs() {
    let Some((mut s, id, mut rx)) = shown("slots-quick") else { return };
    let _pictures = pictures(&[("menus", "bench", 0)]);
    for (slot, item, n) in [(6, "gold_ingot", 5), (7, "diamond_sword", 1), (8, "stone", 8)] {
        put(&mut s, id, slot, item, n);
    }
    s.player_command(id, "gild");
    let quick = |count: u8, from: u8, to: u8| StackAction::Move { count, from: ReqSlot::Slot(from), to: ReqSlot::Menu(to) };
    assert!(!ask(&mut s, id, &mut rx, quick(2, 6, 0)), "a part of the stack: this is no quick move");
    assert!(open(&s, id).is_empty());
    assert!(!ask(&mut s, id, &mut rx, quick(5, 6, 11)), "gold is no sword");
    assert_eq!(open(&s, id), ["13: gold_ingot 5"]);
    assert!(!ask(&mut s, id, &mut rx, quick(1, 7, 0)));
    assert_eq!(open(&s, id), ["11: diamond_sword 1", "13: gold_ingot 5"]);
    assert!(!ask(&mut s, id, &mut rx, quick(8, 8, 0)));
    s.plugin_tick();
    assert_eq!(open(&s, id), ["11: diamond_sword 1", "13: gold_ingot 5", "15: diamond_sword 1"], "stone goes nowhere");
    assert_eq!(carried(&s, id), ["stone 8"]);
    // Right from the start it is a move like any other.
    s.handle(ToGame::CloseScreen { id });
    let gold = s.players[&id].inv.slots.iter().position(|i| i.info().name == "gold_ingot").unwrap();
    s.player_command(id, "gild");
    assert!(ask(&mut s, id, &mut rx, quick(5, gold as u8, 13)));
    assert_eq!(open(&s, id), ["13: gold_ingot 5"]);
}

/// What a menu says of its slots is looked at before anything is shown.
#[test]
fn a_menu_with_slots_that_cannot_be_is_refused() {
    let mut s = sim("slots-refused");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let slot = |slot: u32, only: &[&str]| pl::OpenSlot { slot, what: pl::SlotUse::PutAndTake, only: only.iter().map(|o| o.to_string()).collect(), most: 0 };
    let menu = |open: Vec<pl::OpenSlot>, keeping: pl::MenuKeeping| pl::ItemMenu { title: "t".into(), rows: 1, items: vec![], open, keeping, pictures: vec![] };
    let mut show = |m| s.show_menu("menus", id, m).map(|_| ());
    use pl::MenuKeeping::*;
    assert_eq!(show(menu(vec![slot(9, &[])], GiveBack)), Err("slot 9 is outside a menu of 1 rows (slots 0 to 8)".into()));
    assert_eq!(show(menu(vec![slot(1, &[]), slot(1, &[])], GiveBack)), Err("slot 1 is open twice".into()));
    assert!(show(menu(vec![slot(1, &["minecraft:no_such_item"])], GiveBack)).is_err());
    assert_eq!(show(menu(vec![slot(1, &["#no_such_tag"])], GiveBack)), Err("there is no item tag #minecraft:no_such_tag".into()));
    assert!(show(menu(vec![slot(1, &[])], Stash("Not A Name".into()))).is_err());
    assert_eq!(show(menu(vec![slot(1, &["emerald", "#minecraft:swords"])], Stash("a_name-1".into()))), Ok(()));
    // A stash that nothing is said of is open wherever there is no button.
    let item = pl::ItemStack { id: "stick".into(), count: 1, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    let button = pl::MenuItem { slot: 4, item };
    let bag = pl::ItemMenu { items: vec![button], ..menu(vec![], Stash("bag".into())) };
    assert_eq!(show(bag), Ok(()));
    assert_eq!(s.open_items(id).iter().map(|(slot, _)| *slot).collect::<Vec<_>>(), [0, 1, 2, 3, 5, 6, 7, 8]);
}

/// Another title and other pictures leave everything else of a menu as it is. A Bedrock game has to
/// open its screen anew for them, with nothing on the cursor.
#[test]
fn a_menu_gets_another_title_and_other_pictures() {
    let _pictures = pictures(&[("gems", "wood", 0), ("gems", "frame", 3), ("gems", "lamp", 1)]);
    for bedrock in [false, true] {
        let mut s = sim("slots-title");
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        if bedrock {
            s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
        }
        put(&mut s, id, 0, "diamond", 5);
        let menu = |pictures: &[&str]| pl::ItemMenu {
            title: "One".into(),
            rows: 1,
            items: vec![],
            open: vec![pl::OpenSlot { slot: 0, what: pl::SlotUse::PutAndTake, only: vec![], most: 0 }],
            keeping: pl::MenuKeeping::GiveBack,
            pictures: pictures.iter().map(|p| p.to_string()).collect(),
        };
        assert_eq!(s.show_menu("menus", id, menu(&["gems:brick"])), Err("there is no menu picture gems:brick".into()));
        assert_eq!(s.show_menu("menus", id, menu(&["gems:wood"; 9])), Err("a menu has 8 pictures at most, not 9".into()));
        assert!(s.set_menu_title("menus", id, "Two".into(), &[]).is_err(), "there is no menu");
        let number = s.show_menu("menus", id, menu(&["gems:frame", "gems:wood"])).unwrap();
        let told = |rx: &mut Rx| -> Vec<String> {
            let say = |e: &Event| match e {
                Event::MenuPictures(p) => Some(crate::plugin::menu_pictures::names(p).join(" ")),
                Event::OpenScreen { title: Some(Tag::String(t)), window, .. } => Some(format!("{t} in {window}")),
                Event::ScreenClosed { window } => Some(format!("closed {window}")),
                Event::ScreenContent { slots, cursor, .. } => Some(format!("{}, {}", short(&slots[0]), short(cursor))),
                _ => None,
            };
            std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| say(&e)).collect()
        };
        // Those at the bottom come first.
        assert_eq!(told(&mut rx), ["gems:wood gems:frame", "One in 1", "-, -"]);
        s.players.get_mut(&id).unwrap().menu.own[0] = ItemStack::new(items::item_id("emerald").unwrap(), 2);
        let on_cursor = ItemStack::new(items::item_id("stick").unwrap(), 3);
        s.players.get_mut(&id).unwrap().inv.cursor = on_cursor;
        assert!(s.set_menu_title("other", id, "Two".into(), &[]).is_err(), "it is not theirs");
        s.set_menu_title("menus", id, "Two".into(), &["gems:lamp".into()]).unwrap();
        s.set_menu_title("menus", id, "Three".into(), &[]).unwrap();
        let expected: &[&str] = match bedrock {
            false => &["gems:lamp", "Two in 1", "emerald 2, stick 3", "Three in 1", "emerald 2, stick 3"],
            true => &["closed 1", "gems:lamp", "Two in 2", "emerald 2, -", "closed 2", "Three in 3", "emerald 2, -"],
        };
        assert_eq!(told(&mut rx), expected);
        assert_eq!(carried(&s, id), ["diamond 5", "stick 3"]);
        // It is the same menu still, and what lies in it is the player's when it closes.
        assert_eq!(s.plugin_menu(id), Some((number, "menus")));
        assert_eq!(open(&s, id), ["0: emerald 2"]);
        s.close_menu("menus", id);
        assert_eq!(s.plugin_menu(id), None);
        assert_eq!(carried(&s, id), ["diamond 5", "stick 3", "emerald 2"]);
    }
}
