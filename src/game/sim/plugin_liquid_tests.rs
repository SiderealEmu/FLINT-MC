//! Liquids of plugins' own: how far and how fast they flow, what they turn into, what buckets and
//! dispensers do with them, and what they are to whoever is in them. (`data::blocks::TEST_SYRUP` and
//! `TEST_BRINE`, on the flat test world: grass top at y = -61.)

use super::environment_tests::join;
use super::interact_tests::{drain, give, survival};
use super::plugins::api_pos;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{COVERED, TEST_BRINE, TEST_SYRUP};
use crate::plugin::content::{self, tests::with_test_blocks};
use crate::plugin::{self as pl, Host};

const AT: P = [0, -60, 0];

fn name(s: &Sim, at: P) -> &'static str {
    registry().block_of(s.bs(at)).name
}

/// A source of one of them.
fn pour(s: &mut Sim, at: P, liquid: &str) {
    s.put(at, st(liquid, &[("level", "0")]));
}

/// The levels of what is in the blocks from `at` to the east, "-" where there is none of it.
fn levels(s: &Sim, at: P, liquid: &str, n: i32) -> Vec<&'static str> {
    (0..n).map(|x| [at[0] + x, at[1], at[2]]).map(|p| if name(s, p) == liquid { s.prop(p, "level") } else { "-" }).collect()
}

fn look(s: &mut Sim, id: i32, at: [f64; 3]) {
    let p = s.players.get_mut(&id).unwrap();
    let e = p.eye();
    let d = [at[0] - e[0], at[1] - e[1], at[2] - e[2]];
    p.snap.pos.yaw = (-d[0]).atan2(d[2]).to_degrees() as f32;
    p.snap.pos.pitch = (-d[1]).atan2(d[0].hypot(d[2])).to_degrees() as f32;
}

/// The bucket of one of them.
fn bucket(liquid: &str) -> ItemStack {
    let c = content::get().unwrap();
    c.stack(c.item(liquid).unwrap(), 1)
}

/// What a player holds: a plugin's item by its id.
fn held(s: &Sim, id: i32) -> String {
    let stack = s.players[&id].inv.held();
    content::get().unwrap().of(stack).map_or_else(|| stack.info().name.to_string(), |own| own.id.clone())
}

fn ticks(s: &mut TestSim, id: i32, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.whole_player_tick(id);
    }
}

#[test]
fn it_flows_as_far_and_as_fast_as_it_says() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_flow");
    pour(&mut s, AT, TEST_SYRUP);
    s.run(9);
    assert_eq!(levels(&s, AT, TEST_SYRUP, 2), ["0", "-"]);
    s.run(2);
    assert_eq!(levels(&s, AT, TEST_SYRUP, 3), ["0", "2", "-"]);
    s.run(60);
    assert_eq!(levels(&s, AT, TEST_SYRUP, 5), ["0", "2", "4", "6", "-"]);
    // Without its source it is gone.
    s.set_block_flags(AT, ids::AIR, fl::ALL);
    s.run(200);
    assert_eq!(levels(&s, AT, TEST_SYRUP, 4), ["-"; 4]);

    let far = [20, -60, 0];
    pour(&mut s, far, TEST_BRINE);
    s.run(80);
    assert_eq!(levels(&s, far, TEST_BRINE, 7), ["0", "1", "2", "3", "4", "5", "-"]);
    // Down a hole it falls, and goes on from there as from a source.
    s.set_block_flags([22, -61, 0], ids::AIR, fl::ALL);
    s.set_block_flags([22, -62, 0], ids::AIR, fl::ALL);
    s.run(80);
    assert_eq!((s.prop([22, -61, 0], "level"), s.prop([22, -62, 0], "level")), ("8", "8"));
}

/// A source is drawn as high as its block for as long as there is more of it on top.
#[test]
fn a_source_says_what_is_on_top_of_it() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_covered");
    let above = [0, -60, 0];
    let below = [0, -61, 0];
    pour(&mut s, below, TEST_SYRUP);
    assert_eq!(s.prop(below, "level"), "0");
    pour(&mut s, above, TEST_SYRUP);
    assert_eq!((s.prop(below, "level"), s.prop(above, "level")), (COVERED, "0"));
    s.run(100);
    assert_eq!(s.prop(below, "level"), COVERED, "it is a source all the same");
    s.set_block_flags(above, ids::AIR, fl::ALL);
    s.run(100);
    assert_eq!(s.prop(below, "level"), "0");
    // One that is poured in under it, too.
    pour(&mut s, [5, -60, 0], TEST_BRINE);
    s.set_block_flags([5, -61, 0], st(TEST_BRINE, &[("level", "0")]), fl::ALL);
    assert_eq!(s.prop([5, -61, 0], "level"), COVERED);
    // Something else on top is something else.
    pour(&mut s, [9, -61, 0], TEST_BRINE);
    s.put([9, -60, 0], st("glass", &[]));
    assert_eq!(s.prop([9, -61, 0], "level"), "0");
}

