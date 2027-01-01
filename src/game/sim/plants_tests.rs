//! Plants on the flat test world (grass top at y = -61): random ticks are run directly at a
//! block, so a test does not wait for the random position generator.

use super::redstone_tests::{TestSim, sim, st, state_string};
use super::update::*;
use super::*;
use crate::data::generated as ids;

impl TestSim {
    /// Random-tick one block `n` times.
    fn tick_at(&mut self, p: P, n: u32) {
        for _ in 0..n {
            let s = self.bs(p);
            if registry().info(s).has(flag::RANDOM_TICKS) {
                self.random_tick(s, p);
            }
            self.send_block_changes();
        }
    }

    fn name(&self, p: P) -> &'static str {
        registry().block_of(self.bs(p)).name
    }
}

#[test]
fn wheat_grows_on_farmland_and_needs_light() {
    fastrand::seed(1);
    let mut s = sim("wheat");
    s.command_setblock([0, -61, 0], "farmland[moisture=7]");
    s.command_setblock([0, -60, 0], "wheat");
    s.tick_at([0, -60, 0], 3000);
    assert_eq!(s.prop([0, -60, 0], "age"), "7");
    // A crop with no farmland under it pops off (shape update).
    s.command_setblock([2, -60, 0], "wheat");
    assert_eq!(s.name([2, -60, 0]), "wheat", "setblock forces it");
    s.command_setblock([2, -59, 0], "stone");
    s.command_setblock([2, -59, 0], "air");
    assert_eq!(s.bs([2, -60, 0]), ids::AIR);
    // In the dark a crop does not grow.
    for (x, z) in [(5, 4), (5, 5), (5, 6), (4, 5), (6, 5)] {
        s.command_setblock([x, -59, z], "stone");
    }
    s.command_setblock([4, -60, 5], "stone");
    s.command_setblock([6, -60, 5], "stone");
    s.command_setblock([5, -60, 4], "stone");
    s.command_setblock([5, -60, 6], "stone");
    s.command_setblock([5, -61, 5], "farmland[moisture=7]");
    s.command_setblock([5, -60, 5], "wheat");
    s.command_setblock([5, -59, 5], "stone");
    s.tick_at([5, -60, 5], 3000);
    assert_eq!(s.prop([5, -60, 5], "age"), "0");
}

/// Light is worked out between the ticks: a crop beside a lamp that goes out or on is asked while it is as it was.
#[test]
fn crops_beside_a_torch_go_by_the_light_there_was() {
    let mut s = sim("wheat-torch");
    let (crop, lamp, other) = ([0, -60, 0], [1, -60, 0], [-1, -60, 0]);
    for (from, to, stays) in [("glowstone", "stone", true), ("torch", "air", true), ("stone", "glowstone", false)] {
        for (x, z) in (-2..4).flat_map(|x| (-2..3).map(move |z| (x, z))) {
            s.command_setblock([x, -59, z], "stone");
            s.command_setblock([x, -60, z], "stone");
        }
        s.command_setblock(lamp, from);
        s.run_tick();
        s.set_block_flags([0, -61, 0], st("farmland", &[]), fl::CLIENTS | fl::KNOWN_SHAPE);
        s.set_block_flags(crop, st("wheat", &[]), fl::CLIENTS | fl::KNOWN_SHAPE);
        s.command_setblock(lamp, to);
        assert_eq!(s.name(crop) == "wheat", stays, "{from} becomes {to}");
        if stays {
            s.command_setblock(other, "dirt");
            assert_eq!(s.name(crop), "wheat", "still the same tick");
            s.run_tick();
            assert_eq!(s.name(crop), "wheat", "nobody asks it");
            s.command_setblock(other, "stone");
            assert_eq!(s.name(crop), "air", "now it is dark");
        }
    }
}

