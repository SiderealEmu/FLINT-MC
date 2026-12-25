//! Buttons, levers and torches of plugins' own, in the game: where they are put, what becomes of them
//! when that goes, what presses them and what they give power to.
//! (`data::blocks::{TEST_BUTTON, TEST_LEVER, TEST_TORCH}`, on the flat test world: grass top at y = -61.)

use super::environment_tests::join;
use super::interact_tests::{block, drain};
use super::plugin_hung_tests::{dropped, hang};
use super::projectile_block_tests::{launch, tick};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{TEST_BUTTON, TEST_LEVER, TEST_TORCH};
use crate::game::mob::types_gen::id as ty;
use crate::plugin::content::tests::with_test_blocks;

/// The faces of a block one clicks on.
const UP: u8 = 1;
const DOWN: u8 = 0;
const NORTH: u8 = 2;
const SOUTH: u8 = 3;
const EAST: u8 = 5;

type Received = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A builder in the test world, who looks north.
fn builder(name: &str) -> (TestSim, i32, Received) {
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [2.5, -60.0, 8.5]);
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = 1;
    p.snap.pos.yaw = 180.0;
    (s, id, rx)
}

/// A click with an empty hand.
fn click(s: &mut Sim, id: i32, on: P) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, ItemStack::EMPTY);
    s.eng.actor = Some(id);
    s.use_item_on(id, 0, on[0], on[1], on[2], SOUTH, [0.5; 3], false);
    s.eng.actor = None;
}

fn is(name: &str, face: &str, facing: &str, powered: bool) -> String {
    format!("{name}[face={face},facing={facing},powered={powered}]")
}

/// The sounds somebody was told of, by their names on Java.
fn heard(rx: &mut Received) -> Vec<&'static str> {
    drain(rx).iter().filter_map(|e| if let Event::Sound { java, .. } = &**e { Some(*java) } else { None }).collect()
}

#[test]
fn a_button_of_a_plugin_is_put_and_pressed_as_vanillas() {
    let _content = with_test_blocks();
    let (mut s, id, mut rx) = builder("plugin_button");
    // On a wall, on the floor and under a ceiling. Beside the wall there is a lamp.
    let (wall, at) = ([0, -59, 5], [0, -59, 6]);
    s.set_block_flags(wall, st("stone", &[]), fl::ALL);
    s.set_block_flags([-1, -59, 5], st("redstone_lamp", &[]), fl::ALL);
    hang(&mut s, id, TEST_BUTTON, wall, SOUTH);
    hang(&mut s, id, TEST_BUTTON, wall, DOWN);
    hang(&mut s, id, TEST_BUTTON, [3, -61, 5], UP);
    assert_eq!(block(&s, at), is(TEST_BUTTON, "wall", "south", false));
    assert_eq!(block(&s, [0, -60, 5]), is(TEST_BUTTON, "ceiling", "north", false));
    assert_eq!(block(&s, [3, -60, 5]), is(TEST_BUTTON, "floor", "north", false));
    assert!(registry().shapes[registry().info(s.bs(at)).shape as usize].is_empty(), "nobody bumps into it");
    // Pressed it gives power through the wall for a second and a half. The one who pressed it hears
    // that from the server: their game shows them a hook for a string.
    heard(&mut rx);
    click(&mut s, id, at);
    assert_eq!(block(&s, at), is(TEST_BUTTON, "wall", "south", true));
    assert!(heard(&mut rx).contains(&"block.wooden_button.click_on"));
    s.run(4);
    assert_eq!(block(&s, [-1, -59, 5]), "redstone_lamp[lit=true]");
    s.run(25);
    assert_eq!(block(&s, at), is(TEST_BUTTON, "wall", "south", true));
    s.run(10);
    assert_eq!((block(&s, at), block(&s, [-1, -59, 5])), (is(TEST_BUTTON, "wall", "south", false), "redstone_lamp[lit=false]".into()));
    // One on the floor is a button to the game too, which makes that sound by itself.
    heard(&mut rx);
    click(&mut s, id, [3, -60, 5]);
    assert_eq!((block(&s, [3, -60, 5]), heard(&mut rx).contains(&"block.wooden_button.click_on")), (is(TEST_BUTTON, "floor", "north", true), false));
    // They drop when what they are on goes.
    s.set_block_flags(wall, ids::AIR, fl::ALL);
    s.run(2);
    assert_eq!((s.bs(at), s.bs([0, -60, 5])), (ids::AIR, ids::AIR));
    assert_eq!(dropped(&mut s), [TEST_BUTTON, TEST_BUTTON]);
    // Not in the air.
    hang(&mut s, id, TEST_BUTTON, [9, -50, 5], UP);
    assert_eq!(s.bs([9, -49, 5]), ids::AIR);
}

