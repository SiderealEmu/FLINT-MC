//! What blocks give off by themselves because a plugin said so: who is shown it, where, and until
//! when. On the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::data::blocks::registry;
use crate::game::command_out::CmdEvent;
use crate::game::mob::decor::moving;
use crate::game::turn;
use crate::plugin::content::tests::with_test_blocks;
use crate::plugin::{BlockEffect, Dimension, GivenOff, GivenParticles, GivenSound, Host, Location, StructureBlock, Vec3, effects::Effects};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn vec([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn particles(particle: &str, at: [f64; 3], every: u32) -> BlockEffect {
    let what = GivenParticles { particle: particle.into(), count: 1, spread: vec([0.0; 3]), speed: 0.0 };
    BlockEffect { what: GivenOff::Particles(what), at: vec(at), every }
}

fn sound(sound: &str, every: u32) -> BlockEffect {
    BlockEffect { what: GivenOff::Sound(GivenSound { sound: sound.into(), volume: 1.0, pitch: 1.0 }), at: vec([0.5; 3]), every }
}

const NOTHING: [Vec<[f64; 3]>; 2] = [Vec::new(), Vec::new()];

/// Where a player was shown particles, and where they heard sounds, since the last time.
fn seen(rx: &mut Rx) -> [Vec<[f64; 3]>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::Cmd(e) => match &**e {
                CmdEvent::Particle { pos, .. } => out[0].push(*pos),
                CmdEvent::Sound { pos, .. } => out[1].push(*pos),
                _ => {}
            },
            _ => {}
        }
    }
    out
}

fn run(s: &mut TestSim, line: &str) {
    s.console_command(line, false);
}

/// So many ticks go by, for the plugins too.
fn pass(s: &mut TestSim, ticks: u32) {
    for _ in 0..ticks {
        s.tick += 1;
        s.run(1);
        s.plugin_tick();
    }
}

#[test]
fn whoever_is_near_is_shown_what_blocks_give_off() {
    let mut s = sim("effects_near");
    let (_, mut near) = join(&mut s, [4.5, -60.0, 0.5]);
    let (_, mut further) = join(&mut s, [24.5, -60.0, 0.5]);
    let (_, mut far) = join(&mut s, [64.5, -60.0, 0.5]);
    let give = vec![particles("minecraft:flame", [0.5, 1.0, 0.5], 1), sound("minecraft:block.fire.ambient", 2)];
    s.set_block_effects("pit", "minecraft:gold_block", give).unwrap();
    pass(&mut s, 5);
    assert_eq!(seen(&mut near), NOTHING, "there is no such block yet");

    // Whatever puts it there: it is found within a second.
    run(&mut s, "setblock 1 -60 0 gold_block");
    pass(&mut s, 20);
    seen(&mut near);
    seen(&mut further);
    pass(&mut s, 200);
    let [flames, sounds] = seen(&mut near);
    assert_eq!(flames, vec![[1.5, -59.0, 0.5]; 200], "one each tick");
    assert!((60..=140).contains(&sounds.len()) && sounds[0] == [1.5, -59.5, 0.5], "about every other tick: {}", sounds.len());
    let [flames, sounds] = seen(&mut further);
    assert!((20..=90).contains(&flames.len()), "a quarter of them further away: {}", flames.len());
    assert_eq!(sounds.len(), 0, "out of earshot");
    assert_eq!(seen(&mut far), NOTHING);

    // Gone with the block, at once.
    run(&mut s, "setblock 1 -60 0 air");
    seen(&mut near);
    pass(&mut s, 5);
    assert_eq!(seen(&mut near), NOTHING);

    // And with the plugin.
    run(&mut s, "setblock 1 -60 0 gold_block");
    pass(&mut s, 25);
    assert!(!seen(&mut near)[0].is_empty());
    s.plugin_gone("pit");
    pass(&mut s, 25);
    assert_eq!(seen(&mut near), NOTHING);
}

