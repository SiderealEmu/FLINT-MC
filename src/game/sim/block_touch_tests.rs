//! Placing, touching and breaking single blocks as vanilla does (found by tools/sweep_bot.py),
//! on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::interact_tests::{B, Rx, block, click, drain, give, held, items_on_ground, level_events, sounds, survival, with_player};
use super::redstone_tests::{TestSim, sim};
use super::update::*;
use super::*;

/// Look at the point `at` from where the player stands.
fn look(s: &mut Sim, id: i32, at: [f64; 3]) {
    let p = s.players.get_mut(&id).unwrap();
    let e = p.eye();
    let d = [at[0] - e[0], at[1] - e[1], at[2] - e[2]];
    p.snap.pos.yaw = (-d[0]).atan2(d[2]).to_degrees() as f32;
    p.snap.pos.pitch = (-d[1]).atan2(d[0].hypot(d[2])).to_degrees() as f32;
}

/// A pond of still water, one block deep, with a survival player beside it.
fn pond(name: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    for x in -1..=1 {
        for z in -1..=1 {
            s.command_setblock([x, -61, z], "water");
        }
    }
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 2.5]);
    survival(&mut s, id);
    look(&mut s, id, [0.5, -60.11, 0.5]);
    drain(&mut rx);
    (s, id, rx)
}

fn use_held(s: &mut Sim, id: i32) {
    s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
}

fn ticks(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.tick_projectiles();
        s.tick_player(id);
        s.send_block_changes();
    }
}

fn mobs_named(s: &Sim, name: &str) -> usize {
    s.mobs.list.values().filter(|m| m.t.name == name).count()
}

/// Place `item` from the hand on the block at `on`, on its face `face`.
fn place_at(s: &mut Sim, id: i32, item: &str, on: P, face: u8) {
    give(s, id, item, 2);
    s.use_item_on(id, 0, on[0], on[1], on[2], face, [0.5, 0.5, 0.5], false);
}

#[test]
fn lily_pads_and_frogspawn_go_on_still_water() {
    let (mut s, id, _rx) = pond("touch_lily");
    let top = [0, -60, 0];
    for item in ["lily_pad", "frogspawn"] {
        give(&mut s, id, item, 2);
        use_held(&mut s, id);
        assert_eq!(block(&s, top), item);
        assert_eq!(held(&s, id), (item, 1));
        s.command_setblock(top, "air");
        // Not on the ground.
        s.use_item_on(id, 0, 3, -61, 2, 1, [0.5, 1.0, 0.5], false);
        assert_eq!(block(&s, [3, -60, 2]), "air", "{item}");
    }
}

/// In adventure mode too: only `ItemStack.useOn` asks for `can_place_on`.
#[test]
fn lily_pads_are_put_down_in_adventure_mode() {
    let (mut s, id, _rx) = pond("touch_lily_adventure");
    s.players.get_mut(&id).unwrap().gamemode = 2;
    give(&mut s, id, "lily_pad", 2);
    use_held(&mut s, id);
    assert_eq!((block(&s, [0, -60, 0]).as_str(), held(&s, id)), ("lily_pad", ("lily_pad", 1)));
}

#[test]
fn a_bucket_under_water_takes_what_the_eyes_are_in() {
    let (mut s, id, _rx) = pond("touch_dive");
    let eyes = [0, -59, 2];
    s.command_setblock(eyes, "water");
    give(&mut s, id, "bucket", 1);
    use_held(&mut s, id);
    assert_eq!((block(&s, eyes).as_str(), held(&s, id)), ("air", ("water_bucket", 1)));
}

/// Into a slab, or beside it by somebody who sneaks.
#[test]
fn who_sneaks_pours_beside_a_block() {
    for sneaking in [false, true] {
        let (mut s, id, _rx) = pond(&format!("touch_pour_{sneaking}"));
        s.command_setblock([0, -60, 0], "stone_slab[type=bottom]");
        s.players.get_mut(&id).unwrap().env.sneaking = sneaking;
        look(&mut s, id, [0.5, -59.5, 0.5]);
        give(&mut s, id, "water_bucket", 1);
        use_held(&mut s, id);
        assert_eq!(held(&s, id), ("bucket", 1));
        assert_eq!(block(&s, [0, -60, 0]).contains("waterlogged=true"), !sneaking);
        assert_eq!(block(&s, [0, -59, 0]).starts_with("water"), sneaking);
    }
}

