//! Ladders, chains, lanterns and boards on walls of plugins' own, in the game: where they may hang,
//! what becomes of them when that goes, who climbs in them and what they sound like.
//! (`data::blocks::{TEST_LADDER, TEST_CHAIN, TEST_LANTERN, TEST_PANEL, TEST_VINE}`, on the flat test
//! world: grass top at y = -61.)

use super::environment_tests::join;
use super::interact_tests::{block, drain, items_on_ground};
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{TEST_CHAIN, TEST_LADDER, TEST_LANTERN, TEST_PANEL, TEST_VINE};
use crate::game::mob::blocks::climbable;
use crate::plugin::content::{self, tests::with_test_blocks};

/// The faces of a block one clicks on.
const UP: u8 = 1;
const DOWN: u8 = 0;
const NORTH: u8 = 2;
const SOUTH: u8 = 3;
const EAST: u8 = 5;

/// A player who holds some of a plugin's block and uses it on a face of the block at `on`.
pub(super) fn hang(s: &mut Sim, id: i32, name: &str, on: P, face: u8) {
    let c = content::get().unwrap();
    let stack = c.stack(&c.items[c.block(name).unwrap().item], 64);
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack);
    let sneaking = p.env.sneaking;
    s.use_item_on(id, 0, on[0], on[1], on[2], face, [0.5; 3], sneaking);
}

/// The plugin items that lie around, which are cleared away.
pub(super) fn dropped(s: &mut Sim) -> Vec<String> {
    let c = content::get().unwrap();
    let id = |e: &Entity| if let Body::Item { stack, .. } = &e.body { c.of(stack).map(|i| i.id.clone()) } else { None };
    let all = s.entities.values().filter_map(id).collect();
    s.entities.retain(|_, e| !matches!(e.body, Body::Item { .. }));
    all
}

#[test]
fn a_ladder_of_a_plugin_hangs_on_walls() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_ladder");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let (wall, at) = ([0, -59, 5], [0, -59, 6]);
    s.set_block_flags(wall, st("stone", &[]), fl::ALL);
    hang(&mut s, id, TEST_LADDER, wall, SOUTH);
    assert_eq!(block(&s, at), format!("{TEST_LADDER}[facing=south,waterlogged=false]"));
    assert!(climbable(s.bs(at)));
    assert!(registry().shapes[registry().info(s.bs(at)).shape as usize].is_empty(), "nobody bumps into it");
    // Not on the ground with no wall near, nor on the side of a pane.
    hang(&mut s, id, TEST_LADDER, [6, -61, 5], UP);
    assert_eq!(s.bs([6, -60, 5]), ids::AIR);
    s.set_block_flags([8, -60, 5], st("glass_pane", &[]), fl::ALL);
    hang(&mut s, id, TEST_LADDER, [8, -60, 5], SOUTH);
    assert_eq!(s.bs([8, -60, 6]), ids::AIR);
    // In water it stands in it, and it drops when its wall goes.
    s.set_block_flags([1, -59, 5], crate::data::generated::WATER, fl::ALL);
    hang(&mut s, id, TEST_LADDER, wall, EAST);
    assert_eq!(block(&s, [1, -59, 5]), format!("{TEST_LADDER}[facing=east,waterlogged=true]"));
    assert_eq!(items_on_ground(&s), []);
    s.set_block_flags(wall, ids::AIR, fl::ALL);
    s.run(2);
    assert_eq!((s.bs(at), registry().block_of(s.bs([1, -59, 5])).name), (ids::AIR, "water"));
    assert_eq!(dropped(&mut s), [TEST_LADDER, TEST_LADDER]);
}

#[test]
fn chains_and_lanterns_of_a_plugin_hang_as_vanillas_do() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_chain");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    // A chain lies along the face it is placed against, and needs nothing to hold on to.
    let beam = [0, -55, 5];
    s.set_block_flags(beam, st("stone", &[]), fl::ALL);
    hang(&mut s, id, TEST_CHAIN, beam, DOWN);
    hang(&mut s, id, TEST_CHAIN, [0, -56, 5], EAST);
    assert_eq!(block(&s, [0, -56, 5]), format!("{TEST_CHAIN}[axis=y,waterlogged=false]"));
    assert_eq!(block(&s, [1, -56, 5]), format!("{TEST_CHAIN}[axis=x,waterlogged=false]"));
    assert!(climbable(s.bs([0, -56, 5])) && !climbable(st("iron_chain", &[])), "this one says so");
    // A lantern hangs from it, and stands on the ground.
    hang(&mut s, id, TEST_LANTERN, [0, -56, 5], DOWN);
    hang(&mut s, id, TEST_LANTERN, [3, -61, 5], UP);
    let lantern = |hanging| format!("{TEST_LANTERN}[hanging={hanging},waterlogged=false]");
    assert_eq!((block(&s, [0, -57, 5]), block(&s, [3, -60, 5])), (lantern(true), lantern(false)));
    assert_eq!((registry().info(s.bs([3, -60, 5])).emission, climbable(s.bs([3, -60, 5]))), (4, false));
    // The beam goes, the chain stays; the chain goes, and the lantern with it.
    s.set_block_flags(beam, ids::AIR, fl::ALL);
    s.run(2);
    assert_eq!(block(&s, [0, -57, 5]), lantern(true));
    s.set_block_flags([0, -56, 5], ids::AIR, fl::ALL);
    s.run(2);
    assert_eq!((s.bs([0, -57, 5]), dropped(&mut s)), (ids::AIR, vec![TEST_LANTERN.to_string()]));
    // Nothing hangs in the air: beside a wall it finds no hold.
    s.set_block_flags([6, -58, 5], st("stone", &[]), fl::ALL);
    hang(&mut s, id, TEST_LANTERN, [6, -58, 5], EAST);
    assert_eq!(s.bs([7, -58, 5]), ids::AIR);
}

