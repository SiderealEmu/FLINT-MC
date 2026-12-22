//! What a block makes of a neighbour that changes, held to vanilla by
//! tools/parity/block_fuzz.py (random piles of blocks), and what sculk hears of blocks at work.

use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;

const P0: P = [0, -58, 0];

fn at(d: [i32; 3]) -> P {
    [P0[0] + d[0], P0[1] + d[1], P0[2] + d[2]]
}

fn name(s: &Sim, d: [i32; 3]) -> &'static str {
    registry().block_of(s.bs(at(d))).name
}

/// Puts blocks down as they are, whatever their neighbours say.
fn strict(s: &mut Sim, blocks: &[([i32; 3], &str)]) {
    for (d, spec) in blocks {
        let state = super::redstone_tests::parse_state(spec).0;
        s.set_block_flags(at(*d), state, fl::CLIENTS | fl::KNOWN_SHAPE | fl::SKIP_ON_PLACE);
    }
}

/// `place::shape_from` for a neighbour that has just become `spec`.
fn told(s: &mut Sim, dir: u8, spec: &str) -> &'static str {
    let p = rel(P0, dir);
    let nb = super::redstone_tests::parse_state(spec).0;
    s.set_block_flags(p, nb, fl::ALL);
    registry().block_of(s.bs(P0)).name
}

/// A block put down in an odd state keeps it until the side that decides it changes.
#[test]
fn only_the_side_that_decides_matters() {
    let mut s = sim("shape-side");
    // A pane that claims to join to the west and the north keeps that when something comes above.
    strict(&mut s, &[([0, 0, 0], "glass_pane[west=true,north=true]")]);
    told(&mut s, UP, "stone");
    assert_eq!((s.prop(P0, "west"), s.prop(P0, "north")), ("true", "true"));
    told(&mut s, EAST, "stone");
    assert_eq!((s.prop(P0, "west"), s.prop(P0, "north"), s.prop(P0, "east")), ("true", "true", "true"));
    s.set_block_flags(rel(P0, WEST), st("dirt", &[]), fl::ALL);
    s.set_block_flags(rel(P0, WEST), ids::AIR, fl::ALL);
    assert_eq!((s.prop(P0, "west"), s.prop(P0, "north")), ("false", "true"));

    // A ladder in the air stays until its own wall is asked, a flower goes with any neighbour.
    strict(&mut s, &[([0, 0, 0], "ladder[facing=north]")]);
    assert_eq!(told(&mut s, EAST, "dirt"), "ladder");
    assert_eq!(told(&mut s, UP, "dirt"), "ladder");
    assert_eq!(told(&mut s, SOUTH, "glass_pane"), "air");
    strict(&mut s, &[([0, 0, 0], "poppy")]);
    assert_eq!(told(&mut s, WEST, "dirt"), "air");
    // A candle needs a middle to stand on, but only when it is put down.
    strict(&mut s, &[([0, 0, 0], "candle")]);
    assert_eq!(told(&mut s, DOWN, "glass_pane"), "candle");
    s.set_block_flags(rel(P0, DOWN), ids::AIR, fl::ALL);
    assert_eq!(name(&s, [0, 0, 0]), "candle");
    let [x, y, z] = P0;
    assert!(!place::can_survive(&s.world, x, y, z, st("candle", &[])));
}

/// The upper half of a pitcher crop looks for its lower half whatever changes, and a door that
/// finds the other half of another kind of door becomes one of that kind.
#[test]
fn halves_look_for_each_other() {
    let mut s = sim("shape-halves");
    strict(&mut s, &[([0, 0, 0], "pitcher_crop[age=4,half=upper]")]);
    assert_eq!(told(&mut s, EAST, "barrel"), "air");
    strict(&mut s, &[([0, -1, 0], "stone"), ([0, 0, 0], "oak_door[half=lower]")]);
    assert_eq!(told(&mut s, UP, "iron_door[half=upper,facing=east]"), "iron_door");
    assert_eq!((s.prop(P0, "half"), s.prop(P0, "facing")), ("lower", "east"));
    assert_eq!(told(&mut s, UP, "iron_door[half=lower]"), "air");
}

/// A piston whose arm comes back still holds what leans on its back and lies on its top; what it
/// no longer holds once it moves falls.
#[test]
fn things_lean_on_a_piston_that_pulls_back() {
    let mut s = sim("shape-piston");
    // Facing down: its top is whole at all times.
    strict(&mut s, &[([0, 0, 0], "piston[extended=true,facing=down]"), ([0, -1, 0], "piston_head[facing=down]")]);
    s.command_setblock(at([0, 1, 0]), "redstone_wire");
    s.command_setblock(at([1, 1, 0]), "stone");
    s.neighbor_changed(P0, kind::block(st("stone", &[])));
    s.run(1);
    assert_eq!(name(&s, [0, 0, 0]), "moving_piston");
    s.command_setblock(at([0, 2, 0]), "stone");
    s.command_setblock(at([0, 1, 1]), "stone");
    s.set_block_flags(at([0, 1, 1]), ids::AIR, fl::ALL);
    s.neighbor_changed(at([0, 1, 0]), 0);
    assert_eq!(name(&s, [0, 1, 0]), "redstone_wire");
    s.run(4);
    assert_eq!((name(&s, [0, 0, 0]), name(&s, [0, 1, 0])), ("piston", "redstone_wire"));
}

