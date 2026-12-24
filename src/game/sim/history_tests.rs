//! Who changed what is noted, and taken back without touching what others did.

use super::environment_tests::join;
use super::interact_tests::give;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::history::{self, Keeper};

type P = [i32; 3];

/// A flat world with a history.
fn kept(name: &str) -> (Keeper, TestSim) {
    let mut s = sim(name);
    let k = history::open(&s.dir.join("history/test.db"), &history::Settings::default()).unwrap();
    k.begin(None);
    s.handle(ToGame::KeepHistory(k.pen()));
    for x in -12..=12 {
        for z in -12..=12 {
            for y in 0..4 {
                s.set_block_flags([x, y, z], st("stone", &[]), 2);
            }
        }
    }
    (k, s)
}

fn player(s: &mut Sim, at: P) -> i32 {
    let (id, rx) = join(s, [at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5]);
    s.set_gamemode(id, 1);
    std::mem::forget(rx);
    id
}

fn dig(s: &mut Sim, id: i32, [x, y, z]: P) {
    s.handle(ToGame::Dig { id, action: Dig::Start, x, y, z, face: 1, seq: 1 });
}

/// Put what the player holds on top of a block.
fn put(s: &mut Sim, id: i32, item: &str, [x, y, z]: P) {
    give(s, id, item, 1);
    s.handle(ToGame::UseItemOn { id, hand: 0, x, y, z, face: 1, cursor: [0.5, 1.0, 0.5], sneaking: false, seq: 1 });
}

