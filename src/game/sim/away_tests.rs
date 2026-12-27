//! Players who are away (`away.rs`): found, looked into, changed and moved by plugins, and what
//! they find when they come back.

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::nbt::{Compound, Tag};
use crate::plugin::{self as pl, Host};
use std::time::{Duration, SystemTime};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;
use pl::PlayerItems::{EnderChest, Inventory as Carried};

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

fn uuid(name: &str) -> Uuid {
    Uuid::from_u128(name.bytes().fold(7, |a, b| a * 256 + b as u128))
}

/// A login with what the connection read of the player's file.
fn log_in(s: &mut Sim, name: &str, saved: Option<Compound>) -> (i32, Rx) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let (reply, mut got) = oneshot::channel();
    s.handle(ToGame::Join {
        uuid: uuid(name),
        name: name.into(),
        edition: Edition::Java,
        properties: Arc::new([]),
        bedrock: None,
        skin: None,
        ip: None,
        saved,
        resume: None,
        tx: tx.into(),
        reply,
    });
    (got.try_recv().unwrap().unwrap().id, rx)
}

/// Ticks of the bookkeeping alone, after which what was asked for is on the disk.
fn pass(s: &mut Sim, ticks: u64) {
    for _ in 0..ticks {
        s.tick += 1;
        s.tick_aways();
    }
    for _ in 0..500 {
        if s.aways.files.idle() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the files were not written");
}

fn count(items: &[Option<pl::ItemStack>], id: &str) -> u32 {
    items.iter().flatten().filter(|i| i.id == id).map(|i| i.count as u32).sum()
}

/// Whoever looks after the server may change a player's file with an editor of their own.
#[test]
fn a_file_edited_after_they_left_is_what_they_come_back_with() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let mut s = sim("away-edited");
    let path = player::data_path(&s.world.dir, &uuid("Steve"));
    let (id, _r) = log_in(&mut s, "Steve", None);
    s.players.get_mut(&id).unwrap().xp_level = 3;
    s.handle(ToGame::Leave { id });
    pass(&mut s, 5);
    // Not edited: what is kept here is as good as the file, and newer than what was read of it before.
    let mut c = player::read_file(&path).unwrap();
    let (id, _r) = log_in(&mut s, "Steve", None);
    assert_eq!(s.players[&id].xp_level, 3);
    s.handle(ToGame::Leave { id });
    pass(&mut s, 5);
    c.insert("XpLevel", Tag::Int(7));
    player::write_file(&path, &c).unwrap();
    assert_eq!(s.away_player(&uuid("Steve").to_string()).unwrap().level, 7, "plugins find it too");
    pass(&mut s, 220);
    assert!(s.aways.open.is_empty() && s.aways.written.contains_key(&uuid("Steve")));
    let (id, _r) = log_in(&mut s, "Steve", Some(c));
    assert_eq!(s.players[&id].xp_level, 7);
}