#[test]
fn an_arrow_presses_a_button_of_a_plugin_and_water_washes_it_away() {
    let _content = with_test_blocks();
    let (mut s, id, _rx) = builder("plugin_button_arrow");
    let (wall, at) = ([0, -59, 5], [0, -59, 6]);
    s.set_block_flags(wall, st("stone", &[]), fl::ALL);
    hang(&mut s, id, TEST_BUTTON, wall, SOUTH);
    let arrow = launch(&mut s, ty::ARROW, [0.5, -58.5, 11.5], [0.0, 0.0, -1.0], 1.0);
    tick(&mut s, 70);
    assert_eq!(block(&s, at), is(TEST_BUTTON, "wall", "south", true), "as long as it sticks there");
    s.mobs.list.remove(&arrow);
    tick(&mut s, 31);
    assert_eq!(block(&s, at), is(TEST_BUTTON, "wall", "south", false));
    dropped(&mut s);
    s.set_block_flags([0, -59, 7], crate::data::generated::WATER, fl::ALL);
    s.run(12);
    assert_eq!((registry().block_of(s.bs(at)).name, dropped(&mut s)), ("water", vec![TEST_BUTTON.to_string()]));
    // Nor is one put into water.
    hang(&mut s, id, TEST_BUTTON, wall, SOUTH);
    assert!(!block(&s, at).contains("waterlogged"));
}

#[test]
fn a_lever_of_a_plugin_stays_as_it_is_put() {
    let _content = with_test_blocks();
    let (mut s, id, _rx) = builder("plugin_lever");
    let (wall, at) = ([0, -59, 5], [1, -59, 5]);
    s.set_block_flags(wall, st("stone", &[]), fl::ALL);
    s.set_block_flags([-1, -59, 5], st("redstone_lamp", &[]), fl::ALL);
    hang(&mut s, id, TEST_LEVER, wall, EAST);
    hang(&mut s, id, TEST_LEVER, [4, -61, 5], UP);
    assert_eq!((block(&s, at), block(&s, [4, -60, 5])), (is(TEST_LEVER, "wall", "east", false), is(TEST_LEVER, "floor", "north", false)));
    click(&mut s, id, at);
    s.run(100);
    assert_eq!((block(&s, at), block(&s, [-1, -59, 5])), (is(TEST_LEVER, "wall", "east", true), "redstone_lamp[lit=true]".into()));
    click(&mut s, id, at);
    s.run(8);
    assert_eq!((block(&s, at), block(&s, [-1, -59, 5])), (is(TEST_LEVER, "wall", "east", false), "redstone_lamp[lit=false]".into()));
    // Who breaks one that is on takes its power away.
    click(&mut s, id, at);
    s.run(4);
    s.set_block_flags(at, ids::AIR, fl::ALL);
    s.run(8);
    assert_eq!(block(&s, [-1, -59, 5]), "redstone_lamp[lit=false]");
}

#[test]
fn a_torch_of_a_plugin_stands_and_leans() {
    let _content = with_test_blocks();
    let (mut s, id, _rx) = builder("plugin_torch");
    let is = |facing: &str, lit: bool| format!("{TEST_TORCH}[facing={facing},lit={lit}]");
    let wall = [0, -59, 5];
    s.set_block_flags(wall, st("stone", &[]), fl::ALL);
    // On the ground, on a post, and on each side of a wall, where it leans away from it.
    hang(&mut s, id, TEST_TORCH, [4, -61, 5], UP);
    s.set_block_flags([6, -60, 5], st("oak_fence", &[]), fl::ALL);
    hang(&mut s, id, TEST_TORCH, [6, -60, 5], UP);
    hang(&mut s, id, TEST_TORCH, wall, SOUTH);
    hang(&mut s, id, TEST_TORCH, wall, NORTH);
    hang(&mut s, id, TEST_TORCH, wall, EAST);
    assert_eq!((block(&s, [4, -60, 5]), block(&s, [6, -59, 5])), (is("up", true), is("up", true)));
    assert_eq!([[0, -59, 6], [0, -59, 4], [1, -59, 5]].map(|p| block(&s, p)), ["south", "north", "east"].map(|f| is(f, true)));
    // Under a ceiling there is no place for one, but beside it there may be a wall.
    s.set_block_flags([9, -57, 5], st("stone", &[]), fl::ALL);
    hang(&mut s, id, TEST_TORCH, [9, -57, 5], DOWN);
    assert_eq!(s.bs([9, -58, 5]), ids::AIR);
    // Told that it is out it stays where it is, and gives no light.
    let at = [0, -59, 6];
    let light = |s: &Sim, p: P| registry().info(s.bs(p)).emission;
    assert_eq!(light(&s, at), 12);
    s.set_block_flags(at, st(TEST_TORCH, &[("facing", "south"), ("lit", "false")]), fl::ALL);
    s.run(2);
    assert_eq!((block(&s, at), light(&s, at)), (is("south", false), 0));
    // Its wall goes, or the ground, and it with that.
    s.set_block_flags(wall, ids::AIR, fl::ALL);
    s.set_block_flags([4, -61, 5], ids::AIR, fl::ALL);
    s.run(2);
    assert_eq!([at, [0, -59, 4], [1, -59, 5], [4, -60, 5]].map(|p| s.bs(p)), [ids::AIR; 4]);
    assert_eq!(dropped(&mut s), [TEST_TORCH; 4]);
    // Water washes it away.
    hang(&mut s, id, TEST_TORCH, [4, -61, 8], UP);
    s.set_block_flags([4, -60, 9], crate::data::generated::WATER, fl::ALL);
    s.run(12);
    assert_eq!((registry().block_of(s.bs([4, -60, 8])).name, dropped(&mut s)), ("water", vec![TEST_TORCH.to_string()]));
}
