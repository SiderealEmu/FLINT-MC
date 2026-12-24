//! Fire, lava fires and nether portals on the flat test world (grass top at y = -61).

use super::redstone_tests::{TestSim, sim, st, stack};
use super::update::*;
use super::*;

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

/// How many blocks named `name` in the box from `lo` to `hi`.
fn count(s: &Sim, lo: P, hi: P, name: &str) -> usize {
    let mut n = 0;
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                if name_at(s, [x, y, z]) == name {
                    n += 1;
                }
            }
        }
    }
    n
}

fn fire_sim(name: &str) -> TestSim {
    let mut s = sim(name);
    // The test world has no players to be near.
    s.rules.set("fire_spread_radius_around_player", -1);
    s
}

#[test]
fn fire_burns_a_wooden_floor_away() {
    fastrand::seed(5);
    let mut s = fire_sim("fire_floor");
    for x in -2..=2 {
        for z in -2..=2 {
            s.command_setblock([x, -60, z], "oak_planks");
        }
    }
    assert!(s.ignite_from_item([0, -59, 0], NORTH, true));
    assert_eq!(s.prop([0, -59, 0], "age"), "0");
    // Standing on planks, the fire doesn't cling to anything.
    assert_eq!(s.prop([0, -59, 0], "north"), "false");
    s.run(600);
    assert!(count(&s, [-3, -60, -3], [3, -55, 3], "fire") > 1, "fire spreads over the planks");
    s.run(6000);
    // Like vanilla, a fire burns most of a floor and dies out, leaving a few planks.
    assert!(count(&s, [-2, -60, -2], [2, -60, 2], "oak_planks") < 10, "most planks burn away");
    assert_eq!(count(&s, [-3, -61, -3], [3, -55, 3], "fire"), 0, "and the fire dies out");
    assert_eq!(name_at(&s, [0, -61, 0]), "grass_block");
}

#[test]
fn fire_needs_a_player_nearby_to_spread() {
    fastrand::seed(6);
    let mut s = sim("fire_far");
    for x in -1..=1 {
        s.command_setblock([x, -60, 0], "oak_planks");
    }
    assert!(s.ignite_from_item([0, -59, 0], NORTH, true));
    s.run(2000);
    // No one within 128 blocks: the fire neither ages nor spreads nor burns anything.
    assert_eq!(s.prop([0, -59, 0], "age"), "0");
    assert_eq!(count(&s, [-1, -60, 0], [1, -60, 0], "oak_planks"), 3);
    assert_eq!(count(&s, [-2, -60, -2], [2, -55, 2], "fire"), 1);
}

#[test]
fn fire_without_fuel_goes_out_but_netherrack_burns_forever() {
    fastrand::seed(7);
    let mut s = fire_sim("fire_fuel");
    s.command_setblock([0, -60, 0], "stone");
    s.command_setblock([4, -60, 0], "netherrack");
    assert!(s.ignite_from_item([0, -59, 0], NORTH, true));
    assert!(s.ignite_from_item([4, -59, 0], NORTH, true));
    s.run(1500);
    assert_eq!(name_at(&s, [0, -59, 0]), "air", "fire on stone ages and goes out");
    assert_eq!(name_at(&s, [4, -59, 0]), "fire", "netherrack keeps it burning");
    assert!(s.prop([4, -59, 0], "age").parse::<i32>().unwrap() > 3, "and old");
    // Taking the netherrack away puts it out through its shape update.
    s.set_block_flags([4, -60, 0], ids::AIR, fl::ALL);
    s.send_block_changes();
    assert_eq!(name_at(&s, [4, -59, 0]), "air");
}

#[test]
fn soul_fire_stays_on_soul_blocks() {
    fastrand::seed(8);
    let mut s = fire_sim("fire_soul");
    s.command_setblock([0, -60, 0], "soul_sand");
    s.command_setblock([2, -60, 0], "soul_soil");
    assert!(s.ignite_from_item([0, -59, 0], NORTH, true));
    assert!(s.ignite_from_item([2, -59, 0], NORTH, false));
    assert_eq!(name_at(&s, [0, -59, 0]), "soul_fire");
    assert_eq!(name_at(&s, [2, -59, 0]), "soul_fire");
    s.run(2000);
    assert_eq!(name_at(&s, [0, -59, 0]), "soul_fire", "soul fire never burns out");
    s.set_block_flags([0, -60, 0], ids::STONE, fl::ALL);
    assert_eq!(name_at(&s, [0, -59, 0]), "air", "nor stays off soul blocks");
}

#[test]
fn fire_clings_to_the_side_of_burnable_blocks() {
    fastrand::seed(9);
    let mut s = fire_sim("fire_cling");
    s.command_setblock([5, -57, 0], "oak_log");
    // Floating next to the log: the fire hangs on its east face.
    assert!(s.fire_can_be_placed_at([6, -57, 0], NORTH));
    assert!(s.ignite_from_item([6, -57, 0], NORTH, true));
    assert_eq!(s.prop([6, -57, 0], "west"), "true");
    assert_eq!(s.prop([6, -57, 0], "east"), "false");
    // Nothing to hold on to: no fire.
    assert!(!s.fire_can_be_placed_at([8, -57, 0], NORTH));
    assert!(!s.ignite_from_item([8, -57, 0], NORTH, true));
    // Without the log the fire falls away.
    s.set_block_flags([5, -57, 0], ids::AIR, fl::ALL);
    assert_eq!(name_at(&s, [6, -57, 0]), "air");
}

