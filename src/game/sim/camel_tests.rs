//! Camels and camel husks (mob/kinds/camel.rs).

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::horse_tests::{G, Rx, click, held, hold, m, sounds, ticks, world};
use super::redstone_tests::{TestSim, st, stack};
use super::*;
use crate::game::mob::kinds::{camel, horse};
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::vehicle::boat::key;
use crate::game::mob::{Mob, SpawnReason, slot};

const SADDLE: &str = "equipment:{saddle:{id:\"minecraft:saddle\",count:1}}";

/// Late enough that a camel can have stood for a while.
fn desert(name: &str) -> (TestSim, i32, Rx) {
    let (t, p, rx) = world(name);
    t.world.set_game_time(5000);
    (t, p, rx)
}

fn camel_at(t: &mut Sim, name: &str, extra: &str) -> i32 {
    t.summon_nbt(name, [10.5, G, 8.5], &nbt(&format!("{{OnGround:1b,Motion:[0.0d,-0.0784d,0.0d],{extra}}}"))).unwrap()
}

/// Without the brain, which would send it for a walk.
fn still(t: &mut Sim, id: i32) {
    t.mobs.list.get_mut(&id).unwrap().ai.brain = None;
}

fn sit(t: &mut Sim, id: i32) {
    t.with_mob(id, camel::sit_down);
}

/// Sitting takes two seconds and getting up a little more; meanwhile, and while it sits, it
/// is low and does not budge. Pain, water and a rider's push get it up.
#[test]
fn a_camel_sits_and_gets_up() {
    let (mut t, p, mut rx) = desert("camel-sit");
    let c = camel_at(&mut t, "camel", SADDLE);
    still(&mut t, c);
    ticks(&mut t, 2);
    assert!(!camel::refuses_to_move(m(&t, c)));
    assert_eq!((m(&t, c).height() * 1000.0).round(), 2375.0);
    sounds(&mut rx);
    sit(&mut t, c);
    assert_eq!(sounds(&mut rx), ["entity.camel.sit"]);
    assert!(camel::sitting(m(&t, c)) && camel::changing_pose(m(&t, c)));
    assert_eq!((m(&t, c).height() * 1000.0).round(), 945.0);
    ticks(&mut t, 39);
    assert!(camel::changing_pose(m(&t, c)));
    ticks(&mut t, 1);
    assert!(camel::sitting(m(&t, c)) && !camel::changing_pose(m(&t, c)));
    let saved = crate::game::mob::save::save(m(&t, c));
    assert_eq!(saved.long("LastPoseTick"), Some(-5002));
    assert_eq!(saved.int("Tame"), Some(1), "camels are born tame");

    // A rider who wants to go gets it up; until it stands it does not move.
    assert!(t.start_riding(p, c, true));
    ticks(&mut t, 1);
    let low = t.players[&p].snap.pos.y;
    let pl = t.players.get_mut(&p).unwrap();
    (pl.ride_stick, pl.server_steers) = ([0.0, 1.0], true);
    let z = m(&t, c).pos;
    ticks(&mut t, 52);
    assert!(!camel::sitting(m(&t, c)));
    assert_eq!(m(&t, c).pos, z);
    ticks(&mut t, 10);
    assert!(m(&t, c).pos != z, "now it walks");
    assert!(t.players[&p].snap.pos.y > low + 1.2, "the rider went up with it");
    t.players.get_mut(&p).unwrap().ride_stick = [0.0; 2];
    t.stop_riding(p);

    sit(&mut t, c);
    ticks(&mut t, 45);
    t.with_mob(c, |m, cx| crate::game::mob::combat::hurt(m, cx, crate::game::mob::Damage::of(DamageKind::Generic), 1.0));
    assert!(!camel::refuses_to_move(m(&t, c)), "hurt, it is up at once");
    sit(&mut t, c);
    ticks(&mut t, 45);
    let at = m(&t, c).block_pos();
    for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1)] {
        t.set_block(at[0] + x, at[1], at[2] + z, st("water", &[("level", "0")]), true);
    }
    ticks(&mut t, 2);
    assert!(!camel::sitting(m(&t, c)), "it does not sit in water");
}

