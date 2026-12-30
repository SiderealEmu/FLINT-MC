//! Coral out of water, sniffer eggs and sulfur springs (springs.rs, coral.rs).

use super::environment_tests::join;
use super::interact_tests::{B, block, give, tick_block_entities};
use super::redstone_tests::{TestSim, sim, stack};
use super::*;
use crate::game::effect;

/// Blocks and mobs, as in a tick of the server; `go` also ticks block entities.
fn run(s: &mut TestSim, n: u32) {
    for _ in 0..n {
        s.run(1);
    }
}

#[test]
fn coral_dies_on_dry_land() {
    let mut s = sim("coral_dry");
    s.command_setblock([0, -60, 0], "brain_coral_block");
    s.command_setblock([2, -60, 0], "brain_coral[waterlogged=false]");
    s.command_setblock([4, -60, 0], "tube_coral_fan[waterlogged=false]");
    s.command_setblock([6, -60, 0], "stone");
    s.command_setblock([6, -60, 1], "fire_coral_wall_fan[facing=south,waterlogged=false]");
    // A block of coral only looks for water when something next to it changes.
    s.command_setblock([0, -59, 0], "stone");
    run(&mut s, 59);
    assert_eq!(block(&s, [2, -60, 0]), "brain_coral[waterlogged=false]");
    run(&mut s, 45);
    assert_eq!(block(&s, [0, -60, 0]), "dead_brain_coral_block");
    assert_eq!(block(&s, [2, -60, 0]), "dead_brain_coral[waterlogged=false]");
    assert_eq!(block(&s, [4, -60, 0]), "dead_tube_coral_fan[waterlogged=false]");
    assert_eq!(block(&s, [6, -60, 1]), "dead_fire_coral_wall_fan[facing=south,waterlogged=false]");
    // In water it lives (and water runs out of it).
    s.command_setblock([12, -60, 0], "horn_coral[waterlogged=true]");
    run(&mut s, 105);
    assert_eq!(block(&s, [12, -60, 0]), "horn_coral[waterlogged=true]");
    // No floor, no coral.
    s.command_setblock([2, -61, 0], "air");
    assert_eq!(block(&s, [2, -60, 0]), "air");
}

#[test]
fn placed_coral_is_wet_only_in_water() {
    let mut s = sim("coral_placed");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 3.5]);
    for p in [[2, -60, 0], [1, -60, -1], [1, -60, 1]] {
        s.command_setblock(p, "stone"); // the water stays where it is
    }
    s.command_setblock([1, -60, 0], "water");
    for (name, x) in [("brain_coral", 0), ("fire_coral_block", 3), ("horn_coral", 1)] {
        give(&mut s, id, name, 1);
        s.use_item_on(id, 0, x, -61, 0, 1, [0.5, 1.0, 0.5], false);
    }
    assert_eq!(block(&s, [0, -60, 0]), "brain_coral[waterlogged=false]");
    assert_eq!(block(&s, [1, -60, 0]), "horn_coral[waterlogged=true]");
    assert_eq!(block(&s, [3, -60, 0]), "fire_coral_block");
    run(&mut s, 105);
    // The first stands next to the water, so it lives.
    assert_eq!(block(&s, [0, -60, 0]), "brain_coral[waterlogged=false]");
    assert_eq!(block(&s, [3, -60, 0]), "dead_fire_coral_block");
    // Falling water is full, that does for corals and conduits (and for no other block).
    for (name, x, wet) in [("horn_coral_fan", -2, true), ("conduit", 0, true), ("oak_slab", 2, false), ("horn_coral", 3, false)] {
        s.command_setblock([x, -60, 5], if name == "horn_coral" { "water[level=1]" } else { "water[level=8]" });
        give(&mut s, id, name, 1);
        s.use_item_on(id, 0, x, -61, 5, 1, [0.5, 1.0, 0.5], false);
        assert!(block(&s, [x, -60, 5]).contains(&format!("waterlogged={wet}")), "{name}: {}", block(&s, [x, -60, 5]));
    }
}

#[test]
fn sniffer_eggs_hatch() {
    let mut s = sim("sniffer_egg");
    s.command_setblock([0, -61, 0], "moss_block");
    s.command_setblock([0, -60, 0], "sniffer_egg");
    run(&mut s, 3999);
    assert_eq!(block(&s, [0, -60, 0]), "sniffer_egg[hatch=0]");
    run(&mut s, 302);
    assert_eq!(block(&s, [0, -60, 0]), "sniffer_egg[hatch=1]");
    run(&mut s, 4302);
    assert_eq!(block(&s, [0, -60, 0]), "sniffer_egg[hatch=2]");
    let snifflets = |s: &Sim| s.mobs.list.values().filter(|m| m.t.name == "sniffer" && m.is_baby()).count();
    assert_eq!(snifflets(&s), 0);
    run(&mut s, 4302);
    assert_eq!(block(&s, [0, -60, 0]), "air");
    assert_eq!(snifflets(&s), 1);
}

