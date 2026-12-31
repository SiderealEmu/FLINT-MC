//! What a block makes of a neighbour that changes, held to vanilla by
//! tools/parity/block_fuzz.py (random piles of blocks), and what sculk hears of blocks at work.

use super::redstone_tests::{TestSim, sim, st, stack};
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
    for above in ["redstone_wire", "snow"] {
        strict(&mut s, &[([0, 0, 0], "piston[extended=true,facing=down]"), ([0, -1, 0], "piston_head[facing=down]")]);
        s.command_setblock(at([0, 1, 0]), above);
        s.command_setblock(at([1, 1, 0]), "stone");
        s.neighbor_changed(P0, kind::block(st("stone", &[])));
        s.run(1);
        assert_eq!(name(&s, [0, 0, 0]), "moving_piston");
        s.command_setblock(at([0, 2, 0]), "stone");
        s.command_setblock(at([0, 1, 1]), "stone");
        s.set_block_flags(at([0, 1, 1]), ids::AIR, fl::ALL);
        s.neighbor_changed(at([0, 1, 0]), 0);
        assert_eq!(name(&s, [0, 1, 0]), above);
        assert!(s.snow_survives(at([0, 1, 0])), "snow falls onto it too");
        s.run(4);
        assert_eq!((name(&s, [0, 0, 0]), name(&s, [0, 1, 0])), ("piston", above));
    }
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

/// Something caught inside a block is stopped at the cells vanilla cut its shape into, not only
/// at its outside: an anvil that comes down around a boat holds it by its neck.
#[test]
fn caught_inside_a_block() {
    use crate::game::collide::Who;
    use crate::game::mob::{motion, view};
    use crate::game::physics::Aabb;
    let mut s = sim("shape-caught");
    let mut falls = |spec: &str, above: f64, by: f64| {
        strict(&mut s, &[([0, 0, 0], spec)]);
        let (x, y, z) = (P0[0] as f64, P0[1] as f64 + above, P0[2] as f64);
        let bb = Aabb { min: [x - 0.7, y, z + 0.2], max: [x + 0.7, y + 0.5, z + 1.6] };
        let mv = [0.0, -by, 0.0];
        let mut boxes = Vec::new();
        let v = view::Region::new(&s.world);
        view::boxes_in_way(&v, &Who::thing(y), &bb, &motion::expand_towards(&bb, mv), &mut boxes);
        ((above + motion::collide_with(mv, &bb, &boxes)[1]) * 10000.0).round() / 10000.0
    };
    // As vanilla 26.4.1 does it with a boat.
    assert_eq!(falls("chipped_anvil[facing=north]", 0.88, 0.28), 0.75);
    assert_eq!(falls("composter", 0.9, 0.28), 0.875);
    // A whole block is one cell, and from above nothing changes.
    assert_eq!(falls("stone", 0.88, 0.28), 0.6);
    assert_eq!(falls("chipped_anvil[facing=north]", 1.1, 0.28), 1.0);
}

/// Falling water is dragged down along a wall, but not along any kind of ice that melts.
#[test]
fn falling_water_beside_ice() {
    use crate::game::mob::{fluid, motion, view};
    let mut s = sim("flow-ice");
    let mut drags = |spec: &str| {
        strict(&mut s, &[([0, 0, 0], "water[level=8]"), ([1, 0, 0], spec)]);
        let v = view::Region::new(&s.world);
        motion::flow(&v, fluid::of(s.bs(P0)), P0[0], P0[1], P0[2])[1] < -0.9
    };
    // (It is the far side of the neighbour that counts.)
    assert!(drags("oak_stairs[facing=east]") && !drags("oak_stairs[facing=west]") && drags("soul_sand"));
    assert!(drags("stone") && drags("blue_ice") && drags("packed_ice"));
    assert!(!drags("ice") && !drags("frosted_ice") && !drags("brittle_ice") && !drags("glass_pane"));
}

