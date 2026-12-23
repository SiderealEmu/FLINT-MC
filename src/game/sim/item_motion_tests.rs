//! Dropped items and orbs moving (sim/item_motion.rs) on the flat test world (grass top at
//! y = -61, so things rest at y = -60). The exact numbers come from vanilla 26.4.1
//! (tools/parity/entities/item_motion.txt compares whole runs).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::update::*;
use super::*;

fn put(s: &mut Sim, p: P, state: u16) {
    s.set_block_flags(p, state, fl::CLIENTS);
}

fn block(name: &str) -> u16 {
    registry().block(name).unwrap().default
}

fn drop_stick(s: &mut Sim, pos: [f64; 3], vel: [f64; 3], count: u8, pickup_delay: i16) -> i32 {
    s.spawn_entity(pos, vel, Body::Item { stack: stack("stick", count), pickup_delay })
}

fn orb(s: &mut Sim, pos: [f64; 3]) -> i32 {
    s.spawn_entity(pos, [0.0; 3], Body::Xp { value: 3, count: 1 })
}

/// Soul sand slows an item sliding over it: the speed factor 0.4 on the first move, then
/// the air's 0.98 (vanilla m4: 0.1568).
#[test]
fn soul_sand_slows_a_sliding_item() {
    let mut s = sim("imotion_soul");
    for x in 0..8 {
        put(&mut s, [x, -61, 0], block("soul_sand"));
    }
    let item = drop_stick(&mut s, [0.5, -60.0, 0.5], [0.4, 0.0, 0.0], 1, 32767);
    s.tick_entities();
    assert_eq!(s.entities[&item].vel[0], 0.15680000538825994);
}

/// A water current carries an item along: vanilla m1's first tick, 0.0276 a tick to the
/// east along a channel that flows east.
#[test]
fn a_water_current_carries_an_item() {
    let mut s = sim("imotion_current");
    put(&mut s, [0, -60, 0], block("water"));
    for x in 1..8 {
        put(&mut s, [x, -60, 0], st("water", &[("level", &x.to_string())]));
    }
    for x in -1..9 {
        put(&mut s, [x, -60, -1], block("stone"));
        put(&mut s, [x, -60, 1], block("stone"));
    }
    put(&mut s, [-1, -60, 0], block("stone"));
    let item = drop_stick(&mut s, [1.5, -60.0, 0.5], [0.0; 3], 1, 32767);
    s.tick_entities();
    let e = &s.entities[&item];
    assert_eq!(e.vel, [0.02758280039520264, 4.900000328104948E-4, 0.0]);
    assert!((e.pos[0] - 1.51386).abs() < 1e-9 && e.pos[1] == -59.99949999997625, "{:?}", e.pos);
}

/// Bubble columns: soul sand pushes up, magma pulls down (vanilla m2 and m3).
#[test]
fn bubble_columns_lift_and_drag_items() {
    let mut s = sim("imotion_bubbles");
    for (x, below, drag) in [(0, "soul_sand", "false"), (4, "magma_block", "true")] {
        put(&mut s, [x, -61, 0], block(below));
        for y in -60..=-56 {
            put(&mut s, [x, y, 0], st("bubble_column", &[("drag", drag)]));
        }
    }
    let up = drop_stick(&mut s, [0.5, -60.0, 0.5], [0.0; 3], 1, 32767);
    let down = drop_stick(&mut s, [4.5, -57.0, 0.5], [0.0; 3], 1, 32767);
    s.tick_entities();
    assert_eq!(s.entities[&up].vel[1], 0.05929000117721967);
    assert_eq!(s.entities[&down].vel[1], -0.028910000539394094);
}

/// An item falling onto a slime block bounces back up; on plain ground it does not.
#[test]
fn slime_blocks_bounce_items() {
    let mut s = sim("imotion_slime");
    put(&mut s, [0, -61, 0], block("slime_block"));
    let bouncy = drop_stick(&mut s, [0.5, -55.0, 0.5], [0.0; 3], 1, 32767);
    let flat = drop_stick(&mut s, [4.5, -55.0, 0.5], [0.0; 3], 1, 32767);
    let (mut up, mut flat_up) = (false, false);
    for _ in 0..40 {
        s.tick_entities();
        up |= s.entities[&bouncy].vel[1] > 0.1;
        flat_up |= s.entities[&flat].vel[1] > 0.1;
    }
    assert!(up, "bounced off the slime block");
    assert!(!flat_up, "grass does not bounce");
}

/// A cobweb holds a falling item: it moves a twentieth of the way down and loses its speed.
#[test]
fn a_cobweb_holds_an_item() {
    let mut s = sim("imotion_cobweb");
    put(&mut s, [0, -60, 0], block("cobweb"));
    put(&mut s, [0, -59, 0], block("cobweb"));
    let item = drop_stick(&mut s, [0.5, -58.5, 0.5], [0.0, -0.2, 0.0], 1, 32767);
    s.tick_entities();
    s.tick_entities();
    let e = &s.entities[&item];
    assert!(e.pos[1] > -58.8, "hardly sank: {}", e.pos[1]);
    assert!(e.vel[1].abs() < 0.05, "stopped: {}", e.vel[1]);
}

