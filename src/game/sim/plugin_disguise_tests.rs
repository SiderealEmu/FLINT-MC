//! Players who look like something else to everybody but themself (`plugin_disguises.rs`): what
//! the others' games are told. On the flat test world (grass top at y = -61).

use super::brain_tests::calm;
use super::environment_tests::join;
use super::interact_tests::{Rx, drain, survival};
use super::plugin_mob_tests::mob_like;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::mob::data::{Value, flag};
use crate::game::mob::slot;
use crate::game::mob::track::{MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::plugin::content;
use crate::plugin::shapes::tests as shapes;
use crate::plugin::{self as pl, Host};

/// A world where one player (the first) watches another.
fn world(name: &str) -> (TestSim, (i32, Rx), (i32, Rx)) {
    let mut s = sim(name);
    calm(&mut s);
    let mut a = join(&mut s, [4.5, -60.0, 0.5]);
    let mut v = join(&mut s, [0.5, -60.0, 0.5]);
    for (id, rx) in [&mut a, &mut v] {
        survival(&mut s, *id);
        drain(rx);
    }
    s.run_tick();
    let seen = drain(&mut v.1);
    assert!(shown_as_players(&seen).contains(&a.0), "they see each other before anything happens");
    drain(&mut a.1);
    (s, a, v)
}

fn like(kind: &str) -> pl::Disguise {
    pl::Disguise { kind: kind.into(), data: String::new(), skin: None, name: None }
}

fn shown_as_players(seen: &[Arc<Event>]) -> Vec<i32> {
    seen.iter().filter_map(|e| if let Event::PlayerShown(p, _) = &**e { Some(p.id) } else { None }).collect()
}

fn shown_as_mobs(seen: &[Arc<Event>]) -> Vec<&MobSpawn> {
    seen.iter().filter_map(|e| if let Event::MobsShown(l) = &**e { Some(l) } else { None }).flatten().collect()
}

fn players_gone(seen: &[Arc<Event>]) -> Vec<i32> {
    seen.iter().filter_map(|e| if let Event::PlayersHidden(l) = &**e { Some(l) } else { None }).flatten().copied().collect()
}

fn mobs_gone(seen: &[Arc<Event>]) -> Vec<i32> {
    seen.iter().filter_map(|e| if let Event::MobsHidden(l) = &**e { Some(l) } else { None }).flatten().copied().collect()
}

fn updates(seen: &[Arc<Event>], id: i32) -> Vec<&MobUpdate> {
    seen.iter().filter_map(|e| if let Event::MobUpdates(l) = &**e { Some(l) } else { None }).flat_map(|l| l.iter()).filter(|u| u.id() == id).collect()
}

/// A tick, and what the watcher heard in it.
fn tick(s: &mut Sim, rx: &mut Rx) -> Vec<Arc<Event>> {
    s.run_tick();
    drain(rx)
}

fn shared(d: &mob::data::Synced) -> u8 {
    match d.get(meta::ENTITY_SHARED_FLAGS) {
        Value::Byte(b) => *b,
        v => panic!("{v:?}"),
    }
}

fn name_of(m: &MobSpawn) -> (bool, bool) {
    let shown = matches!(m.data.get(meta::ENTITY_CUSTOM_NAME_VISIBLE), Value::Bool(true));
    (matches!(m.data.get(meta::ENTITY_CUSTOM_NAME), Value::Text(Some(_))), shown)
}

/// Others lose the player's body and get a mob with the player's id where the player is; the
/// player hears nothing of it. It ends the same way.
#[test]
fn others_see_a_mob_in_the_players_place() {
    let (mut s, (a, mut ra), (_, mut rv)) = world("disguise_shown");
    assert!(s.disguise(a).is_none());
    s.set_disguise("masks", a, Some(&like("minecraft:fox"))).unwrap();
    assert_eq!(s.disguise(a).unwrap().kind, "minecraft:fox");
    let seen = drain(&mut rv);
    assert!(players_gone(&seen).contains(&a));
    assert!(shown_as_players(&seen).is_empty());
    let mobs = shown_as_mobs(&seen);
    assert_eq!(mobs.len(), 1);
    assert_eq!((mobs[0].id, mobs[0].ty, mobs[0].pos), (a, ty::FOX, [4.5, -60.0, 0.5]));
    assert_ne!(mobs[0].uuid, s.players[&a].snap.uuid, "that one is on the player list");
    assert_eq!(name_of(mobs[0]), (true, true), "it has the player's name over its head");
    assert!(!drain(&mut ra).iter().any(|e| matches!(&**e, Event::MobsShown(_) | Event::PlayersHidden(_))));
    // Nothing moves: nothing is told.
    tick(&mut s, &mut rv);
    assert!(updates(&tick(&mut s, &mut rv), a).is_empty());

    s.set_disguise("masks", a, None).unwrap();
    assert!(s.disguise(a).is_none());
    let seen = drain(&mut rv);
    assert_eq!(mobs_gone(&seen), [a]);
    assert_eq!(shown_as_players(&seen), [a]);
    // Once more does nothing at all.
    s.set_disguise("masks", a, None).unwrap();
    assert!(drain(&mut rv).is_empty());
}

/// It goes where the player goes, turns its head and its body, sneaks, burns and holds things as
/// they do.
#[test]
fn it_does_what_the_player_does() {
    let (mut s, (a, _ra), (_, mut rv)) = world("disguise_does");
    s.set_disguise("masks", a, Some(&like("zombie"))).unwrap();
    drain(&mut rv);
    let go = |s: &mut Sim, x: f64, yaw: f32| {
        let placed = s.players[&a].placed.load(std::sync::atomic::Ordering::Relaxed);
        s.handle(ToGame::Move { id: a, pos: Pos { x, y: -60.0, z: 0.5, yaw, pitch: 10.0, on_ground: true }, placed, turns: false });
    };
    let mut at = 4.5;
    let mut turned = false;
    for i in 1..=10 {
        go(&mut s, 4.5 + 0.2 * i as f64, -90.0);
        for u in updates(&tick(&mut s, &mut rv), a) {
            match u {
                MobUpdate::Move { to, .. } => at = to[0],
                MobUpdate::Head { head_yaw, .. } => turned |= *head_yaw == -90.0,
                _ => {}
            }
        }
    }
    assert!((at - 6.5).abs() < 0.41, "it follows: {at}");
    assert!(turned, "it looks where they look");

    s.handle(ToGame::Sneak { id: a, sneaking: true });
    let seen = tick(&mut s, &mut rv);
    let more = tick(&mut s, &mut rv);
    let sneaks =
        updates(&seen, a).into_iter().chain(updates(&more, a)).any(|u| matches!(u, MobUpdate::Data { data, .. } if shared(data) & flag::CROUCHING != 0));
    assert!(sneaks);
    s.handle(ToGame::Sneak { id: a, sneaking: false });

    let slot0 = s.players[&a].inv.selected;
    s.players.get_mut(&a).unwrap().inv.set(slot0, ItemStack::new(items::item_id("iron_sword").unwrap(), 1));
    let mut armed = false;
    for _ in 0..3 {
        armed |= updates(&tick(&mut s, &mut rv), a).iter().any(
            |u| matches!(u, MobUpdate::Equipment { slots, .. } if slots.iter().any(|(at, i)| *at as usize == slot::MAINHAND && i.info().name == "iron_sword")),
        );
    }
    assert!(armed);
}

/// A swing, a blow, death and the way back.
#[test]
fn it_is_hurt_dies_and_comes_back() {
    let (mut s, (a, mut ra), (_, mut rv)) = world("disguise_dies");
    s.set_disguise("masks", a, Some(&like("zombie"))).unwrap();
    tick(&mut s, &mut rv);
    s.disguise_swings(a, false, None);
    assert!(updates(&tick(&mut s, &mut rv), a).iter().any(|u| matches!(u, MobUpdate::Swing { offhand: false, .. })));
    assert!(s.hurt(a, 3.0, DamageKind::Generic, None, 0.0));
    let seen = tick(&mut s, &mut rv);
    assert!(updates(&seen, a).iter().any(|u| matches!(u, MobUpdate::Damage { .. })));

    s.run(20);
    drain(&mut rv);
    s.hurt(a, 1000.0, DamageKind::Kill, None, 0.0);
    assert!(s.players[&a].dead);
    let seen = tick(&mut s, &mut rv);
    assert!(updates(&seen, a).iter().any(|u| matches!(u, MobUpdate::Event { event: 3, .. })), "it falls over");
    let mut gone = false;
    for _ in 0..25 {
        gone |= mobs_gone(&tick(&mut s, &mut rv)).contains(&a);
    }
    assert!(gone, "and is gone after a second");
    drain(&mut ra);
    s.handle(ToGame::Respawn { id: a });
    assert!(!s.players[&a].dead);
    s.players.get_mut(&a).unwrap().snap.pos.x = 4.5;
    let mut seen = drain(&mut rv);
    seen.extend(tick(&mut s, &mut rv));
    assert!(shown_as_players(&seen).is_empty(), "who comes back is still disguised");
    let mobs = shown_as_mobs(&seen);
    assert_eq!((mobs[0].id, mobs[0].ty), (a, ty::ZOMBIE));
    assert_eq!(mobs[0].health, mobs[0].max_health);
    assert!(!updates(&tick(&mut s, &mut rv), a).iter().any(|u| matches!(u, MobUpdate::Event { .. })));
}

/// The name over its head is the player's own, another or none.
#[test]
fn it_may_have_another_name_or_none() {
    let (mut s, (a, _ra), (_, mut rv)) = world("disguise_names");
    s.set_disguise("masks", a, Some(&pl::Disguise { name: Some("§cGrim".into()), ..like("zombie") })).unwrap();
    assert_eq!(name_of(shown_as_mobs(&drain(&mut rv))[0]), (true, true));
    s.set_disguise("masks", a, Some(&pl::Disguise { name: Some(String::new()), ..like("zombie") })).unwrap();
    assert_eq!(name_of(shown_as_mobs(&drain(&mut rv))[0]), (false, false));
    assert_eq!(s.disguise(a).unwrap().name.as_deref(), Some(""));
}

/// What nobody can look like is refused and changes nothing.
#[test]
fn some_things_nobody_looks_like() {
    let (mut s, (a, _ra), (v, mut rv)) = world("disguise_refused");
    let mut no = |d: pl::Disguise, id: i32| {
        let e = s.set_disguise("masks", id, Some(&d)).unwrap_err();
        assert!(s.disguise(id).is_none());
        e
    };
    assert!(no(like("minecraft:unicorn"), a).contains("minecraft:unicorn"));
    for kind in ["minecraft:player", "minecraft:ender_dragon", "minecraft:arrow", "minecraft:lightning_bolt"] {
        assert!(no(like(kind), a).contains("nobody can look like"), "{kind}");
    }
    no(pl::Disguise { data: "{Color:".into(), ..like("sheep") }, a);
    assert!(no(pl::Disguise { skin: Some(pl::NpcSkin::Default), ..like("sheep") }, a).contains("person"));
    assert!(no(like("sheep"), 77).contains("no such player"));
    assert!(drain(&mut rv).is_empty());
    let _ = v;
}

/// What is given with it is on it, and people are people with a skin.
#[test]
fn it_is_as_its_data_says() {
    let (mut s, (a, _ra), (_, mut rv)) = world("disguise_data");
    s.set_disguise("masks", a, Some(&pl::Disguise { data: "{IsBaby:1b}".into(), ..like("minecraft:zombie") })).unwrap();
    assert!(shown_as_mobs(&drain(&mut rv))[0].baby);
    s.set_disguise("masks", a, Some(&pl::Disguise { skin: Some(pl::NpcSkin::Default), ..like("minecraft:mannequin") })).unwrap();
    let seen = drain(&mut rv);
    assert_eq!(mobs_gone(&seen), [a]);
    assert_eq!(shown_as_mobs(&seen)[0].ty, ty::MANNEQUIN);
    // Things that stand there: a block.
    s.set_disguise("masks", a, Some(&pl::Disguise { data: r#"{block_state:"minecraft:barrel"}"#.into(), ..like("block_display") })).unwrap();
    assert_eq!(shown_as_mobs(&drain(&mut rv))[0].ty, ty::BLOCK_DISPLAY);
    s.hurt(a, 1.0, DamageKind::Generic, None, 0.0);
    s.disguise_swings(a, false, None);
    let seen = tick(&mut s, &mut rv);
    assert!(!updates(&seen, a).iter().any(|u| matches!(u, MobUpdate::Damage { .. } | MobUpdate::Swing { .. })));
}

/// The bones of a mob with a shape of its own have ids that nothing else has.
#[test]
fn a_shape_brings_its_bones() {
    let (mut s, (a, _ra), (_, mut rv)) = world("disguise_shape");
    let beetle = pl::CustomMob { look: pl::MobLook::Shape(shapes::beetle()), ..mob_like("beetle", "Beetle", "minecraft:spider") };
    let mobs = vec![("masks".to_string(), beetle)];
    let _content = content::tests::with_content(content::Registry::build(content::check(content::Declared { mobs, ..Default::default() }), 900).unwrap());
    s.set_disguise("masks", a, Some(&like("beetle"))).unwrap();
    let seen = drain(&mut rv);
    let list = shown_as_mobs(&seen);
    assert_eq!(list[0].id, a);
    let bones: Vec<i32> = list[1..].iter().map(|m| m.id).collect();
    // (Fourteen, and two that make its shadow.)
    assert_eq!(bones.len(), 16);
    assert!(bones.iter().all(|b| !s.players.contains_key(b) && !s.mobs.list.contains_key(b)));
    let next = s.alloc_id();
    assert!(!bones.contains(&next));
    // They move with the player.
    let mut moved = false;
    for i in 1..=8 {
        let placed = s.players[&a].placed.load(std::sync::atomic::Ordering::Relaxed);
        s.handle(ToGame::Move { id: a, pos: Pos { x: 4.5 + 0.2 * i as f64, y: -60.0, z: 0.5, yaw: -90.0, pitch: 0.0, on_ground: true }, placed, turns: false });
        let seen = tick(&mut s, &mut rv);
        moved |= bones.iter().any(|&b| !updates(&seen, b).is_empty());
    }
    assert!(moved);
    // Dead, and back again with all of them.
    s.hurt(a, 1000.0, DamageKind::Kill, None, 0.0);
    let gone: Vec<i32> = (0..25).flat_map(|_| mobs_gone(&tick(&mut s, &mut rv))).collect();
    assert!(gone.contains(&a) && bones.iter().all(|b| gone.contains(b)));
    s.handle(ToGame::Respawn { id: a });
    s.players.get_mut(&a).unwrap().snap.pos.x = 4.5;
    let mut seen = drain(&mut rv);
    seen.extend(tick(&mut s, &mut rv));
    let list = shown_as_mobs(&seen);
    assert_eq!(list.iter().map(|m| m.id).collect::<Vec<_>>(), [&[a][..], &bones].concat());
    let gone: Vec<i32> = (0..25).flat_map(|_| mobs_gone(&tick(&mut s, &mut rv))).collect();
    assert!(gone.is_empty(), "{gone:?}");
    s.set_disguise("masks", a, None).unwrap();
    let gone = mobs_gone(&drain(&mut rv));
    assert!(gone.contains(&a) && bones.iter().all(|b| gone.contains(b)));
}

/// Whoever comes later sees it too; a player who leaves takes it along, and plugins that stop take
/// it off.
#[tokio::test]
async fn it_goes_when_the_player_or_the_plugins_do() {
    let (mut s, (a, _ra), (v, mut rv)) = world("disguise_ends");
    s.set_disguise("masks", a, Some(&like("fox"))).unwrap();
    s.set_disguise("masks", v, Some(&like("cow"))).unwrap();
    drain(&mut rv);
    let (_, mut late) = join(&mut s, [2.5, -60.0, 2.5]);
    let seen = tick(&mut s, &mut late);
    let kinds: std::collections::BTreeSet<u16> = shown_as_mobs(&seen).iter().map(|m| m.ty).collect();
    assert_eq!(kinds, [ty::FOX, ty::COW].into());
    assert!(shown_as_players(&seen).is_empty());

    // The next world: those here lose it, and it is worn there.
    s.change_dimension(a, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert!(mobs_gone(&drain(&mut late)).contains(&a));
    assert!(s.disguise(a).is_some());
    s.handle(ToGame::Leave { id: a });
    s.run_tick();
    assert!(s.disguise(a).is_none());

    drain(&mut late);
    s.plugin_disguises_clear();
    let seen = drain(&mut late);
    assert!(mobs_gone(&seen).contains(&v) && shown_as_players(&seen).contains(&v));
}
