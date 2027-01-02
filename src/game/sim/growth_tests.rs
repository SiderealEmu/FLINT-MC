//! Trees, huge mushrooms and fungi, and bone meal that places features, on the flat test
//! world (grass top at y = -61).

use super::redstone_tests::{TestSim, sim};
use super::update::*;
use crate::game::command_out::CmdEvent;
use super::*;

impl TestSim {
    fn nm(&self, p: P) -> &'static str {
        registry().block_of(self.bs(p)).name
    }

    /// How many blocks in a box around `p` have a name passing `f`.
    fn count_near(&self, p: P, r: i32, h: (i32, i32), f: impl Fn(&str) -> bool) -> usize {
        let mut n = 0;
        for x in -r..=r {
            for y in h.0..=h.1 {
                for z in -r..=r {
                    if f(self.nm([p[0] + x, p[1] + y, p[2] + z])) {
                        n += 1;
                    }
                }
            }
        }
        n
    }

    /// Random-tick one block `n` times.
    fn tick_at_random(&mut self, p: P, n: u32) {
        for _ in 0..n {
            let st = self.bs(p);
            if registry().info(st).has(flag::RANDOM_TICKS) {
                self.random_tick(st, p);
            }
            self.send_block_changes();
        }
    }

    /// Bone meal until the block changes (or `tries` runs out).
    fn bonemeal_until_changed(&mut self, p: P, tries: u32) -> bool {
        let start = self.bs(p);
        for _ in 0..tries {
            self.grow_crop(p);
            self.send_block_changes();
            if self.bs(p) != start {
                return true;
            }
        }
        false
    }
}

#[test]
fn saplings_grow_trees() {
    fastrand::seed(31);
    let mut s = sim("trees");
    s.command_setblock([0, -60, 0], "oak_sapling");
    { let st = s.bs([0, -60, 0]); s.advance_tree(st, [0, -60, 0]); }
    assert_eq!(s.prop([0, -60, 0], "stage"), "1");
    { let st = s.bs([0, -60, 0]); s.advance_tree(st, [0, -60, 0]); }
    assert_eq!(s.nm([0, -60, 0]), "oak_log", "the trunk replaces the sapling");
    assert_eq!(s.nm([0, -61, 0]), "dirt", "grass under the trunk turns to dirt");
    assert!(s.count_near([0, -60, 0], 3, (2, 8), |n| n == "oak_leaves") > 20);
    // Leaves get their distance to the trunk.
    let leaf = (2..9).find_map(|y| [[1, -60 + y, 0], [0, -60 + y, 1]].into_iter().find(|&p| s.nm(p) == "oak_leaves")).expect("leaves by the trunk");
    assert_eq!(s.prop(leaf, "distance"), "1");
    assert_eq!(s.prop(leaf, "persistent"), "false");

    // Four spruce saplings make a 2x2 trunk.
    for (x, z) in [(10, 10), (11, 10), (10, 11), (11, 11)] {
        s.command_setblock([x, -60, z], "spruce_sapling[stage=1]");
    }
    { let st = s.bs([11, -60, 11]); s.advance_tree(st, [11, -60, 11]); }
    for (x, z) in [(10, 10), (11, 10), (10, 11), (11, 11)] {
        assert_eq!(s.nm([x, -60, z]), "spruce_log", "{x} {z}");
    }

    // A single dark oak sapling cannot grow and takes no bone meal.
    s.command_setblock([-10, -60, 0], "dark_oak_sapling");
    assert!(!s.grow_crop([-10, -60, 0]));

    // A sapling under a roof stays a sapling (and keeps its block).
    s.command_setblock([-5, -60, -5], "birch_sapling[stage=1]");
    s.command_setblock([-5, -58, -5], "stone");
    // Whoever watches it notices the try, as in vanilla, which takes it away and puts it back.
    s.command_setblock([-4, -60, -5], "observer[facing=west]");
    { let st = s.bs([-5, -60, -5]); s.advance_tree(st, [-5, -60, -5]); }
    assert_eq!(s.nm([-5, -60, -5]), "birch_sapling");
    s.run(2);
    assert_eq!(s.prop([-4, -60, -5], "powered"), "true");
    // Four that find no room are watched too, each of them.
    for (x, z) in [(-10, 10), (-9, 10), (-10, 11), (-9, 11)] {
        s.command_setblock([x, -60, z], "spruce_sapling[stage=1]");
    }
    s.command_setblock([-9, -57, 11], "stone");
    s.command_setblock([-8, -60, 11], "observer[facing=west]");
    { let st = s.bs([-10, -60, 10]); s.advance_tree(st, [-10, -60, 10]); }
    assert_eq!(s.nm([-9, -60, 11]), "spruce_sapling");
    s.run(2);
    assert_eq!(s.prop([-8, -60, 11], "powered"), "true");
}