#[test]
fn farmland_dries_out_unless_water_is_near() {
    fastrand::seed(2);
    let mut s = sim("farmland");
    s.command_setblock([0, -61, 0], "farmland[moisture=1]");
    s.tick_at([0, -61, 0], 1);
    assert_eq!(s.prop([0, -61, 0], "moisture"), "0");
    s.tick_at([0, -61, 0], 1);
    assert_eq!(s.bs([0, -61, 0]), ids::DIRT, "dry bare farmland turns to dirt");
    // A crop on it keeps it.
    s.command_setblock([2, -61, 0], "farmland");
    s.command_setblock([2, -60, 0], "carrots");
    s.tick_at([2, -61, 0], 5);
    assert_eq!(s.name([2, -61, 0]), "farmland");
    // Water four blocks away wets it.
    s.command_setblock([8, -61, 0], "farmland");
    s.command_setblock([12, -61, 0], "water");
    s.tick_at([8, -61, 0], 1);
    assert_eq!(s.prop([8, -61, 0], "moisture"), "7");
    // A solid block on top turns it to dirt a tick later.
    s.command_setblock([8, -60, 0], "stone");
    assert_eq!(s.name([8, -61, 0]), "farmland");
    s.run(1);
    assert_eq!(s.bs([8, -61, 0]), ids::DIRT);
}

#[test]
fn sugar_cane_grows_three_high_and_breaks_without_water() {
    fastrand::seed(3);
    let mut s = sim("cane");
    s.command_setblock([0, -61, 0], "sand");
    s.command_setblock([1, -61, 0], "water");
    s.command_setblock([0, -60, 0], "sugar_cane");
    for _ in 0..200 {
        s.tick_at([0, -60, 0], 16);
        s.tick_at([0, -59, 0], 16);
    }
    assert_eq!(s.name([0, -59, 0]), "sugar_cane");
    assert_eq!(s.name([0, -58, 0]), "sugar_cane");
    assert_eq!(s.bs([0, -57, 0]), ids::AIR, "three at most");
    // On a block that cannot hold it the cane breaks one tick later, then the rest.
    s.command_setblock([0, -61, 0], "stone");
    assert_eq!(s.name([0, -60, 0]), "sugar_cane");
    s.run(1);
    assert_eq!(s.bs([0, -60, 0]), ids::AIR);
    s.run(2);
    assert_eq!(s.bs([0, -59, 0]), ids::AIR);
    assert_eq!(s.bs([0, -58, 0]), ids::AIR);
}

#[test]
fn cactus_grows_and_breaks_next_to_a_block() {
    fastrand::seed(4);
    let mut s = sim("cactus");
    s.command_setblock([0, -61, 0], "sand");
    s.command_setblock([0, -60, 0], "cactus");
    for _ in 0..40 {
        s.tick_at([0, -60, 0], 16);
        s.tick_at([0, -59, 0], 16);
    }
    assert_eq!(s.name([0, -59, 0]), "cactus");
    let top = s.name([0, -58, 0]);
    assert!(top == "cactus" || top == "cactus_flower", "{top}");
    s.command_setblock([1, -59, 0], "stone");
    s.run(1);
    assert_eq!(s.bs([0, -59, 0]), ids::AIR, "a solid block beside breaks it");
}

#[test]
fn stem_grows_a_pumpkin_and_lets_go_when_it_is_taken() {
    fastrand::seed(5);
    let mut s = sim("stem");
    s.command_setblock([0, -61, 0], "farmland[moisture=7]");
    s.command_setblock([0, -60, 0], "pumpkin_stem[age=7]");
    for x in -1..=1 {
        for z in -1..=1 {
            if (x, z) != (0, 0) && (x == 0 || z == 0) {
                s.command_setblock([x, -61, z], "dirt");
            }
        }
    }
    s.tick_at([0, -60, 0], 400);
    assert_eq!(s.name([0, -60, 0]), "attached_pumpkin_stem");
    let d = kind::get_dir(s.bs([0, -60, 0]), "facing").unwrap();
    let f = rel([0, -60, 0], d);
    assert_eq!(s.name(f), "pumpkin");
    s.command_setblock(f, "air");
    assert_eq!(s.name([0, -60, 0]), "pumpkin_stem");
    assert_eq!(s.prop([0, -60, 0], "age"), "7");
}