#[test]
fn it_hardens_where_its_plugin_says() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_hard");
    // Lava next to syrup, whichever was there first.
    pour(&mut s, [0, -60, 0], TEST_SYRUP);
    s.put([1, -60, 0], st("lava", &[("level", "0")]));
    assert_eq!((name(&s, [0, -60, 0]), name(&s, [1, -60, 0])), ("sandstone", "lava"));
    pour(&mut s, [2, -60, 0], TEST_SYRUP);
    assert_eq!(name(&s, [2, -60, 0]), "sandstone");
    // Brine makes clay of syrup when it flows up to it.
    pour(&mut s, [20, -60, 0], TEST_SYRUP);
    pour(&mut s, [24, -60, 0], TEST_BRINE);
    s.run(100);
    assert_eq!(name(&s, [20, -60, 0]), TEST_SYRUP, "the source is not reached: {:?}", (20..26).map(|x| name(&s, [x, -60, 0])).collect::<Vec<_>>());
    assert!((21..24).any(|x| name(&s, [x, -60, 0]) == "clay"));
    // Nobody said anything of water: neither goes where the other is.
    pour(&mut s, [40, -60, 0], TEST_SYRUP);
    s.put([43, -60, 0], st("water", &[("level", "0")]));
    s.run(100);
    let met: Vec<_> = (40..44).map(|x| name(&s, [x, -60, 0])).collect();
    assert_eq!((met[0], met[3]), (TEST_SYRUP, "water"), "{met:?}");
    assert!(met.iter().all(|n| [TEST_SYRUP, "water"].contains(n)), "{met:?}");
}

#[test]
fn only_one_that_renews_fills_the_gap_between_two_sources() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_renews");
    for (z, liquid) in [(0, TEST_SYRUP), (20, TEST_BRINE)] {
        for x in 0..3 {
            s.set_block_flags([x, -61, z], if x == 1 { ids::AIR } else { st(liquid, &[("level", "0")]) }, fl::ALL);
        }
    }
    s.run(100);
    assert_eq!((name(&s, [1, -61, 0]), s.prop([1, -61, 0], "level")), (TEST_SYRUP, "2"));
    assert_eq!((name(&s, [1, -61, 20]), s.prop([1, -61, 20], "level")), (TEST_BRINE, "0"));
}

#[test]
fn a_bucket_takes_it_and_pours_it_out() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_bucket");
    let pool = [0, -61, 0];
    pour(&mut s, pool, TEST_SYRUP);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 2.5]);
    survival(&mut s, id);
    look(&mut s, id, [0.5, -60.11, 0.5]);
    drain(&mut rx);
    give(&mut s, id, "bucket", 1);
    let use_it = |s: &mut TestSim| s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    use_it(&mut s);
    assert_eq!((name(&s, pool), held(&s, id)), ("air", TEST_SYRUP.to_string()));
    let full = s.players[&id].inv.held().clone();
    assert_eq!((full.count, full.max_stack(), pl::content::get().unwrap().of(&full).unwrap().display.as_str()), (1, 1, "Yolk Bucket"));
    // And back into the hole, from the hand of somebody who looks at its wall.
    look(&mut s, id, [0.5, -60.5, 0.02]);
    use_it(&mut s);
    assert_eq!((name(&s, pool), s.prop(pool, "level"), held(&s, id)), (TEST_SYRUP, "0", "bucket".to_string()));
    // What flows does not go into a bucket.
    pour(&mut s, [6, -60, 0], TEST_BRINE);
    s.run(20);
    s.players.get_mut(&id).unwrap().snap.pos.x = 7.5;
    look(&mut s, id, [7.5, -59.9, 0.5]);
    use_it(&mut s);
    assert_eq!((held(&s, id), s.prop([7, -60, 0], "level")), ("bucket".to_string(), "1"));

    // A Bedrock player's game looks through it and clicks what is behind.
    let p = s.players.get_mut(&id).unwrap();
    p.snap.edition = Edition::Bedrock;
    p.snap.pos.x = 0.5;
    look(&mut s, id, [0.5, -60.11, 0.5]);
    s.use_item_on(id, 0, 0, -62, 0, UP, [0.5, 1.0, 0.5], false);
    assert_eq!((name(&s, pool), held(&s, id)), ("air", TEST_SYRUP.to_string()));
    s.use_item_on(id, 0, 0, -62, 0, UP, [0.5, 1.0, 0.5], false);
    assert_eq!((name(&s, pool), held(&s, id)), (TEST_SYRUP, "bucket".to_string()));
}

