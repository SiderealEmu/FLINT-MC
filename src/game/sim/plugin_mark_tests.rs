//! Marks of plugins on a player's locator bar (`plugin_marks.rs`), and players sent elsewhere.

use super::environment_tests::join;
use super::growing_tests::summon;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::{CmdEvent, WaypointKind};
use crate::plugin::{BlockPos, Dimension, Host, Mark, MarkPlace, content};
use tokio::sync::mpsc::UnboundedReceiver;

type Rx = UnboundedReceiver<Arc<Event>>;

fn at(x: i32, y: i32, z: i32) -> Mark {
    Mark { at: MarkPlace::Block(BlockPos { dimension: Dimension::Overworld, x, y, z }), color: None, icon: None }
}

/// What the client is told of its bar in a tick: `+` a new mark (its style and colour), `>` one
/// that moved, `-` one that is gone, with the first of the marks' ids as 1.
fn bar(s: &mut Sim, rx: &mut Rx, ids: &mut Vec<Uuid>) -> Vec<String> {
    s.tick_plugin_marks();
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        let Event::Cmd(e) = &*e else { continue };
        let CmdEvent::Waypoints { batch, picks } = &**e else { continue };
        for m in picks.iter().map(|&i| &batch.msgs[i as usize]) {
            let n = ids.iter().position(|u| *u == m.uuid).unwrap_or_else(|| {
                ids.push(m.uuid);
                ids.len() - 1
            }) + 1;
            let place = |k: &WaypointKind| if let WaypointKind::Block([x, y, z]) = k { format!("{x} {y} {z}") } else { panic!("{k:?}") };
            out.push(match (m.op, &m.body) {
                (0, Some((look, k))) => format!("+{n} {} {} {:x?}", place(k), look.style, look.color),
                (2, Some((_, k))) => format!(">{n} {}", place(k)),
                (1, None) => format!("-{n}"),
                other => panic!("{other:?}"),
            });
        }
    }
    out
}

#[test]
fn marks_point_to_places_and_entities() {
    let mut s = sim("plugin_marks");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut other) = join(&mut s, [4.5, -60.0, 0.5]);
    let ids = &mut Vec::new();
    s.set_mark("quests", a, "home", &at(500, 70, -900)).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), ["+1 500 70 -900 minecraft:default None"]);
    s.set_mark("quests", a, "home", &at(500, 70, -900)).unwrap();
    assert!(bar(&mut s, &mut rx, ids).is_empty(), "nothing is new");
    s.set_mark("quests", a, "home", &at(500, 71, -900)).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), [">1 500 71 -900"]);
    // Another look is another mark to Java clients, of the same id.
    s.set_mark("quests", a, "home", &Mark { color: Some(0xff_aa00), ..at(500, 71, -900) }).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1", "+1 500 71 -900 minecraft:default Some(ffaa00)"]);

    // It is there in its own dimension only.
    let nether = MarkPlace::Block(BlockPos { dimension: Dimension::Nether, x: 1, y: 2, z: 3 });
    s.set_mark("quests", a, "fortress", &Mark { at: nether, ..at(0, 0, 0) }).unwrap();
    assert!(bar(&mut s, &mut rx, ids).is_empty());
    s.set_mark("quests", a, "home", &Mark { at: nether, ..at(0, 0, 0) }).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1"]);
    s.remove_mark("quests", a, "home");
    s.remove_mark("quests", a, "fortress");
    assert!(bar(&mut s, &mut rx, ids).is_empty() && s.plugins.screens.marks.is_empty());

    // An entity's goes along with it, and is gone with it. (Another plugin's name is its own.)
    let pig = summon(&mut s, "pig", [10.5, -60.0, 3.5], "NoAI:1b");
    let on = |e: i32| Mark { at: MarkPlace::Entity(e), ..at(0, 0, 0) };
    s.set_mark("quests", a, "prey", &on(pig)).unwrap();
    s.set_mark("friends", a, "prey", &on(b)).unwrap();
    ids.clear();
    let mut new = bar(&mut s, &mut rx, ids);
    new.sort();
    assert_eq!(new, ["+1 4 -60 0 minecraft:default None", "+2 10 -60 3 minecraft:default None"]);
    assert!(ids[0] != ids[1]);
    s.mob_mut(pig).unwrap().pos = [12.5, -59.0, 3.5];
    assert_eq!(bar(&mut s, &mut rx, ids), [">2 12 -59 3"]);
    s.mob_mut(pig).unwrap().pos = [12.7, -59.0, 3.5];
    assert!(bar(&mut s, &mut rx, ids).is_empty(), "still in that block");
    s.remove_entity(pig);
    s.run_tick();
    assert_eq!(bar(&mut s, &mut rx, ids), ["-2"]);

    // Somebody in another dimension is not to be found in this one.
    s.players.get_mut(&b).unwrap().snap.dim = Dim::Nether;
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1"]);
    s.players.get_mut(&b).unwrap().snap.dim = Dim::Overworld;
    assert_eq!(bar(&mut s, &mut rx, ids), ["+1 4 -60 0 minecraft:default None"]);

    // Plugins that stop take theirs along; nobody else heard of any of it.
    s.plugin_screens_clear();
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1"]);
    assert!(bar(&mut s, &mut other, ids).is_empty());
    assert!(s.set_mark("quests", 9999, "home", &at(0, 0, 0)).is_err());
    for n in 0..64 {
        s.set_mark("quests", a, &n.to_string(), &at(n, 0, 0)).unwrap();
    }
    assert!(s.set_mark("quests", a, "64", &at(0, 0, 0)).unwrap_err().contains("at most 64"));
    s.set_mark("quests", a, "63", &at(0, 0, 0)).unwrap();
}