#[test]
fn a_mushroom_without_room_is_seen_to_go_and_come_back() {
    fastrand::seed(5);
    let mut s = sim("mushroom-low");
    s.command_setblock([0, -61, 0], "mycelium");
    s.command_setblock([0, -60, 0], "red_mushroom");
    s.command_setblock([0, -58, 0], "stone");
    s.command_setblock([1, -60, 0], "observer[facing=west]");
    let st = s.bs([0, -60, 0]);
    s.growth_perform_bonemeal(st, [0, -60, 0]);
    assert_eq!(s.nm([0, -60, 0]), "red_mushroom");
    s.run(2);
    assert_eq!(s.prop([1, -60, 0], "powered"), "true");
}

#[test]
fn saplings_grow_by_random_ticks_in_the_light() {
    fastrand::seed(32);
    let mut s = sim("sapling-ticks");
    s.command_setblock([0, -60, 0], "acacia_sapling");
    for _ in 0..400 {
        let st = s.bs([0, -60, 0]);
        if s.nm([0, -60, 0]) != "acacia_sapling" {
            break;
        }
        s.random_tick(st, [0, -60, 0]);
    }
    assert_eq!(s.nm([0, -60, 0]), "acacia_log");
}

#[test]
fn huge_mushrooms_and_fungi_grow_from_bone_meal() {
    fastrand::seed(33);
    let mut s = sim("mushrooms");
    s.command_setblock([0, -61, 0], "mycelium");
    s.command_setblock([0, -60, 0], "brown_mushroom");
    assert!(s.bonemeal_until_changed([0, -60, 0], 50));
    assert_eq!(s.nm([0, -60, 0]), "mushroom_stem");
    assert!(s.count_near([0, -60, 0], 3, (3, 8), |n| n == "brown_mushroom_block") > 10);

    s.command_setblock([10, -61, 0], "crimson_nylium");
    s.command_setblock([10, -60, 0], "crimson_fungus");
    assert!(s.bonemeal_until_changed([10, -60, 0], 50));
    assert_eq!(s.nm([10, -60, 0]), "crimson_stem");
    assert!(s.count_near([10, -60, 0], 3, (2, 14), |n| n == "nether_wart_block") > 5);

    // A fungus off its own nylium takes no bone meal.
    s.command_setblock([-10, -61, 0], "warped_nylium");
    s.command_setblock([-10, -60, 0], "crimson_fungus");
    assert!(!s.grow_crop([-10, -60, 0]));

    // In the Nether, whose floor is at another height than the overworld's.
    s.enter(crate::world::dim::Dim::Nether);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.world.read_chunk(ChunkPos { x, z }, |_| ()); // loads it
    }
    for x in -4..=4 {
        for y in 70..110 {
            for z in -4..=4 {
                s.set_block_flags([x, y, z], ids::AIR, fl::CLIENTS);
            }
        }
    }
    s.command_setblock([0, 69, 0], "crimson_nylium");
    s.command_setblock([0, 70, 0], "crimson_fungus");
    assert!(s.bonemeal_until_changed([0, 70, 0], 50));
    assert_eq!([s.nm([0, 70, 0]), s.nm([0, 71, 0]), s.nm([0, 72, 0])], ["crimson_stem"; 3]);
    assert!(s.count_near([0, 70, 0], 3, (2, 14), |n| n == "nether_wart_block") > 5);
}