/// Two stacks lying still join on the item's 40th tick, the smaller into the bigger; a
/// stack that can never be picked up (pickup delay 32767) never merges.
#[test]
fn resting_stacks_merge_on_the_fortieth_tick() {
    let mut s = sim("imotion_merge");
    let small = drop_stick(&mut s, [0.3, -60.0, 0.5], [0.0; 3], 1, 10);
    let big = drop_stick(&mut s, [0.9, -60.0, 0.5], [0.0; 3], 2, 10);
    let kept = drop_stick(&mut s, [4.3, -60.0, 0.5], [0.0; 3], 1, 32767);
    let kept2 = drop_stick(&mut s, [4.9, -60.0, 0.5], [0.0; 3], 2, 32767);
    for _ in 0..39 {
        s.tick_entities();
    }
    assert!(s.entities.contains_key(&small) && s.entities.contains_key(&big), "not yet");
    s.tick_entities();
    assert!(!s.entities.contains_key(&small), "the smaller stack went into the bigger");
    match &s.entities[&big].body {
        Body::Item { stack, .. } => assert_eq!(stack.count, 3),
        _ => unreachable!(),
    }
    assert!(s.entities.contains_key(&kept) && s.entities.contains_key(&kept2));
}

/// Orbs only fold together when their ids are a multiple of 40 apart, on ticks 1, 21...
#[test]
fn orbs_merge_only_forty_ids_apart() {
    let mut s = sim("imotion_orbs");
    let a = orb(&mut s, [0.5, -60.0, 0.5]);
    let b = orb(&mut s, [0.5, -60.0, 0.5]);
    while s.next_id < a + 40 {
        s.alloc_id();
    }
    let c = orb(&mut s, [0.5, -60.0, 0.5]);
    assert_eq!(c - a, 40);
    let (_, mut heard) = join(&mut s, [4.5, -60.0, 4.5]);
    while heard.try_recv().is_ok() {}
    s.tick_entities();
    while let Ok(e) = heard.try_recv() {
        assert!(!matches!(&*e, Event::EntityChanged { .. }), "nobody is told of a count that no client shows");
    }
    assert!(!s.entities.contains_key(&c), "40 ids apart: merged into the first");
    assert!(s.entities.contains_key(&b), "1 id apart: left alone");
    match s.entities[&a].body {
        Body::Xp { count, .. } => assert_eq!(count, 2),
        _ => unreachable!(),
    }
}

/// An item falling down the side of a honey block slides at vanilla's honey speed from
/// its fifth tick (vanilla m15).
#[test]
fn honey_slows_an_item_sliding_down_its_side() {
    let mut s = sim("imotion_honey");
    for y in -60..=-57 {
        put(&mut s, [0, y, 0], block("honey_block"));
    }
    let item = drop_stick(&mut s, [1.07, -57.0, 0.5], [0.0; 3], 1, 32767);
    let mut fall = Vec::new();
    for _ in 0..6 {
        s.tick_entities();
        fall.push(s.entities[&item].vel[1]);
    }
    assert_eq!(fall, [-0.03920000076293945, -0.0776160022583008, -0.115263684456482, -0.15215841372877212, -0.12485200485992436, -0.12485200485992436]);
}

/// Boats are solid to items and orbs (vanilla getEntityCollisions: canBeCollidedWith): an
/// item dropped on a boat rests on its top, 0.5625 above the ground. An orb lands there too
/// and bounces as vanilla m23 does, then, resting against the boat, counts as stuck in it
/// and hops out at a random speed (as on vanilla), so only its lowest point is checked.
#[test]
fn items_and_orbs_land_on_a_boat() {
    let mut s = sim("imotion_boat");
    // A player far enough away that the orb does not follow (8 blocks) keeps the boats loaded.
    let _watcher = super::environment_tests::join(&mut s, [4.5, -60.0, 20.5]);
    let boat = s.summon("oak_boat", [0.5, -60.0, 0.5]).unwrap();
    let under = s.summon("oak_boat", [8.5, -60.0, 0.5]).unwrap();
    s.tick_mobs();
    let item = drop_stick(&mut s, [0.5, -57.0, 0.5], [0.0; 3], 1, 32767);
    let xp = orb(&mut s, [8.5, -57.0, 0.5]);
    let mut lowest = f64::MAX;
    for tick in 1..=40 {
        s.tick_mobs();
        s.tick_entities();
        let y = s.entities[&xp].pos[1];
        lowest = lowest.min(y);
        if tick == 14 {
            // Vanilla m23's first bounce (ticks 43 and 44 there).
            assert_eq!(s.entities[&xp].vel[1], 0.13581485287159256);
        }
    }
    assert_eq!(s.mobs.list[&boat].pos[1], -60.0);
    assert_eq!(s.entities[&item].pos[1], -59.4375);
    assert!(s.entities[&item].on_ground);
    assert_eq!(s.mobs.list[&under].pos[1], -60.0);
    assert_eq!(lowest, -59.4375);
}
