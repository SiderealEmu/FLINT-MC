//! Redstone ore lighting up (sim/redstone_ore.rs) on the flat test world (grass top at
//! y = -61, so things stand at y = -60).

use super::environment_tests::join;
use super::interact_tests::{block, give, survival};
use super::redstone_tests::{sim, st, stack};
use super::update::P;
use super::*;
use crate::game::Dig;

const ORE: P = [0, -61, 0];

fn lit(s: &Sim, p: P) -> bool {
    registry().prop(s.bs(p), "lit") == Some("true")
}

fn ore(s: &mut Sim, p: P, name: &str) {
    s.command_setblock(p, name);
    assert!(!lit(s, p));
}

#[test]
fn a_dropped_item_or_an_orb_landing_on_it_lights_it() {
    let mut s = sim("ore_item");
    ore(&mut s, ORE, "redstone_ore");
    s.spawn_entity([0.5, -59.5, 0.5], [0.0; 3], Body::Item { stack: stack("stick", 1), pickup_delay: 32767 });
    for _ in 0..3 {
        s.tick_entities();
    }
    assert!(!lit(&s, ORE), "still falling");
    for _ in 0..5 {
        s.tick_entities();
    }
    assert!(lit(&s, ORE), "the stick landed on it");
    let deep = [4, -61, 0];
    ore(&mut s, deep, "deepslate_redstone_ore");
    s.spawn_entity([4.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 3, count: 1 });
    s.tick_entities();
    assert!(lit(&s, deep), "the orb rests on it");
}

#[test]
fn a_random_tick_puts_it_out() {
    let mut s = sim("ore_out");
    s.command_setblock(ORE, "redstone_ore[lit=true]");
    let state = s.bs(ORE);
    assert!(registry().info(state).has(flag::RANDOM_TICKS), "only a lit ore ticks");
    assert!(!registry().info(st("redstone_ore", &[])).has(flag::RANDOM_TICKS));
    s.random_tick(state, ORE);
    assert!(!lit(&s, ORE));
}

#[test]
fn players_light_it_by_walking_punching_and_clicking() {
    let mut s = sim("ore_player");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    ore(&mut s, ORE, "redstone_ore");
    // A careful (sneaking) step does not light it.
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    s.player_environment(id);
    assert!(!lit(&s, ORE));
    s.players.get_mut(&id).unwrap().env.sneaking = false;
    s.player_environment(id);
    assert!(lit(&s, ORE));

    // Starting to dig one lights it.
    let dug = [3, -61, 0];
    ore(&mut s, dug, "redstone_ore");
    s.dig(id, Dig::Start, dug[0], dug[1], dug[2]);
    assert!(lit(&s, dug));

    // A click lights it; flint and steel is then not used, a block is still placed.
    let clicked = [-2, -61, 0];
    ore(&mut s, clicked, "deepslate_redstone_ore");
    give(&mut s, id, "flint_and_steel", 1);
    s.use_item_on(id, 0, clicked[0], clicked[1], clicked[2], 1, [0.5, 1.0, 0.5], false);
    assert!(lit(&s, clicked));
    assert_eq!(block(&s, [-2, -60, 0]), "air", "no fire on top");
    s.command_setblock(clicked, "deepslate_redstone_ore");
    give(&mut s, id, "stone", 1);
    s.use_item_on(id, 0, clicked[0], clicked[1], clicked[2], 1, [0.5, 1.0, 0.5], false);
    assert!(lit(&s, clicked));
    assert_eq!(block(&s, [-2, -60, 0]), "stone");
}

#[test]
fn mobs_and_boats_light_it() {
    let mut s = sim("ore_mob");
    let _watcher = join(&mut s, [8.5, -60.0, 8.5]);
    ore(&mut s, ORE, "redstone_ore");
    s.summon("pig", [0.5, -60.0, 0.5]).unwrap();
    let boat = [4, -61, 0];
    ore(&mut s, boat, "redstone_ore");
    s.summon("oak_boat", [4.5, -60.0, 0.5]).unwrap();
    for _ in 0..3 {
        s.tick_mobs();
    }
    assert!(lit(&s, ORE), "the pig");
    assert!(lit(&s, boat), "the boat");
}

#[test]
fn bedrock_shows_the_lit_ore_as_its_own_block() {
    use crate::data::{bedrock_block_hash, java_to_bedrock};
    let t = java_to_bedrock();
    for (java, bedrock) in [("redstone_ore", "redstone_ore"), ("deepslate_redstone_ore", "deepslate_redstone_ore")] {
        assert_eq!(t[st(java, &[("lit", "false")]) as usize], bedrock_block_hash(&format!("minecraft:{bedrock}")));
        assert_eq!(t[st(java, &[("lit", "true")]) as usize], bedrock_block_hash(&format!("minecraft:lit_{bedrock}")));
    }
}