#[test]
fn bone_meal_on_grass_nylium_moss_and_netherrack() {
    fastrand::seed(34);
    let mut s = sim("spread");
    assert!(s.grow_crop([0, -61, 0]));
    let plants = s.count_near([0, -60, 0], 7, (0, 1), |n| n.contains("grass") || n == "poppy" || n == "dandelion" || n.contains("tulip") || n.contains("daisy") || n == "cornflower" || n == "azure_bluet");
    assert!(plants > 10, "{plants} plants");

    for x in 18..=22 {
        for z in -2..=2 {
            s.command_setblock([x, -61, z], "crimson_nylium");
        }
    }
    assert!(s.grow_crop([20, -61, 0]));
    assert!(s.count_near([20, -60, 0], 2, (0, 0), |n| n == "crimson_roots" || n.ends_with("fungus")) > 3);

    // (Features need the 3x3 chunks around them loaded: the test world has chunks -2..2.)
    for x in -14..=-10 {
        for z in -2..=2 {
            s.command_setblock([x, -61, z], "stone");
        }
    }
    s.command_setblock([-12, -61, 0], "moss_block");
    assert!(s.grow_crop([-12, -61, 0]));
    assert!(s.count_near([-12, -61, 0], 2, (0, 0), |n| n == "moss_block") > 3);

    s.command_setblock([0, -61, 20], "netherrack");
    s.command_setblock([1, -61, 20], "warped_nylium");
    assert!(s.grow_crop([0, -61, 20]));
    assert_eq!(s.nm([0, -61, 20]), "warped_nylium");
}

#[test]
fn bone_meal_on_hanging_plants() {
    fastrand::seed(35);
    let mut s = sim("hanging");
    s.command_setblock([0, -55, 0], "rooted_dirt");
    assert!(s.grow_crop([0, -55, 0]));
    assert_eq!(s.nm([0, -56, 0]), "hanging_roots");
    assert!(!s.grow_crop([0, -55, 0]), "room below is needed");

    s.command_setblock([3, -55, 0], "mangrove_leaves[persistent=true]");
    assert!(s.grow_crop([3, -55, 0]));
    assert_eq!(s.nm([3, -56, 0]), "mangrove_propagule");
    assert_eq!(s.prop([3, -56, 0], "hanging"), "true");
    assert_eq!(s.prop([3, -56, 0], "age"), "0");
    s.tick_at_random([3, -56, 0], 4);
    assert_eq!(s.prop([3, -56, 0], "age"), "4", "hanging propagules age on random ticks");
    assert!(!s.grow_crop([3, -56, 0]), "a grown hanging propagule takes no bone meal");

    s.command_setblock([6, -55, 0], "pale_oak_log");
    s.command_setblock([6, -56, 0], "pale_hanging_moss[tip=true]");
    assert!(s.grow_crop([6, -56, 0]));
    assert_eq!(s.nm([6, -57, 0]), "pale_hanging_moss");
    assert_eq!(s.prop([6, -57, 0], "tip"), "true");
}

#[test]
fn mushrooms_spread_in_the_dark() {
    fastrand::seed(36);
    let mut s = sim("mushroom-spread");
    for x in -6..=6 {
        for z in -6..=6 {
            s.command_setblock([x, -59, z], "stone");
            s.command_setblock([x, -61, z], "stone");
        }
    }
    s.command_setblock([0, -60, 0], "red_mushroom");
    s.tick_at_random([0, -60, 0], 400);
    let n = s.count_near([0, -60, 0], 4, (-1, 1), |n| n == "red_mushroom");
    assert!(n >= 2, "{n} mushrooms");
}

