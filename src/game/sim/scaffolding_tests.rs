//! Scaffolding on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::update::*;
use super::*;

fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick_level();
        s.tick_entities();
        s.tick_pistons();
    }
}

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

fn props(s: &Sim, p: P) -> (u8, bool) {
    let st = s.bs(p);
    let r = registry();
    (r.prop(st, "distance").unwrap().parse().unwrap(), r.prop(st, "bottom") == Some("true"))
}

/// A player holding scaffolding clicks a face of the block at `p`, facing `yaw`.
fn click(s: &mut Sim, id: i32, p: P, face: u8, yaw: f32, sneaking: bool) {
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("scaffolding", 64));
    s.players.get_mut(&id).unwrap().snap.pos.yaw = yaw;
    s.use_item_on(id, 0, p[0], p[1], p[2], face, [0.5, 1.0, 0.5], sneaking);
    step(s, 1);
}

fn items(s: &Sim, name: &str) -> u32 {
    let id = crate::data::items::item_id(name).unwrap();
    s.entities.values().filter_map(|e| match &e.body {
        Body::Item { stack, .. } if stack.id == id => Some(stack.count as u32),
        _ => None,
    }).sum()
}

#[test]
fn scaffolding_builds_up_and_out() {
    let mut s = sim("scaf_build");
    let (id, _rx) = join(&mut s, [-2.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    click(&mut s, id, [0, -61, 0], UP, 0.0, false);
    assert_eq!(name_at(&s, [0, -60, 0]), "scaffolding");
    assert_eq!(props(&s, [0, -60, 0]), (0, false), "standing on grass");
    // Clicking the side of scaffolding builds on top of the column.
    click(&mut s, id, [0, -60, 0], WEST, 0.0, false);
    click(&mut s, id, [0, -60, 0], WEST, 0.0, false);
    assert_eq!(name_at(&s, [0, -58, 0]), "scaffolding", "two more on top");
    assert_eq!(props(&s, [0, -58, 0]), (0, false));
    // Clicking the top builds outwards the way the player faces (yaw 0 = south, +z).
    for _ in 0..6 {
        click(&mut s, id, [0, -58, 0], UP, 0.0, false);
    }
    for (i, z) in (1..=6).enumerate() {
        assert_eq!(props(&s, [0, -58, z]), (i as u8 + 1, true), "piece {z} out");
    }
    // The seventh piece has no support: it falls and lands on the ground below.
    click(&mut s, id, [0, -58, 0], UP, 0.0, false);
    assert_ne!(name_at(&s, [0, -58, 7]), "scaffolding", "falls at once");
    step(&mut s, 30);
    assert_eq!(name_at(&s, [0, -60, 7]), "scaffolding", "and lands on the grass");
    assert_eq!(props(&s, [0, -60, 7]), (0, false));
}

#[test]
fn scaffolding_needs_support_to_place() {
    let mut s = sim("scaf_air");
    s.command_setblock([0, -55, 0], "stone");
    let (id, _rx) = join(&mut s, [-2.5, -55.0, 0.5]);
    click(&mut s, id, [0, -55, 0], EAST, 0.0, false);
    assert_eq!(name_at(&s, [1, -55, 0]), "air", "nothing holds it up beside a floating block");
    click(&mut s, id, [0, -55, 0], UP, 0.0, false);
    assert_eq!(name_at(&s, [0, -54, 0]), "scaffolding", "but it stands on the stone");
}

#[test]
fn scaffolding_collapses_without_its_base() {
    let mut s = sim("scaf_collapse");
    for y in -60..=-56 {
        s.command_setblock([0, y, 0], "scaffolding");
    }
    for z in 1..=3 {
        s.command_setblock([0, -56, z], "scaffolding");
    }
    step(&mut s, 5);
    assert_eq!(props(&s, [0, -56, 3]), (3, true), "distances settle");
    s.command_setblock([0, -61, 0], "air");
    s.command_setblock([0, -62, 0], "air");
    step(&mut s, 20);
    assert!((-60..=-56).all(|y| name_at(&s, [0, y, 0]) == "air"), "the tower broke");
    assert!((1..=3).all(|z| name_at(&s, [0, -56, z]) == "air"), "the arm came down too");
    assert_eq!(items(&s, "scaffolding"), 8, "every piece dropped");
}

#[test]
fn scaffolding_keeps_water() {
    let mut s = sim("scaf_water");
    s.command_setblock([0, -60, 0], "water");
    let (id, _rx) = join(&mut s, [-2.5, -60.0, 0.5]);
    click(&mut s, id, [0, -61, 0], UP, 0.0, false);
    assert_eq!(registry().prop(s.bs([0, -60, 0]), "waterlogged"), Some("true"));
}

