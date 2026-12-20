//! Trees, huge mushrooms and fungi, and bone meal that places features, on the flat test
//! world (grass top at y = -61).

use super::redstone_tests::{TestSim, sim};
use super::update::*;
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
    { let st = s.bs([-5, -60, -5]); s.advance_tree(st, [-5, -60, -5]); }
    assert_eq!(s.nm([-5, -60, -5]), "birch_sapling");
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


/// How long one feature placement in the live world takes (region copy, feature, write back).
#[test]
#[ignore]
fn feature_growth_cost() {
    let mut s = sim("growth-cost");
    let t = std::time::Instant::now();
    for _ in 0..100 {
        s.in_region([0, -60, 0], |_, _| false);
    }
    eprintln!("region copy: {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
    let t = std::time::Instant::now();
    for i in 0..100 {
        s.grow_crop([(i % 10) * 2, -61, (i / 10) * 2]);
    }
    eprintln!("grass bone meal: {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
}
