//! Fences, walls and panes of plugins' own, in the game: what they go on to, what goes on to them,
//! and that they hold leads, as vanilla's do. (`data::blocks::TEST_FENCE`, `TEST_WALL` and
//! `TEST_PANE`, on the flat test world: grass top at y = -61.)

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{SIDES, TEST_FENCE, TEST_GATE, TEST_PANE, TEST_WALL, TEST_WINDOW};
use crate::plugin::content::{self, tests::with_test_blocks};

/// What a fence, wall or pane says of its four sides, clockwise from the north.
fn sides(s: &Sim, at: P) -> [&'static str; 4] {
    SIDES.map(|side| registry().prop(s.bs(at), side).unwrap_or("?"))
}

/// A player who holds some of a block, vanilla's or a plugin's, and places it on the ground at
/// some places, one after another.
fn place(s: &mut Sim, id: i32, block: &str, at: &[[i32; 2]]) {
    let stack = match content::get().unwrap().block(block) {
        Some(b) => content::get().unwrap().stack(&content::get().unwrap().items[b.item], 64),
        None => ItemStack::new(items::item_id(block).unwrap(), 64),
    };
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack);
    for &[x, z] in at {
        s.use_item_on(id, 0, x, -61, z, 1, [0.5, 1.0, 0.5], false);
        assert_eq!(registry().block_of(s.bs([x, -60, z])).name, block);
    }
}

#[test]
fn a_fence_of_a_plugin_joins_the_fences_of_its_kind() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_fence");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let (yes, no) = ("true", "false");
    let at = [0, -60, 5];
    place(&mut s, id, TEST_FENCE, &[[0, 5]]);
    assert_eq!(sides(&s, at), [no; 4]);
    // One of oak beside it joins it, and it that one; one of nether bricks does not, for this one
    // is of wood. Nor does a wall, while one more of its own does.
    place(&mut s, id, "oak_fence", &[[1, 5]]);
    assert_eq!((sides(&s, at), sides(&s, [1, -60, 5])), ([no, yes, no, no], [no, no, no, yes]));
    place(&mut s, id, "nether_brick_fence", &[[-1, 5]]);
    assert_eq!((sides(&s, at)[3], sides(&s, [-1, -60, 5])), (no, [no; 4]));
    place(&mut s, id, "cobblestone_wall", &[[0, 4]]);
    assert_eq!((sides(&s, at)[0], sides(&s, [0, -60, 4])), (no, ["none"; 4]));
    place(&mut s, id, TEST_FENCE, &[[0, 6]]);
    assert_eq!((sides(&s, at), sides(&s, [0, -60, 6])), ([no, yes, yes, no], [yes, no, no, no]));
    // A full block and a gate that stands across, and they let go of what is gone.
    s.set_block_flags([-1, -60, 5], st("stone", &[]), fl::ALL);
    s.set_block_flags([0, -60, 4], st(TEST_GATE, &[("facing", "east")]), fl::ALL);
    assert_eq!(sides(&s, at), [yes; 4]);
    s.set_block_flags([0, -60, 4], st(TEST_GATE, &[("facing", "south")]), fl::ALL);
    s.set_block_flags([1, -60, 5], ids::AIR, fl::ALL);
    assert_eq!(sides(&s, at), [no, no, yes, yes]);
    // It is too high to jump over, and what stands alone is as high as a block.
    let top = |s: &Sim, at: P| registry().shapes[registry().info(s.bs(at)).shape as usize].iter().map(|b| b[4]).fold(0.0, f32::max);
    assert_eq!(top(&s, at), 1.5);
    place(&mut s, id, TEST_FENCE, &[[5, 5]]);
    assert_eq!(top(&s, [5, -60, 5]), 1.0);
    // Water stands in one that is put into it.
    s.set_block_flags([5, -60, 8], crate::data::generated::WATER, fl::ALL);
    s.use_item_on(id, 0, 5, -61, 8, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((registry().block_of(s.bs([5, -60, 8])).name, registry().prop(s.bs([5, -60, 8]), "waterlogged")), (TEST_FENCE, Some(yes)));
}