/// `block_interaction_range` counts for what looks for a block by itself.
#[test]
fn buckets_reach_as_far_as_the_player() {
    let (mut s, id, _rx) = pond("touch_reach");
    s.command_setblock([0, -60, -6], "water");
    look(&mut s, id, [0.5, -59.5, -5.5]);
    give(&mut s, id, "bucket", 1);
    use_held(&mut s, id);
    assert_eq!(held(&s, id), ("bucket", 1));
    s.players.get_mut(&id).unwrap().attr_values[crate::game::mob::types_gen::attr::BLOCK_INTERACTION_RANGE as usize] = 12.0;
    use_held(&mut s, id);
    assert_eq!(held(&s, id), ("water_bucket", 1));
}

#[test]
fn frogspawn_hatches_into_tadpoles() {
    let (mut s, _id, mut rx) = pond("touch_hatch");
    let top = [0, -60, 0];
    s.command_setblock(top, "frogspawn");
    let state = s.bs(top);
    s.frogspawn_tick(state, top);
    assert_eq!(block(&s, top), "air");
    let n = mobs_named(&s, "tadpole");
    assert!((2..=5).contains(&n), "{n}");
    assert!(sounds(&drain(&mut rx)).contains(&"block.frogspawn.hatch"));
}

#[test]
fn a_spawn_egg_works_on_still_water() {
    let (mut s, id, _rx) = pond("touch_egg");
    give(&mut s, id, "cod_spawn_egg", 2);
    use_held(&mut s, id);
    assert_eq!((mobs_named(&s, "cod"), held(&s, id)), (1, ("cod_spawn_egg", 1)));
    // Looking at the ground there is no water to use it on.
    look(&mut s, id, [3.5, -61.0, 2.5]);
    use_held(&mut s, id);
    assert_eq!(mobs_named(&s, "cod"), 1);
}

#[test]
fn placed_leaves_stay_and_know_their_log() {
    let (mut s, id, _rx) = with_player("touch_leaves", "oak_log");
    place_at(&mut s, id, "oak_leaves", B, 5);
    assert_eq!(block(&s, [1, -60, 0]), "oak_leaves[distance=1,persistent=true,waterlogged=false]");
}

#[test]
fn heads_look_the_way_the_player_does_and_feel_redstone() {
    let (mut s, id, _rx) = with_player("touch_heads", "stone");
    look(&mut s, id, [0.5, -58.5, 0.5]); // north
    place_at(&mut s, id, "piglin_head", B, 1);
    let at = [0, -59, 0];
    assert_eq!(block(&s, at), "piglin_head[powered=false,rotation=8]");
    s.command_setblock([1, -59, 0], "redstone_block");
    assert_eq!(block(&s, at), "piglin_head[powered=true,rotation=8]");
    s.command_setblock([1, -59, 0], "air");
    assert_eq!(block(&s, at), "piglin_head[powered=false,rotation=8]");
}

#[test]
fn hanging_signs_and_beds_mind_only_what_holds_them() {
    let (mut s, _id, _rx) = with_player("touch_support", "oak_hanging_sign");
    s.command_setblock([0, -59, 0], "stone");
    s.command_setblock(B, "oak_hanging_sign");
    // Something beside it or below it is nothing to it.
    for p in [[1, -60, 0], [0, -61, 0]] {
        s.command_setblock(p, "stone");
        s.command_setblock(p, "air");
    }
    assert!(block(&s, B).starts_with("oak_hanging_sign"));
    s.command_setblock([0, -59, 0], "air");
    assert_eq!(block(&s, B), "air");
    // Half a bed stands by itself, and leaves nothing.
    s.command_setblock(B, "red_bed[part=foot]");
    s.command_setblock([1, -60, 0], "stone");
    assert!(block(&s, B).starts_with("red_bed"));
}

#[test]
fn half_a_bed_leaves_nothing() {
    let (mut s, id, _rx) = with_player("touch_half_bed", "red_bed[part=foot,facing=north]");
    s.destroy_block(id, B[0], B[1], B[2]);
    assert_eq!(items_on_ground(&s), []);
    s.command_setblock([0, -60, -1], "red_bed[part=head,facing=north]");
    s.command_setblock(B, "red_bed[part=foot,facing=north]");
    s.destroy_block(id, B[0], B[1], B[2]);
    assert_eq!(items_on_ground(&s), [("red_bed", 1)]);
    assert_eq!(block(&s, [0, -60, -1]), "air");
}

