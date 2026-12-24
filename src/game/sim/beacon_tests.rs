//! Beacons: whose clock they go by, and what a command that edits one leaves alone.

use super::environment_tests::join;
use super::interact_tests::*;
use super::redstone_tests::{sim, TestSim};
use super::update::P;
use super::*;
use crate::game::machine::{Beacon, Machine};

/// The beacon, one block above the flat ground's lowest layer of base.
const B: P = [8, -59, 8];

/// A beacon on one whole layer of iron, giving `power`, and someone beside it.
fn build(name: &str, power: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [B[0] as f64 + 3.5, -60.0, B[2] as f64 + 0.5]);
    for x in -1..=1 {
        for z in -1..=1 {
            s.command_setblock([B[0] + x, B[1] - 1, B[2] + z], "iron_block");
        }
    }
    s.console_command(&format!("setblock {} {} {} beacon{{primary_effect:\"{power}\"}}", B[0], B[1], B[2]), false);
    s.load_container(B);
    (s, id, rx)
}

fn beacon(s: &Sim) -> Beacon {
    match &s.containers[&B].machine {
        Some(Machine::Beacon(b)) => b.clone(),
        _ => panic!("no beacon"),
    }
}

/// `Level.getGameTime() % 80`, so a world that slept while the server ran goes on where it was.
#[test]
fn a_beacon_goes_by_the_time_of_the_world() {
    let (mut s, id, _rx) = build("beacon_clock", "minecraft:speed");
    s.world.set_game_time(159);
    s.tick_beacon(B); // (The beam goes up.)
    s.world.set_game_time(160);
    s.tick = 33;
    s.tick_beacon(B);
    assert_eq!(beacon(&s).levels, 1);
    let speed = s.players[&id].effect(effect::SPEED).expect("the power comes with the first count");
    assert_eq!((speed.duration, speed.amplifier, speed.ambient), (220, 0, true));
    s.players.get_mut(&id).unwrap().effects.clear();
    s.world.set_game_time(161);
    s.tick = 80;
    s.tick_beacon(B);
    assert!(s.players[&id].effect(effect::SPEED).is_none(), "not a moment of the world's clock");
}

/// The levels are counted, never read: `/data` leaves them, and drops powers no beacon has.
#[test]
fn editing_a_beacon_keeps_its_levels() {
    let (mut s, _id, mut rx) = build("beacon_edit", "minecraft:speed");
    s.world.set_game_time(79);
    s.tick_beacon(B);
    s.world.set_game_time(80);
    s.tick_beacon(B);
    drain(&mut rx);
    s.console_command(&format!("data merge block {} {} {} {{Levels:4,primary_effect:\"haste\",secondary_effect:\"minecraft:poison\"}}", B[0], B[1], B[2]), false);
    let b = beacon(&s);
    assert_eq!((b.levels, b.primary, b.secondary), (1, Some(effect::HASTE), None));
    s.send_block_changes();
    let told = drain(&mut rx).iter().find_map(|e| match &**e {
        Event::BlockEntityData { ty: "beacon", data, .. } => Some((**data).clone()),
        _ => None,
    });
    let told = told.expect("everyone near is told");
    assert_eq!(told.whole("Levels"), Some(1));
    assert_eq!(told.str("primary_effect"), Some("minecraft:haste"));
    assert!(told.get("secondary_effect").is_none());
}

/// The beam is followed ten blocks a tick. Under glass 35 blocks up that takes four ticks,
/// so whether the beacon is heard going on depends on where it was when the levels came.
#[test]
fn a_long_beam_takes_its_time() {
    for (from, first, heard) in [(77, 160, true), (76, 80, false), (78, 160, false)] {
        let (mut s, _id, mut rx) = build(&format!("beacon_beam_{from}"), "minecraft:speed");
        s.command_setblock([B[0], B[1] + 35, B[2]], "glass");
        drain(&mut rx);
        let mut came = None;
        for t in from..=170 {
            s.world.set_game_time(t);
            s.tick_beacon(B);
            if came.is_none() && beacon(&s).levels > 0 {
                came = Some(t);
            }
        }
        assert_eq!(came, Some(first), "from {from}");
        let on = drain(&mut rx).iter().any(|e| matches!(&**e, Event::Sound { java: "block.beacon.activate", .. }));
        assert_eq!(on, heard, "from {from}");
    }
}

/// Stone over the beacon: the beam is gone once it was followed again, the levels stay.
#[test]
fn a_blocked_beam_gives_nothing() {
    let (mut s, id, _rx) = build("beacon_blocked", "minecraft:speed");
    for t in 79..=80 {
        s.world.set_game_time(t);
        s.tick_beacon(B);
    }
    assert!(s.players.get_mut(&id).unwrap().effects.drain(..).count() > 0);
    s.command_setblock([B[0], B[1] + 5, B[2]], "stone");
    for t in 159..=160 {
        s.world.set_game_time(t);
        s.tick_beacon(B);
    }
    assert!(s.players[&id].effects.is_empty());
    assert_eq!((beacon(&s).levels, beacon(&s).beam), (1, false));
}
