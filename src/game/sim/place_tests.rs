//! Where a block from the hand goes and which way it turns, held to vanilla by
//! tools/parity/use_fuzz.py (random right clicks).

use super::redstone_tests::sim;
use super::update::*;
use super::*;

const P0: P = [0, -58, 0];

fn state(spec: &str) -> u16 {
    super::redstone_tests::parse_state(spec).0
}

/// What the item `item` puts down, clicked on `face` of the block at [`P0`] at `cursor`, by one
/// who looks along `yaw` and `pitch`.
fn put(s: &Sim, item: &str, face: u8, cursor: [f32; 3], [yaw, pitch]: [f32; 2]) -> Vec<(P, u16)> {
    let i = items::item(items::item_id(item).unwrap());
    let c = place::Ctx { x: P0[0], y: P0[1], z: P0[2], face, cursor, yaw, pitch, sneaking: false };
    place::place(&s.world, &c, i.block, i.wall_block, item).into_iter().flatten().map(|(x, y, z, st)| ([x, y, z], st)).collect()
}

/// Sets blocks around [`P0`] as they are.
fn around(s: &mut Sim, blocks: &[([i32; 3], &str)]) {
    for (d, spec) in blocks {
        s.set_block_flags([P0[0] + d[0], P0[1] + d[1], P0[2] + d[2]], state(spec), fl::CLIENTS | fl::KNOWN_SHAPE | fl::SKIP_ON_PLACE);
    }
}

/// A block that takes the clicked block's place goes by the face clicked all the same.
#[test]
fn into_grass_and_seagrass() {
    let mut s = sim("place-replaced");
    around(&mut s, &[([0, -1, 0], "dirt"), ([0, 0, 0], "short_grass")]);
    let mid = [0.5, 0.5, 0.5];
    let one = |s: &Sim, item: &str, face: u8, y: f32| put(s, item, face, [0.5, y, 0.5], [0.0, 10.0])[0];
    assert_eq!(one(&s, "oak_log", SOUTH, 0.5), (P0, state("oak_log[axis=z]")));
    assert_eq!(one(&s, "lightning_rod", DOWN, 0.5), (P0, state("lightning_rod[facing=down]")));
    assert_eq!(one(&s, "oak_slab", DOWN, 0.3), (P0, state("oak_slab[type=top]")));
    assert_eq!(one(&s, "oak_slab", NORTH, 1.0), (P0, state("oak_slab[type=top]")));
    assert_eq!(one(&s, "oak_stairs", NORTH, 0.7), (P0, state("oak_stairs[facing=south,half=top]")));
    // A trapdoor in the grass has no wall to hang on.
    assert_eq!(one(&s, "oak_trapdoor", NORTH, 0.2), (P0, state("oak_trapdoor[facing=north,half=top]")));
    assert_eq!(one(&s, "hopper", EAST, 0.5), (P0, state("hopper[facing=west]")));
    // What was in water is in water.
    around(&mut s, &[([0, 0, 0], "seagrass")]);
    assert_eq!(put(&s, "oak_slab", UP, mid, [0.0, 10.0]), [(P0, state("oak_slab[waterlogged=true]"))]);
    assert_eq!(put(&s, "mangrove_propagule", UP, mid, [0.0, 10.0]), [(P0, state("mangrove_propagule[age=4,waterlogged=true]"))]);
    around(&mut s, &[([0, -1, 0], "clay"), ([0, 1, 0], "water")]);
    let halves = put(&s, "small_dripleaf", UP, mid, [0.0, 10.0]);
    assert!(halves.len() == 2 && halves.iter().all(|h| registry().prop(h.1, "waterlogged") == Some("true")), "{halves:?}");
}

/// Heads need something behind them on a wall, else they stand; lanterns hang or stand by
/// where one looks; no ladder goes in front of a ladder.
#[test]
fn walls_and_ceilings() {
    let mut s = sim("place-walls");
    let mid = [0.5, 0.5, 0.5];
    around(&mut s, &[([0, -1, 0], "stone"), ([0, 0, 0], "short_grass")]);
    assert_eq!(put(&s, "player_head", NORTH, mid, [0.0, 5.0]), [(P0, state("player_head"))]);
    around(&mut s, &[([0, 0, -1], "glass_pane")]);
    assert_eq!(put(&s, "player_head", NORTH, mid, [0.0, 5.0]), [(P0, state("player_wall_head[facing=south]"))]);
    // A torch takes any wall before the ground when one looks along the ground.
    around(&mut s, &[([0, 0, -1], "stone")]);
    assert_eq!(put(&s, "torch", NORTH, mid, [0.0, 5.0]), [(P0, state("wall_torch[facing=south]"))]);
    around(&mut s, &[([0, 1, 0], "stone")]);
    assert_eq!(put(&s, "lantern", NORTH, mid, [0.0, -5.0]), [(P0, state("lantern[hanging=true]"))]);
    assert_eq!(put(&s, "lantern", NORTH, mid, [0.0, 5.0]), [(P0, state("lantern"))]);
    around(&mut s, &[([0, 0, 0], "ladder[facing=north]"), ([0, 0, -1], "air"), ([1, 0, -1], "stone")]);
    assert_eq!(put(&s, "ladder", NORTH, mid, [0.0, 5.0]), []);
    // Lichen with a face in the air takes no other face.
    around(&mut s, &[([0, 0, 0], "resin_clump[east=true]"), ([1, 0, 0], "air")]);
    assert_eq!(put(&s, "resin_clump", UP, mid, [0.0, 80.0]), []);
    around(&mut s, &[([1, 0, 0], "stone")]);
    assert_eq!(put(&s, "resin_clump", UP, mid, [0.0, 80.0]), [(P0, state("resin_clump[east=true,down=true]"))]);
    // It takes the place of a sculk vein, and sits on the side of deep snow.
    around(&mut s, &[([0, 0, 0], "sculk_vein[north=true]")]);
    assert_eq!(put(&s, "glow_lichen", UP, mid, [0.0, 80.0]), [(P0, state("glow_lichen[down=true]"))]);
    around(&mut s, &[([0, 0, 0], "snow[layers=8]"), ([1, 0, 0], "air")]);
    assert_eq!(put(&s, "sculk_vein", EAST, mid, [0.0, 80.0]), [([1, -58, 0], state("sculk_vein[west=true]"))]);
}