#[test]
fn who_left_is_found_and_changed_and_comes_back_so() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let mut s = sim("away-left");
    let (viewer, mut rv) = join(&mut s, [0.5, -60.0, 0.5]);
    let (id, _r) = log_in(&mut s, "Steve", None);
    let id_of = uuid("Steve").to_string();
    let known = s.known_player("steve").unwrap();
    assert_eq!((known.uuid.as_str(), known.name.as_str(), known.online), (id_of.as_str(), "Steve", Some(id)));
    // Here they are nobody who is away.
    assert!(s.away_player(&id_of).is_none() && s.away_items(&id_of, Carried).unwrap_err().contains("online"));
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(3, stack("diamond", 5));
    p.inv.set(inventory::HEAD, stack("iron_helmet", 1));
    p.ender[4] = stack("emerald", 7);
    (p.xp_level, p.food, p.gamemode) = (12, 15, 0);
    p.snap.pos = Pos { x: 30.5, y: -60.0, z: 8.5, yaw: 90.0, pitch: 0.0, on_ground: true };
    s.handle(ToGame::Leave { id });

    assert_eq!(s.known_player(&id_of).map(|k| (k.name, k.online)), Some(("Steve".into(), None)));
    assert_eq!(s.known_players().len(), 1);
    assert!(s.known_player("Alex").is_none() && s.known_player(&uuid("Alex").to_string()).is_none() && s.away_player(&uuid("Alex").to_string()).is_none());
    let away = s.away_player(&id_of).unwrap();
    assert_eq!((away.name.as_str(), away.level, away.food, away.health, away.location.x, away.location.yaw), ("Steve", 12, 15, 20.0, 30.5, 90.0));
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    assert!((now - 5..=now).contains(&away.last_seen));

    // One thing is taken by a plugin, others by hand.
    let mut items = s.away_items(&id_of, Carried).unwrap();
    assert_eq!((items.len(), count(&items, "minecraft:diamond"), count(&items, "minecraft:iron_helmet")), (41, 5, 1));
    let gold = pl::ItemStack { id: "minecraft:gold_ingot".into(), ..items[3].take().unwrap() };
    s.set_away_slot(&id_of, Carried, 40, Some(&gold)).unwrap();
    assert!(s.set_away_slot(&id_of, Carried, 41, None).is_err() && s.set_away_slot(&id_of, EnderChest, 27, None).is_err());
    s.open_away_items(viewer, &id_of, EnderChest, true).unwrap();
    let window = s.players[&viewer].menu.window;
    let click = |s: &mut Sim, slot: i16| s.handle(ToGame::Click { id: viewer, window, state_id: 0, slot, button: 0, mode: inventory::mode::QUICK_MOVE });
    click(&mut s, 4);
    assert_eq!(s.players[&viewer].inv.slots.iter().filter(|i| i.info().name == "emerald").map(|i| i.count).sum::<u8>(), 7);
    assert_eq!(count(&s.away_items(&id_of, EnderChest).unwrap(), "minecraft:emerald"), 0);
    s.move_away_player(&id_of, pl::Location { dimension: pl::Dimension::Nether, x: 1.5, y: 70.0, z: 2.5, yaw: 10.0, pitch: 0.0 }).unwrap();

    // They come back before anything of that is in their file, which was read before too.
    while rv.try_recv().is_ok() {}
    let (id, _r) = log_in(&mut s, "Steve", Some(Compound::new()));
    let p = s.players.values().chain(s.players.all()).find(|p| p.snap.id == id).unwrap();
    assert_eq!((p.snap.dim, p.snap.pos.x, p.snap.pos.y, p.xp_level), (Dim::Nether, 1.5, 70.0, 12));
    assert_eq!((&p.inv.slots[3], &p.inv.slots[inventory::OFFHAND]), (&stack("diamond", 5), &stack("gold_ingot", 5)));
    assert!(p.ender.iter().all(|i| i.is_empty()));
    // The screen over their things closed first.
    assert_eq!(s.players.all().find(|p| p.snap.id == viewer).unwrap().menu.kind, MenuKind::Inventory);
    assert!(std::iter::from_fn(|| rv.try_recv().ok()).any(|e| matches!(&*e, Event::ScreenClosed { .. })));
    assert!(s.away_player(&id_of).is_none() && s.set_away_slot(&id_of, Carried, 0, None).is_err());
}

