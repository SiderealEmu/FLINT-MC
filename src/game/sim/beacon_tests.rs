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
    s.world.set_game_time(80);
    s.tick_beacon(B);
    drain(&mut rx);
    s.console_command(&format!("data merge block {} {} {} {{Levels:4,primary_effect:\"haste\",secondary_effect:\"minecraft:poison\"}}", B[0], B[1], B[2]), false);
    let b = beacon(&s);
    assert_eq!((b.levels, b.primary, b.secondary), (1, Some(effect::HASTE), None));
    let told = drain(&mut rx).iter().find_map(|e| match &**e {
        Event::BlockEntityData { ty: "beacon", data, .. } => Some((**data).clone()),
        _ => None,
    });
    let told = told.expect("everyone near is told");
    assert_eq!(told.whole("Levels"), Some(1));
    assert_eq!(told.str("primary_effect"), Some("minecraft:haste"));
    assert!(told.get("secondary_effect").is_none());
}