#[test]
fn trees_carry_bee_nests_with_bees() {
    fastrand::seed(37);
    let mut s = sim("bees");
    assert!(s.in_region([0, -60, 0], |l, r| super::growth::place_named_for_tests("fancy_oak_bees", l, r, [0, -60, 0])));
    let mut found = None;
    for x in -3..=3 {
        for y in 0..12 {
            for z in -3..=3 {
                if s.nm([x, -60 + y, z]) == "bee_nest" {
                    found = Some([x, -60 + y, z]);
                }
            }
        }
    }
    let p = found.expect("a bee nest");
    let be = s.world.block_entity(p[0], p[1], p[2]).expect("its block entity");
    assert!(be.list("bees").is_some_and(|b| b.len() >= 2), "{be:?}");
}



#[test]
fn pitcher_crops_grow_two_blocks_tall() {
    fastrand::seed(41);
    let mut s = sim("pitcher");
    s.command_setblock([0, -61, 0], "farmland[moisture=7]");
    s.command_setblock([0, -60, 0], "pitcher_crop");
    s.run(2);
    assert_eq!(s.nm([0, -60, 0]), "pitcher_crop", "a young pitcher has no upper half and stays");
    for age in 1..=4 {
        assert!(s.grow_crop([0, -60, 0]));
        assert_eq!(s.prop([0, -60, 0], "age"), age.to_string());
    }
    assert_eq!(s.nm([0, -59, 0]), "pitcher_crop");
    assert_eq!(s.prop([0, -59, 0], "half"), "upper");
    assert!(!s.grow_crop([0, -59, 0]), "a grown pitcher takes no bone meal");
    // Random ticks grow it too.
    s.command_setblock([3, -61, 0], "farmland[moisture=7]");
    s.command_setblock([3, -60, 0], "pitcher_crop");
    s.tick_at_random([3, -60, 0], 2000);
    assert_eq!(s.prop([3, -60, 0], "age"), "4");
    // An upper half without its lower one goes, whatever its age.
    for age in 0..=4 {
        s.console_command(&format!("setblock 6 -60 0 pitcher_crop[half=upper,age={age}] strict"), false);
        assert_eq!(s.nm([6, -60, 0]), "pitcher_crop");
        s.command_setblock([6, -61, 0], "farmland");
        assert_eq!(s.nm([6, -60, 0]), "air", "{age}");
        s.command_setblock([6, -61, 0], "stone");
    }
}

#[test]
fn dripleaf_grows_from_bone_meal_and_needs_its_stem() {
    fastrand::seed(42);
    let mut s = sim("dripleaf");
    s.command_setblock([0, -61, 0], "clay");
    s.command_setblock([0, -60, 0], "small_dripleaf[half=lower,facing=east]");
    s.command_setblock([0, -59, 0], "small_dripleaf[half=upper,facing=east]");
    assert!(s.grow_crop([0, -59, 0]));
    let top = (-60..-54).rev().find(|&y| s.nm([0, y, 0]) == "big_dripleaf").expect("a big dripleaf");
    assert!(top >= -59, "at least one stem");
    for y in -60..top {
        assert_eq!(s.nm([0, y, 0]), "big_dripleaf_stem");
        assert_eq!(s.prop([0, y, 0], "facing"), "east");
    }
    // Bone meal on a big dripleaf grows it a block.
    s.command_setblock([4, -61, 0], "clay");
    s.command_setblock([4, -60, 0], "big_dripleaf");
    assert!(s.grow_crop([4, -60, 0]));
    assert_eq!(s.nm([4, -60, 0]), "big_dripleaf_stem");
    assert_eq!(s.nm([4, -59, 0]), "big_dripleaf");
    assert!(s.grow_crop([4, -60, 0]), "and on its stem");
    assert_eq!(s.nm([4, -58, 0]), "big_dripleaf");
    // Without the clay the stems break a tick later and the leaf goes with them.
    s.command_setblock([4, -61, 0], "air");
    s.run(3);
    for y in -60..=-58 {
        assert_eq!(s.nm([4, y, 0]), "air", "y {y}");
    }
}