/// Two ride a camel, the first steers; sneaking opens it and its food feeds it.
#[test]
fn two_ride_a_camel() {
    let (mut t, p, mut rx) = desert("camel-two");
    let (q, _rx2) = join(&mut t, [12.5, G, 8.5]);
    let c = camel_at(&mut t, "camel", "Health:20.0f");
    still(&mut t, c);
    hold(&mut t, p, stack("saddle", 1));
    click(&mut t, p, c);
    assert_eq!(m(&t, c).equipment[slot::SADDLE].info().name, "saddle");
    assert!(sounds(&mut rx).contains(&"entity.camel.saddle"));
    hold(&mut t, p, stack("cactus", 3));
    click(&mut t, p, c);
    assert_eq!((m(&t, c).health, m(&t, c).in_love > 0, held(&t, p)), (22.0, true, ("cactus", 2)));
    assert!(sounds(&mut rx).contains(&"entity.camel.eat"));
    hold(&mut t, p, ItemStack::EMPTY);
    click(&mut t, p, c);
    click(&mut t, q, c);
    assert_eq!(m(&t, c).passengers, [p, q]);
    ticks(&mut t, 1);
    assert_eq!(m(&t, c).controller, Some(p));
    // Facing south: one sits half a block ahead, the other 0.7 behind, two blocks up.
    let (a, b, at) = (t.players[&p].snap.pos, t.players[&q].snap.pos, m(&t, c).pos);
    let near = |v: f64, w: f64| (v - w).abs() < 1.0e-6;
    assert!(near(a.z - at[2], 0.5) && near(b.z - at[2], (-0.7_f32) as f64), "{} {}", a.z - at[2], b.z - at[2]);
    assert!(near(a.y - at[1], 2.0 - 0.6) && near(b.y, a.y), "{}", a.y - at[1]);
    let (r, _rx3) = join(&mut t, [8.5, G, 10.5]);
    click(&mut t, r, c);
    assert!(t.vehicle_of(r).is_none(), "no room for a third");
    t.stop_riding(p);
    t.stop_riding(q);
    t.players.get_mut(&p).unwrap().env.sneaking = true;
    click(&mut t, p, c);
    assert!(matches!(t.players[&p].menu.kind, crate::game::menu::MenuKind::Mount { mount: ty::CAMEL, columns: 0 }));
}

/// Letting go of the jump key dashes: a leap ahead, then nearly three seconds before the
/// next. Sprinting is faster.
#[test]
fn a_camel_dashes_and_gallops() {
    let (mut t, p, mut rx) = desert("camel-dash");
    let c = camel_at(&mut t, "camel", SADDLE);
    still(&mut t, c);
    assert!(t.start_riding(p, c, true));
    let pl = t.players.get_mut(&p).unwrap();
    pl.server_steers = true;
    pl.snap.pos.yaw = 0.0;
    pl.ride_keys = key::JUMP;
    ticks(&mut t, 15);
    let at = m(&t, c).pos;
    t.players.get_mut(&p).unwrap().ride_keys = 0;
    sounds(&mut rx);
    ticks(&mut t, 1);
    assert!(sounds(&mut rx).contains(&"entity.camel.dash"));
    assert!(m(&t, c).data.bool(meta::CAMEL_DASH));
    // 22.2222 x its speed ahead, 1.4285 x its jump strength up.
    assert!((m(&t, c).pos[2] - at[2] - 22.2222 * 0.09).abs() < 0.001, "{}", m(&t, c).pos[2] - at[2]);
    assert!((m(&t, c).pos[1] - at[1] - (1.4285 * 0.42 - 0.0784)).abs() < 0.001, "{}", m(&t, c).pos[1] - at[1]);
    ticks(&mut t, 25);
    assert!(m(&t, c).on_ground && !m(&t, c).data.bool(meta::CAMEL_DASH));
    let far = m(&t, c).pos[2] - at[2];
    assert!((8.0..14.0).contains(&far), "{far}");
    // Not again yet.
    t.players.get_mut(&p).unwrap().ride_keys = key::JUMP;
    ticks(&mut t, 5);
    t.players.get_mut(&p).unwrap().ride_keys = 0;
    ticks(&mut t, 2);
    assert!(!m(&t, c).data.bool(meta::CAMEL_DASH));
    sounds(&mut rx);
    ticks(&mut t, 25);
    assert!(sounds(&mut rx).contains(&"entity.camel.dash_ready"));

    let pl = t.players.get_mut(&p).unwrap();
    pl.ride_stick = [0.0, 1.0];
    pl.snap.pos.yaw = 180.0;
    ticks(&mut t, 60);
    let pace = |t: &mut TestSim| {
        let z = m(t, c).pos[2];
        ticks(t, 5);
        (z - m(t, c).pos[2]) / 5.0
    };
    let walk = pace(&mut t);
    assert!((walk - 0.09 / 0.454).abs() < 0.002, "{walk}");
    t.players.get_mut(&p).unwrap().sprinting = true;
    ticks(&mut t, 20);
    let run = pace(&mut t);
    assert!((run - 0.19 / 0.454).abs() < 0.002, "{run}");
}