#[test]
fn leaves_decay_once_their_log_is_gone() {
    fastrand::seed(6);
    let mut s = sim("leaves");
    s.command_setblock([0, -60, 0], "oak_log");
    for x in 1..=3 {
        s.command_setblock([x, -60, 0], "oak_leaves[persistent=false]");
    }
    s.run(3);
    assert_eq!(s.prop([1, -60, 0], "distance"), "1");
    assert_eq!(s.prop([3, -60, 0], "distance"), "3");
    s.command_setblock([0, -60, 0], "air");
    s.run(10);
    assert_eq!(s.prop([1, -60, 0], "distance"), "7");
    assert_eq!(s.prop([3, -60, 0], "distance"), "7");
    s.tick_at([2, -60, 0], 1);
    assert_eq!(s.bs([2, -60, 0]), ids::AIR, "decayed");
    // Persistent leaves stay.
    s.command_setblock([5, -60, 0], "oak_leaves[persistent=true]");
    s.tick_at([5, -60, 0], 5);
    assert_eq!(s.name([5, -60, 0]), "oak_leaves");
}

#[test]
fn kelp_grows_up_through_water_and_its_body_follows() {
    fastrand::seed(7);
    let mut s = sim("kelp");
    for y in -60..=-55 {
        for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            s.command_setblock([x, y, z], "glass");
        }
        s.command_setblock([0, y, 0], "water");
    }
    s.command_setblock([0, -60, 0], "kelp[age=0]");
    for _ in 0..200 {
        for y in -60..=-55 {
            s.tick_at([0, y, 0], 1);
        }
    }
    assert_eq!(s.name([0, -60, 0]), "kelp_plant");
    assert_eq!(s.name([0, -55, 0]), "kelp", "grew to the top of the water");
    assert_eq!(s.name([0, -54, 0]), "air");
    // Cutting the middle pops what is above (a tick later each).
    s.command_setblock([0, -58, 0], "water");
    assert_eq!(s.name([0, -59, 0]), "kelp", "the cut end becomes a head");
    s.run(10);
    assert_eq!(s.name([0, -57, 0]), "water");
    assert_eq!(s.name([0, -55, 0]), "water");
}

#[test]
fn vines_grow_down_and_need_a_wall() {
    fastrand::seed(8);
    let mut s = sim("vines");
    for y in -60..=-55 {
        s.command_setblock([0, y, 1], "stone");
    }
    s.command_setblock([0, -55, 0], "vine[south=true]");
    for _ in 0..400 {
        for y in -60..=-55 {
            s.tick_at([0, y, 0], 1);
        }
    }
    assert_eq!(s.name([0, -56, 0]), "vine");
    // Without the wall (and no vine above it holding it), a vine falls off.
    s.command_setblock([3, -58, 1], "stone");
    s.command_setblock([3, -58, 0], "vine[south=true]");
    s.command_setblock([3, -58, 1], "air");
    assert_eq!(s.bs([3, -58, 0]), ids::AIR);
}

#[test]
fn grass_spreads_to_lit_dirt_and_dies_under_stone() {
    fastrand::seed(9);
    let mut s = sim("grass");
    s.command_setblock([1, -61, 0], "dirt");
    for _ in 0..500 {
        s.tick_at([0, -61, 0], 1);
    }
    assert_eq!(s.name([1, -61, 0]), "grass_block");
    s.command_setblock([0, -60, 0], "stone");
    s.tick_at([0, -61, 0], 1);
    assert_eq!(s.bs([0, -61, 0]), ids::DIRT);
    // A bottom slab closes the top face too; a top slab does not.
    s.command_setblock([3, -60, 0], "oak_slab[type=bottom]");
    s.tick_at([3, -61, 0], 1);
    assert_eq!(s.name([3, -61, 0]), "dirt");
    s.command_setblock([5, -60, 0], "oak_slab[type=top]");
    s.tick_at([5, -61, 0], 1);
    assert_eq!(s.name([5, -61, 0]), "grass_block");
    // One layer of snow does not hurt grass, though it closes that face; nylium has no such rule.
    for (x, ground, then) in [(7, "grass_block", "grass_block"), (9, "crimson_nylium", "netherrack"), (11, "warped_nylium", "netherrack")] {
        s.command_setblock([x, -61, 0], ground);
        s.command_setblock([x, -60, 0], "snow");
        s.tick_at([x, -61, 0], 1);
        assert_eq!(s.name([x, -61, 0]), then);
    }
}