#[test]
fn a_mark_with_an_icon_needs_the_pack() {
    let mut s = sim("plugin_mark_icons");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let ids = &mut Vec::new();
    let coin = |color| Mark { icon: Some("gems:coin".into()), color, ..at(5, -60, 5) };
    let _content = content::tests::with_coin();
    s.set_mark("quests", a, "coin", &coin(None)).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), ["+1 5 -60 5 minecraft:default None"]);
    s.players.get_mut(&a).unwrap().has_pack = true;
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1", "+1 5 -60 5 gems:coin Some(ffffff)"], "as it was drawn");
    s.set_mark("quests", a, "coin", &coin(Some(0xff11_2233))).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1", "+1 5 -60 5 gems:coin Some(112233)"]);
    // One that nobody has (its plugin is new, and waits for a restart) is the dot too.
    s.set_mark("quests", a, "coin", &Mark { icon: Some("gems:star".into()), ..coin(None) }).unwrap();
    assert_eq!(bar(&mut s, &mut rx, ids), ["-1", "+1 5 -60 5 minecraft:default None"]);

    // Bedrock clients do not say whether they took it, and are told of the picture anyway.
    let (b, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    s.players.get_mut(&b).unwrap().snap.edition = Edition::Bedrock;
    s.set_mark("quests", b, "coin", &coin(None)).unwrap();
    assert_eq!(bar(&mut s, &mut rx, &mut Vec::new()), ["+1 5 -60 5 gems:coin Some(ffffff)"]);
}

#[test]
fn players_are_sent_to_another_server() {
    let mut s = sim("plugin_transfer");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    while rx.try_recv().is_ok() {}
    assert!(Host::transfer(&mut *s, a, "play.example.org", 25565));
    assert!(!Host::transfer(&mut *s, 9999, "play.example.org", 25565));
    let told = std::iter::from_fn(|| rx.try_recv().ok()).any(|e| match &*e {
        Event::Cmd(c) => matches!(&**c, CmdEvent::Transfer { host, port: 25565 } if host == "play.example.org"),
        _ => false,
    });
    assert!(told);
}