/// The brain: it walks after a cactus, runs when hurt, and sits down now and then.
#[test]
fn a_camel_has_a_mind_of_its_own() {
    let (mut t, p, _rx) = desert("camel-brain");
    let c = camel_at(&mut t, "camel", "Age:0");
    t.with_mob(c, |m, _| m.pos = [16.5, G, 8.5]);
    hold(&mut t, p, stack("cactus", 1));
    let away = |t: &Sim| {
        let (a, b) = (m(t, c).pos, t.players[&p].snap.pos);
        ((a[0] - b.x).powi(2) + (a[2] - b.z).powi(2)).sqrt()
    };
    let mut left = 2000;
    while away(&t) > 3.6 && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    assert!(left > 0, "it comes for the cactus: {}", away(&t));
    hold(&mut t, p, ItemStack::EMPTY);
    ticks(&mut t, 21);
    t.with_mob(c, |m, cx| {
        camel::sit_down(m, cx);
        crate::game::mob::combat::hurt(m, cx, crate::game::mob::Damage::of(DamageKind::PlayerAttack), 1.0)
    });
    // It runs from spot to spot, which may bring it back to where it began.
    let (mut way, mut left) = (0.0_f64, 200);
    while way < 1.0 && left > 0 {
        let from = m(&t, c).pos;
        ticks(&mut t, 1);
        let at = m(&t, c).pos;
        way += ((at[0] - from[0]).powi(2) + (at[2] - from[2]).powi(2)).sqrt();
        left -= 1;
    }
    assert!(way >= 1.0, "it runs: {way}");
    let mut left = 60_000;
    while !camel::sitting(m(&t, c)) && left > 0 {
        if left % 40 == 0 {
            t.with_mob(c, |m, _| m.pos = [10.5, G, 8.5]);
        }
        ticks(&mut t, 1);
        left -= 1;
    }
    assert!(left > 0, "it sits down in the end");
}

/// Two fed camels have a calf, which is small, is not ridden and grows by eating.
#[test]
fn camels_have_calves() {
    let (mut t, p, _rx) = desert("camel-calf");
    let a = camel_at(&mut t, "camel", "Age:0");
    let b = camel_at(&mut t, "camel", "Age:0");
    t.with_mob(b, |m, _| m.pos[2] += 3.0);
    hold(&mut t, p, stack("cactus", 5));
    click(&mut t, p, a);
    click(&mut t, p, b);
    hold(&mut t, p, ItemStack::EMPTY);
    let calf = |t: &Sim| t.mobs.list.values().find(|m| m.ty == ty::CAMEL && m.is_baby()).map(|m| m.id);
    let mut left = 600;
    while calf(&t).is_none() && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    let c = calf(&t).expect("a calf");
    assert_eq!(((m(&t, c).width() * 100.0).round(), (m(&t, c).height() * 100.0).round()), (95.0, 140.0));
    click(&mut t, p, c);
    assert!(t.vehicle_of(p).is_none(), "nobody rides a calf");
    hold(&mut t, p, stack("cactus", 1));
    let age = m(&t, c).baby_age;
    click(&mut t, p, c);
    assert_eq!((m(&t, c).baby_age, held(&t, p).1), (age + 200, 0));
}

