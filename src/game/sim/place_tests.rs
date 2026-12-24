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

/// A vine with all its faces gives way to the far half of a bed all the same.
#[test]
fn a_bed_into_a_vine() {
    let mut s = sim("place-bed-vine");
    around(&mut s, &[([0, -1, 0], "stone"), ([0, -1, -1], "stone"), ([0, 0, 0], "vine[east=true,north=true,south=true,up=true,west=true]")]);
    let halves = put(&s, "red_bed", 2, [0.5, 0.5, 0.0], [0.0, 10.0]);
    assert_eq!(halves.len(), 2, "{halves:?}");
    assert!(halves.iter().any(|h| h.0 == P0));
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

/// What a click tells the clicker and one who stands by (tools/parity/hear_fuzz.py): a door goes
/// into water under a sculk vein, a trapdoor that its neighbours shut again is heard to open
/// first, the open screen closes before the next one opens, and a lectern without its book
/// closes at once.
#[test]
fn what_clicks_say() {
    use super::redstone_tests::stack;
    type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;
    let mut s = sim("place-said");
    let (id, mut rx) = super::environment_tests::join(&mut s, [2.5, -58.0, 0.5]);
    let (_, mut near) = super::environment_tests::join(&mut s, [3.5, -58.0, 0.5]);
    let click = |s: &mut Sim, item: &str| {
        let p = s.players.get_mut(&id).unwrap();
        let slot = p.inv.selected;
        p.inv.set(slot, stack(item, 1));
        s.use_item_on(id, 0, P0[0], P0[1], P0[2], EAST, [1.0, 0.5, 0.5], false);
    };
    let sounds = |rx: &mut Rx| -> Vec<&'static str> {
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::Sound { java, .. } = *e { Some(java) } else { None }).collect()
    };
    let screens = |rx: &mut Rx| -> Vec<(bool, u8)> {
        let one = |e: Arc<Event>| match &*e {
            Event::OpenScreen { window, .. } | Event::Fx(crate::game::blockfx::Fx::OpenLectern { window, .. }) => Some((true, *window)),
            Event::ScreenClosed { window } => Some((false, *window)),
            _ => None,
        };
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(one).collect()
    };
    around(&mut s, &[([0, -1, 0], "stone"), ([0, 0, 0], "water"), ([-1, 1, 0], "stone"), ([0, 1, 0], "sculk_vein[west=true,waterlogged=true]")]);
    click(&mut s, "oak_door");
    assert_eq!([s.bs(P0), s.bs(rel(P0, UP))].map(|b| registry().block_of(b).name), ["oak_door"; 2]);

    // Lichen that falls off the trapdoor tells it that no power is near.
    around(&mut s, &[([0, 1, 0], "air"), ([0, -1, 0], "glow_lichen[up=true]"), ([0, 0, 0], "acacia_trapdoor[powered=true]")]);
    sounds(&mut near);
    click(&mut s, "nether_wart");
    let heard: Vec<_> = sounds(&mut near).into_iter().filter(|j| j.contains("trapdoor")).collect();
    assert_eq!(heard, ["block.wooden_trapdoor.close", "block.wooden_trapdoor.open"]);

    around(&mut s, &[([0, 0, 0], "crafting_table")]);
    screens(&mut rx);
    click(&mut s, "stick");
    click(&mut s, "stick");
    let said = screens(&mut rx);
    assert!(matches!(said[..], [(true, a), (false, b), (true, _)] if a == b), "{said:?}");
    around(&mut s, &[([0, 0, 0], "lectern[has_book=true]")]);
    click(&mut s, "stick");
    s.check_screens();
    let said = screens(&mut rx);
    assert!(matches!(said[..], [(false, _), (true, a), (false, b)] if a == b), "{said:?}");
}

/// A mob from an egg stands on what is in its own block, however wide it is
/// (`EntityType.getYOffset`): a sniffer beside a wall does not stand on the wall.
#[test]
fn wide_mobs_from_eggs() {
    let mut s = sim("place-eggs");
    around(&mut s, &[([0, -1, 0], "stone"), ([0, 0, 0], "oak_slab"), ([-1, 0, 0], "stone"), ([-1, 1, 0], "stone")]);
    let at = |s: &mut Sim, egg: &str, below: bool| {
        let id = s.spawn_from_egg(&super::redstone_tests::stack(egg, 1), P0, mob::SpawnReason::SpawnItemUse, true, below, None).unwrap();
        s.mobs.list.get(&id).unwrap().pos[1]
    };
    assert_eq!(at(&mut s, "sniffer_spawn_egg", false), P0[1] as f64 + 0.5);
    s.set_block_flags(P0, ids::AIR, fl::CLIENTS);
    assert_eq!(at(&mut s, "panda_spawn_egg", false), P0[1] as f64);
    // On top of a fence: what is under the block counts too.
    around(&mut s, &[([0, -1, 0], "oak_fence")]);
    assert_eq!(at(&mut s, "pig_spawn_egg", true), P0[1] as f64 + 0.5);
}