/// Turns by chance go to a door's lower half only, and to no chest that stands open.
#[test]
fn doors_and_chests_of_copper_weather_once() {
    let mut s = sim("plants-copper-door");
    s.command_setblock([1, -60, 0], "copper_door[half=lower]");
    s.command_setblock([1, -59, 0], "copper_door[half=upper]");
    s.command_setblock([8, -60, 0], "copper_chest[type=right]");
    s.command_setblock([8, -60, 8], "copper_chest");
    s.openers.insert([8, -60, 8], 1);
    for _ in 0..3000 {
        for p in [[1, -59, 0], [8, -60, 0], [8, -60, 8]] {
            let state = s.bs(p);
            s.random_tick(state, p);
        }
    }
    assert_eq!([s.name([1, -59, 0]), s.name([8, -60, 8])], ["copper_door", "copper_chest"]);
    assert_eq!(s.name([8, -60, 0]), "copper_chest");
    for _ in 0..3000 {
        let state = s.bs([1, -60, 0]);
        s.random_tick(state, [1, -60, 0]);
    }
    assert_eq!([s.name([1, -60, 0]), s.name([1, -59, 0])], ["oxidized_copper_door"; 2]);
}

#[test]
fn ice_melts_by_a_light_and_copper_weathers() {
    fastrand::seed(10);
    let mut s = sim("ice");
    s.command_setblock([0, -60, 0], "ice");
    s.tick_at([0, -60, 0], 1);
    assert_eq!(s.name([0, -60, 0]), "ice", "sunlight does not melt ice");
    s.command_setblock([1, -60, 0], "glowstone");
    s.tick_at([0, -60, 0], 1);
    assert_eq!(s.bs([0, -60, 0]), ids::WATER);
    s.command_setblock([4, -60, 0], "cut_copper_stairs[facing=east]");
    for _ in 0..1000 {
        s.tick_at([4, -60, 0], 1);
        if s.name([4, -60, 0]) != "cut_copper_stairs" {
            break;
        }
    }
    assert_eq!(s.name([4, -60, 0]), "exposed_cut_copper_stairs");
    assert_eq!(s.prop([4, -60, 0], "facing"), "east");
    // Less weathered copper nearby holds it back.
    s.command_setblock([6, -60, 0], "copper_block");
    s.tick_at([4, -60, 0], 400);
    assert_eq!(s.name([4, -60, 0]), "exposed_cut_copper_stairs");
}

#[test]
fn budding_amethyst_grows_a_cluster() {
    fastrand::seed(11);
    let mut s = sim("amethyst");
    s.command_setblock([0, -58, 0], "budding_amethyst");
    s.tick_at([0, -58, 0], 2000);
    let up = [0, -57, 0];
    assert_eq!(s.name(up), "amethyst_cluster");
    assert_eq!(s.prop(up, "facing"), "up");
    // It grows into falling water too, and is dry there; into water that runs it does not grow.
    s.command_setblock([0, -58, 9], "budding_amethyst");
    s.command_setblock([1, -58, 9], "water[level=8]");
    s.command_setblock([-1, -58, 9], "water[level=1]");
    s.tick_at([0, -58, 9], 400);
    assert!(s.name([1, -58, 9]).contains("amethyst"), "{}", s.name([1, -58, 9]));
    assert_eq!(s.prop([1, -58, 9], "waterlogged"), "false");
    assert_eq!(s.name([-1, -58, 9]), "water");
}

#[test]
fn random_ticks_reach_every_section_with_ticking_blocks() {
    let mut s = sim("randomtick");
    for x in 0..16 {
        for z in 0..16 {
            s.command_setblock([x, -61, z], "farmland[moisture=7]");
            s.command_setblock([x, -60, z], "wheat");
        }
    }
    s.rules.set("random_tick_speed", 200);
    let t = std::time::Instant::now();
    s.run(200);
    let grown = (0..16).flat_map(|x| (0..16).map(move |z| (x, z))).filter(|&(x, z)| s.prop([x, -60, z], "age") != "0").count();
    eprintln!("{grown} of 256 grew in {:?}", t.elapsed());
    assert!(grown > 160, "{grown} of 256 grew");
    let _ = st("wheat", &[]);
}

