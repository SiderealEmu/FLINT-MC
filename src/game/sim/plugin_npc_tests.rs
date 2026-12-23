//! People who are no players as plugins make them (`plugin_npcs.rs`).

use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::meta;
use crate::plugin::{self as pl, Host, content::tests::with_test_blocks};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    s.rules.set("spawn_mobs", 0);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    drain(&mut rx);
    (s, id, rx)
}

fn live(s: &mut TestSim, ticks: u32) {
    for _ in 0..ticks {
        s.run(1);
        s.tick_mobs();
    }
}

fn at(x: f64, z: f64, yaw: f32) -> pl::Location {
    pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z, yaw, pitch: 0.0 }
}

fn somebody() -> pl::Npc {
    pl::Npc {
        name: Some("§6Otto".into()),
        description: None,
        skin: pl::NpcSkin::Default,
        slim: None,
        hidden: pl::SkinParts::empty(),
        pose: pl::NpcPose::Standing,
        left_handed: false,
        immovable: false,
        invulnerable: true,
        watches: 0.0,
    }
}

fn mob(s: &Sim, id: i32) -> &mob::Mob {
    &s.mobs.list[&id]
}

/// How far a person's head is from looking somewhere, in degrees.
fn off(m: &mob::Mob, to: [f64; 3]) -> f32 {
    let yaw = (-(to[0] - m.pos[0])).atan2(to[2] - m.pos[2]).to_degrees() as f32;
    mob::wrap_degrees(m.head_yaw - yaw).abs()
}

/// What a plugin says of a person is what it reads back, also of one that was saved.
#[test]
fn a_person_is_what_the_plugin_says() {
    let _content = with_test_blocks();
    let (mut s, _, _rx) = world("npc-says");
    let skins = [
        (pl::NpcSkin::Default, None),
        (pl::NpcSkin::Player("Notch".into()), None),
        (pl::NpcSkin::Custom("flint_test:keeper".into()), Some(true)),
        (pl::NpcSkin::Textures(("e30=".into(), Some("c2ln".into()))), None),
    ];
    let id = s.spawn_npc("flint_test", at(3.5, 3.5, 90.0), &somebody()).unwrap();
    assert_eq!((mob(&s, id).yaw, mob(&s, id).head_yaw), (90.0, 90.0));
    for (skin, slim) in skins {
        let npc = pl::Npc {
            description: Some("§7Sells bread".into()),
            skin: skin.clone(),
            hidden: pl::SkinParts::CAPE | pl::SkinParts::HAT,
            pose: pl::NpcPose::Crouching,
            left_handed: true,
            immovable: true,
            watches: 6.5,
            ..somebody()
        };
        s.set_npc("flint_test", id, &npc).unwrap();
        let saved = mob::save::save(mob(&s, id));
        let loaded = mob::save::load(&saved, 77).unwrap();
        s.mobs.list.insert(77, Box::new(loaded));
        for id in [id, 77] {
            let is = s.npc(id).unwrap();
            assert_eq!(format!("{:?}", is.skin), format!("{skin:?}"));
            assert_eq!((is.name.as_deref(), is.description.as_deref(), is.slim), (Some("§6Otto"), Some("§7Sells bread"), slim));
            assert_eq!((is.hidden, is.pose, is.left_handed), (npc.hidden, npc.pose, true));
            assert_eq!((is.immovable, is.invulnerable, is.watches), (true, true, 6.5));
        }
        s.mobs.list.remove(&77);
    }
    assert_eq!(mob(&s, id).height(), 1.5, "crouching ones are smaller");
    // The plugin's own skin by its short name, too; and what is none.
    s.set_npc("flint_test", id, &pl::Npc { skin: pl::NpcSkin::Custom("keeper".into()), ..somebody() }).unwrap();
    assert!(matches!(s.npc(id).unwrap().skin, pl::NpcSkin::Custom(id) if id == "flint_test:keeper"));
    for (skin, why) in [
        (pl::NpcSkin::Custom("nobody".into()), "no plugin has a skin flint_test:nobody"),
        (pl::NpcSkin::Player("not a name".into()), "\"not a name\" is no player's name"),
    ] {
        assert_eq!(s.set_npc("flint_test", id, &pl::Npc { skin: skin.clone(), ..somebody() }).unwrap_err(), why);
        let before = s.mobs.list.len();
        assert_eq!(s.spawn_npc("flint_test", at(3.5, 3.5, 0.0), &pl::Npc { skin, ..somebody() }).unwrap_err(), why);
        assert_eq!(s.mobs.list.len(), before);
    }
    assert!(s.set_npc("flint_test", id, &pl::Npc { watches: f32::NAN, ..somebody() }).is_err());
    // Nobody else is one.
    let cow = Host::spawn_entity(&mut *s, "minecraft:cow", at(5.5, 5.5, 0.0), None).unwrap();
    assert!(s.npc(cow).is_none() && s.set_npc("flint_test", cow, &somebody()).is_err());
}