#[test]
fn a_bell_falls_when_what_holds_it_goes() {
    let (mut s, id, _rx) = with_player("touch_bell", "stone");
    place_at(&mut s, id, "bell", B, 5);
    let at = [1, -60, 0];
    assert_eq!(block(&s, at), "bell[attachment=single_wall,facing=west,powered=false]");
    // A wall on the other side too.
    s.command_setblock([2, -60, 0], "stone");
    assert_eq!(block(&s, at), "bell[attachment=double_wall,facing=west,powered=false]");
    s.command_setblock([2, -60, 0], "air");
    assert_eq!(block(&s, at), "bell[attachment=single_wall,facing=west,powered=false]");
    s.command_setblock(B, "air");
    assert_eq!(block(&s, at), "air");
}

#[test]
fn water_plants_leave_their_water() {
    let (mut s, id, _rx) = with_player("touch_kelp", "air");
    for plant in ["kelp", "seagrass"] {
        s.set_block_flags(B, super::redstone_tests::st(plant, &[]), fl::CLIENTS);
        s.destroy_block(id, B[0], B[1], B[2]);
        assert_eq!(block(&s, B), "water[level=0]", "{plant}");
    }
}

#[test]
fn plants_that_need_a_place_are_not_put_anywhere() {
    let (mut s, id, _rx) = with_player("touch_plants", "stone");
    let top = [0, -59, 0];
    for item in ["kelp", "bamboo", "chorus_flower", "sugar_cane", "cactus", "seagrass", "small_dripleaf"] {
        place_at(&mut s, id, item, B, 1);
        assert_eq!((block(&s, top).as_str(), held(&s, id)), ("air", (item, 2)));
    }
    // Vines hang from below, twisting ones stand; both start at some age.
    place_at(&mut s, id, "twisting_vines", B, 1);
    assert!(block(&s, top).starts_with("twisting_vines[age="));
    s.command_setblock(top, "air");
    place_at(&mut s, id, "weeping_vines", B, 1);
    assert_eq!(block(&s, top), "air");
    // A vine that has all the sides there are takes no other: nothing is used up.
    for left in [1, 2] {
        place_at(&mut s, id, "vine", B, 5);
        assert!(block(&s, [1, -60, 0]).contains("east=false,north=false,south=false,up=false,west=true"));
        assert_eq!(held(&s, id), ("vine", left));
    }
}

#[test]
fn a_statue_takes_the_next_pose() {
    let (mut s, id, mut rx) = with_player("touch_statue", "copper_golem_statue[copper_golem_pose=standing]");
    give(&mut s, id, "stick", 0);
    for pose in ["sitting", "running", "star", "standing"] {
        drain(&mut rx);
        click(&mut s, id, B);
        assert_eq!(kind::value(s.bs(B), "copper_golem_pose"), Some(pose));
        assert_eq!(sounds(&drain(&mut rx)), ["entity.copper_golem_become_statue"]);
    }
    // Honeycomb waxes it as it stands; an axe takes the wax off, then wakes the golem.
    give(&mut s, id, "honeycomb", 1);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "waxed_copper_golem_statue[copper_golem_pose=standing,facing=north,waterlogged=false]");
    give(&mut s, id, "iron_axe", 1);
    click(&mut s, id, B);
    assert!(block(&s, B).starts_with("copper_golem_statue["));
    assert_eq!(mobs_named(&s, "copper_golem"), 0);
    click(&mut s, id, B);
    assert_eq!((block(&s, B).as_str(), mobs_named(&s, "copper_golem")), ("air", 1));
    assert_eq!(s.players[&id].inv.held().damage(), 2);
}