/// The rule takes any number, and a tick comes to its end with all of them.
#[test]
fn the_fastest_random_ticks_have_an_end() {
    let mut s = sim("randomtickmost");
    s.command_setblock([0, -61, 0], "farmland[moisture=7]");
    s.command_setblock([0, -60, 0], "wheat");
    s.rules.set("random_tick_speed", i32::MAX);
    s.run(20);
    assert_eq!(s.prop([0, -60, 0], "age"), "7");
}

#[test]
fn bone_meal_grows_crops_grass_and_berries() {
    fastrand::seed(12);
    let mut s = sim("bonemeal");
    s.command_setblock([0, -61, 0], "farmland[moisture=7]");
    s.command_setblock([0, -60, 0], "wheat");
    assert!(s.grow_crop([0, -60, 0]));
    let age: i32 = s.prop([0, -60, 0], "age").parse().unwrap();
    assert!((2..=5).contains(&age), "age {age}");
    for _ in 0..4 {
        s.grow_crop([0, -60, 0]);
    }
    assert_eq!(s.prop([0, -60, 0], "age"), "7");
    assert!(!s.grow_crop([0, -60, 0]), "a grown crop takes no bone meal");
    // Short grass doubles.
    s.command_setblock([2, -60, 0], "short_grass");
    assert!(s.grow_crop([2, -60, 0]));
    assert_eq!(s.name([2, -60, 0]), "tall_grass");
    assert_eq!(s.prop([2, -59, 0], "half"), "upper");
    // A berry bush grows a stage; a ripe one is picked by hand.
    s.command_setblock([4, -60, 0], "sweet_berry_bush[age=1]");
    assert!(s.grow_crop([4, -60, 0]));
    assert_eq!(s.prop([4, -60, 0], "age"), "2");
    let bush = s.bs([4, -60, 0]);
    assert!(s.plant_use([4, -60, 0], bush, &item::ItemStack::default(), None));
    assert_eq!(s.prop([4, -60, 0], "age"), "1");
    // Kelp grows one block; a body passes it to its head.
    for y in -60..=-57 {
        for (x, z) in [(7, 0), (5, 0), (6, 1), (6, -1)] {
            s.command_setblock([x, y, z], "glass");
        }
        s.command_setblock([6, y, 0], "water");
    }
    s.command_setblock([6, -60, 0], "kelp_plant");
    s.command_setblock([6, -59, 0], "kelp[age=3]");
    assert!(s.grow_crop([6, -60, 0]));
    assert_eq!(s.name([6, -59, 0]), "kelp_plant");
    assert_eq!(s.name([6, -58, 0]), "kelp");
    assert_eq!(s.prop([6, -58, 0], "age"), "4");
    // Stone takes none.
    s.command_setblock([0, -61, 3], "stone");
    assert!(!s.grow_crop([0, -61, 3]));
}

#[test]
fn dispensers_use_bone_meal() {
    use super::redstone_tests::stack;
    fastrand::seed(13);
    let mut s = sim("dispbonemeal");
    s.command_setblock([1, -61, 0], "farmland[moisture=7]");
    s.command_setblock([1, -60, 0], "carrots");
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("bone_meal", 3)]);
    s.pulse([0, -60, 1]);
    assert_ne!(s.prop([1, -60, 0], "age"), "0");
    assert_eq!(s.count_of([0, -60, 0], "bone_meal"), 2);
    // Nothing to grow: the bone meal stays (and the dispenser clicks as it fails).
    s.command_setblock([1, -60, 0], "stone");
    s.pulse([0, -60, 1]);
    assert_eq!(s.count_of([0, -60, 0], "bone_meal"), 2);
}