/// Two people have different faces of the game's own, and each keeps theirs.
#[test]
fn a_person_without_a_skin_keeps_one_of_the_games() {
    let (mut s, _, _rx) = world("npc-default");
    let mut profile = |x: f64| {
        let id = s.spawn_npc("test", at(x, 3.5, 0.0), &somebody()).unwrap();
        let first = mob::decor::mannequin::profile(mob(&s, id));
        s.set_npc("test", id, &pl::Npc { name: Some("Emil".into()), ..somebody() }).unwrap();
        assert_eq!(first, mob::decor::mannequin::profile(mob(&s, id)));
        first
    };
    assert_ne!(profile(2.5), profile(4.5));
}

/// They go where they are sent about as fast as a player walks, round a wall, and stop there.
#[test]
fn a_person_walks_where_they_are_sent() {
    let (mut s, _, _rx) = world("npc-walks");
    let id = s.spawn_npc("test", at(3.5, 3.5, 0.0), &somebody()).unwrap();
    live(&mut s, 5);
    assert_eq!(s.walk_to(id, pl::Vec3 { x: 3.5, y: -60.0, z: 13.5 }, 1.0), Ok(true));
    assert!(s.is_walking(id));
    live(&mut s, 20);
    let from = mob(&s, id).pos;
    live(&mut s, 10);
    let speed = (mob(&s, id).pos[2] - from[2]) / 10.0;
    assert!((0.18..0.26).contains(&speed), "a player walks 0.216 blocks a tick, they {speed}");
    live(&mut s, 40);
    assert!(!s.is_walking(id));
    let there = mob(&s, id).pos;
    assert!((there[0] - 3.5).abs() < 0.7 && (there[2] - 13.5).abs() < 0.9, "{there:?}");
    live(&mut s, 40);
    let still = mob(&s, id).pos;
    assert!((still[0] - there[0]).hypot(still[2] - there[2]) < 0.3, "{there:?} {still:?}");

    for x in 0..=7 {
        for y in -60..-57 {
            s.set_block(x, y, 9, st("stone", &[]), true);
        }
    }
    assert_eq!(s.walk_to(id, pl::Vec3 { x: 3.5, y: -60.0, z: 5.5 }, 1.0), Ok(true));
    live(&mut s, 140);
    let back = mob(&s, id).pos;
    assert!((back[0] - 3.5).abs() < 0.7 && (back[2] - 5.5).abs() < 0.9, "{back:?}");

    s.set_npc("test", id, &pl::Npc { immovable: true, ..somebody() }).unwrap();
    assert_eq!(s.walk_to(id, pl::Vec3 { x: 3.5, y: -60.0, z: 1.5 }, 1.0), Err("they are immovable".into()));
}

