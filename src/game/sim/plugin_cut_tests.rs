//! Stairs and slabs of plugins' own, in the game: placed, joined at corners, laid two in one
//! place, filled with water and dug as vanilla's are. (`data::blocks::TEST_STAIRS` and
//! `TEST_HALVES`, on the flat test world: grass top at y = -61.)

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{TEST_HALVES, TEST_STAIRS};
use crate::game::turn::{Quarter, about, turn_state};
use crate::plugin::content::{self, tests::with_test_blocks};

/// A creative player who looks a way and holds some of a plugin block.
fn builder(s: &mut Sim, block: &str, gamemode: u8, count: u8) -> i32 {
    let c = content::get().unwrap();
    let (id, _rx) = join(s, [0.5, -60.0, 8.5]);
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = gamemode;
    let slot = p.inv.selected;
    p.inv.set(slot, c.stack(&c.items[c.block(block).unwrap().item], count));
    id
}

fn look(s: &mut Sim, id: i32, yaw: f32) {
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.yaw, p.snap.pos.pitch) = (yaw, 20.0);
}

/// What a block says of itself.
fn says(s: &Sim, at: [i32; 3], names: &[&str]) -> Vec<&'static str> {
    names.iter().map(|k| registry().prop(s.bs(at), k).unwrap_or("?")).collect()
}

#[test]
fn stairs_of_a_plugin_stand_and_join_as_vanillas_do() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_stairs");
    let id = builder(&mut s, TEST_STAIRS, 1, 8);
    let of = ["facing", "half", "shape", "waterlogged"];
    // They go up away from the player, on the ground and against the lower half of a side.
    look(&mut s, id, 180.0);
    s.use_item_on(id, 0, 0, -61, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(registry().block_of(s.bs([0, -60, 5])).name, TEST_STAIRS);
    assert_eq!(says(&s, [0, -60, 5], &of), ["north", "bottom", "straight", "false"]);
    // Against the upper half they hang upside down.
    s.set_block_flags([3, -59, 5], st("stone", &[]), fl::ALL);
    look(&mut s, id, -90.0);
    s.use_item_on(id, 0, 3, -59, 5, 4, [0.0, 0.8, 0.5], false);
    assert_eq!(says(&s, [2, -59, 5], &of), ["east", "top", "straight", "false"]);
    // Vanilla's stairs make corners with them, and they with vanilla's.
    for (at, facing) in [([10, -60, 10], "north"), ([20, -60, 20], "north")] {
        let ours = at[0] == 10;
        let (first, second) = if ours { (TEST_STAIRS, "oak_stairs") } else { ("oak_stairs", TEST_STAIRS) };
        s.set_block_flags(at, st(first, &[("facing", facing), ("half", "bottom")]), fl::ALL);
        s.set_block_flags([at[0], at[1], at[2] - 1], st(second, &[("facing", "west"), ("half", "bottom")]), fl::ALL);
        s.run(2);
        assert_eq!(says(&s, at, &["shape"]), ["outer_left"], "{first} beside {second}");
        s.set_block_flags([at[0], at[1], at[2] - 1], ids::AIR, fl::ALL);
        s.run(2);
        assert_eq!(says(&s, at, &["shape"]), ["straight"]);
    }
    // Commands and what turns structures know their states.
    s.console_command(&format!("setblock 30 -60 30 {TEST_STAIRS}[facing=west,half=top,waterlogged=true]"), false);
    assert_eq!(says(&s, [30, -60, 30], &of), ["west", "top", "straight", "true"]);
    let (ours, oak) = (st(TEST_STAIRS, &[("facing", "east"), ("half", "bottom")]), st("oak_stairs", &[("facing", "east"), ("half", "bottom")]));
    let props = |state: u16| registry().props(state).collect::<Vec<_>>();
    for (axis, degrees) in [([0.0, 1.0, 0.0], 90.0), ([0.0, 1.0, 0.0], 180.0), ([1.0, 0.0, 0.0], 90.0), ([0.0, 0.0, 1.0], 180.0)] {
        let q = Quarter::nearest(about(axis, degrees).unwrap());
        assert_eq!(props(turn_state(ours, q)), props(turn_state(oak, q)), "{axis:?} {degrees}");
    }
    // A mob and an item stand on the step, not on a full block's top.
    s.set_block_flags([-6, -60, 0], st(TEST_STAIRS, &[("facing", "north"), ("half", "bottom")]), fl::ALL);
    for z in [0.25, 0.75] {
        s.console_command(&format!("summon item -5.5 -58 {z} {{Item:{{id:\"minecraft:stone\",count:1}},PickupDelay:100}}"), false);
    }
    for _ in 0..30 {
        s.tick += 1;
        s.tick_entities();
    }
    let mut heights: Vec<f64> =
        s.entities.values().filter(|e| matches!(e.body, Body::Item { .. })).map(|e| (e.pos[1] + 60.0) * 100.0).map(f64::round).collect();
    heights.sort_by(f64::total_cmp);
    assert_eq!(heights, [50.0, 100.0]);
}