/// A one-block pool over potent sulfur over `below`.
fn spring(s: &mut TestSim, below: &str) {
    s.command_setblock([0, -61, 0], below);
    s.command_setblock(B, "potent_sulfur");
    for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        s.command_setblock([x, -60, z], "glass");
        s.command_setblock([x, -59, z], "glass");
    }
    assert_eq!(block(s, B), "potent_sulfur[potent_sulfur_state=dry]");
    s.command_setblock([0, -59, 0], "water");
}

fn go(s: &mut TestSim, n: u32) {
    for _ in 0..n {
        s.run(1);
        s.tick_mobs();
        s.tick_entities();
        s.tick += 1;
        tick_block_entities(s);
    }
}

#[test]
fn gas_makes_dizzy() {
    let mut s = sim("spring_gas");
    spring(&mut s, "stone");
    assert_eq!(block(&s, B), "potent_sulfur[potent_sulfur_state=wet]");
    let (id, _rx) = join(&mut s, [0.5, -59.2, 0.5]);
    go(&mut s, 11);
    let e = s.players[&id].effect(effect::NAUSEA).expect("dizzy").clone();
    assert!(e.ambient && e.duration > 60);
    // The water gone, the spring is dry.
    s.command_setblock([0, -59, 0], "air");
    assert_eq!(block(&s, B), "potent_sulfur[potent_sulfur_state=dry]");
}

#[test]
fn springs_over_magma_erupt_now_and_then() {
    let mut s = sim("spring_magma");
    spring(&mut s, "magma_block");
    let state = |s: &Sim| registry().prop(s.world.get_block(0, -60, 0), "potent_sulfur_state").unwrap().to_string();
    assert_eq!(state(&s), "dormant");
    let mut spans = vec![(state(&s), 0u32)];
    for _ in 0..1600 {
        go(&mut s, 1);
        let now = state(&s);
        if spans.last().unwrap().0 != now {
            spans.push((now, 0));
        }
        spans.last_mut().unwrap().1 += 1;
    }
    assert!(spans.len() >= 4, "{spans:?}");
    for (what, ticks) in &spans[1..spans.len() - 1] {
        // Always the same for one spring.
        assert_eq!(ticks % 20, 0);
        assert!(if what == "erupting" { (20..=40).contains(ticks) } else { (300..=600).contains(ticks) }, "{spans:?}");
    }
}

/// An eruption without water above (only a strict `/setblock` or a structure makes one) ends at the next full second.
/// (Looked at on vanilla.)
#[test]
fn eruptions_without_water_end_at_once() {
    let mut s = sim("spring_no_water");
    // (Apart: one that changes has those beside it look, and find no water.)
    for x in 0..8 {
        s.console_command(&format!("setblock {} -58 0 potent_sulfur[potent_sulfur_state=erupting] strict", x * 2), false);
    }
    go(&mut s, 21);
    let states: Vec<_> = (0..8).map(|x| registry().prop(s.world.get_block(x * 2, -58, 0), "potent_sulfur_state").unwrap()).collect();
    assert_eq!(states, ["dormant"; 8]);
}

#[test]
fn springs_over_lava_throw_things() {
    let mut s = sim("spring_lava");
    s.rules.set("spawn_mobs", 0);
    let (_, _rx) = join(&mut s, [9.5, -60.0, 0.5]); // mobs live near players
    spring(&mut s, "lava");
    assert_eq!(block(&s, B), "potent_sulfur[potent_sulfur_state=continuous]");
    let pig = s.summon("pig", [0.5, -58.0, 0.5]).unwrap();
    s.spawn_entity([0.5, -58.0, 0.5], [0.0; 3], Body::Item { stack: stack("stone", 1), pickup_delay: 0 });
    let mut top = -60.0f64;
    let mut item = -60.0f64;
    for _ in 0..60 {
        go(&mut s, 1);
        // It may come down beside the spring and die of the fall.
        top = top.max(s.mobs.list.get(&pig).map_or(top, |m| m.pos[1]));
        item = item.max(s.entities.values().map(|e| e.pos[1]).fold(-60.0, f64::max));
    }
    assert!((-55.0..-49.0).contains(&top), "{top}");
    assert!((-55.0..-49.0).contains(&item), "{item}");
}

/// A Bedrock client has to be told that a geyser lifts its player, Java's sees it.
#[test]
fn a_geyser_lifts_bedrock_players() {
    use crate::game::blockfx::{Drive, Fx};
    let mut s = sim("spring_lift");
    let (id, mut rx) = join(&mut s, [0.5, -58.0, 0.5]);
    spring(&mut s, "lava");
    let mut lifted = |s: &mut TestSim, set: fn(&mut Player)| {
        set(s.players.get_mut(&id).unwrap());
        while rx.try_recv().is_ok() {}
        go(s, 3);
        std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(**e, Event::Fx(Fx::Driven { by: Drive::Geyser, ticks: 100 }))).count()
    };
    assert_eq!(lifted(&mut s, |_| {}), 0);
    assert_eq!(lifted(&mut s, |p| p.snap.edition = crate::game::Edition::Bedrock), 3);
    assert_eq!(lifted(&mut s, |p| p.snap.pos.x += 3.0), 0);
}