/// Which chunks live is found by looking around the players, and is what going through all chunks in memory finds;
/// one that comes far away from all of them changes nothing.
#[test]
fn chunks_that_live_are_found_around_the_players() {
    use crate::world::ChunkPos;
    let mut s = sim("livingchunks");
    let bring = |s: &TestSim, x: i32, z: i32| {
        while !s.world.load_if_ready(ChunkPos { x, z }) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    // (With holes here and there, near the players too.)
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))).filter(|&(x, z)| (x * 7 + z * 3) % 41 != 5) {
        bring(&s, x, z);
    }
    (s.eng.tick_all, s.s.simulation_distance) = (false, 3);
    let mut ids = Vec::new();
    for at in [[-130.5, -50.0, -130.5], [40.5, -50.0, 8.5]] {
        ids.push(super::environment_tests::join(&mut s, at));
    }
    s.console_command("forceload add 150 -150", false);
    s.console_command("forceload add -100 100 -60 120", false);
    let slow = |s: &TestSim| {
        let mut all: Vec<ChunkPos> = s.world.loaded_positions();
        let there: std::collections::HashSet<(i32, i32)> = all.iter().map(|c| (c.x, c.z)).collect();
        let near = s.kept_going();
        all.retain(|c| {
            let goes_on = near.iter().any(|p| (p.0 - c.x).abs() <= 3 && (p.1 - c.z).abs() <= 3) || s.forced.entities_tick((c.x, c.z));
            goes_on && (-1..=1).all(|dx| (-1..=1).all(|dz| there.contains(&(c.x + dx, c.z + dz))))
        });
        all.sort_by_key(|c| (c.x, c.z));
        all.iter().map(|c| (c.x, c.z)).collect::<Vec<_>>()
    };
    let mut rng = fastrand::Rng::with_seed(3);
    for _ in 0..40 {
        let found: Vec<(i32, i32)> = s.chunks_that_live().at.iter().map(|c| (c.x, c.z)).collect();
        assert!(found.len() > 20, "{} chunks live", found.len());
        assert_eq!(found, slow(&s));
        for (id, _) in &ids {
            let p = &mut s.players.get_mut(id).unwrap().snap.pos;
            (p.x, p.z) = (rng.i32(-180..180) as f64, rng.i32(-180..180) as f64);
        }
    }
    let before = s.chunks_that_live();
    bring(&s, 60, 60);
    assert!(Arc::ptr_eq(&before, &s.chunks_that_live()), "a chunk came that is none of these");
    // A hole beside a player that is filled.
    let hole = (-14..14i32).flat_map(|x| (-14..14i32).map(move |z| (x, z))).find(|&(x, z)| (x * 7 + z * 3) % 41 == 5 && x.abs() < 10 && z.abs() < 10).unwrap();
    let p = &mut s.players.get_mut(&ids[0].0).unwrap().snap.pos;
    (p.x, p.z) = (hole.0 as f64 * 16.0 + 8.0, hole.1 as f64 * 16.0 + 8.0);
    let lives = |s: &mut TestSim| s.chunks_that_live().at.iter().any(|c| (c.x, c.z) == hole);
    assert!(!lives(&mut s));
    bring(&s, hole.0, hole.1);
    assert!(lives(&mut s));
    assert_eq!(s.chunks_that_live().at.iter().map(|c| (c.x, c.z)).collect::<Vec<_>>(), slow(&s));
}