#[test]
fn dispensers_take_it_and_pour_it_out() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_dispenser");
    let front = [1, -60, 0];
    s.put(AT, st("dispenser", &[("facing", "east"), ("triggered", "false")]));
    let inv = s.hopper_inv(AT).unwrap();
    s.inv_put(&inv, 0, bucket(TEST_BRINE));
    let fire = |s: &mut TestSim| {
        s.set_block_flags([0, -59, 0], st("redstone_block", &[]), fl::ALL);
        s.run(6);
        s.set_block_flags([0, -59, 0], ids::AIR, fl::ALL);
        s.run(2);
    };
    let inside = |s: &TestSim| s.inv_get(&inv, 0);
    fire(&mut s);
    assert_eq!((name(&s, front), s.prop(front, "level")), (TEST_BRINE, "0"));
    assert_eq!(inside(&s).info().name, "bucket");
    fire(&mut s);
    assert_ne!((name(&s, front), s.prop(front, "level")), (TEST_BRINE, "0"));
    assert!(inside(&s).stacks_with(&bucket(TEST_BRINE)), "{:?}", inside(&s));
}

/// To whoever is in it, it is water where it is deep.
#[test]
fn one_swims_where_it_is_deep_and_wades_where_it_flows() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_swim");
    // A basin, so that it stays where it is.
    for x in -1..=1 {
        for z in -1..=1 {
            for y in -60..=-58 {
                s.set_block_flags([x, y, z], ids::STONE, fl::ALL);
            }
        }
    }
    for y in [-60, -59, -58] {
        s.set_block_flags([0, y, 0], st(TEST_SYRUP, &[("level", "0")]), fl::ALL);
    }
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().env.fire = 100;
    ticks(&mut s, id, 20);
    let p = &s.players[&id];
    assert!(p.env.fire <= 0 && p.env.air < 300, "fire {}, air {}", p.env.fire, p.env.air);
    // (`on-fluid-touch`)
    let bather = |s: &Sim| s.bather(id).map(|(e, at, liquid, eyes)| (e.id, [at.x, at.y, at.z], liquid, eyes));
    assert_eq!(bather(&s), Some((id, [0, -60, 0], TEST_SYRUP, true)));

    pour(&mut s, [10, -60, 0], TEST_SYRUP);
    s.run(40);
    assert_eq!(s.prop([11, -60, 0], "level"), "2");
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.x, p.env.fire, p.env.air) = (11.5, 100, 300);
    ticks(&mut s, id, 5);
    let p = &s.players[&id];
    assert!(p.env.fire > 90 && p.env.air == 300, "fire {}, air {}", p.env.fire, p.env.air);
    assert_eq!(bather(&s), Some((id, [11, -60, 0], TEST_SYRUP, false)));
    // Above what is left of it one touches nothing; beside a source one does with a shoulder.
    s.players.get_mut(&id).unwrap().snap.pos.y = -59.3;
    assert_eq!(bather(&s), None);
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.x, p.snap.pos.y) = (10.5, -60.0);
    assert_eq!(bather(&s), Some((id, [10, -60, 0], TEST_SYRUP, false)));
}

#[test]
fn plugins_know_it_from_water() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_facts");
    let at = |p: P| api_pos(p, Dim::Overworld);
    assert_eq!(s.place_fluid(at(AT), TEST_BRINE), Ok(true));
    assert_eq!(s.place_fluid(at(AT), TEST_BRINE), Ok(false), "there is some");
    s.run(60);
    let f = s.fluid(at(AT)).unwrap();
    assert_eq!((f.id.as_str(), f.source, f.falling, f.height), (TEST_BRINE, true, false, 8.0 / 9.0));
    let f = s.fluid(at([3, -60, 0])).unwrap();
    assert_eq!((f.source, f.height, f.flow.x, f.flow.z), (false, 5.0 / 9.0, 1.0, 0.0));
    assert_eq!(s.take_fluid(at([3, -60, 0])), None);
    assert_eq!(s.take_fluid(at(AT)).as_deref(), Some(TEST_BRINE));
    assert_ne!(s.prop(AT, "level"), "0");
}

/// Nobody digs it, and what is built into it takes its place.
#[test]
fn it_gives_way_to_blocks_and_not_to_hands() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_liquid_dig");
    pour(&mut s, AT, TEST_SYRUP);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 2.5]);
    for gamemode in [0, 1] {
        s.players.get_mut(&id).unwrap().gamemode = gamemode;
        drain(&mut rx);
        s.dig(id, Dig::Start, AT[0], AT[1], AT[2]);
        s.dig(id, Dig::Finish, AT[0], AT[1], AT[2]);
        assert_eq!(name(&s, AT), TEST_SYRUP);
    }
    survival(&mut s, id);
    give(&mut s, id, "stone", 1);
    s.use_item_on(id, 0, AT[0], AT[1] - 1, AT[2], UP, [0.5, 1.0, 0.5], false);
    assert_eq!(name(&s, AT), "stone");
}