#[test]
fn a_dragon_egg_jumps_away_from_a_hand() {
    let (mut s, id, mut rx) = with_player("touch_dragon_egg", "dragon_egg");
    give(&mut s, id, "stick", 0);
    let find = |s: &Sim| {
        let mut l = Vec::new();
        for x in -16..=16 {
            for y in -64..=-50 {
                for z in -16..=16 {
                    if block(s, [x, y, z]) == "dragon_egg" {
                        l.push([x, y, z]);
                    }
                }
            }
        }
        l
    };
    drain(&mut rx);
    click(&mut s, id, B);
    let at = find(&s);
    assert_eq!(at.len(), 1);
    assert_ne!(at[0], B);
    let evs = drain(&mut rx);
    // Bedrock: how far back it is, each way, and which of the three are less than nothing.
    let trail = evs.iter().find_map(|e| match &**e {
        Event::LevelEvent { bedrock: 2010, data, .. } => Some(*data),
        _ => None,
    });
    let back = [0, 1, 2].map(|i| B[i] - at[0][i]);
    let less = back.map(|v| (v < 0) as i32);
    assert_eq!(trail, Some(back[0].abs() << 16 | back[1].abs() << 8 | back[2].abs() | (less[0] | less[1] << 1 | less[2] << 2) << 24));
    let e: Vec<_> = level_events(&evs).into_iter().filter(|e| e.0 == 2015).collect();
    assert_eq!(e, [(2015, (at[0][0] + 16) << 16 | (at[0][1] + 60 + 8) << 8 | (at[0][2] + 16))]);
    s.command_setblock(at[0], "air");
    // A punch does the same in survival; a creative player breaks it.
    s.command_setblock(B, "dragon_egg");
    s.dig(id, Dig::Start, B[0], B[1], B[2]);
    let at = find(&s);
    assert!(at.len() == 1 && at[0] != B);
    s.command_setblock(at[0], "air");
    // One that would have broken it at once mines the air it left: shears wear by that.
    give(&mut s, id, "shears", 1);
    for (speed, wear) in [(1, 0), (1024, 1)] {
        super::trigger_tests::run(&mut s, &format!("attribute @p block_break_speed base set {speed}"));
        s.command_setblock(B, "dragon_egg");
        s.dig(id, Dig::Start, B[0], B[1], B[2]);
        let at = find(&s);
        assert!(at.len() == 1 && at[0] != B);
        assert_eq!(s.players[&id].inv.held().damage(), wear);
        s.command_setblock(at[0], "air");
    }
    s.command_setblock(B, "dragon_egg");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.dig(id, Dig::Start, B[0], B[1], B[2]);
    assert_eq!(find(&s), Vec::<P>::new());
}

#[test]
fn digging_throws_particles() {
    let (mut s, id, mut rx) = with_player("touch_dig", "obsidian");
    drain(&mut rx);
    s.handle(ToGame::Dig { id, action: Dig::Start, x: B[0], y: B[1], z: B[2], face: 3, seq: 1 });
    ticks(&mut s, id, 8);
    let dug = |evs: Vec<Arc<Event>>| evs.iter().filter_map(|e| if let Event::Dug { face: 3, tick, .. } = **e { Some(tick) } else { None }).collect::<Vec<_>>();
    assert_eq!(dug(drain(&mut rx)), (1..=8).collect::<Vec<_>>());
    s.handle(ToGame::Dig { id, action: Dig::Abort, x: B[0], y: B[1], z: B[2], face: 3, seq: 2 });
    ticks(&mut s, id, 4);
    assert!(dug(drain(&mut rx)).is_empty());
}