#[test]
fn lichen_carpet_and_shelf_mushrooms_take_bone_meal() {
    fastrand::seed(43);
    let mut s = sim("lichen");
    for y in -60..=-57 {
        for z in -2..=2 {
            s.command_setblock([1, y, z], "stone");
        }
    }
    s.command_setblock([0, -59, 0], "glow_lichen[east=true]");
    assert!(s.grow_crop([0, -59, 0]));
    let n = s.count_near([0, -59, 0], 1, (-1, 1), |n| n == "glow_lichen");
    assert!(n >= 2, "{n} lichen");

    // A carpet against a wall grows a top that hangs on the same wall.
    s.command_setblock([5, -60, 5], "stone");
    s.command_setblock([5, -59, 5], "stone");
    s.command_setblock([4, -60, 5], "pale_moss_carpet[east=low]");
    assert!(s.grow_crop([4, -60, 5]));
    assert_eq!(s.nm([4, -59, 5]), "pale_moss_carpet");
    assert_eq!(s.prop([4, -59, 5], "bottom"), "false");
    assert_eq!(s.prop([4, -59, 5], "east"), "low");

    s.command_setblock([8, -60, 0], "oak_log");
    s.command_setblock([8, -60, 1], "shelf_mushroom[facing=south]");
    assert!(s.grow_crop([8, -60, 1]));
    assert_eq!(s.prop([8, -60, 1], "age"), "1");
    assert!(!s.grow_crop([8, -60, 1]));
}

#[test]
fn eyeblossoms_open_at_night_and_tell_their_neighbours() {
    fastrand::seed(44);
    let mut s = sim("eyeblossom");
    s.set_clock(0, 6000);
    s.command_setblock([0, -60, 0], "closed_eyeblossom");
    s.command_setblock([2, -60, 0], "closed_eyeblossom");
    s.command_setblock([0, -60, 3], "potted_closed_eyeblossom");
    let (_, mut rx) = super::environment_tests::join(&mut s, [1.5, -60.0, 1.5]);
    // The colours of the bits that rose, and what was heard.
    let mut told = move || {
        let (mut bits, mut heard) = (Vec::new(), Vec::new());
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::Cmd(c) => {
                    if let CmdEvent::Particle { particle, pos, .. } = &**c {
                        // (Three doubles of the place it flies to come after the kind, then the colour.)
                        assert_eq!(crate::game::particle::name(particle.ty), "trail");
                        let c = particle.java.len() - 1 - 4;
                        bits.push((pos.map(|v| v.floor() as i32), i32::from_be_bytes(particle.java[c..c + 4].try_into().unwrap())));
                    }
                }
                Event::Sound { java, .. } if java.contains("eyeblossom") => heard.push(java.to_string()),
                Event::LevelSound { name, .. } if name.starts_with("open") => heard.push(name.to_string()),
                Event::BedrockLevelEvent { id: 2009, data, .. } => heard.push(format!("bedrock {data}")),
                _ => {}
            }
        }
        (bits, heard)
    };
    s.tick_at_random([0, -60, 0], 1);
    assert_eq!(s.nm([0, -60, 0]), "closed_eyeblossom", "closed by day");
    s.set_clock(0, 18000);
    s.tick_at_random([0, -60, 0], 1);
    assert_eq!(s.nm([0, -60, 0]), "open_eyeblossom");
    assert_eq!(s.nm([2, -60, 0]), "closed_eyeblossom");
    let orange = 16545810;
    let owned = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert_eq!(told(), (vec![([0, -60, 0], orange)], owned(&["bedrock 96", "block.eyeblossom.open_long", "open"])));
    s.run(25);
    assert_eq!(s.nm([2, -60, 0]), "open_eyeblossom", "the neighbour follows a few ticks later");
    assert_eq!(told(), (vec![([2, -60, 0], orange)], owned(&["bedrock 96", "block.eyeblossom.open", "open"])));
    s.tick_at_random([0, -60, 3], 1);
    assert_eq!(s.nm([0, -60, 3]), "potted_open_eyeblossom");
    assert_eq!(told(), (vec![([0, -60, 3], orange)], owned(&["bedrock 96", "block.eyeblossom.open_long", "open"])));
}

