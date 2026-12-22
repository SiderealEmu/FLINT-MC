//! What lies flat, of plugins' own: who presses their plates and how strong these are, rails that
//! carry carts just as vanilla's do, and sheets on the ground. (`data::blocks::TEST_PAD` and those
//! after it, on the flat test world: grass top at y = -61. The event of a plate is with the others
//! in `plugin_news_tests.rs`.)

use super::environment_tests::join;
use super::minecart_tests::{GROUND, cart, pos, step, vel, world};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{TEST_BOOSTER, TEST_DETECTOR, TEST_PAD, TEST_PLATE, TEST_RAIL, TEST_SCALE};
use crate::plugin::content::{self, tests::with_test_blocks};
use std::collections::BTreeSet;

fn name(s: &Sim, at: P) -> &'static str {
    registry().block_of(s.bs(at)).name
}

fn summon(s: &mut Sim, what: &str) {
    s.console_command(&format!("summon {what}"), false);
}

fn clear(s: &mut Sim, kinds: &str) {
    s.console_command(&format!("kill @e[type={kinds}]"), false);
}

#[test]
fn plates_go_down_under_those_they_are_for() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_plates");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 8.5]);
    let (plate, scale) = ([0, -60, 0], [4, -60, 0]);
    for (at, block) in [(plate, TEST_PLATE), (scale, TEST_SCALE)] {
        s.put(at, st(block, &[]));
        s.put([at[0] + 1, -60, 0], st("redstone_wire", &[]));
        // Its power goes into the ground below it as well.
        s.set_block_flags([at[0], -62, 0], st("redstone_lamp", &[]), fl::ALL);
    }
    let wire = |s: &Sim, at: P| registry().prop(s.bs([at[0] + 1, -60, 0]), "power").unwrap().parse::<i32>().unwrap();
    let lit = |s: &Sim, at: P| registry().prop(s.bs([at[0], -62, 0]), "lit") == Some("true");
    // One for players and mobs stays up under an item, and the other tells one from sixteen.
    for x in [0.5, 4.5] {
        summon(&mut s, &format!("item {x} -60.0 0.5 {{Item:{{id:\"minecraft:stone\"}}}}"));
    }
    step(&mut s, 3);
    assert_eq!((s.prop(plate, "powered"), s.prop(scale, "power")), ("false", "1"));
    assert_eq!((wire(&s, plate), wire(&s, scale), lit(&s, plate), lit(&s, scale)), (0, 1, false, true));
    for i in 0..15 {
        summon(&mut s, &format!("item 4.5 -60.0 0.5 {{Item:{{id:\"minecraft:stone\",count:64}},Tags:[\"n{i}\"]}}"));
    }
    summon(&mut s, "pig 0.5 -60.0 0.5 {NoAI:1b}");
    step(&mut s, 12);
    assert_eq!((s.prop(plate, "powered"), s.prop(scale, "power")), ("true", "15"));
    assert_eq!((wire(&s, plate), wire(&s, scale), lit(&s, plate), lit(&s, scale)), (15, 15, true, true));
    // They come up again a while after everybody is gone.
    clear(&mut s, "!player");
    step(&mut s, 30);
    assert_eq!((s.prop(plate, "powered"), s.prop(scale, "power")), ("false", "0"));
    assert_eq!((wire(&s, plate), wire(&s, scale), lit(&s, plate), lit(&s, scale)), (0, 0, false, false));
    // A player, with a sound that is as deep as a plate of stone gives.
    s.enter_player(id);
    let at = s.players[&id].snap.pos;
    s.moved(id, Pos { x: 0.5, y: -60.0, z: 0.5, ..at });
    s.player_environment(id);
    assert_eq!(s.prop(plate, "powered"), "true");
    // It drops when the ground is dug away.
    s.set_block_flags([0, -61, 0], ids::AIR, fl::ALL);
    assert_eq!((name(&s, plate), wire(&s, plate)), ("air", 0));
}

/// Carts on a line that goes down a slope, round two corners and over rails with power and
/// without, tick for tick: where they are, how fast, and the states of the rails.
type Ride = Vec<([f64; 3], [f64; 3], f32, Vec<String>)>;