/// A door's hinge goes by the spot in the block where the door comes to stand, and by the
/// weight of the walls before the door beside it; a chest beside half a double chest stays single.
#[test]
fn doors_and_chests() {
    let mut s = sim("place-doors");
    around(&mut s, &[([0, 0, 0], "stone"), ([1, -1, 0], "stone")]);
    let hinge = |s: &Sim, x: f32| registry().prop(put(s, "oak_door", EAST, [x, 0.5, 0.5], [180.0, 0.0])[0].1, "hinge").unwrap();
    around(&mut s, &[([2, 0, 0], "stone"), ([0, 1, 0], "stone"), ([2, 1, 0], "stone")]);
    assert_eq!(hinge(&s, 1.0), "left");
    around(&mut s, &[([0, 1, 0], "air"), ([0, 0, 0], "oak_door[facing=north,half=lower]")]);
    assert_eq!(hinge(&s, 1.0), "right");
    around(&mut s, &[([0, 0, 0], "chest[facing=north,type=right]"), ([1, 0, 0], "air"), ([2, 0, 0], "air")]);
    assert_eq!(put(&s, "chest", WEST, [0.0, 0.5, 0.5], [0.0, 0.0]), [([-1, -58, 0], state("chest[facing=north]"))]);
}

/// Scaffolding against a wall that has scaffolding in front goes on top of that.
#[test]
fn scaffolding_beside_a_wall() {
    let mut s = sim("place-scaffold");
    around(&mut s, &[([0, 0, 0], "stone"), ([1, -1, 0], "stone"), ([1, 0, 0], "scaffolding[distance=0]"), ([1, 1, 0], "seagrass")]);
    let got = put(&s, "scaffolding", EAST, [1.0, 0.5, 0.5], [0.0, 0.0]);
    assert_eq!(got, [([1, -57, 0], state("scaffolding[distance=0,waterlogged=true]"))]);
}

/// `/data get block` tells the fields vanilla always writes, also of a block just placed.
#[test]
fn data_of_fresh_blocks() {
    let mut s = sim("place-data");
    for (block, key) in [("spawner", "MaxNearbyEntities"), ("oak_sign", "front_text"), ("vault", "config"), ("end_gateway", "Age"), ("test_block", "mode"), ("test_instance_block", "data")] {
        s.set_block_flags(P0, state(block), fl::ALL);
        assert!(s.block_entity_data(P0).is_some_and(|c| c.get(key).is_some()), "{block}");
    }
}

/// A shield in the other hand makes an axe wait for a sneaking click, honeycomb not; a shovel
/// puts out a campfire, but not while sneaking; no block breaks by a debug stick, and shears
/// wear on flowers.
#[test]
fn tools_on_blocks() {
    use super::redstone_tests::stack;
    let mut s = sim("place-tools");
    let (id, _rx) = super::environment_tests::join(&mut s, [2.5, -58.0, 0.5]);
    let click = |s: &mut Sim, block: &str, main: &str, off: &str, sneaking: bool| {
        s.set_block_flags(P0, state(block), fl::ALL);
        let p = s.players.get_mut(&id).unwrap();
        let slot = p.inv.selected;
        p.inv.set(slot, stack(main, 1));
        p.inv.set(inventory::OFFHAND, stack(off, 1));
        s.use_item_on(id, 0, P0[0], P0[1], P0[2], UP, [0.5, 1.0, 0.5], sneaking);
        s.bs(P0)
    };
    assert_eq!(click(&mut s, "oak_log", "iron_axe", "shield", false), state("oak_log"));
    assert_eq!(click(&mut s, "oak_log", "iron_axe", "shield", true), state("stripped_oak_log"));
    assert_eq!(click(&mut s, "copper_block", "honeycomb", "shield", false), state("waxed_copper_block"));
    assert_eq!(click(&mut s, "campfire[lit=true]", "iron_shovel", "air", true), state("campfire[lit=true]"));
    assert_eq!(click(&mut s, "campfire[lit=true]", "iron_shovel", "air", false), state("campfire[lit=false]"));
    let dig = |s: &mut Sim, block: &str, tool: &str| {
        s.set_block_flags(P0, state(block), fl::CLIENTS | fl::KNOWN_SHAPE | fl::SKIP_ON_PLACE);
        let p = s.players.get_mut(&id).unwrap();
        let slot = p.inv.selected;
        p.inv.set(slot, stack(tool, 1));
        s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
        (s.bs(P0), s.players[&id].inv.held().damage())
    };
    assert_eq!(dig(&mut s, "dandelion", "debug_stick"), (state("dandelion"), 0));
    assert_eq!(dig(&mut s, "dandelion", "shears"), (ids::AIR, 1));
    assert_eq!(dig(&mut s, "dandelion", "iron_pickaxe"), (ids::AIR, 0));
}