/// A small wild world where much grows, and mobs turn up at night, while blocks change and players
/// walk and jump about: what it comes to, tick by tick.
fn wilds(name: &str, seed: u64, never: bool) -> (Vec<(String, Vec<u16>)>, usize) {
    let mut s = sim(name);
    s.mobs.luck.never = never;
    s.blocks.never = never;
    // (Nobody waits for the disk: when a chunk and its mobs are there decides who can turn up, and how far the light
    // of the blocks below goes.)
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        s.mobs.all_in_play((x, z));
        while !s.world.load_if_ready(crate::world::ChunkPos { x, z }) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let mut rng = fastrand::Rng::with_seed(seed);
    let ground = ["dirt", "dirt", "grass_block", "grass_block", "grass_block", "mycelium", "farmland", "sand", "stone", "ice", "water", "crimson_nylium", "lava", "oak_planks", "budding_amethyst"].map(|n| st(n, &[]));
    let above = [st("wheat", &[("age", "2")]), st("oak_leaves", &[("distance", "7")]), st("oak_leaves", &[("distance", "3")]), st("snow", &[]), st("stone", &[]), st("sugar_cane", &[]), st("oak_sapling", &[]), st("glowstone", &[]), st("lava", &[]), st("vine", &[("east", "true")]), st("cave_vines", &[]), st("kelp", &[]), st("oak_planks", &[])];
    for x in -32..48 {
        for z in -32..48 {
            s.world.set_block(x, -61, z, ground[rng.usize(0..ground.len())]);
            if rng.u8(0..8) == 0 {
                s.world.set_block(x, -60 + rng.i32(0..3), z, above[rng.usize(0..above.len())]);
            }
        }
    }
    s.rules.set("random_tick_speed", 40);
    s.rules.set("spawn_mobs", 1);
    s.rules.set("advance_time", 0);
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    let mut ids = Vec::new();
    let mut heard = Vec::new();
    for at in [[-30.5, -50.0, -30.5], [44.5, -50.0, 40.5]] {
        let (id, rx) = super::environment_tests::join(&mut s, at);
        s.players.get_mut(&id).unwrap().gamemode = 1;
        ids.push(id);
        heard.push(rx);
    }
    let (mut seen, mut most) = (Vec::new(), 0);
    for tick in 0..100 {
        for _ in 0..rng.usize(0..6) {
            let p = [rng.i32(-32..48), -61 + rng.i32(0..3), rng.i32(-32..48)];
            let state = if rng.bool() { 0 } else { ground[rng.usize(0..ground.len())] };
            s.set_block_flags(p, state, fl::ALL);
        }
        for &id in &ids {
            let far = if rng.u8(0..12) == 0 { 30.0 } else { 1.0 };
            let p = &mut s.players.get_mut(&id).unwrap().snap.pos;
            (p.x, p.z) = ((p.x + (rng.f64() - 0.5) * far).clamp(-31.0, 47.0), (p.z + (rng.f64() - 0.5) * far).clamp(-31.0, 47.0));
        }
        if tick == 50 {
            s.rules.set("random_tick_speed", 25);
        }
        s.run_tick();
        let mobs: Vec<String> = s.mobs.list.values().map(|m| format!("{} {} {:?}", m.id, m.t.name, m.pos)).collect();
        let blocks = (0..84 * 84 * 8).map(|i| s.world.get_block(i / 8 / 84 - 34, i % 8 - 62, i / 8 % 84 - 34)).collect();
        most = most.max(mobs.len());
        seen.push((format!("tick {tick} dice {}\n{}", fastrand::get_seed(), mobs.join("\n")), blocks));
    }
    assert_eq!((s.eng.living.looks_ahead(), s.mobs.early_spawns.is_some()), (!never, !never));
    (seen, most)
}

/// What the crew looks up a tick early changes nothing: neither what grows nor who turns up.
#[test]
fn many_threads_let_the_same_things_grow_as_one() {
    let mut most = 0;
    for seed in std::env::var("WILDS").map_or(1..4, |s| s.parse::<u64>().map_or(1..4, |n| n..n + 40)) {
        fastrand::seed(seed);
        let (one, _) = wilds("wilds-one", seed, true);
        fastrand::seed(seed);
        let (many, mobs) = wilds("wilds-many", seed, false);
        for ((a, here), (b, there)) in one.iter().zip(&many) {
            assert!(a == b, "seed {seed}:\none thread:   {a}\nmany threads: {b}");
            let differ: Vec<String> = (0..).zip(here.iter().zip(there)).filter(|(_, (h, t))| h != t).map(|(i, (&h, &t))| format!("{:?}: {} / {}", [i / 8 / 84 - 34, i % 8 - 62, i / 8 % 84 - 34], state_string(h), state_string(t))).collect();
            assert!(differ.is_empty(), "seed {seed}, {}: one thread / many threads\n{}", a.lines().next().unwrap_or_default(), differ.join("\n"));
        }
        most = most.max(mobs);
    }
    assert!(most > 5, "only {most} mobs came");
}