/// A bell between two walls looks at their far sides, as vanilla's does.
#[test]
fn a_bell_between_two_walls() {
    let mut s = sim("shape-bell");
    let bell = "bell[attachment=double_wall,facing=north]";
    // The open side of the stairs is towards the bell, their back away from it.
    strict(&mut s, &[([0, 0, 0], bell)]);
    told(&mut s, SOUTH, "oak_stairs[facing=south]");
    assert_eq!(s.prop(P0, "attachment"), "double_wall");
    strict(&mut s, &[([0, 0, 0], bell)]);
    told(&mut s, SOUTH, "oak_stairs[facing=north]");
    assert_eq!((s.prop(P0, "attachment"), s.prop(P0, "facing")), ("single_wall", "north"));
}

/// Water taken out of a block that hung on only as long as nobody touched it, and out of a
/// barrier, which only a player in creative mode can do.
#[test]
fn water_leaves_a_block() {
    let mut s = sim("shape-water");
    strict(&mut s, &[([0, 0, 0], "ladder[facing=north,waterlogged=true]")]);
    let state = s.bs(P0);
    assert!(s.pickup_block(P0, state, false).is_some());
    assert_eq!(name(&s, [0, 0, 0]), "air");
    strict(&mut s, &[([0, 0, 0], "barrier[waterlogged=true]")]);
    let state = s.bs(P0);
    assert!(s.pickup_block(P0, state, false).is_none());
    assert_eq!(s.prop(P0, "waterlogged"), "true");
    assert!(s.pickup_block(P0, state, true).is_some());
    assert_eq!(s.prop(P0, "waterlogged"), "false");
    // A sponge leaves it alone as well.
    strict(&mut s, &[([0, 0, 0], "barrier[waterlogged=true]")]);
    s.set_block_flags(at([1, 0, 0]), st("sponge", &[]), fl::ALL);
    assert_eq!((s.prop(P0, "waterlogged"), name(&s, [1, 0, 0])), ("true", "sponge"));
}

/// Rails, repeaters and wire lie on a hopper's rim; lanterns and torches want its middle.
#[test]
fn a_hoppers_rim_holds() {
    let mut s = sim("shape-hopper");
    strict(&mut s, &[([0, -1, 0], "hopper")]);
    let [x, y, z] = P0;
    for (what, ok) in [("rail", true), ("repeater", true), ("comparator", true), ("redstone_wire", true), ("oak_pressure_plate", true), ("lantern", false), ("torch", false)] {
        assert_eq!(place::can_survive(&s.world, x, y, z, st(what, &[])), ok, "{what}");
    }
}

/// The game events that `what` brings about, in order.
fn heard(s: &mut TestSim, what: impl FnOnce(&mut TestSim)) -> Vec<&'static str> {
    s.eng.listeners.told = Some(Vec::new());
    what(s);
    s.eng.listeners.told.take().unwrap()
}

#[test]
fn blocks_at_work_are_heard() {
    let mut s = sim("shape-heard");
    let stone = kind::block(st("stone", &[]));
    // Pistons.
    s.command_setblock(P0, "piston[facing=up]");
    let out = heard(&mut s, |s| {
        s.command_setblock(at([1, 0, 0]), "redstone_block");
        s.neighbor_changed(P0, stone);
        s.run(1);
    });
    assert_eq!(out, ["block_activate"]);
    let back = heard(&mut s, |s| {
        s.set_block_flags(at([1, 0, 0]), ids::AIR, fl::ALL);
        s.run(4);
    });
    assert_eq!(back, ["block_deactivate"]);
    // An empty dispenser clicks.
    s.command_setblock(at([5, 0, 0]), "dispenser[facing=up]");
    let state = s.bs(at([5, 0, 0]));
    assert_eq!(heard(&mut s, |s| s.dispense_from(Kind::Dispenser, state, at([5, 0, 0]))), ["block_activate"]);
    // Two hooks and the string between them: both click.
    for (x, facing) in [(-1, "east"), (3, "west")] {
        s.command_setblock(at([x - if x < 0 { 1 } else { -1 }, 0, 5]), "stone");
        s.command_setblock(at([x, 0, 5]), &format!("tripwire_hook[facing={facing}]"));
    }
    for x in 0..=2 {
        s.command_setblock(at([x, 0, 5]), "tripwire");
    }
    s.run(1);
    assert_eq!(s.prop(at([3, 0, 5]), "attached"), "true");
    let cut = heard(&mut s, |s| {
        s.set_block_flags(at([1, 0, 5]), ids::AIR, fl::ALL);
    });
    assert!(cut.len() == 2 && cut.iter().all(|e| *e == "block_activate" || *e == "block_detach"), "{cut:?}");
    // A dripleaf that tilts.
    strict(&mut s, &[([0, 0, -5], "big_dripleaf")]);
    let state = s.bs(at([0, 0, -5]));
    assert!(heard(&mut s, |s| s.dripleaf_tilt(state, at([0, 0, -5]), "unstable", false)).is_empty());
    let state = s.bs(at([0, 0, -5]));
    assert_eq!(heard(&mut s, |s| s.dripleaf_tilt(state, at([0, 0, -5]), "partial", true)), ["block_change"]);
}