#[test]
fn rain_puts_fire_out() {
    fastrand::seed(10);
    let mut s = fire_sim("fire_rain");
    s.time.weather_rain(Some(100_000));
    for t in 0..40 {
        s.time.tick(t, false, true);
    }
    assert!(s.time.is_raining());
    s.command_setblock([0, -60, 0], "stone");
    s.command_setblock([1, -60, 0], "white_wool");
    s.command_setblock([1, -59, 0], "white_wool");
    assert!(s.ignite_from_item([0, -59, 0], NORTH, true));
    s.run(1500);
    assert_eq!(count(&s, [-2, -60, -2], [3, -55, 2], "fire"), 0);
}

#[test]
fn lava_sets_fire_to_wood_nearby() {
    fastrand::seed(11);
    let mut s = fire_sim("fire_lava");
    let lava = st("lava", &[("level", "0")]);
    s.set_block_flags([0, -60, 0], lava, fl::CLIENTS);
    s.set_block_flags([10, -60, 0], lava, fl::CLIENTS);
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        s.command_setblock([dx, -60, dz], "oak_planks");
        s.command_setblock([10 + dx, -60, dz], "stone");
    }
    for _ in 0..300 {
        s.lava_random_tick([0, -60, 0], &mut crate::game::mob::Rng::seeded(fastrand::u64(..)));
        s.lava_random_tick([10, -60, 0], &mut crate::game::mob::Rng::seeded(fastrand::u64(..)));
    }
    assert!(count(&s, [-2, -60, -2], [2, -57, 2], "fire") > 0, "lava lights the planks");
    assert_eq!(count(&s, [8, -60, -2], [12, -57, 2], "fire"), 0, "but not stone");
}

#[test]
fn fire_in_an_obsidian_frame_lights_a_portal() {
    fastrand::seed(12);
    let mut s = fire_sim("fire_portal");
    // A frame along x, 2 wide and 3 tall inside, without corners.
    for x in 1..=2 {
        s.command_setblock([x, -60, 8], "obsidian");
        s.command_setblock([x, -56, 8], "obsidian");
    }
    for y in -59..=-57 {
        s.command_setblock([0, y, 8], "obsidian");
        s.command_setblock([3, y, 8], "obsidian");
    }
    assert!(s.fire_can_be_placed_at([1, -58, 8], WEST), "the middle of an empty frame takes fire");
    assert!(s.ignite_from_item([1, -59, 8], EAST, true));
    for x in 1..=2 {
        for y in -59..=-57 {
            assert_eq!(name_at(&s, [x, y, 8]), "nether_portal", "portal at {x} {y}");
            assert_eq!(s.prop([x, y, 8], "axis"), "x");
        }
    }
    // A broken frame takes the whole portal down.
    s.set_block_flags([3, -58, 8], ids::AIR, fl::ALL);
    assert_eq!(count(&s, [1, -59, 8], [2, -57, 8], "nether_portal"), 0);
    assert_eq!(count(&s, [1, -59, 8], [2, -57, 8], "air"), 6);

    // An unfinished frame (no top) just burns on the obsidian and goes out.
    s.command_setblock([20, -60, 8], "obsidian");
    s.command_setblock([21, -60, 8], "obsidian");
    s.command_setblock([19, -59, 8], "obsidian");
    s.command_setblock([22, -59, 8], "obsidian");
    assert!(s.ignite_from_item([20, -59, 8], NORTH, true));
    assert_eq!(name_at(&s, [20, -59, 8]), "fire");
}

#[test]
fn dispensers_light_fires_and_campfires() {
    fastrand::seed(13);
    let mut s = fire_sim("fire_dispenser");
    s.command_setblock([0, -60, 0], "stone");
    s.put_container([0, -60, 1], st("dispenser", &[("facing", "up")]), "dispenser", 9, &[stack("flint_and_steel", 1)]);
    s.command_setblock([1, -60, 1], "stone");
    s.pulse([-1, -60, 1]);
    assert_eq!(name_at(&s, [0, -59, 1]), "fire");
    let worn = s.items_at([0, -60, 1]).into_iter().find(|i| !i.is_empty()).expect("flint and steel left");
    assert_eq!(worn.damage(), 1);

    s.put_container([4, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("flint_and_steel", 1)]);
    s.command_setblock([5, -60, 0], "campfire[lit=false]");
    s.pulse([4, -60, -1]);
    assert_eq!(s.prop([5, -60, 0], "lit"), "true");

    // Facing a stone wall, nothing happens and the tool keeps its durability.
    s.put_container([8, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("flint_and_steel", 1)]);
    s.command_setblock([9, -60, 0], "stone");
    s.pulse([8, -60, -1]);
    let tool = s.items_at([8, -60, 0]).into_iter().find(|i| !i.is_empty()).unwrap();
    assert_eq!(tool.damage(), 0);
}

