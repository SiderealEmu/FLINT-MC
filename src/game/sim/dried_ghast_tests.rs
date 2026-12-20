//! Dried ghasts on the flat test world (grass top at y = -61).

use super::redstone_tests::sim;
use super::update::*;
use super::*;

fn hydration(s: &Sim, p: P) -> u8 {
    registry().prop(s.bs(p), "hydration").unwrap().parse().unwrap()
}

#[test]
fn dried_ghasts_soak_up_water_and_hatch() {
    let mut s = sim("ghast_hatch");
    let p = [0, -60, 0];
    s.command_setblock(p, "dried_ghast[facing=east,waterlogged=true]");
    assert!(registry().info(s.bs(p)).has(flag::RANDOM_TICKS), "dried ghasts tick randomly");
    let st = s.bs(p);
    s.dried_ghast_random_tick(st, p);
    assert!(s.has_block_tick(p, kind::block(st)), "a random tick schedules the 5000 tick soak");
    for level in 1..=3 {
        let st = s.bs(p);
        s.dried_ghast_tick(st, p);
        assert_eq!(hydration(&s, p), level);
    }
    let st = s.bs(p);
    s.dried_ghast_tick(st, p);
    assert_eq!(s.bs(p), ids::WATER, "the block goes, its water stays");
    let ty = crate::game::mob::types::by_name("happy_ghast").unwrap();
    let ghast: Vec<_> = s.mobs.list.values().filter(|m| m.ty == ty).collect();
    assert_eq!(ghast.len(), 1);
    assert!(ghast[0].is_baby() && (ghast[0].yaw == -90.0 || ghast[0].yaw == 270.0), "a baby facing east (yaw {})", ghast[0].yaw);
}

#[test]
fn dried_ghasts_dry_out_of_water() {
    let mut s = sim("ghast_dry");
    let p = [0, -60, 0];
    s.command_setblock(p, "dried_ghast[hydration=2]");
    let st = s.bs(p);
    s.dried_ghast_tick(st, p);
    assert_eq!(hydration(&s, p), 1);
    let st = s.bs(p);
    s.dried_ghast_random_tick(st, p);
    assert!(s.has_block_tick(p, kind::block(st)), "still damp: another check is scheduled");
    s.command_setblock(p, "dried_ghast[hydration=0]");
    let st = s.bs(p);
    let had = s.has_block_tick(p, kind::block(st));
    s.dried_ghast_random_tick(st, p);
    assert_eq!(s.has_block_tick(p, kind::block(st)), had, "a dry one needs nothing");
}