/// Bamboo, dripstone and sulfur spikes stop things where their position moves them to; a bucket
/// goes by the outline.
#[test]
fn bamboo_stands_beside_the_middle() {
    use crate::data::outlines;
    use crate::game::collide::{Who, boxes, shape_at};
    let (bamboo, spike) = (st("bamboo", &[]), st("pointed_dripstone", &[("thickness", "base")]));
    // `Mth.getSeed(0, 0, 0)` is 0: the farthest to the north-west, a quarter of a block for
    // bamboo and an eighth for dripstone.
    assert_eq!(boxes(bamboo, [0, 5, 0], &Who::NONE), [[0.15625, 0.0, 0.15625, 0.34375, 1.0, 0.34375]]);
    assert_eq!(boxes(spike, [0, 5, 0], &Who::NONE), [[0.0, 0.0, 0.0, 0.75, 1.0, 0.75]]);
    for (x, z) in (-9..9).flat_map(|x| (-9..9).map(move |z| (x * 7, z * 3))) {
        let outline: Vec<[f64; 6]> = outlines::boxes(spike, [x, 0, z]).collect();
        let shape = shape_at(spike, [x, 0, z]);
        assert!(shape.len() == 1 && (0..6).all(|i| (shape[0][i] as f64 - outline[0][i]).abs() < 1.0e-6), "{x} {z}");
    }
    let mut s = sim("shape-bamboo");
    s.command_setblock([0, -60, 0], "bamboo");
    s.command_setblock([0, -60, 1], "torch");
    let down = |s: &TestSim, x: f64, z: f64| s.clip_view([x, -57.5, z], 0.0, 90.0, 4.5, buckets::Fluids::Sources).map(|s| (s.pos, s.face));
    assert_eq!(down(&s, 0.25, 0.25), Some(([0, -60, 0], 1)));
    assert_eq!(down(&s, 0.5, 0.5), Some(([0, -61, 0], 1)), "past the bamboo");
    assert_eq!(down(&s, 0.5, 1.5), Some(([0, -60, 1], 1)));
    assert_eq!(down(&s, 0.8, 1.5), Some(([0, -61, 1], 1)), "past the torch");
}

/// Farmland that turns to dirt lifts what stands on it, items too, but not what sits deep in it;
/// mud that dries to clay does the same.
#[test]
fn farmland_and_mud_lift_what_stands_on_them() {
    let mut s = sim("shape-lift");
    let (farm, dirt, mud, clay) = (st("farmland", &[]), st("dirt", &[]), st("mud", &[]), st("clay", &[]));
    let [x, y, z] = P0.map(|c| c as f64);
    let mut lifted = |old: u16, new: u16, kind: &str, above: f64| {
        s.set_block_flags(P0, old, fl::ALL);
        let id = s.summon_nbt(kind, [x + 0.5, y + above, z + 0.5], &super::brain_tests::nbt("{Item:{id:stone},NoGravity:1b}")).unwrap();
        s.push_entities_up(P0, old, new);
        let at = s.entities.get(&id).map(|e| e.pos[1]).or_else(|| s.mobs.list.get(&id).map(|m| m.pos[1])).unwrap();
        s.entities.remove(&id);
        s.mobs.list.remove(&id);
        ((at - y) * 10000.0).round() / 10000.0
    };
    assert_eq!(lifted(farm, dirt, "item", 0.9375), 1.0);
    assert_eq!(lifted(farm, dirt, "arrow", 0.9375), 1.0);
    assert_eq!(lifted(mud, clay, "minecart", 0.875), 1.0);
    // Its top (0.7 of a block) stays under the last sixteenth.
    assert_eq!(lifted(farm, dirt, "minecart", 0.0), 0.0);
    assert_eq!(lifted(farm, dirt, "minecart", 0.5), 1.0);
}

