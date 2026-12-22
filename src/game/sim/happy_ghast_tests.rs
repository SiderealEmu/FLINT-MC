//! Happy ghasts and ghastlings (mob/kinds/happy_ghast.rs), and their riders.

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::horse_tests::{G, Rx, click, drops, held, hold, m, sounds, ticks, world};
use super::redstone_tests::{TestSim, stack};
use super::*;
use crate::game::mob::kinds::happy_ghast as ghast;
use crate::game::mob::slot;
use crate::game::mob::types_gen::{attr, meta};
use crate::game::mob::vehicle::boat::key;

const HARNESS: &str = "equipment:{body:{id:\"minecraft:white_harness\",count:1}}";

fn ghast_at(t: &mut Sim, at: [f64; 3], extra: &str) -> i32 {
    t.summon_nbt("happy_ghast", at, &nbt(&format!("{{{extra}}}"))).unwrap()
}

/// A Bedrock rider's stick, keys and look: the server moves the ghast.
fn steer(t: &mut TestSim, p: i32, keys: u8, stick: [f32; 2], look: [f32; 2]) {
    let pl = t.players.get_mut(&p).unwrap();
    (pl.ride_keys, pl.ride_stick, pl.server_steers) = (keys, stick, true);
    (pl.snap.pos.yaw, pl.snap.pos.pitch) = (look[0], look[1]);
}

/// Harnesses go on grown ones only, and come off with shears once nobody rides it.
#[test]
fn a_harness_makes_it_a_mount() {
    let (mut t, p, mut rx) = world("ghast-harness");
    let g = ghast_at(&mut t, [12.5, G, 8.5], "NoAI:1b");
    ticks(&mut t, 1);
    click(&mut t, p, g);
    assert!(t.vehicle_of(p).is_none(), "a bare one carries nobody");
    hold(&mut t, p, stack("white_harness", 1));
    click(&mut t, p, g);
    assert_eq!(m(&t, g).equipment[slot::BODY].info().name, "white_harness");
    assert!(sounds(&mut rx).contains(&"entity.happy_ghast.equip"));
    hold(&mut t, p, stack("shears", 1));
    t.players.get_mut(&p).unwrap().env.sneaking = true;
    click(&mut t, p, g);
    assert!(!m(&t, g).equipment[slot::BODY].is_empty(), "not while sneaking");
    t.players.get_mut(&p).unwrap().env.sneaking = false;
    click(&mut t, p, g);
    assert!(m(&t, g).equipment[slot::BODY].is_empty());
    assert_eq!(drops(&t), ["white_harness"]);
    assert!(sounds(&mut rx).contains(&"entity.happy_ghast.unequip"));

    let baby = ghast_at(&mut t, [8.5, G, 11.5], "NoAI:1b,Age:-24000");
    hold(&mut t, p, stack("white_harness", 1));
    click(&mut t, p, baby);
    assert!(m(&t, baby).equipment[slot::BODY].is_empty(), "too big for a ghastling");
    hold(&mut t, p, stack("snowball", 2));
    click(&mut t, p, baby);
    assert_eq!((m(&t, baby).baby_age, held(&t, p).1), (-21600, 1), "a snowball helps it grow by a tenth");
}

/// Four sit around it; the goggles go down with the first and up with the last.
#[test]
fn four_ride_a_happy_ghast() {
    let (mut t, p, mut rx) = world("ghast-four");
    let g = ghast_at(&mut t, [12.5, G, 8.5], &format!("NoAI:1b,{HARNESS}"));
    ticks(&mut t, 1);
    sounds(&mut rx);
    let mut riders = vec![p];
    let mut inboxes: Vec<Rx> = Vec::new();
    for i in 0..4 {
        let (q, r) = join(&mut t, [8.5, G, 5.5 + i as f64]);
        riders.push(q);
        inboxes.push(r);
    }
    for &r in &riders {
        click(&mut t, r, g);
    }
    assert_eq!(m(&t, g).passengers, riders[..4], "the fifth finds no room");
    let goggles = |s: Vec<&str>| s.iter().filter(|s| s.contains("goggles")).map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(goggles(sounds(&mut rx)), ["entity.happy_ghast.harness_goggles_down"]);
    let at = m(&t, g).pos;
    // Facing south: ahead, to the right, behind, to the left; 4 up less the players' own 0.6.
    let want = [[0.0, 1.7], [-1.7, 0.0], [0.0, -1.7], [1.7, 0.0]];
    for (r, w) in riders.iter().zip(want) {
        let s = t.players[r].snap.pos;
        let got = [s.x - at[0], s.y - at[1], s.z - at[2]];
        assert!((got[0] - w[0]).abs() < 1.0e-6 && (got[1] - 3.4).abs() < 1.0e-6 && (got[2] - w[1]).abs() < 1.0e-6, "{got:?}");
    }
    for &r in &riders[..4] {
        t.stop_riding(r);
        let s = t.players[&r].snap.pos;
        assert_eq!([s.x, s.y, s.z], [at[0], at[1] + 4.0, at[2]], "off on its back");
    }
    assert_eq!(goggles(sounds(&mut rx)), ["entity.happy_ghast.harness_goggles_up"]);
}