/// A husk in ten comes riding: it steers the camel husk, a parched sits behind it. Nobody
/// else's mob steers it once a player clicked it, and it stays then.
#[test]
fn husks_come_on_camels() {
    let (mut t, p, _rx) = desert("camel-husk");
    let mut ride = None;
    for _ in 0..2000 {
        let id = t.spawn_mob(ty::HUSK, [20.5, G, 8.5], SpawnReason::Natural, None);
        if m(&t, id).vehicle.is_some_and(|v| m(&t, v).ty == ty::CAMEL_HUSK) {
            ride = Some(id);
            break;
        }
        t.mobs.list.clear();
    }
    let husk = ride.expect("one in ten");
    let c = m(&t, husk).vehicle.unwrap();
    assert_eq!(m(&t, husk).equipment[slot::MAINHAND].info().name, "iron_spear");
    let riders: Vec<u16> = m(&t, c).passengers.iter().map(|r| m(&t, *r).ty).collect();
    assert_eq!(riders, [ty::HUSK, ty::PARCHED]);
    assert!(m(&t, c).controlled_by_mob && m(&t, c).controller == Some(husk) && horse::mob_controlled(m(&t, c)));
    assert!(!crate::game::mob::leash::can_be_leashed(m(&t, c)));
    assert!(!m(&t, c).persistent);
    let at = m(&t, c).pos;
    let pos = &mut t.players.get_mut(&p).unwrap().snap.pos;
    (pos.x, pos.z) = (at[0] - 3.0, at[2]);
    hold(&mut t, p, stack("rabbit_foot", 2));
    click(&mut t, p, c);
    assert!(m(&t, c).persistent && m(&t, c).in_love == 0);
    assert_eq!(held(&t, p), ("rabbit_foot", 2), "healthy, it wants none");
    t.with_mob(c, |m, _| m.set_health(10.0));
    click(&mut t, p, c);
    assert_eq!((m(&t, c).health, held(&t, p).1), (12.0, 1));
    // The husk steers it at the player.
    t.s.difficulty = 2;
    t.players.get_mut(&p).unwrap().gamemode = 0;
    t.players.get_mut(&p).unwrap().snap.pos.x = at[0] - 10.0;
    let far = |t: &Sim| m(t, c).pos[0] - t.players[&p].snap.pos.x;
    // (The camel husk has walks of its own in mind as well: vanilla has it so.)
    let start = far(&t);
    let mut left = 5000;
    while far(&t) > start - 3.0 && left > 0 {
        if far(&t) > 14.0 {
            t.with_mob(c, |m, _| m.pos = at);
        }
        t.players.get_mut(&p).unwrap().health = 20.0;
        ticks(&mut t, 1);
        left -= 1;
    }
    assert!(left > 0, "from {start} to {}", far(&t));
}

/// What vanilla's attributes say.
#[test]
fn a_camel_is_strong_and_slow() {
    let c = Mob::new(ty::CAMEL, 1, [0.0; 3], SpawnReason::MobSummoned);
    let near = |a: u8, v: f64| assert!((c.attr(a) - v).abs() < 1.0e-6, "{a}: {}", c.attr(a));
    near(attr::MAX_HEALTH, 32.0);
    near(attr::MOVEMENT_SPEED, 0.09);
    near(attr::JUMP_STRENGTH, 0.42);
    near(attr::STEP_HEIGHT, 1.5);
}