#[test]
fn a_board_of_a_plugin_hangs_on_a_wall_and_shows_what_it_is_told() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_panel");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let (wall, at) = ([0, -59, 5], [0, -59, 4]);
    s.set_block_flags(wall, st("chest", &[]), fl::ALL);
    // (Who sneaks does not open the chest.)
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    hang(&mut s, id, TEST_PANEL, wall, NORTH);
    let is = |shows: &str| format!("{TEST_PANEL}[facing=north,shows={shows},waterlogged=false]");
    assert_eq!(block(&s, at), is("low"), "on the front of a chest, which is no full block");
    // It is a thing at the wall, not a cube.
    let info = registry().info(s.bs(at));
    let boxes = &registry().shapes[info.shape as usize];
    assert!(!boxes.is_empty() && boxes.iter().all(|b| b[2] >= 11.0 / 16.0), "{boxes:?}");
    // It keeps its place when it shows something else, and lights up as it says.
    s.set_block_flags(at, st(TEST_PANEL, &[("facing", "north"), ("shows", "high")]), fl::ALL);
    s.run(2);
    assert_eq!((block(&s, at), registry().info(s.bs(at)).emission), (is("high"), 6));
    // Not on the ground, and it drops when the wall goes.
    hang(&mut s, id, TEST_PANEL, [6, -61, 5], UP);
    assert_eq!(s.bs([6, -60, 5]), ids::AIR);
    s.set_block_flags(wall, ids::AIR, fl::ALL);
    s.run(2);
    assert_eq!((s.bs(at), dropped(&mut s)), (ids::AIR, vec![TEST_PANEL.to_string()]));
}

#[test]
fn a_vine_of_a_plugin_is_climbed() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_vine");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.set_block_flags([0, -60, 5], st("oak_leaves", &[("persistent", "true")]), fl::ALL);
    hang(&mut s, id, TEST_VINE, [0, -60, 5], UP);
    hang(&mut s, id, TEST_VINE, [0, -59, 5], UP);
    assert_eq!((block(&s, [0, -59, 5]), block(&s, [0, -58, 5])), (TEST_VINE.to_string(), TEST_VINE.to_string()));
    assert!(climbable(s.bs([0, -58, 5])));
    // Whoever falls into it is not hurt by the fall before.
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = 0;
    p.snap.pos = Pos { x: 0.5, y: -58.0, z: 5.5, yaw: 0.0, pitch: 0.0, on_ground: false };
    p.fall_distance = 20.0;
    s.whole_player_tick(id);
    assert_eq!(s.players[&id].fall_distance, 0.0);
}

/// The sounds a block names itself, those it leaves out and the one it wants silent.
#[test]
fn blocks_of_plugins_have_sounds_of_their_own() {
    use crate::data::sounds::block_sounds;
    let _content = with_test_blocks();
    let own = block_sounds(st(TEST_LANTERN, &[("hanging", "true")])).unwrap();
    let iron = block_sounds(st("iron_block", &[])).unwrap();
    assert_eq!((own.break_sound, own.step, own.place, own.hit, own.fall), ("flint_test:clink", iron.step, iron.place, "", "block.bell.use"));
    assert_eq!((own.volume, own.pitch), (0.5, 1.2));
    assert_eq!(block_sounds(st(TEST_CHAIN, &[])).unwrap().break_sound, iron.break_sound, "one that says nothing");
    // Who places one hears it as it says: half as loud and higher.
    let mut s = sim("plugin_block_sounds");
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    drain(&mut rx);
    hang(&mut s, id, TEST_LANTERN, [0, -61, 0], UP);
    let heard = drain(&mut rx).iter().find_map(|e| match &**e {
        Event::Sound { java, volume, pitch, .. } => Some((*java, *volume, *pitch)),
        _ => None,
    });
    assert_eq!(heard, Some((iron.place, 0.75, 1.2 * 0.8)));
}
