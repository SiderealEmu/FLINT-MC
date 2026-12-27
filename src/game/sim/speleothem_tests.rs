//! Pointed dripstone, icicles, cauldrons filling and weather snow/ice on the flat test world
//! (grass top at y = -61).

use super::redstone_tests::sim;
use super::update::*;
use super::*;

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

/// Place a block like a player clicking face `face` of `against` with this pitch.
fn place_at(s: &mut Sim, block: &str, against: P, face: u8, pitch: f32, sneaking: bool) -> bool {
    let c = place::Ctx { x: against[0], y: against[1], z: against[2], face, cursor: [0.5; 3], yaw: 0.0, pitch, sneaking, from: None };
    let b = registry().block(block).unwrap().default;
    match place::place(&s.world, &c, b, crate::data::items::NONE, block) {
        Some(changes) => {
            for (x, y, z, st) in changes {
                s.set_and_update([x, y, z], st);
            }
            true
        }
        None => false,
    }
}

/// Hang a stalactite of `n` pieces from the underside of `ceiling`.
fn stalactite(s: &mut Sim, block: &str, ceiling: P, n: i32) {
    for i in 0..n {
        assert!(place_at(s, block, [ceiling[0], ceiling[1] - i, ceiling[2]], DOWN, -60.0, false), "piece {i} placed");
    }
}

fn items_near(s: &Sim, p: P) -> Vec<u16> {
    s.entities
        .values()
        .filter(|e| (e.pos[0] - p[0] as f64 - 0.5).abs() < 1.5 && (e.pos[2] - p[2] as f64 - 0.5).abs() < 1.5)
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } => Some(stack.id),
            _ => None,
        })
        .collect()
}

/// A fluid source held in by stone on its four sides.
fn pool(s: &mut Sim, p: P, fluid: &str) {
    for d in [NORTH, SOUTH, WEST, EAST] {
        s.command_setblock(rel(p, d), "stone");
    }
    s.command_setblock(p, fluid);
}