fn ride(name: &str, rail: &str, booster: &str) -> (TestSim, Ride) {
    let mut s = world(name);
    for x in 0..3 {
        s.set_block(x, -60, 0, ids::STONE, false);
    }
    let line: Vec<P> =
        (0..3).map(|x| [x, -59, 0]).chain((3..9).map(|x| [x, -60, 0])).chain((1..5).map(|z| [8, -60, z])).chain((9..14).map(|x| [x, -60, 4])).collect();
    for (i, &p) in line.iter().enumerate() {
        s.put(p, st(if i == 5 || i == 14 { booster } else { rail }, &[]));
    }
    s.put([5, -60, 1], st("redstone_block", &[]));
    let id = cart(&mut s, "minecart", [0.5, -59.0, 0.5], 0.4, "");
    let mut out = Vec::new();
    for _ in 0..70 {
        step(&mut s, 1);
        let rails = line.iter().map(|&p| registry().props(s.bs(p)).map(|(k, v)| format!("{k}={v} ")).collect()).collect();
        out.push((pos(&s, id), vel(&s, id), s.mobs.list[&id].pitch, rails));
    }
    (s, out)
}

#[test]
fn a_cart_runs_on_rails_of_a_plugin_as_on_vanillas() {
    let _content = with_test_blocks();
    let (_v, on_vanillas) = ride("plugin_ride_v", "rail", "powered_rail");
    let (s, on_own) = ride("plugin_ride_p", TEST_RAIL, TEST_BOOSTER);
    for (tick, (a, b)) in on_vanillas.iter().zip(&on_own).enumerate() {
        assert_eq!((a.0, a.1, &a.3), (b.0, b.1, &b.3), "tick {tick}");
    }
    let last = on_own.last().unwrap();
    assert!(last.0[2] > 4.0, "it came round both corners: {last:?}");
    let shapes: BTreeSet<&str> = last.3.iter().flat_map(|r| r.split(' ')).filter_map(|p| p.strip_prefix("shape=")).collect();
    assert_eq!(shapes, ["ascending_west", "east_west", "north_east", "north_south", "south_west"].into());
    assert_eq!((name(&s, [3, -60, 0]), s.prop([5, -60, 0], "powered"), s.prop([10, -60, 4], "powered")), (TEST_RAIL, "true", "false"));
    // A client leans a cart on the slope by itself on vanilla's, and as it is told on others.
    assert!(on_vanillas.iter().all(|t| t.2 == 0.0));
    for t in &on_own {
        let on_slope = t.0[0] > 3.0 && t.0[0] < 4.0 && t.0[2] == 0.5;
        assert_eq!(t.2.abs(), if on_slope { 44.93 } else { 0.0 }, "{t:?}");
    }
    // One that stands still faces along its rail there too. (A client turns it on vanilla's.)
    let mut s = world("plugin_stand");
    for (x, (rail, shape, want)) in [
        ("rail", "north_south", (0.0, 0.0)),
        (TEST_RAIL, "north_south", (90.0, 0.0)),
        (TEST_RAIL, "east_west", (0.0, 0.0)),
        (TEST_BOOSTER, "ascending_north", (90.0, -44.93)),
        (TEST_BOOSTER, "ascending_west", (0.0, -44.93)),
    ]
    .into_iter()
    .enumerate()
    {
        let x = x as i32 * 4;
        s.set_block_flags([x - 1, -60, 0], ids::STONE, fl::ALL);
        s.set_block_flags([x, -60, -1], ids::STONE, fl::ALL);
        s.set_block_flags([x, -60, 0], st(rail, &[("shape", shape)]), fl::CLIENTS);
        let id = cart(&mut s, "minecart", [x as f64 + 0.5, if shape.starts_with('a') { -59.4 } else { GROUND }, 0.5], 0.0, "");
        step(&mut s, 5);
        let m = &s.mobs.list[&id];
        assert_eq!((m.yaw, m.pitch), want, "{rail} {shape}");
    }
}