/// The dust flies from the side they hit by now, and goes on until a dead digger's body is gone;
/// giving up a block names where they dug last, too, unless it is out of reach and nothing is dug.
#[test]
fn a_dig_changes_sides_and_outlives_the_digger() {
    let (mut s, id, mut rx) = with_player("touch_dig_side", "obsidian");
    s.dig_side(id, Dig::Start, B[0], B[1], B[2], 3);
    s.dig_side(id, Dig::Side, B[0], B[1], B[2], 5);
    drain(&mut rx);
    ticks(&mut s, id, 2);
    let sides = |evs: Vec<Arc<Event>>| evs.iter().filter_map(|e| if let Event::Dug { face, .. } = **e { Some(face) } else { None }).collect::<Vec<_>>();
    assert_eq!(sides(drain(&mut rx)), [5, 5]);
    let gone = |evs: Vec<Arc<Event>>| evs.iter().filter_map(|e| if let Event::BreakProgress { x, y, z, stage: -1, .. } = **e { Some([x, y, z]) } else { None }).collect::<Vec<_>>();
    let next = [B[0] + 1, B[1], B[2]];
    s.dig(id, Dig::Abort, next[0], next[1], next[2]);
    assert_eq!(gone(drain(&mut rx)), [B, next]);
    s.dig(id, Dig::Abort, B[0] + 20, B[1], B[2]);
    assert!(gone(drain(&mut rx)).is_empty());
    // Who gave it up may still say that it is done, and who only watches by now gives it up.
    s.dig_side(id, Dig::Start, B[0], B[1], B[2], 2);
    s.dig(id, Dig::Abort, B[0], B[1], B[2]);
    s.dig(id, Dig::Finish, B[0], B[1], B[2]);
    let late = s.players.get_mut(&id).unwrap().late_dig.take().unwrap();
    assert_eq!(late.stage, 0, "the cracks the others heard of last");
    s.dig_side(id, Dig::Start, B[0], B[1], B[2], 2);
    s.players.get_mut(&id).unwrap().gamemode = 3;
    s.dig_side(id, Dig::Side, B[0], B[1], B[2], 4);
    drain(&mut rx);
    ticks(&mut s, id, 1);
    assert_eq!(sides(drain(&mut rx)), [4]);
    s.dig(id, Dig::Abort, B[0], B[1], B[2]);
    assert_eq!(gone(drain(&mut rx)), [B]);
    // What they may not dig they are given back, also where it is air.
    let back = |evs: Vec<Arc<Event>>| evs.iter().filter(|e| matches!(***e, Event::BlockChanged { .. })).count();
    s.dig(id, Dig::Start, B[0], B[1], B[2]);
    s.dig(id, Dig::Start, B[0], B[1] + 1, B[2]);
    assert_eq!(back(drain(&mut rx)), 2);
    s.players.get_mut(&id).unwrap().gamemode = 2;
    s.dig(id, Dig::Start, B[0], B[1] + 1, B[2]);
    assert_eq!(back(drain(&mut rx)), 1);
    assert!(s.players[&id].dig.is_none());
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.dig_side(id, Dig::Start, B[0], B[1], B[2], 2);
    s.players.get_mut(&id).unwrap().dead = true;
    ticks(&mut s, id, 2);
    assert_eq!(sides(drain(&mut rx)), [2, 2]);
    // A new body digs nothing, and may use at once what the old one had to wait for.
    let pearl = super::redstone_tests::stack("ender_pearl", 1);
    s.start_cooldown(id, &pearl, 20);
    s.respawn(id);
    assert!(s.players[&id].dig.is_none() && !s.on_cooldown(id, &pearl));
}

#[test]
fn a_snowball_splashes_into_water() {
    let (mut s, id, mut rx) = pond("touch_splash");
    s.command_setblock([0, -62, 0], "water");
    give(&mut s, id, "snowball", 1);
    use_held(&mut s, id);
    drain(&mut rx);
    ticks(&mut s, id, 6);
    let heard = drain(&mut rx).iter().filter(|e| matches!(&***e, Event::MobSound { java: "entity.generic.splash", source: 6, .. })).count();
    assert_eq!(heard, 1);
}

#[test]
fn doors_and_trapdoors_put_beside_power_are_open_from_the_start() {
    let (mut s, id, mut rx) = with_player("touch_powered", "air");
    let power = [B[0] + 1, B[1], B[2]];
    let ground = [B[0], B[1] - 1, B[2]];
    s.command_setblock(power, "redstone_block");
    for item in ["oak_door", "oak_trapdoor", "oak_fence_gate"] {
        drain(&mut rx);
        place_at(&mut s, id, item, ground, 1);
        let open = |p: P| (kind::value(s.bs(p), "open"), kind::value(s.bs(p), "powered"));
        assert_eq!(open(B), (Some("true"), Some("true")), "{item}");
        if item == "oak_door" {
            assert_eq!(open([B[0], B[1] + 1, B[2]]), (Some("true"), Some("true")));
        }
        assert!(sounds(&drain(&mut rx)).iter().all(|n| !n.contains("open")), "{item}");
        s.command_setblock(B, "air");
        s.command_setblock([B[0], B[1] + 1, B[2]], "air");
    }
    // A crafter there is triggered, and tries to craft.
    place_at(&mut s, id, "crafter", ground, 1);
    assert_eq!(kind::value(s.bs(B), "triggered"), Some("true"));
    drain(&mut rx);
    ticks(&mut s, id, 5);
    assert!(level_events(&drain(&mut rx)).iter().any(|e| e.0 == 1050));
}