#[test]
fn two_slabs_of_a_plugin_fill_a_place() {
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let mut s = sim("plugin_slabs");
    let id = builder(&mut s, TEST_HALVES, 0, 8);
    let held = |s: &Sim| s.players[&id].inv.held().count;
    let slab = |kind| st(TEST_HALVES, &[("type", kind), ("waterlogged", "false")]);
    look(&mut s, id, 180.0);
    // One on the ground, and a second on top of it in the same place.
    s.use_item_on(id, 0, 0, -61, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((s.bs([0, -60, 5]), held(&s)), (slab("bottom"), 7));
    s.use_item_on(id, 0, 0, -60, 5, 1, [0.5, 0.5, 0.5], false);
    assert_eq!((s.bs([0, -60, 5]), s.bs([0, -59, 5]), held(&s)), (slab("double"), ids::AIR, 6));
    // Below a block it goes to the upper half, and vanilla's slab does not join it.
    s.set_block_flags([2, -58, 5], st("stone", &[]), fl::ALL);
    s.use_item_on(id, 0, 2, -58, 5, 0, [0.5, 0.0, 0.5], false);
    assert_eq!((s.bs([2, -59, 5]), held(&s)), (slab("top"), 5));
    let stone = ItemStack::new(items::item_id("stone_slab").unwrap(), 2);
    let p = s.players.get_mut(&id).unwrap();
    let ours = std::mem::replace(&mut p.inv.slots[p.inv.selected], stone);
    s.use_item_on(id, 0, 2, -59, 5, 0, [0.5, 0.5, 0.5], false);
    assert_eq!((s.bs([2, -59, 5]), registry().block_of(s.bs([2, -60, 5])).name), (slab("top"), "stone_slab"));
    let p = s.players.get_mut(&id).unwrap();
    p.inv.slots[p.inv.selected] = ours;
    // Placed into water it keeps the water, and two of them leave no room for it.
    s.set_block_flags([4, -61, 5], crate::data::generated::WATER, fl::ALL);
    s.use_item_on(id, 0, 4, -62, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(s.bs([4, -61, 5]), st(TEST_HALVES, &[("type", "bottom"), ("waterlogged", "true")]));
    s.use_item_on(id, 0, 4, -61, 5, 1, [0.5, 0.5, 0.5], false);
    assert_eq!(s.bs([4, -61, 5]), slab("double"));

    // A single one drops one, two drop a stack of two.
    let mut count = |at: [i32; 3]| {
        s.destroy_block_world(at, true, 512);
        let mut stacks = Vec::new();
        s.entities.retain(|_, e| match &e.body {
            Body::Item { stack, .. } => {
                assert_eq!(c.of(stack).map(|i| i.id.as_str()), Some(TEST_HALVES));
                stacks.push(stack.count);
                false
            }
            _ => true,
        });
        stacks
    };
    assert_eq!((count([2, -59, 5]), count([0, -60, 5])), (vec![1], vec![2]));
}

/// Redstone and light take them for what vanilla's are: two slabs in one place are a solid
/// block, stairs and one slab are not.
#[test]
fn light_and_redstone_go_by_the_half_that_is_there() {
    let _content = with_test_blocks();
    let reg = registry();
    let of = |name: &str, props: &[(&str, &'static str)]| {
        let s = st(name, props);
        (conductor(s), reg.info(s).dampening, crate::data::outlines::boxes(s, [0; 3]).count())
    };
    assert_eq!(of(TEST_HALVES, &[("type", "double")]), of("stone_slab", &[("type", "double")]));
    assert_eq!(of(TEST_HALVES, &[("type", "double")]), (true, 15, 1));
    assert_eq!(of(TEST_HALVES, &[("type", "top")]), (false, 0, 1));
    assert_eq!(of(TEST_STAIRS, &[("shape", "inner_left")]), of("oak_stairs", &[("shape", "inner_left")]));
    // To a Bedrock player each state is one of its own, but for the water.
    let bedrock = crate::data::java_to_bedrock();
    let ids: std::collections::BTreeSet<u32> =
        reg.block(TEST_STAIRS).map(|b| (b.base..b.base + b.state_count()).map(|s| bedrock[s as usize]).collect()).unwrap();
    assert_eq!(ids.len(), 40);
}

/// A structure that is placed turned or mirrored turns the plugins' blocks in it too.
#[test]
fn structures_turn_the_blocks_of_plugins() {
    use crate::data::blocks::{TEST_AXLE, TEST_CRATE, TEST_PLANKS};
    use crate::world::worldgen::structure::piece::{Mirror, Rotation, mirror_state, rotate_state};
    let stairs = |facing, shape| st(TEST_STAIRS, &[("facing", facing), ("shape", shape)]);
    let krate = |facing| st(TEST_CRATE, &[("facing", facing)]);
    let axle = |axis| st(TEST_AXLE, &[("axis", axis)]);
    assert_eq!(rotate_state(stairs("north", "inner_left"), Rotation::Cw90), stairs("east", "inner_left"));
    assert_eq!(mirror_state(stairs("north", "inner_left"), Mirror::LeftRight), stairs("south", "inner_right"));
    assert_eq!(rotate_state(krate("east"), Rotation::Ccw90), krate("north"));
    assert_eq!((rotate_state(krate("up"), Rotation::Cw180), mirror_state(krate("west"), Mirror::FrontBack)), (krate("up"), krate("east")));
    assert_eq!((rotate_state(axle("x"), Rotation::Cw90), rotate_state(axle("z"), Rotation::Cw180)), (axle("z"), axle("z")));
    assert_eq!(rotate_state(st(TEST_PLANKS, &[]), Rotation::Cw90), st(TEST_PLANKS, &[]));
}