/// The rider's stick flies it where they look, the jump key lifts it, and it turns an eighth
/// of the way each tick (speeds measured on Mojang's Bedrock server and on vanilla).
#[test]
fn its_first_rider_flies_it() {
    let (mut t, p, _rx) = world("ghast-fly");
    let g = ghast_at(&mut t, [8.5, G + 2.0, 8.5], HARNESS);
    assert!(t.start_riding(p, g, true));
    steer(&mut t, p, 0, [0.0; 2], [0.0; 2]);
    ticks(&mut t, 80);
    assert_eq!(m(&t, g).controller, Some(p));
    let from = m(&t, g).pos;
    steer(&mut t, p, key::UP, [0.0, 1.0], [0.0; 2]);
    ticks(&mut t, 40);
    let d = m(&t, g).pos[2] - from[2];
    assert!((d - 5.4).abs() < 0.2 && (m(&t, g).pos[1] - from[1]).abs() < 0.01, "{d}");
    steer(&mut t, p, key::JUMP, [0.0; 2], [0.0; 2]);
    let from = m(&t, g).pos;
    ticks(&mut t, 40);
    let up = m(&t, g).pos[1] - from[1];
    assert!((up - 2.5).abs() < 0.3, "{up}");
    steer(&mut t, p, key::UP, [0.0, 1.0], [0.0, 45.0]);
    ticks(&mut t, 40);
    assert!(m(&t, g).vel[1] < -0.05, "looking down flies it down: {:?}", m(&t, g).vel);
    steer(&mut t, p, 0, [0.0; 2], [90.0, 0.0]);
    let yaw = m(&t, g).yaw;
    ticks(&mut t, 1);
    assert!((m(&t, g).yaw - yaw - (90.0 - yaw) / 8.0).abs() < 1.0e-3, "{}", m(&t, g).yaw);

    // Nobody steers one without its harness.
    t.with_mob(g, |m, _| m.set_item(slot::BODY, ItemStack::EMPTY));
    ticks(&mut t, 1);
    assert!(m(&t, g).controller.is_none());
}

/// It holds still, square to the grid and solid, while a player stands on it and half a
/// second longer.
#[test]
fn it_holds_still_for_whoever_stands_on_it() {
    let (mut t, p, _rx) = world("ghast-still");
    let g = ghast_at(&mut t, [8.5, G + 2.0, 8.5], &format!("Rotation:[30f,0f],{HARNESS}"));
    ticks(&mut t, 70);
    assert!(!ghast::holds_still(m(&t, g)) && !m(&t, g).solid);
    assert!(t.start_riding(p, g, true));
    ticks(&mut t, 5);
    t.stop_riding(p);
    ticks(&mut t, 2);
    let still = |t: &TestSim| m(t, g).data.get(meta::HAPPY_GHAST_STAYS_STILL).as_bool();
    assert!(still(&t) && m(&t, g).solid);
    ticks(&mut t, 10);
    let at = m(&t, g).pos;
    ticks(&mut t, 40);
    assert!(still(&t));
    assert_eq!(m(&t, g).pos, at);
    let off = m(&t, g).yaw.rem_euclid(90.0);
    assert!(off < 1.0e-3 || off > 90.0 - 1.0e-3, "{off}");
    // A mount on its back does not count as a ghast of its own: walk off the edge.
    let pl = t.players.get_mut(&p).unwrap();
    (pl.snap.pos.x, pl.snap.pos.y) = (18.5, G);
    ticks(&mut t, 9);
    assert!(still(&t));
    ticks(&mut t, 3);
    assert!(!still(&t) && !m(&t, g).solid);
}

/// A bare one keeps within 64 blocks of its home, one in a harness within 32; a ghastling
/// grows up into the larger home.
#[test]
fn it_stays_near_its_home() {
    let (mut t, _p, _rx) = world("ghast-home");
    let bare = ghast_at(&mut t, [12.5, G + 2.0, 8.5], "");
    let worn = ghast_at(&mut t, [4.5, G + 2.0, 8.5], HARNESS);
    let baby = ghast_at(&mut t, [8.5, G + 2.0, 14.5], "Age:-5");
    assert!((m(&t, baby).height() - 0.95).abs() < 0.01, "{}", m(&t, baby).height());
    ticks(&mut t, 80);
    let radius = |id: i32| crate::game::mob::save::save(m(&t, id)).int("home_radius");
    assert_eq!((radius(bare), radius(worn)), (Some(64), Some(32)));
    assert!(!m(&t, baby).is_baby());
    assert_eq!(radius(baby), Some(64));
    assert!((m(&t, baby).height() - 4.0).abs() < 1.0e-6);
}

/// It mends a health point a second in the clouds and one every 30 seconds elsewhere.
#[test]
fn clouds_mend_it() {
    let (mut t, p, _rx) = world("ghast-clouds");
    t.players.get_mut(&p).unwrap().snap.pos.y = 190.0;
    let high = ghast_at(&mut t, [12.5, 191.0, 8.5], "NoAI:1b,Health:5f");
    let low = ghast_at(&mut t, [4.5, 180.0, 8.5], "NoAI:1b,Health:5f");
    assert_eq!(m(&t, high).attr(attr::MAX_HEALTH), 20.0);
    ticks(&mut t, 200);
    assert!((13.0..=16.0).contains(&m(&t, high).health), "{}", m(&t, high).health);
    assert_eq!(m(&t, low).health, 5.0);
}