/// `ServerPlayerGameMode`: digging goes on when the block changes under the tool (ore lights up),
/// and what the client finished too early breaks when it is due, though the next block is dug by
/// then.
#[test]
fn digging_goes_on() {
    use super::redstone_tests::stack;
    let mut s = sim("place-dig");
    let (id, mut rx) = super::environment_tests::join(&mut s, [2.5, -58.0, 0.5]);
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack("iron_pickaxe", 1));
    let next = rel(P0, UP);
    around(&mut s, &[([0, 0, 0], "redstone_ore"), ([0, 1, 0], "stone")]);
    let wait = |s: &mut Sim, n: u32| {
        for _ in 0..n {
            s.tick += 1;
            s.dig_tick(id);
        }
    };
    // Redstone ore with an iron pickaxe takes 15 ticks, stone 8.
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    assert_eq!(s.bs(P0), state("redstone_ore[lit=true]"));
    wait(&mut s, 5);
    s.dig(id, Dig::Finish, P0[0], P0[1], P0[2]);
    assert_eq!(s.bs(P0), state("redstone_ore[lit=true]"), "too early");
    s.dig(id, Dig::Start, next[0], next[1], next[2]);
    wait(&mut s, 8);
    assert_eq!(s.bs(P0), state("redstone_ore[lit=true]"));
    wait(&mut s, 2);
    assert_eq!(s.bs(P0), ids::AIR);
    assert_eq!(s.bs(next), state("stone"));
    s.dig(id, Dig::Finish, next[0], next[1], next[2]);
    assert_eq!(s.bs(next), ids::AIR);
    // What breaks at one blow in between leaves the dig where it was, counted anew; the dust
    // still flies from the side that was hit.
    around(&mut s, &[([0, 0, 0], "stone"), ([1, 0, 0], "torch")]);
    s.dig_side(id, Dig::Start, P0[0], P0[1], P0[2], 3);
    wait(&mut s, 5);
    s.dig_side(id, Dig::Start, P0[0] + 1, P0[1], P0[2], 5);
    let d = s.players[&id].dig.as_ref().expect("goes on");
    assert_eq!(([d.x, d.y, d.z], d.face, d.start), (P0, 3, s.tick));
    s.dig(id, Dig::Abort, P0[0], P0[1], P0[2]);
    // Sand that lands is drawn at once by Java clients.
    around(&mut s, &[([0, 0, 0], "stone")]);
    s.set_block_flags([P0[0], P0[1] + 3, P0[2]], state("sand"), fl::ALL);
    while rx.try_recv().is_ok() {}
    super::falling_tests::step(&mut s, 20);
    let top = rel(P0, UP);
    let sand = state("sand");
    assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, Event::FallsLanded(l) if l.iter().any(|l| (l.at, l.state) == (top, sand)))));
    // A block that cannot be broken goes back to the client.
    around(&mut s, &[([0, 0, 0], "stone")]);
    s.players.get_mut(&id).unwrap().gamemode = 2;
    while rx.try_recv().is_ok() {}
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    let back = std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(*e, Event::BlockChanged { x, y, z, .. } if [x, y, z] == P0));
    assert!(back && s.players[&id].dig.is_none());
}