/// A command from the console, and all that comes of it.
fn cmd(s: &mut Sim, line: &str) -> String {
    let said = s.console_command(line, false).join("\n");
    for _ in 0..500 {
        s.run_tick();
        if !s.taking_back() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(!s.taking_back(), "{line}: {said}");
    said
}

fn name(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

/// Everything around, blocks and what they hold.
fn all(s: &mut Sim) -> Vec<(P, u16, Option<Compound>)> {
    let mut out = Vec::new();
    for y in -2..12 {
        for x in -14..=14 {
            for z in -14..=14 {
                out.push(([x, y, z], s.bs([x, y, z]), s.block_entity_data([x, y, z])));
            }
        }
    }
    out
}

fn differ(a: &[(P, u16, Option<Compound>)], b: &[(P, u16, Option<Compound>)]) -> Vec<String> {
    a.iter().zip(b).filter(|(a, b)| a != b).map(|(a, b)| format!("{:?}: {} {:?} is {} {:?}", a.0, state_string(a.1), a.2, state_string(b.1), b.2)).take(5).collect()
}

use super::plugins::state_string;
use crate::nbt::Compound;

#[test]
fn times() {
    use super::history::span;
    assert_eq!((span("30m"), span("1d12h"), span("2W")), (Some(1800), Some(129_600), Some(1_209_600)));
    assert_eq!([span(""), span("5"), span("h"), span("5x"), span("0m"), span("99999999999999999999d")], [None; 6]);
}

#[test]
fn without_it_there_are_no_commands() {
    let mut s = sim("history-off");
    let said = s.console_command("history player nobody", false).join("\n");
    assert!(said.contains("Unknown"), "{said}");
    assert!(s.log.is_none());
}

#[test]
fn what_one_player_did() {
    let (_k, mut s) = kept("history-player");
    let (one, two) = (player(&mut s, [0, 4, 0]), player(&mut s, [2, 4, 2]));
    let before = all(&mut s);
    for x in 1..=3 {
        dig(&mut s, one, [x, 3, 0]);
    }
    put(&mut s, one, "oak_planks", [-2, 3, 0]);
    // Somebody else goes on where they were.
    put(&mut s, two, "glass", [2, 2, 0]);
    put(&mut s, two, "cobblestone", [0, 3, 3]);
    assert_eq!([name(&s, [1, 3, 0]), name(&s, [2, 3, 0]), name(&s, [-2, 4, 0]), name(&s, [0, 4, 3])], ["air", "glass", "oak_planks", "cobblestone"]);
    let after = all(&mut s);

    let told = cmd(&mut s, "history player p1000");
    assert!(told.contains("placed oak planks at -2 4 0") && told.contains("removed stone at 1 3 0"), "{told}");
    assert!(cmd(&mut s, "rollback player somebody 1h").contains("Nothing is known"));
    assert!(cmd(&mut s, "rollback player p1000 soon").contains("is no time"));

    let said = cmd(&mut s, "rollback player P1000 1h");
    assert!(said.contains("3 places"), "{said}");
    assert_eq!([name(&s, [1, 3, 0]), name(&s, [2, 3, 0]), name(&s, [3, 3, 0]), name(&s, [-2, 4, 0]), name(&s, [0, 4, 3])], ["stone", "glass", "stone", "air", "cobblestone"]);
    assert!(cmd(&mut s, "history player p1000").contains("taken back"));
    // There is nothing left of it to take back but the place that is somebody else's now.
    assert!(cmd(&mut s, "rollback player p1000 1h").contains("0 places"));

    // (The empty one, then the real one.)
    cmd(&mut s, "rollback undo");
    cmd(&mut s, "rollback undo");
    assert_eq!(differ(&after, &all(&mut s)), [""; 0]);
    assert!(cmd(&mut s, "rollback undo").contains("no rollback"));

    // Both, one after the other, leave nothing.
    cmd(&mut s, "rollback player p1001 1h");
    cmd(&mut s, "rollback player p1000 1h");
    assert_eq!(differ(&before, &all(&mut s)), [""; 0]);
}

#[test]
fn things_in_chests() {
    let (_k, mut s) = kept("history-chest");
    let (one, two) = (player(&mut s, [0, 4, 0]), player(&mut s, [2, 4, 2]));
    let chest = [1, 4, 1];
    cmd(&mut s, "setblock 1 4 1 chest{Items:[{Slot:0b,id:\"diamond\",count:5},{Slot:1b,id:\"iron_ingot\",count:10}]}");
    let before = s.block_entity_data(chest);
    let open = |s: &mut Sim, id: i32| {
        s.handle(ToGame::UseItemOn { id, hand: 0, x: 1, y: 4, z: 1, face: 1, cursor: [0.5; 3], sneaking: false, seq: 1 });
        s.players[&id].menu.window
    };
    let take = |s: &mut Sim, id: i32, window: u8, slot: i16| {
        s.handle(ToGame::Click { id, window, state_id: 0, slot, button: 0, mode: inventory::mode::QUICK_MOVE });
        s.handle(ToGame::CloseScreen { id });
    };
    give(&mut s, one, "air", 0);
    give(&mut s, two, "air", 0);
    let w = open(&mut s, one);
    take(&mut s, one, w, 0);
    let w = open(&mut s, two);
    take(&mut s, two, w, 1);
    let told = cmd(&mut s, "history player p1000");
    assert!(told.contains("took 5 diamond (chest) at 1 4 1"), "{told}");
    cmd(&mut s, "rollback player p1000 1h");
    // (What the other one took is theirs.)
    let has = |s: &Sim| s.containers[&chest].items.iter().filter(|i| !i.is_empty()).map(|i| (i.info().name, i.count)).collect::<Vec<_>>();
    s.load_container(chest);
    assert_eq!(has(&s), [("diamond", 5)]);
    // The chest itself goes, with all that is in it.
    dig(&mut s, one, chest);
    assert_eq!(name(&s, chest), "air");
    cmd(&mut s, "rollback player p1000 1h");
    s.load_container(chest);
    assert_eq!((name(&s, chest), has(&s)), ("chest", vec![("diamond", 5)]));
    cmd(&mut s, "rollback player p1001 1h");
    assert_eq!(s.block_entity_data(chest), before);
    // Whoever put a chest there does not lose what others have put into it.
    give(&mut s, one, "chest", 1);
    put(&mut s, one, "chest", [4, 3, 4]);
    let has = |s: &mut Sim| s.block_entity_data([4, 4, 4]).map(|c| c.list("Items").map_or(0, |l| l.len()));
    give(&mut s, two, "dirt", 3);
    s.handle(ToGame::UseItemOn { id: two, hand: 0, x: 4, y: 4, z: 4, face: 1, cursor: [0.5; 3], sneaking: false, seq: 1 });
    let w = s.players[&two].menu.window;
    let slot = 27 + 27 + s.players[&two].inv.selected as i16;
    take(&mut s, two, w, slot);
    assert_eq!(has(&mut s), Some(1));
    assert!(cmd(&mut s, "rollback player p1000 1h").contains("0 places"));
    assert_eq!((name(&s, [4, 4, 4]), has(&mut s)), ("chest", Some(1)));
}

#[test]
fn tnt_and_what_it_took() {
    let (_k, mut s) = kept("history-tnt");
    let one = player(&mut s, [-10, 4, -10]);
    cmd(&mut s, "setblock 2 4 2 chest{Items:[{Slot:3b,id:\"diamond\",count:5}]}");
    cmd(&mut s, "setblock 0 4 2 oak_door[half=lower,facing=east]");
    cmd(&mut s, "setblock 0 5 2 oak_door[half=upper,facing=east]");
    cmd(&mut s, "setblock 1 4 0 torch");
    let before = all(&mut s);
    s.prime_tnt([1, 4, 1], Some(one));
    for _ in 0..90 {
        s.run_tick();
    }
    assert!(differ(&before, &all(&mut s)).len() == 5);
    assert_eq!(name(&s, [2, 4, 2]), "air");
    let told = cmd(&mut s, "history player p1000");
    assert!(told.contains("(tnt)"), "{told}");
    cmd(&mut s, "rollback player p1000 10m");
    assert_eq!(differ(&before, &all(&mut s)), [""; 0]);
}

#[test]
fn animals_and_signs() {
    let (_k, mut s) = kept("history-animals");
    let one = player(&mut s, [0, 4, 0]);
    cmd(&mut s, "summon cow 1.5 4 1.5 {NoAI:1b,CustomName:\"Berta\"}");
    let (cow, uuid) = s.mobs.list.values().find(|m| m.t.name == "cow").map(|m| (m.id, m.uuid)).unwrap();
    give(&mut s, one, "netherite_sword", 1);
    for _ in 0..40 {
        s.handle(ToGame::Attack { id: one, target: cow });
        (0..12).for_each(|_| s.run_tick());
    }
    assert!(s.mobs.list.by_uuid(uuid).is_none());
    cmd(&mut s, "setblock 3 4 0 oak_sign{front_text:{messages:[\"Shop\",\"\",\"\",\"\"]}}");
    let before = s.block_entity_data([3, 4, 0]).unwrap();
    s.doing(one, |s| s.sign_written(one, [3, 4, 0], true, ["Bad", "", "", ""].map(String::from), &[]));
    let written = s.block_entity_data([3, 4, 0]).unwrap();
    cmd(&mut s, "rollback player p1000 1h");
    let back = s.mobs.list.by_uuid(uuid).expect("the cow is back");
    let m = &s.mobs.list[&back];
    assert!(m.alive() && m.t.name == "cow");
    assert_eq!(s.block_entity_data([3, 4, 0]).unwrap(), before);
    cmd(&mut s, "rollback undo");
    assert!(s.mobs.list.by_uuid(uuid).is_none_or(|id| !s.mobs.list[&id].alive()));
    assert_eq!(s.block_entity_data([3, 4, 0]).unwrap(), written);
}

#[test]
fn an_area_and_a_click() {
    let (_k, mut s) = kept("history-area");
    let (one, mut rx) = join(&mut s, [0.5, 4.0, 0.5]);
    s.set_gamemode(one, 1);
    dig(&mut s, one, [2, 3, 0]);
    dig(&mut s, one, [5, 3, 0]);
    let mut say = |s: &mut Sim, line: &str| {
        s.handle(ToGame::Command { id: one, line: line.into(), signed: Default::default() });
        for _ in 0..30 {
            s.run_tick();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let mut out = String::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::Message { text, .. } = &*e {
                out += &(text.to_plain() + "\n");
            }
        }
        out
    };
    // Not for everybody.
    say(&mut s, "rollback area 3 1h");
    assert_eq!(name(&s, [2, 3, 0]), "air");
    cmd(&mut s, "op p1000");
    let told = say(&mut s, "history near 3");
    assert!(told.contains("at 2 3 0") && !told.contains("at 5 3 0"), "{told}");
    say(&mut s, "history inspect");
    dig(&mut s, one, [1, 3, 0]);
    assert_eq!(name(&s, [1, 3, 0]), "stone");
    // (The history is read on a thread of its own, which a busy machine may keep waiting.)
    let mut said = say(&mut s, "history inspect");
    for _ in 0..100 {
        if said.contains("Nobody has changed anything here") {
            break;
        }
        said += &say(&mut s, "list");
    }
    assert!(said.contains("Nobody has changed anything here"), "{said}");
    let said = say(&mut s, "rollback area 3 1h");
    assert!(said.contains("Taken back: what happened at 1 place."), "{said}");
    assert_eq!((name(&s, [2, 3, 0]), name(&s, [5, 3, 0])), ("stone", "air"));
}