#[test]
fn a_covered_path_is_dirt() {
    let (mut s, id, _rx) = with_player("touch_path", "dirt_path");
    let top = [B[0], B[1] + 1, B[2]];
    place_at(&mut s, id, "oak_fence_gate", B, 1);
    ticks(&mut s, id, 3);
    assert_eq!(block(&s, B), "dirt_path");
    s.command_setblock(top, "stone");
    ticks(&mut s, id, 3);
    assert_eq!(block(&s, B), "dirt");
    // Put under a block it is dirt at once.
    s.command_setblock(B, "air");
    place_at(&mut s, id, "dirt_path", [B[0], B[1] - 1, B[2]], 1);
    assert_eq!(block(&s, B), "dirt");
}

#[test]
fn mushroom_blocks_have_no_skin_between_them() {
    let (mut s, id, _rx) = with_player("touch_mushroom", "red_mushroom_block");
    s.command_setblock(B, "red_mushroom_block");
    place_at(&mut s, id, "red_mushroom_block", B, 1);
    let top = [B[0], B[1] + 1, B[2]];
    assert_eq!(block(&s, top), "red_mushroom_block[down=false,east=true,north=true,south=true,up=true,west=true]");
    assert_eq!(kind::value(s.bs(B), "up"), Some("false"));
}

#[test]
fn banners_stand_on_banners_and_mushrooms_on_the_wall_that_holds() {
    let (mut s, id, _rx) = with_player("touch_banner", "white_banner");
    place_at(&mut s, id, "red_banner", B, 1);
    assert!(block(&s, [B[0], B[1] + 1, B[2]]).starts_with("red_banner["));
    // Not facing the wall it hangs on: the only one there is.
    let (mut s, id, _rx) = with_player("touch_shelf_mushroom", "air");
    s.command_setblock([B[0] + 1, B[1], B[2]], "stone");
    place_at(&mut s, id, "shelf_mushroom", [B[0], B[1] - 1, B[2]], 1);
    assert_eq!(block(&s, B), "shelf_mushroom[age=0,facing=west]");
}

#[test]
fn more_of_the_same_only_where_it_can_grow() {
    // Petals held up by nothing stay as they are; sneaking puts none on top.
    let (mut s, id, _rx) = with_player("touch_petals", "air");
    s.world.set_block(B[0], B[1], B[2], kind::default_state("pink_petals"));
    place_at(&mut s, id, "pink_petals", B, 1);
    assert_eq!(kind::value(s.bs(B), "flower_amount"), Some("2"));
    give(&mut s, id, "pink_petals", 2);
    s.use_item_on(id, 0, B[0], B[1], B[2], 1, [0.5, 0.5, 0.5], true);
    assert_eq!(kind::value(s.bs(B), "flower_amount"), Some("2"));
    s.world.set_block(B[0], B[1] - 1, B[2], kind::default_state("stone"));
    place_at(&mut s, id, "pink_petals", B, 1);
    assert_eq!(kind::value(s.bs(B), "flower_amount"), Some("2"));
}

/// A block's own answer (`useWithoutItem`) is for the main hand; what the other hand holds is
/// used on it.
#[test]
fn blocks_answer_the_main_hand_alone() {
    let (mut s, id, _rx) = pond("touch_other_hand");
    let use_on = |s: &mut Sim, hand: u8, at: P| s.use_item_on(id, hand, at[0], at[1], at[2], 1, [0.5, 1.0, 0.5], false);
    let near = [2, -60, 2];
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, super::redstone_tests::stack("stone", 5));
    for (b, says) in [("lever[face=floor]", "powered=true"), ("oak_trapdoor", "open=true"), ("chest", "")] {
        s.command_setblock([2, -59, 2], "air");
        s.command_setblock(near, b);
        use_on(&mut s, 1, near);
        assert!(says.is_empty() || !block(&s, near).contains(says), "{b}");
        assert_eq!(s.players[&id].menu.window, 0);
        assert_eq!(block(&s, [2, -59, 2]), "stone", "{b}: the stone goes there");
        s.command_setblock([2, -59, 2], "air");
        use_on(&mut s, 0, near);
        assert!(says.is_empty() || block(&s, near).contains(says), "{b}");
    }
    assert_ne!(s.players[&id].menu.window, 0);
}