/// `ServerLevel.destroyBlockProgress` and `Block.playerDestroy`: cracks count on past the ninth
/// stage where nobody says the block is through, and are told less than 32 blocks around; only
/// what the tool is right for makes hungry; whoever has gone far away can still give up.
#[test]
fn digging_makes_cracks_and_hungry() {
    use super::redstone_tests::stack;
    let mut s = sim("place-cracks");
    let (id, _rx) = super::environment_tests::join(&mut s, [2.5, -58.0, 0.5]);
    let (_near, mut near) = super::environment_tests::join(&mut s, [20.5, -58.0, 0.5]);
    let (_far, mut far) = super::environment_tests::join(&mut s, [40.5, -58.0, 0.5]);
    let mut cracks = |s: &mut Sim, n: u32| {
        for _ in 0..n {
            s.tick += 1;
            s.dig_tick(id);
        }
        assert!(!std::iter::from_fn(|| far.try_recv().ok()).any(|e| matches!(*e, Event::BreakProgress { stage: 0.., .. })));
        std::iter::from_fn(|| near.try_recv().ok()).filter_map(|e| if let Event::BreakProgress { stage, .. } = *e { Some(stage) } else { None }).collect::<Vec<i8>>()
    };
    let hold = |s: &mut Sim, item: &str| {
        let p = s.players.get_mut(&id).unwrap();
        let slot = p.inv.selected;
        p.inv.set(slot, stack(item, 1));
        p.exhaustion = 0.0;
    };
    // Stone with a stone pickaxe takes 11.25 ticks.
    around(&mut s, &[([0, 0, 0], "stone")]);
    hold(&mut s, "stone_pickaxe");
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    assert_eq!(cracks(&mut s, 14), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]);
    s.dig(id, Dig::Finish, P0[0], P0[1], P0[2]);
    assert_eq!(cracks(&mut s, 1), [-1]);
    assert_eq!((s.bs(P0), s.players[&id].exhaustion), (ids::AIR, 0.005));
    // With the wrong tool it breaks all the same, for nothing.
    around(&mut s, &[([0, 0, 0], "stone")]);
    hold(&mut s, "stick");
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    cracks(&mut s, 150);
    s.dig(id, Dig::Finish, P0[0], P0[1], P0[2]);
    assert_eq!((s.bs(P0), s.players[&id].exhaustion), (ids::AIR, 0.0));
    around(&mut s, &[([0, 0, 0], "stone")]);
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    s.players.get_mut(&id).unwrap().snap.pos.x += 20.0;
    s.dig(id, Dig::Abort, P0[0], P0[1], P0[2]);
    assert!(s.players[&id].dig.is_none());
}

/// A Bedrock game goes on to the next block and only then says that it gave up the first, which
/// does not end the new dig; and what it has dug before a jump still counts.
#[test]
fn bedrock_games_go_on_to_the_next_block() {
    let mut s = sim("place-dig-on");
    let (id, mut rx) = super::environment_tests::join(&mut s, [2.5, -58.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.players.get_mut(&id).unwrap().snap.pos.on_ground = true;
    let up = rel(P0, UP);
    around(&mut s, &[([0, 0, 0], "oak_log"), ([0, 1, 0], "oak_log")]);
    let mut cracks = |s: &mut Sim, n: u32| {
        for _ in 0..n {
            s.tick += 1;
            s.dig_tick(id);
        }
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::BreakProgress { y, stage, ticks, .. } = *e { Some((y - P0[1], stage, ticks)) } else { None }).collect::<Vec<_>>()
    };
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    assert_eq!(cracks(&mut s, 7), [(0, 0, 60), (0, 1, 60)]);
    s.dig(id, Dig::Start, up[0], up[1], up[2]);
    s.dig(id, Dig::Abort, P0[0], P0[1], P0[2]);
    // 29 more ticks are half of it. A jump makes the pace slower, not what is done less.
    assert_eq!(cracks(&mut s, 30), [(1, 0, 60), (1, 1, 60), (1, 2, 60), (1, 3, 60), (1, 4, 60), (1, 5, 60)]);
    s.players.get_mut(&id).unwrap().snap.pos.on_ground = false;
    assert_eq!(cracks(&mut s, 2), [(1, 5, 300)]);
    s.players.get_mut(&id).unwrap().snap.pos.on_ground = true;
    assert_eq!(cracks(&mut s, 28), [(1, 5, 60), (1, 6, 60), (1, 7, 60), (1, 8, 60), (1, 9, 60)]);
    s.dig(id, Dig::Finish, up[0], up[1], up[2]);
    assert_eq!([s.bs(P0), s.bs(up)], [state("oak_log"), ids::AIR]);
}

/// Nothing goes on when a player digs where only their own game sees a block, and whoever has no
/// speed at all does not even break a flower.
#[test]
fn digging_what_is_not_there() {
    let mut s = sim("place-dig-air");
    let (id, _rx) = super::environment_tests::join(&mut s, [2.5, -58.0, 0.5]);
    around(&mut s, &[([0, 0, 0], "stone")]);
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    let air = rel(P0, UP);
    s.dig(id, Dig::Start, air[0], air[1], air[2]);
    assert_eq!(s.players[&id].dig.as_ref().map(|d| [d.x, d.y, d.z]), Some(air));
    s.tick += 1;
    s.dig_tick(id);
    assert!(s.players[&id].dig.is_none());
    around(&mut s, &[([0, -1, 0], "grass_block"), ([0, 0, 0], "allium")]);
    super::trigger_tests::run(&mut s, "attribute @p block_break_speed base set 0");
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    assert_eq!(s.bs(P0), state("allium"));
    super::trigger_tests::run(&mut s, "attribute @p block_break_speed base reset");
    s.dig(id, Dig::Start, P0[0], P0[1], P0[2]);
    assert_eq!(s.bs(P0), ids::AIR);
}