/// What Bedrock shows of a dripstone over a cauldron (tools/bedrock_diff, `events` with
/// EVENT=dripstone): the drop by its kind of particle, the splash at the new level.
#[test]
fn dripstones_fill_cauldrons() {
    fastrand::seed(46);
    for (fluid, drop, splash) in [("water", 28, (3506, -59.375)), ("lava", 29, (3512, -58.875))] {
        let mut s = sim(&format!("drip-{fluid}"));
        s.command_setblock([0, -56, 0], "stone");
        s.command_setblock([0, -55, 0], fluid);
        s.command_setblock([0, -57, 0], "pointed_dripstone[vertical_direction=down]");
        s.command_setblock([0, -60, 0], "cauldron");
        let (_, mut rx) = super::environment_tests::join(&mut s, [3.5, -60.0, 0.5]);
        let mut told = Vec::new();
        for _ in 0..1000 {
            s.tick_at_random([0, -57, 0], 1);
            s.run(1);
            while let Ok(e) = rx.try_recv() {
                if let Event::BedrockLevelEvent { pos, id, data } = &*e {
                    told.push((*id, *data, *pos));
                }
            }
            if s.nm([0, -60, 0]) != "cauldron" {
                break;
            }
        }
        assert_eq!(s.nm([0, -60, 0]), format!("{fluid}_cauldron"));
        assert_eq!(told.first(), Some(&(2028, drop, [0.0, -57.0, 0.0])), "{fluid}");
        let last = told.last().unwrap();
        assert_eq!((last.0, last.2), (splash.0, [0.5, splash.1, 0.5]), "{fluid}");
    }
}

#[test]
fn chorus_flowers_grow_plants_that_need_support() {
    fastrand::seed(45);
    let mut s = sim("chorus");
    s.command_setblock([0, -61, 0], "end_stone");
    s.command_setblock([0, -60, 0], "chorus_flower");
    for _ in 0..300 {
        let mut flowers = Vec::new();
        for x in -6..=6 {
            for y in 0..14 {
                for z in -6..=6 {
                    if s.nm([x, -60 + y, z]) == "chorus_flower" {
                        flowers.push([x, -60 + y, z]);
                    }
                }
            }
        }
        for p in flowers {
            let st = s.bs(p);
            s.random_tick(st, p);
        }
        s.send_block_changes();
    }
    assert_eq!(s.nm([0, -60, 0]), "chorus_plant");
    assert_eq!(s.prop([0, -60, 0], "down"), "true");
    let plants = s.count_near([0, -60, 0], 6, (0, 13), |n| n == "chorus_plant");
    assert!(plants >= 3, "{plants} plants");
    // Without the end stone the plant breaks, piece by piece.
    s.command_setblock([0, -61, 0], "air");
    s.run(40);
    assert_eq!(s.count_near([0, -60, 0], 6, (0, 13), |n| n == "chorus_plant"), 0);
}

/// The faces of the lichen that grows are not asked whether they still hold on to something.
#[test]
fn lichen_keeps_faces_on_nothing_when_it_grows() {
    fastrand::seed(44);
    let mut s = sim("lichen-loose");
    s.command_setblock([0, -58, 1], "stone");
    // (East and up: there is nothing at either. It can only go on to the south.)
    s.set_block_flags([0, -58, 0], super::redstone_tests::st("glow_lichen", &[("east", "true"), ("up", "true")]), fl::CLIENTS | fl::KNOWN_SHAPE);
    assert!(s.grow_crop([0, -58, 0]));
    let has = |d: &str| s.prop([0, -58, 0], d) == "true";
    assert_eq!(["south", "east", "up", "north", "west", "down"].map(has), [true, true, true, false, false, false]);
}
