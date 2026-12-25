//! What vanilla's connection minds about vehicles their riders' clients move (mob/steer.rs,
//! commands/props.rs): hovering, falling, and being thrown off under water.

use super::decor_tests::nbt;
use super::horse_tests::{G, Rx, m, world};
use super::redstone_tests::{TestSim, st};
use super::*;

const SADDLED: &str = "{Tame:1b,equipment:{saddle:{id:\"minecraft:saddle\",count:1}}}";

/// The player of a quiet world on a mount at `y`, steering it since the last tick.
fn mounted(name: &str, kind: &str, data: &str, y: f64) -> (TestSim, i32, Rx, i32) {
    let (mut t, p, rx) = world(name);
    let v = t.summon_nbt(kind, [10.5, y, 8.5], &nbt(data)).unwrap();
    assert!(t.start_riding(p, v, true));
    t.count_floating(p);
    (t, p, rx, v)
}

/// A tick in which the client says where its mount is.
fn rides_to(t: &mut TestSim, p: i32, y: f64) {
    t.move_vehicle(p, [10.5, y, 8.5], 0.0, 0.0, Some(false));
    let now = t.world.game_time() + 1;
    t.world.set_game_time(now);
    t.tick_mobs();
    t.count_floating(p);
}

fn thrown_out(rx: &mut Rx) -> bool {
    let mut out = false;
    while let Ok(e) = rx.try_recv() {
        out |= matches!(&*e, Event::Kick(why) if why.to_plain().contains("lying"));
    }
    out
}

/// `clientVehicleIsFloating`: 80 ticks are fine, more are not; twice that for a boat, whose
/// gravity is half.
#[test]
fn who_hovers_on_a_mount_is_thrown_out() {
    for (kind, data, most) in [("horse", SADDLED, 80), ("oak_boat", "{}", 160)] {
        let (mut t, p, mut rx, _) = mounted(&format!("hover-{kind}"), kind, data, G + 6.0);
        for n in 1..=most {
            rides_to(&mut t, p, G + 6.0);
            assert!(!thrown_out(&mut rx), "{kind} after {n}");
        }
        rides_to(&mut t, p, G + 6.0);
        assert!(thrown_out(&mut rx), "{kind}");
    }
    // Going down, or with a block beside it, it may stay; and a tick of either starts it anew.
    let (mut t, p, mut rx, _) = mounted("hover-sinks", "horse", SADDLED, G + 60.0);
    for n in 0..200 {
        rides_to(&mut t, p, G + 60.0 - 0.04 * n as f64);
    }
    let y = G + 60.0 - 0.04 * 199.0;
    for n in 0..200 {
        if n == 79 {
            t.set_block(11, y as i32, 8, st("stone", &[]), false);
        }
        rides_to(&mut t, p, y);
    }
    assert!(!thrown_out(&mut rx));
}

/// The client moves the horse, the server counts how far it fell: both are hurt.
#[test]
fn a_mount_its_client_lets_fall_hurts_itself_and_its_rider() {
    let (mut t, p, _rx, h) = mounted("client-fall", "horse", SADDLED, G + 14.0);
    let full = (m(&t, h).health, t.players[&p].health);
    let (mut y, mut v) = (14.0, 0.0);
    loop {
        v = (v - 0.08) * 0.98;
        y = f64::max(y + v, 0.0);
        t.move_vehicle(p, [10.5, G + y, 8.5], 0.0, 0.0, Some(y == 0.0));
        if y == 0.0 {
            break; // Before the horse's own tick, in which it may heal by one (1 in 900).
        }
        let now = t.world.game_time() + 1;
        t.world.set_game_time(now);
        t.tick_mobs();
        t.count_floating(p);
    }
    let lost = (full.0 - m(&t, h).health, full.1 - t.players[&p].health);
    // (14 - 6) / 2 for the horse, 14 - 3 for the rider.
    assert_eq!(lost, (4.0, 11.0));
}

/// `dismountsUnderwater`: horses throw off who has the head under water, player or mob; a
/// nautilus is made for it.
#[test]
fn most_mounts_leave_their_riders_under_water() {
    let (mut t, p, _rx) = world("mount-dives");
    for x in 6..=14 {
        for z in 5..=12 {
            for y in -60..-54 {
                t.set_block(x, y, z, st("water", &[("level", "0")]), false);
            }
        }
    }
    let nautilus = t.summon_nbt("nautilus", [10.5, G + 1.0, 8.5], &nbt("{NoAI:1b}")).unwrap();
    assert!(t.start_riding(p, nautilus, true));
    t.player_environment(p);
    assert_eq!(t.players[&p].vehicle, Some(nautilus));
    let horse = t.summon_nbt("horse", [10.5, G, 8.5], &nbt(SADDLED)).unwrap();
    assert!(t.start_riding(p, horse, true));
    t.player_environment(p);
    assert_eq!(t.players[&p].vehicle, None);

    let zombie = t.summon("zombie", [10.5, G, 8.5]).unwrap();
    for (mount, stays) in [(nautilus, true), (horse, false)] {
        assert!(t.start_riding(zombie, mount, true));
        super::horse_tests::ticks(&mut t, 2);
        assert_eq!(m(&t, zombie).vehicle.is_some(), stays);
    }
}

/// A Bedrock client's connection passes on only where it moves, not that it stays: who came to
/// rest on something since then does not hover.
#[test]
fn a_bedrock_player_who_got_ground_under_the_feet_stays() {
    for ground in [false, true] {
        let (mut t, p, mut rx) = world(&format!("hover-bedrock-{ground}"));
        let pl = t.players.get_mut(&p).unwrap();
        pl.snap.edition = Edition::Bedrock;
        pl.snap.pos.y = G + 6.0;
        t.note_floating(p, 0.0, false);
        if ground {
            t.set_block(8, G as i32 + 5, 8, st("stone", &[]), false);
        }
        for _ in 0..81 {
            t.count_floating(p);
        }
        assert_eq!(thrown_out(&mut rx), !ground);
    }
}

/// Data packs hold players in the air by teleporting them there in every tick, and vanilla
/// begins to count anew each time.
#[test]
fn who_is_teleported_again_and_again_may_hang_in_the_air() {
    for held in [true, false] {
        let (mut t, p, mut rx) = world(&format!("held-in-the-air-{held}"));
        let (up, d) = ([8.5, 2000.0, 8.5], t.dim());
        t.teleport_to(p, &super::travel::Trip::to(d, up, None));
        for _ in 0..200 {
            if held {
                t.teleport_to(p, &super::travel::Trip::to(d, up, None));
            }
            t.note_floating(p, 0.0, false);
            t.count_floating(p);
        }
        assert_eq!(thrown_out(&mut rx), !held);
    }
}

/// It stands on the back of a happy ghast, though the place it can name is a hair inside.
#[test]
fn a_bedrock_player_stands_on_a_happy_ghast() {
    let (mut t, p, _rx) = world("ghast-bedrock");
    let g = t.summon_nbt("happy_ghast", [8.5, G + 10.3, 8.5], &nbt("{still_timeout:10}")).unwrap();
    for _ in 0..30 {
        let top = m(&t, g).bb().max[1];
        let pl = t.players.get_mut(&p).unwrap();
        pl.snap.edition = Edition::Bedrock;
        pl.snap.pos.y = top - 3.0e-6;
        super::horse_tests::ticks(&mut t, 1);
        t.whole_player_tick(p);
    }
    let on = &t.players[&p].melee;
    assert!(m(&t, g).solid && on.stopped_below, "{} {}", m(&t, g).solid, on.stopped_below);
    assert_eq!(on.slid[1], 0.0);
}