/// Rails of plugins and vanilla's go on to each other, but the ones that carry power hand it on to
/// their own kind only.
#[test]
fn rails_go_on_to_vanillas_and_keep_their_power() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_rails");
    s.put([0, -60, 0], st("rail", &[]));
    s.put([1, -60, 0], st(TEST_RAIL, &[]));
    s.put([1, -60, 1], st("rail", &[]));
    assert_eq!([[0, 0], [1, 0], [1, 1]].map(|[x, z]| s.prop([x, -60, z], "shape")), ["east_west", "south_west", "north_south"]);
    for x in 0..12 {
        s.put([x, -60, 4], st(if x == 10 { "powered_rail" } else { TEST_BOOSTER }, &[("shape", "east_west")]));
    }
    s.put([5, -60, 5], st("redstone_block", &[]));
    let on: Vec<bool> = (0..12).map(|x| s.prop([x, -60, 4], "powered") == "true").collect();
    assert_eq!(on, (0..12).map(|x| x < 10).collect::<Vec<_>>());
    s.set_block_flags([5, -60, 5], ids::AIR, fl::ALL);
    assert!((0..12).all(|x| s.prop([x, -60, 4], "powered") == "false"));
    // One that finds carts gives off power while one is on it, and a comparator reads its chest.
    for x in 0..5 {
        s.put([x, -60, 8], st(if x == 2 { TEST_DETECTOR } else { "rail" }, &[("shape", "east_west")]));
    }
    s.put([2, -60, 7], st("redstone_wire", &[]));
    join(&mut s, [30.5, GROUND, -20.5]);
    summon(
        &mut s,
        "chest_minecart 2.5 -60.0 8.5 {Items:[{Slot:0b,id:\"minecraft:stone\",count:64},{Slot:1b,id:\"minecraft:stone\",count:64},{Slot:2b,id:\"minecraft:stone\",count:64}]}",
    );
    step(&mut s, 3);
    assert_eq!((s.prop([2, -60, 8], "powered"), s.prop([2, -60, 7], "power"), s.detector_signal([2, -60, 8])), ("true", "15", 2));
    clear(&mut s, "chest_minecart");
    step(&mut s, 25);
    assert_eq!((s.prop([2, -60, 8], "powered"), s.prop([2, -60, 7], "power")), ("false", "0"));
    // Water stands in one, and the cart's item sets one on it.
    s.set_block_flags([9, -60, 8], crate::data::generated::WATER, fl::ALL);
    let (id, _rx) = join(&mut s, [9.5, GROUND, 10.5]);
    let c = content::get().unwrap();
    let hold = |s: &mut Sim, stack: ItemStack| {
        let p = s.players.get_mut(&id).unwrap();
        let slot = p.inv.selected;
        p.inv.set(slot, stack);
    };
    hold(&mut s, c.stack(&c.items[c.block(TEST_RAIL).unwrap().item], 8));
    s.use_item_on(id, 0, 9, -61, 8, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((name(&s, [9, -60, 8]), s.prop([9, -60, 8], "waterlogged")), (TEST_RAIL, "true"));
    hold(&mut s, ItemStack::new(items::item_id("minecart").unwrap(), 1));
    let carts = |s: &Sim| s.mobs.list.values().filter(|m| m.kind_id() == "minecraft:minecart").count();
    assert_eq!(carts(&s), 0);
    s.use_item_on(id, 0, 9, -60, 8, 1, [0.5, 0.1, 0.5], false);
    assert_eq!(carts(&s), 1);
}

/// A sheet lies on whatever is not air, turns with who lays it, and goes when that does, when a
/// piston pushes it or water comes. Nobody bumps into it.
#[test]
fn a_sheet_lies_on_what_is_below_it() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_sheet");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 8.5]);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let c = content::get().unwrap();
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, c.stack(&c.items[c.block(TEST_PAD).unwrap().item], 64));
    let mut lay = |s: &mut Sim, x: i32, y: i32| {
        s.use_item_on(id, 0, x, y - 1, 5, 1, [0.5, 1.0, 0.5], false);
        assert_eq!(name(s, [x, y, 5]), TEST_PAD, "{x} {y}");
    };
    // On a fence and on another sheet too, as a carpet.
    s.set_block_flags([2, -60, 5], st("oak_fence", &[]), fl::ALL);
    lay(&mut s, 0, -60);
    lay(&mut s, 0, -59);
    lay(&mut s, 2, -59);
    assert!(registry().prop(s.bs([0, -60, 5]), "facing").is_some());
    assert!(registry().shapes[registry().info(s.bs([0, -60, 5])).shape as usize].is_empty());
    let dropped =
        |s: &Sim| s.entities.values().filter(|e| matches!(&e.body, Body::Item { stack, .. } if c.of(stack).is_some_and(|i| i.id == TEST_PAD))).count();
    s.set_block_flags([0, -61, 5], ids::AIR, fl::ALL);
    assert_eq!((name(&s, [0, -60, 5]), name(&s, [0, -59, 5]), dropped(&s)), ("air", "air", 2));
    s.put([-2, -60, 5], st("piston", &[("facing", "east")]));
    lay(&mut s, -1, -60);
    s.put([-2, -60, 4], st("redstone_block", &[]));
    s.run(4);
    assert_eq!((name(&s, [-1, -60, 5]), dropped(&s)), ("piston_head", 3));
    lay(&mut s, 3, -60);
    s.set_block_flags([4, -60, 5], crate::data::generated::WATER, fl::ALL);
    s.run(20);
    assert_eq!((name(&s, [3, -60, 5]), dropped(&s)), ("water", 4));
}