#[test]
fn a_wall_of_a_plugin_is_a_wall() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_wall");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let at = [0, -60, 5];
    let up = |s: &Sim, at: P| registry().prop(s.bs(at), "up").unwrap();
    place(&mut s, id, TEST_WALL, &[[0, 5]]);
    assert_eq!((sides(&s, at), up(&s, at)), (["none"; 4], "true"));
    // Vanilla's walls join it, and it stands without a post in a straight row.
    place(&mut s, id, "cobblestone_wall", &[[1, 5]]);
    place(&mut s, id, TEST_WALL, &[[-1, 5]]);
    assert_eq!((sides(&s, at), up(&s, at)), (["none", "low", "none", "low"], "false"));
    assert_eq!((sides(&s, [1, -60, 5]), up(&s, [1, -60, 5])), (["none", "none", "none", "low"], "true"));
    // A block on top makes it tall, a torch gives it a post, and a wall above a wall as well.
    s.set_block_flags([0, -59, 5], st("stone", &[]), fl::ALL);
    assert_eq!((sides(&s, at), up(&s, at)), (["none", "tall", "none", "tall"], "false"));
    s.set_block_flags([0, -59, 5], st("torch", &[]), fl::ALL);
    assert_eq!((sides(&s, at), up(&s, at)), (["none", "low", "none", "low"], "true"));
    s.set_block_flags([0, -59, 5], ids::AIR, fl::ALL);
    s.set_block_flags([1, -59, 5], st(TEST_WALL, &[]), fl::ALL);
    assert_eq!(up(&s, [1, -60, 5]), "true");
    // Panes go on to it and it to them, and a gate beside it hangs lower.
    place(&mut s, id, "glass_pane", &[[0, 4]]);
    assert_eq!((sides(&s, at), sides(&s, [0, -60, 4])), (["low", "low", "none", "low"], ["false", "false", "true", "false"]));
    s.set_block_flags([0, -60, 6], st(TEST_GATE, &[("facing", "east")]), fl::ALL);
    assert_eq!((sides(&s, at)[2], registry().prop(s.bs([0, -60, 6]), "in_wall")), ("low", Some("true")));
}

#[test]
fn a_pane_of_a_plugin_joins_panes_walls_and_blocks() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_pane");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let (yes, no) = ("true", "false");
    let at = [0, -60, 5];
    place(&mut s, id, TEST_PANE, &[[0, 5]]);
    place(&mut s, id, "glass_pane", &[[1, 5]]);
    place(&mut s, id, TEST_WALL, &[[-1, 5]]);
    place(&mut s, id, "oak_fence", &[[0, 4]]);
    place(&mut s, id, TEST_WINDOW, &[[0, 6]]);
    assert_eq!(sides(&s, at), [no, yes, yes, yes], "a fence it does not join");
    assert_eq!((sides(&s, [1, -60, 5]), sides(&s, [-1, -60, 5])), ([no, no, no, yes], ["none", "low", "none", "none"]));
    // It falls to what digs it, with nothing in the hand, and drops itself.
    s.entities.clear();
    s.destroy_block_world(at, true, 512);
    s.run(1);
    let c = content::get().unwrap();
    let drops: Vec<String> =
        s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { c.of(stack).map(|i| i.id.clone()) } else { None }).collect();
    assert_eq!((drops, sides(&s, [1, -60, 5])), (vec![TEST_PANE.to_string()], [no; 4]));
}

/// A structure that is turned takes the sides of its fences with it, and mirrored ones as well.
#[test]
fn turned_structures_turn_the_sides() {
    use crate::world::worldgen::structure::piece::{Mirror, Rotation, mirror_state, rotate_state};
    let _content = with_test_blocks();
    let r = registry();
    let of = |s: u16| SIDES.map(|side| r.prop(s, side).unwrap());
    let fence = st(TEST_FENCE, &[("north", "true"), ("east", "true")]);
    assert_eq!(of(rotate_state(fence, Rotation::Cw90)), ["false", "true", "true", "false"]);
    let wall = st(TEST_WALL, &[("north", "low"), ("east", "tall"), ("up", "true")]);
    let turned = rotate_state(wall, Rotation::Cw180);
    assert_eq!((of(turned), r.block_of(turned).name, r.prop(turned, "up")), (["none", "none", "low", "tall"], TEST_WALL, Some("true")));
    let pane = st(TEST_PANE, &[("north", "true"), ("waterlogged", "true")]);
    let mirrored = mirror_state(pane, Mirror::LeftRight);
    assert_eq!((of(mirrored), r.prop(mirrored, "waterlogged")), (["false", "false", "true", "false"], Some("true")));
}

/// What the rest of the game goes by: leads, pistons, fire, water, and the ids Bedrock knows them
/// by, which say nothing of the water.
#[test]
fn the_game_takes_them_for_vanillas() {
    use crate::data::behavior;
    let _content = with_test_blocks();
    let r = registry();
    let ties = |name: &str| crate::game::mob::decor::knot::is_fence(st(name, &[]));
    assert_eq!([TEST_FENCE, TEST_WALL, TEST_PANE].map(ties), [true, false, false]);
    let bedrock = crate::data::java_to_bedrock();
    for (name, like, looks) in [(TEST_FENCE, "oak_fence", 16), (TEST_WALL, "cobblestone_wall", 162), (TEST_PANE, "iron_bars", 16)] {
        let (ours, theirs) = (r.block(name).unwrap(), r.block(like).unwrap());
        for (a, b) in (ours.base..ours.base + ours.state_count()).zip(theirs.base..) {
            assert_eq!((behavior::push(a), r.info(a).dampening), (behavior::push(b), r.info(b).dampening));
        }
        let of = |b: u16| (behavior::ignite_odds(b), behavior::burn_odds(b), behavior::liquid_container(b));
        assert_eq!(of(r.block_index(ours.base)), of(r.block_index(theirs.base)), "{name}");
        let ids: std::collections::BTreeSet<u32> = (ours.base..ours.base + ours.state_count()).map(|s| bedrock[s as usize]).collect();
        assert_eq!(ids.len(), looks, "{name}");
    }
}