/// They look at the nearest player and back to where they faced when nobody is near, whether
/// anything can move them or not.
#[test]
fn a_person_looks_at_who_is_near() {
    for immovable in [false, true] {
        let (mut s, player, _rx) = world(if immovable { "npc-looks-fast" } else { "npc-looks" });
        let id = s.spawn_npc("test", at(5.5, 0.5, -90.0), &pl::Npc { watches: 8.0, immovable, ..somebody() }).unwrap();
        live(&mut s, 40);
        let eyes = [0.5, -58.4, 0.5];
        assert!(off(mob(&s, id), eyes) < 3.0, "their head: {}", mob(&s, id).head_yaw);
        assert!(mob::wrap_degrees(mob(&s, id).body_yaw - 90.0).abs() < 5.0, "and they turn round: {}", mob(&s, id).body_yaw);
        assert_eq!(mob(&s, id).pos, [5.5, -60.0, 0.5], "but stay there");
        s.players.get_mut(&player).unwrap().snap.pos.x = -20.0;
        live(&mut s, 80);
        assert!(mob::wrap_degrees(mob(&s, id).body_yaw + 90.0).abs() < 5.0, "back again: {}", mob(&s, id).body_yaw);
        // Nor at a spectator.
        s.players.get_mut(&player).unwrap().snap.pos.x = 0.5;
        s.players.get_mut(&player).unwrap().gamemode = 3;
        live(&mut s, 20);
        assert!(mob::wrap_degrees(mob(&s, id).head_yaw + 90.0).abs() < 5.0);
    }
}

/// One that no plugin asked for anything stands as vanilla's does; told once to look
/// somewhere, they go on looking there.
#[test]
fn a_person_looks_where_they_are_told() {
    let (mut s, _, _rx) = world("npc-told");
    let id = s.spawn_npc("test", at(5.5, 0.5, -90.0), &somebody()).unwrap();
    live(&mut s, 20);
    assert_eq!(mob(&s, id).head_yaw, -90.0, "nobody told them to look at the player");
    let there = [9.5, -58.4, 6.5];
    for _ in 0..20 {
        s.look_at(id, pl::Vec3 { x: there[0], y: there[1], z: there[2] }).unwrap();
        live(&mut s, 1);
    }
    live(&mut s, 40);
    assert!(off(mob(&s, id), there) < 3.0, "{}", mob(&s, id).head_yaw);
}

/// Players, people and mobs swing an arm; nobody else has one.
#[test]
fn an_arm_is_swung() {
    let (mut s, player, mut rx) = world("npc-swings");
    let id = s.spawn_npc("test", at(5.5, 0.5, -90.0), &somebody()).unwrap();
    let pig = Host::spawn_entity(&mut *s, "minecraft:zombie", at(9.5, 0.5, 0.0), Some("{NoAI:1b}")).unwrap();
    live(&mut s, 2);
    drain(&mut rx);
    s.swing_arm(id, pl::Hand::MainHand).unwrap();
    s.swing_arm(pig, pl::Hand::OffHand).unwrap();
    s.swing_arm(player, pl::Hand::OffHand).unwrap();
    let seen = drain(&mut rx);
    let mut of_mobs = Vec::new();
    for e in &seen {
        if let Event::MobUpdates(list) = &**e {
            of_mobs.extend(list.iter().filter_map(|u| if let MobUpdate::Swing { id, offhand, .. } = u { Some((*id, *offhand)) } else { None }));
        }
    }
    assert_eq!(of_mobs, [(id, false), (pig, true)]);
    assert!(seen.iter().any(|e| matches!(&**e, Event::Swing { id, offhand: true, own: true, .. } if *id == player)), "they see it themselves");
    let stand = Host::spawn_entity(&mut *s, "minecraft:armor_stand", at(9.5, 4.5, 0.0), None).unwrap();
    assert!(s.swing_arm(stand, pl::Hand::MainHand).is_err() && s.swing_arm(-5, pl::Hand::MainHand).is_err());
    assert!(mob(&s, id).data.bool(meta::ENTITY_CUSTOM_NAME_VISIBLE), "and one reads their name from afar");
}