#[test]
fn files_are_read_and_written() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let mut s = sim("away-files");
    // Somebody whose name is forgotten, in a world that is not there now, on a boat.
    let (who, path) = (uuid("Old").to_string(), player::data_path(&s.world.dir, &uuid("Old")));
    let three = |x: f64| Tag::List(6, vec![Tag::Double(x), Tag::Double(64.0), Tag::Double(3.5)]);
    let mut boat = Compound::new();
    boat.insert("id", Tag::String("minecraft:oak_boat".into()));
    boat.insert("Pos", three(9.5));
    let mut mount = Compound::new();
    mount.insert("Entity", Tag::Compound(boat));
    let mut c = Compound::new();
    c.insert("Pos", three(9.5));
    c.insert("Dimension", Tag::String("gone:world".into()));
    c.insert("XpLevel", Tag::Int(3));
    c.insert("somebody:else", Tag::Int(1));
    c.insert("RootVehicle", Tag::Compound(mount));
    player::write_file(&path, &c).unwrap();
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let at = |time| std::fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    at(long_ago);
    let time = || std::fs::metadata(&path).unwrap().modified().unwrap();
    let read = || player::read_file(&path).unwrap();
    let pos = |c: &Compound| c.list("Pos").and_then(|l| l[0].as_f64());

    assert_eq!(s.known_player(&who).map(|k| (k.name, k.online)), Some((who.clone(), None)));
    let away = s.away_player(&who).unwrap();
    assert_eq!((away.level, away.last_seen), (3, 1_700_000_000));
    // Only to look changes nothing, and they are let go of after a while.
    pass(&mut s, 60);
    assert_eq!((time(), s.aways.open.len()), (long_ago, 1));
    pass(&mut s, 200);
    assert!(s.aways.open.is_empty() && read().int("DataVersion").is_none());

    // An item, and the rest stays as it was: where they are too, for that world may come back.
    let item = super::plugins::api_stack(&stack("apple", 3));
    s.set_away_slot(&who, Carried, 0, item.as_ref()).unwrap();
    pass(&mut s, 20);
    let now = read();
    assert_eq!((now.str("Dimension"), pos(&now), now.int("XpLevel"), now.int("somebody:else")), (Some("gone:world"), Some(9.5), Some(3), Some(1)));
    assert_eq!(now.list("Inventory").map(|l| l.len()), Some(1));
    assert_eq!(time(), long_ago, "they were not here");

    // Moved, with what they rode.
    s.move_away_player(&who, pl::Location { dimension: pl::Dimension::Overworld, x: 100.5, y: 70.0, z: 3.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    assert!(s.move_away_player(&who, pl::Location { dimension: pl::Dimension::Overworld, x: f64::NAN, y: 70.0, z: 3.5, yaw: 0.0, pitch: 0.0 }).is_err());
    // (A stop or a live update waits for the files.)
    s.write_aways(true);
    let now = read();
    let boat = now.compound("RootVehicle").and_then(|r| r.compound("Entity")).unwrap();
    assert_eq!((now.str("Dimension"), pos(&now), pos(boat)), (Some("minecraft:overworld"), Some(100.5), Some(100.5)));
    // What was written is what they come back with, even if their file was read before that.
    pass(&mut s, 400);
    assert_eq!((s.aways.open.len(), s.aways.written.len()), (0, 1));
    let (id, _r) = log_in(&mut s, "Old", Some(c));
    assert_eq!((s.players[&id].snap.pos.x, s.players[&id].inv.slots[0].count), (100.5, 3));
    assert!(s.aways.written.is_empty());
}

#[test]
fn everybody_who_was_here_is_ranked() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    let mut s = sim("away-tops");
    fn top(s: &mut Sim, what: &str, most: u32) -> Vec<(String, i32)> {
        s.top_statistic(most, "mined", what).unwrap().into_iter().map(|r| (r.name, r.value)).collect()
    }
    let named = |all: &[(&str, i32)]| all.iter().map(|&(n, v)| (n.to_string(), v)).collect::<Vec<_>>();
    let mut here = Vec::new();
    for (name, stone, dirt) in [("Ann", 5, 0), ("Bob", 9, 0), ("Cid", 9, 4), ("Dan", 0, 0), ("Eve", 2, 30)] {
        let (id, r) = log_in(&mut s, name, None);
        assert!(!s.has_played_before(id));
        s.set_statistic(id, "mined", "stone", stone).unwrap();
        s.set_statistic(id, "mined", "dirt", dirt).unwrap();
        here.push((id, r));
    }
    let id = |i: usize| here[i].0;
    s.handle(ToGame::Leave { id: id(1) });
    s.handle(ToGame::Leave { id: id(4) });

    // Those who are away have it in their files, and who has as much as another comes by name.
    assert_eq!(top(&mut s, "stone", 10), named(&[("Bob", 9), ("Cid", 9), ("Ann", 5), ("Eve", 2)]));
    assert_eq!(top(&mut s, "", 2), named(&[("Eve", 32), ("Cid", 13)]));
    assert_eq!(top(&mut s, "stone", 0), []);
    assert_eq!(s.aways.tops.away.len(), 2);
    let who = |name: &str| uuid(name).to_string();
    assert_eq!([s.statistic_of(&who("Eve"), "mined", ""), s.statistic_of(&who("Ann"), "mined", "stone")], [Ok(32), Ok(5)]);

    // Who digs on and leaves has more of it, and so does who is here.
    s.set_statistic(id(0), "mined", "stone", 11).unwrap();
    s.handle(ToGame::Leave { id: id(0) });
    s.set_statistic(id(2), "mined", "stone", 12).unwrap();
    assert_eq!(top(&mut s, "stone", 3), named(&[("Cid", 12), ("Ann", 11), ("Bob", 9)]));

    // Bob is back.
    let (bob, _r) = log_in(&mut s, "Bob", None);
    assert!(s.has_played_before(bob) && !s.has_played_before(9999));
    s.set_statistic(bob, "mined", "stone", 20).unwrap();
    assert_eq!(top(&mut s, "stone", 1), named(&[("Bob", 20)]));
    s.set_statistic(bob, "mined", "stone", 1).unwrap();

    // Nobody asks any more: the files are what there is.
    s.tick = s.tick / 20 * 20 + 13_000;
    s.tick_aways();
    assert!(s.aways.tops.away.is_empty());
    assert_eq!([s.statistic_of(&who("Ann"), "mined", "stone"), s.statistic_of(&who("Ann"), "leave_game", "")], [Ok(11), Ok(1)]);
    assert!(s.aways.tops.away.is_empty());
    assert_eq!(top(&mut s, "stone", 2), named(&[("Cid", 12), ("Ann", 11)]));

    let why = s.statistic_of(&who("Zoe"), "mined", "stone").unwrap_err();
    assert!(why.contains("was here"), "{why}");
    let why = s.top_statistic(3, "custom", "").unwrap_err();
    assert!(why.contains("play_time"), "{why}");
    let why = s.top_statistic(3, "eaten", "").unwrap_err();
    assert!(why.contains("`mined`"), "{why}");
}