#[test]
fn a_block_says_which_of_its_states_give_something_off() {
    let mut s = sim("effects_states");
    let (_, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    s.set_block_effects("pit", "redstone_lamp[lit=true]", vec![particles("minecraft:end_rod", [0.5; 3], 1)]).unwrap();
    run(&mut s, "setblock 1 -60 0 redstone_lamp");
    pass(&mut s, 25);
    assert!(seen(&mut rx)[0].is_empty());
    run(&mut s, "setblock 1 -61 0 redstone_block");
    pass(&mut s, 25);
    assert!(!seen(&mut rx)[0].is_empty());
    // The same words again: something else, or nothing.
    s.set_block_effects("pit", "redstone_lamp[lit=true]", vec![sound("block.note_block.hat", 1)]).unwrap();
    pass(&mut s, 5);
    let [shown, heard] = seen(&mut rx);
    assert_eq!((shown.len(), heard.len()), (0, 5));
    s.set_block_effects("pit", "redstone_lamp[lit=true]", vec![]).unwrap();
    assert!(!s.plugins.effects.any());
}

/// A hundred torches do not fill a player's line.
#[test]
fn nobody_is_shown_too_many_at_once() {
    let mut s = sim("effects_many");
    let (_, mut rx) = join(&mut s, [4.5, -60.0, 4.5]);
    s.set_block_effects("pit", "minecraft:gold_block", vec![particles("minecraft:flame", [0.5, 1.0, 0.5], 1)]).unwrap();
    run(&mut s, "fill 0 -60 0 9 -60 9 gold_block");
    pass(&mut s, 1);
    seen(&mut rx);
    pass(&mut s, 10);
    let [flames, _] = seen(&mut rx);
    assert_eq!(flames.len(), 120);
    let places = std::collections::BTreeSet::from_iter(flames.iter().map(|p| (p[0] as i32, p[2] as i32)));
    assert!(places.len() > 40, "not always the same ones: {}", places.len());
}

#[test]
fn they_turn_with_the_block() {
    let _content = with_test_blocks();
    let mut effects = Effects::default();
    // Out of its front, a bit to the left of who looks at it (east of the middle), and near the top.
    let way = GivenParticles { particle: "flame".into(), count: 0, spread: vec([0.0, 0.1, -1.0]), speed: 0.1 };
    effects.set("pit", "dispenser", vec![BlockEffect { what: GivenOff::Particles(way), at: vec([0.75, 0.875, 0.0]), every: 1 }]).unwrap();
    let mut shown = |state: u16| match effects.of(state)[0].event([10, 20, 30], 0) {
        CmdEvent::Particle { pos, delta, .. } => ([pos[0] - 10.0, pos[1] - 20.0, pos[2] - 30.0], delta),
        _ => panic!(),
    };
    for (facing, at, way) in [
        ("north", [0.75, 0.875, 0.0], [0.0, 0.1, -1.0]),
        ("east", [1.0, 0.875, 0.75], [1.0, 0.1, 0.0]),
        ("south", [0.25, 0.875, 1.0], [0.0, 0.1, 1.0]),
        ("west", [0.0, 0.875, 0.25], [-1.0, 0.1, 0.0]),
        // (Its top looks to the south when its front looks up, and to the north when it looks down.)
        ("up", [0.75, 1.0, 0.875], [0.0, 1.0, 0.1]),
        ("down", [0.75, 0.0, 0.125], [0.0, -1.0, -0.1]),
    ] {
        assert_eq!(shown(st("dispenser", &[("facing", facing)])), (at, way), "{facing}");
    }
    effects.set("pit", "oak_log", vec![particles("flame", [0.5, 1.0, 0.5], 1)]).unwrap();
    for (axis, top) in [("y", [0.5, 1.0, 0.5]), ("x", [1.0, 0.5, 0.5]), ("z", [0.5, 0.5, 0.0])] {
        let CmdEvent::Particle { pos, .. } = effects.of(st("oak_log", &[("axis", axis)]))[0].event([0; 3], 0) else { panic!() };
        assert_eq!(pos, top, "{axis}");
    }
}

/// The flame of a torch that leans from a wall is where vanilla's is.
#[test]
fn the_flame_goes_with_a_leaning_torch() {
    let _content = with_test_blocks();
    let r = registry();
    let torch =
        r.blocks.iter().find(|b| crate::data::items::block_extra(r.block_index(b.base)).class == crate::data::items::TORCH).expect("a torch of a plugin");
    let mut effects = Effects::default();
    effects.set("pit", &torch.id(), vec![particles("flame", [0.5, 0.7, 0.5], 1)]).unwrap();
    for (facing, at) in [("up", [0.5, 0.7, 0.5]), ("north", [0.5, 0.92, 0.77]), ("east", [0.23, 0.92, 0.5])] {
        let CmdEvent::Particle { pos, .. } = effects.of(st(torch.name, &[("facing", facing)]))[0].event([0; 3], 0) else { panic!() };
        assert!((0..3).all(|i| (pos[i] - at[i]).abs() < 1e-9), "{facing}: {pos:?}");
    }
}

#[test]
fn what_cannot_be_is_refused() {
    let mut effects = Effects::default();
    let flame = || vec![particles("flame", [0.5; 3], 1)];
    let mut why = |blocks: &str, what: Vec<BlockEffect>| effects.set("pit", blocks, what).unwrap_err();
    assert_eq!(why("nugget_block", flame()), "there is no block nugget_block");
    assert_eq!(why("minecraft:air", flame()), "minecraft:air gives nothing off");
    assert_eq!(why("redstone_lamp[lit=yes]", flame()), "no block is ever redstone_lamp[lit=yes]");
    assert_eq!(why("redstone_lamp[lit]", flame()), "\"lit\" in redstone_lamp[lit] says no value");
    assert_eq!(why("redstone_lamp[lit=true", flame()), "there is no ] at the end of redstone_lamp[lit=true");
    assert_eq!(why("stone", vec![particles("flames", [0.5; 3], 1)]), "unknown particle flames: did you mean minecraft:flame?");
    assert_eq!(why("stone", vec![particles("flame", [0.5; 3], 0)]), "an effect comes once in 1 to 72000 ticks, not 0");
    assert_eq!(why("stone", vec![particles("flame", [0.5, 9.0, 0.5], 1)]), "an effect is at most 4 blocks from the middle of its block");
    assert_eq!(why("stone", vec![particles("flame", [f64::NAN, 1.0, 0.5], 1)]), "an effect is at most 4 blocks from the middle of its block");
    assert_eq!(why("stone", vec![sound("a horn", 1)]), "\"a horn\" is no id of a sound (such as minecraft:block.fire.ambient)");
    assert_eq!(why("stone", (0..17).flat_map(|_| flame()).collect()), "17 effects are more than the 16 that blocks can have");
    assert!(!effects.any());
}

/// On a structure a block gives it off where it is, turned as the structure is.
#[test]
fn moving_structures_take_it_along() {
    let mut s = sim("effects_ship");
    let (_, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    let smoke = GivenParticles { particle: "smoke".into(), count: 0, spread: vec([0.0, 0.0, -1.0]), speed: 0.1 };
    let out_of_the_front = BlockEffect { what: GivenOff::Particles(smoke), at: vec([0.5, 0.5, 0.0]), every: 1 };
    s.set_block_effects("pit", "furnace", vec![out_of_the_front]).unwrap();
    let blocks = [(0, "minecraft:stone"), (2, "minecraft:furnace[facing=north]")].map(|(x, block)| StructureBlock { x, y: 0, z: 0, block: block.into() });
    let ship = s.spawn_structure(&blocks, Location { dimension: Dimension::Overworld, x: 0.5, y: -55.0, z: 0.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    pass(&mut s, 8);
    let ways = |rx: &mut Rx| {
        let told = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| match &*e {
            Event::Cmd(e) => match &**e {
                CmdEvent::Particle { pos, delta, .. } => Some((pos.map(|v| (v * 100.0).round() / 100.0), delta.map(|v| v.round()))),
                _ => None,
            },
            _ => None,
        });
        told.collect::<Vec<_>>()
    };
    let shown = ways(&mut rx);
    assert!(!shown.is_empty() && shown.iter().all(|s| *s == ([2.5, -55.0, 0.0], [0.0, 0.0, -1.0])), "{shown:?}");
    // A quarter turn about the upright axis: what was in the east is in the north, and looks to the west.
    moving::of_mut(s.mobs.list.get_mut(&ship).unwrap()).unwrap().turn = turn::about([0.0, 1.0, 0.0], 90.0).unwrap();
    pass(&mut s, 8);
    let shown = ways(&mut rx);
    assert!(!shown.is_empty() && shown.iter().all(|s| *s == ([0.0, -55.0, -1.5], [-1.0, 0.0, 0.0])), "{shown:?}");
}
