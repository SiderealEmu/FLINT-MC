//! Turtle eggs on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::update::*;
use super::*;

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

fn egg(s: &Sim, p: P) -> (u8, u8) {
    let st = s.bs(p);
    let r = registry();
    (r.prop(st, "eggs").unwrap().parse().unwrap(), r.prop(st, "hatch").unwrap().parse().unwrap())
}

fn babies(s: &Sim) -> usize {
    let ty = crate::game::mob::types::by_name("turtle").unwrap();
    s.mobs.list.values().filter(|m| m.ty == ty && m.is_baby()).count()
}

#[test]
fn eggs_hatch_mostly_at_dawn() {
    let hatch_chance = |t| Now::on_day(Dim::Overworld, t).at(Attr::TURTLE_EGG_HATCH_CHANCE, || 0).as_f32();
    assert_eq!(hatch_chance(21062), 1.0);
    assert_eq!(hatch_chance(21904 + 24000 * 3), 1.0);
    assert_eq!(hatch_chance(21905), 0.002);
    assert_eq!(hatch_chance(6000), 0.002);
}

#[test]
fn eggs_on_sand_crack_then_hatch() {
    let mut s = sim("egg_hatch");
    s.time.set_clock(crate::game::time::OVERWORLD, 21500, true);
    s.command_setblock([0, -61, 0], "sand");
    s.command_setblock([0, -60, 0], "turtle_egg[eggs=3]");
    s.command_setblock([3, -60, 0], "turtle_egg");
    for hatch in 1..=2 {
        let st = s.bs([0, -60, 0]);
        s.turtle_egg_random_tick(st, [0, -60, 0]);
        assert_eq!(egg(&s, [0, -60, 0]), (3, hatch), "cracks at dawn");
    }
    let st = s.bs([3, -60, 0]);
    s.turtle_egg_random_tick(st, [3, -60, 0]);
    assert_eq!(egg(&s, [3, -60, 0]), (1, 0), "not on sand, nothing happens");
    let st = s.bs([0, -60, 0]);
    s.turtle_egg_random_tick(st, [0, -60, 0]);
    assert_eq!(name_at(&s, [0, -60, 0]), "air");
    assert_eq!(babies(&s), 3, "a baby turtle per egg");
}

#[test]
fn mining_eggs_takes_one_at_a_time() {
    let mut s = sim("egg_mine");
    s.command_setblock([0, -60, 0], "turtle_egg[eggs=3]");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.destroy_block(id, 0, -60, 0);
    assert_eq!(egg(&s, [0, -60, 0]), (2, 0), "two eggs are left");
    assert!(s.entities.is_empty(), "eggs need silk touch to drop");
    s.destroy_block(id, 0, -60, 0);
    s.destroy_block(id, 0, -60, 0);
    assert_eq!(name_at(&s, [0, -60, 0]), "air");
}

#[test]
fn landing_on_eggs_can_break_them() {
    let mut s = sim("egg_trample");
    s.command_setblock([0, -60, 0], "turtle_egg[eggs=2]");
    s.turtle_egg_trample([0, -60, 0], 1);
    assert_eq!(egg(&s, [0, -60, 0]), (1, 0));
    s.turtle_egg_trample([0, -60, 0], 1);
    assert_eq!(name_at(&s, [0, -60, 0]), "air");
}