/// Blasts (from vanilla 26.4.1): one that hardly reaches an item still takes one of its five
/// lives, arrows stuck in a block stay where they are.
#[test]
fn weak_blasts_wear_items_down() {
    let mut s = sim("shape-blast");
    let [x, y, z] = P0.map(|c| c as f64);
    let item = s.spawn_entity([x + 0.5, y, z + 0.5], [0.0; 3], Body::Item { stack: stack("stick", 1), pickup_delay: 32767 });
    let arrow = s.summon_nbt("arrow", [x + 1.5, y + 0.5, z + 0.5], &super::brain_tests::nbt("{inGround:1b}")).unwrap();
    // Behind bedrock: not seen at all, and it is still hurt.
    strict(&mut s, &[([-1, 0, 0], "bedrock"), ([-1, 1, 0], "bedrock"), ([-1, 0, 1], "bedrock"), ([-1, 0, -1], "bedrock"), ([-1, -1, 0], "bedrock")]);
    for left in [4, 3] {
        s.explode([x - 2.5, y + 0.1, z + 0.5], 3.0, false, super::explosion::Interaction::Block, None, None);
        assert_eq!(s.entities.get(&item).unwrap().health, left);
    }
    assert_eq!(s.mobs.list[&arrow].vel, [0.0; 3]);
}

/// Who stands right at a wall does not suffocate by a rounding error, and a shulker that its
/// boat lets go of is in the middle of a block at once.
#[test]
fn at_the_wall_and_out_of_the_boat() {
    let mut s = sim("shape-wall");
    let [x, y, z] = P0.map(|c| c as f64);
    strict(&mut s, &[([-1, 1, 0], "stone"), ([-1, 0, 0], "stone")]);
    let still = super::brain_tests::nbt("{NoAI:1b}");
    let zombie = s.summon_nbt("zombie", [x + 0.24, y, z + 0.5], &still).unwrap();
    let inside = s.summon_nbt("zombie", [x + 0.2, y, z + 0.5], &still).unwrap();
    let region = mob::view::Region::new(&s.world);
    assert!(!mob::motion::in_wall(&s.mobs.list[&zombie], &region) && mob::motion::in_wall(&s.mobs.list[&inside], &region));
    drop(region);
    let boat = s.summon("oak_boat", [x + 5.3, y, z + 5.2]).unwrap();
    let shulker = s.summon_nbt("shulker", [x + 5.0, y, z + 5.0], &still).unwrap();
    assert!(s.start_riding(shulker, boat, true));
    s.stop_riding(shulker);
    let at = s.mobs.list[&shulker].pos;
    assert_eq!([at[0].rem_euclid(1.0), at[1].fract(), at[2].rem_euclid(1.0)], [0.5, 0.0, 0.5], "{at:?}");
}

/// A crystal that a cactus blows up pushes who stands around it, before or after their turn.
#[test]
fn a_blast_within_the_turn_of_mobs_pushes() {
    let mut s = sim("shape-blast-turn");
    super::environment_tests::join(&mut s, [30.5, -60.0, -20.5]);
    let [x, y, z] = P0.map(|c| c as f64);
    strict(&mut s, &[([0, 0, 0], "cactus")]);
    let still = super::brain_tests::nbt("{NoAI:1b,Health:900f,attributes:[{id:max_health,base:900d}]}");
    let before = s.summon_nbt("skeleton", [x + 4.5, y, z + 0.5], &still).unwrap();
    s.summon("end_crystal", [x + 0.5, y + 0.1, z + 1.8]).unwrap();
    let after = s.summon_nbt("skeleton", [x + 0.5, y, z + 5.5], &still).unwrap();
    super::raid_tests::step(&mut s, 1);
    let speed = |id: i32| s.mobs.list[&id].vel;
    assert!(speed(before)[0] > 0.1 && speed(after)[2] > 0.1, "{:?} {:?}", speed(before), speed(after));
}