#[test]
fn stalactites_place_and_thicken() {
    let mut s = sim("sp_place");
    s.command_setblock([0, -50, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [0, -50, 0], 4);
    let t: Vec<_> = (1..=4).map(|i| s.prop([0, -50 - i, 0], "thickness")).collect();
    assert_eq!(t, ["base", "middle", "frustum", "tip"]);
    assert!((1..=4).all(|i| s.prop([0, -50 - i, 0], "vertical_direction") == "down"));
    // Looking down onto the floor: a stalagmite.
    assert!(place_at(&mut s, "pointed_dripstone", [3, -61, 0], UP, 60.0, false));
    assert_eq!((s.prop([3, -60, 0], "vertical_direction"), s.prop([3, -60, 0], "thickness")), ("up", "tip"));
    // A stalagmite under a stalactite tip merges with it, unless placed sneaking.
    s.command_setblock([6, -57, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [6, -57, 0], 2);
    assert!(place_at(&mut s, "pointed_dripstone", [6, -61, 0], UP, 60.0, false));
    assert_eq!((s.prop([6, -60, 0], "vertical_direction"), s.prop([6, -60, 0], "thickness")), ("up", "tip_merge"));
    assert_eq!(s.prop([6, -59, 0], "thickness"), "tip_merge");
    s.command_setblock([9, -57, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [9, -57, 0], 2);
    assert!(place_at(&mut s, "pointed_dripstone", [9, -61, 0], UP, 60.0, true));
    assert_eq!(s.prop([9, -60, 0], "thickness"), "tip", "sneaking keeps the tips apart");
}

#[test]
fn icicles_know_their_attached_piece() {
    let mut s = sim("sp_icicle");
    s.command_setblock([0, -50, 0], "packed_ice");
    stalactite(&mut s, "icicle", [0, -50, 0], 2);
    assert_eq!(s.prop([0, -51, 0], "attached"), "true");
    assert_eq!(s.prop([0, -52, 0], "attached"), "false");
}

#[test]
fn unsupported_speleothems_break() {
    let mut s = sim("sp_break");
    s.command_setblock([0, -50, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [0, -50, 0], 2);
    s.command_setblock([0, -50, 0], "air");
    s.run(3);
    assert_eq!((name_at(&s, [0, -51, 0]), name_at(&s, [0, -52, 0])), ("air", "air"), "the stalactite falls");
    // A stalagmite pops off when its floor goes.
    s.command_setblock([4, -55, 0], "stone");
    assert!(place_at(&mut s, "pointed_dripstone", [4, -55, 0], UP, 60.0, false));
    s.command_setblock([4, -55, 0], "air");
    s.run(2);
    assert_eq!(name_at(&s, [4, -54, 0]), "air");
    assert!(items_near(&s, [4, -54, 0]).contains(&crate::data::items::item_id("pointed_dripstone").unwrap()), "and drops");
}

#[test]
fn dripstone_grows_under_water() {
    fastrand::seed(7);
    let mut s = sim("sp_grow");
    // water / dripstone block / stalactite, open space below.
    s.command_setblock([0, -48, 0], "water");
    s.command_setblock([0, -49, 0], "dripstone_block");
    stalactite(&mut s, "pointed_dripstone", [0, -49, 0], 1);
    for _ in 0..3000 {
        let st = s.bs([0, -50, 0]);
        s.speleothem_random_tick(st, [0, -50, 0]);
    }
    let down = (1..8).take_while(|i| name_at(&s, [0, -50 - i, 0]) == "pointed_dripstone").count();
    let up = (0..8).take_while(|i| name_at(&s, [0, -60 + i, 0]) == "pointed_dripstone").count();
    assert!(down + up >= 3, "it grew: {down} down, {up} stalagmite pieces up");
    // Without water above, nothing grows.
    s.command_setblock([5, -49, 0], "dripstone_block");
    stalactite(&mut s, "pointed_dripstone", [5, -49, 0], 1);
    for _ in 0..3000 {
        let st = s.bs([5, -50, 0]);
        s.speleothem_random_tick(st, [5, -50, 0]);
    }
    assert_eq!(name_at(&s, [5, -51, 0]), "air");
}

#[test]
fn drips_fill_cauldrons_and_dry_mud() {
    let mut s = sim("sp_drip");
    pool(&mut s, [0, -55, 0], "water");
    s.command_setblock([0, -56, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [0, -56, 0], 1);
    s.command_setblock([0, -60, 0], "cauldron");
    let st = s.bs([0, -57, 0]);
    s.maybe_transfer_fluid(st, [0, -57, 0], 0.1);
    s.run(52);
    assert_eq!(name_at(&s, [0, -60, 0]), "cauldron", "the drop takes 50 ticks plus its fall");
    s.run(5);
    assert_eq!((name_at(&s, [0, -60, 0]), s.prop([0, -60, 0], "level")), ("water_cauldron", "1"));
    // Lava drips a third as often.
    pool(&mut s, [4, -55, 0], "lava");
    s.command_setblock([4, -56, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [4, -56, 0], 1);
    s.command_setblock([4, -60, 0], "cauldron");
    let st = s.bs([4, -57, 0]);
    s.maybe_transfer_fluid(st, [4, -57, 0], 0.1);
    s.run(60);
    assert_eq!(name_at(&s, [4, -60, 0]), "cauldron", "0.1 is too much for lava");
    s.maybe_transfer_fluid(st, [4, -57, 0], 0.05);
    s.run(60);
    assert_eq!(name_at(&s, [4, -60, 0]), "lava_cauldron");
    // Mud over a stalactite dries to clay.
    s.command_setblock([8, -54, 0], "mud");
    s.command_setblock([8, -55, 0], "stone");
    stalactite(&mut s, "pointed_dripstone", [8, -55, 0], 1);
    let st = s.bs([8, -56, 0]);
    s.maybe_transfer_fluid(st, [8, -56, 0], 0.1);
    assert_eq!(name_at(&s, [8, -54, 0]), "clay");
}

#[test]
fn icicles_melt_over_magma() {
    let mut s = sim("sp_melt");
    s.command_setblock([0, -55, 0], "packed_ice");
    stalactite(&mut s, "icicle", [0, -55, 0], 2);
    s.command_setblock([0, -58, 0], "magma_block");
    let st = s.bs([0, -57, 0]);
    s.speleothem_random_tick(st, [0, -57, 0]);
    assert_eq!(name_at(&s, [0, -57, 0]), "air", "the free tip melts away");
    assert_eq!(name_at(&s, [0, -56, 0]), "icicle", "the attached piece stays");
}

#[test]
fn rain_fills_cauldrons_and_cold_freezes_water() {
    fastrand::seed(3);
    let mut s = sim("sp_weather");
    s.time.weather_rain(Some(100_000));
    for t in 0..40 {
        s.time.tick(t, false, true);
    }
    assert!(s.time.is_raining());
    s.command_setblock([0, -60, 0], "cauldron");
    for _ in 0..400 {
        s.tick_precipitation(0, 0);
    }
    assert_eq!((name_at(&s, [0, -60, 0]), s.prop([0, -60, 0], "level")), ("water_cauldron", "3"), "rain fills it to the top");
    // A snowy biome: snow piles up, water freezes, cauldrons fill with powder snow.
    let snowy = registry().biome("snowy_plains").unwrap();
    let _ = s.world.fill_biomes(ChunkPos { x: 1, z: 1 }, |_, _, _, _| snowy);
    s.command_setblock([20, -61, 20], "water");
    s.command_setblock([22, -60, 20], "cauldron");
    for _ in 0..200 {
        s.tick_precipitation(20, 20);
        s.tick_precipitation(21, 20);
        s.tick_precipitation(22, 20);
    }
    assert_eq!(name_at(&s, [20, -61, 20]), "ice");
    assert_eq!(name_at(&s, [21, -60, 20]), "snow");
    assert_eq!(s.prop([21, -60, 20], "layers"), "1", "max_snow_accumulation_height is 1");
    assert_eq!(name_at(&s, [22, -60, 20]), "powder_snow_cauldron");
}
