//! Blocks plugins add, in the game: the two test builds always have
//! (`data::blocks::TEST_STONE`, a glowing stone that needs an iron pickaxe, and
//! `TEST_PLANKS`), with the content a plugin would have declared for them
//! (`plugin::content::tests::test_content`). On the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::explosion::Interaction;
use super::redstone_tests::{sim, st, stack};
use super::update::*;
use super::*;
use crate::data::blocks::{TEST_AXLE, TEST_CRATE, TEST_LANTERN, TEST_PLANKS, TEST_SHAFT, TEST_STEP, TEST_STONE, TEST_WINDOW};
use crate::plugin::content::{self, tests::with_test_blocks};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn hold(s: &mut Sim, id: i32, stack: ItemStack) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack);
}

fn hold_item(s: &mut Sim, id: i32, item: &str) {
    hold(s, id, ItemStack::new(items::item_id(item).unwrap(), 1));
}

fn mode(s: &mut Sim, id: i32, gamemode: u8) {
    s.players.get_mut(&id).unwrap().gamemode = gamemode;
}

/// The item stacks lying around.
fn dropped(s: &Sim) -> Vec<ItemStack> {
    s.entities
        .values()
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } => Some(stack.clone()),
            _ => None,
        })
        .collect()
}

fn clear_drops(s: &mut Sim) {
    s.entities.retain(|_, e| !matches!(e.body, Body::Item { .. }));
}

/// A player's ticks, with the game clock moving.
fn ticks(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_player(id);
    }
}

#[test]
fn a_plugin_block_is_placed_by_its_item_and_picked_back() {
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let glow = c.block(TEST_STONE).unwrap();
    let state = c.state_of(glow).unwrap();
    assert!(registry().is_custom(state));
    assert_eq!(st(TEST_STONE, &[]), state);

    let mut s = sim("plugin_block_place");
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    mode(&mut s, id, 0);
    hold(&mut s, id, c.stack(&c.items[glow.item], 3));
    drain(&mut rx);
    // on top of the grass
    s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(s.bs([0, -60, 0]), state, "the block stands on the grass");
    assert_eq!(s.players[&id].inv.held().count, 2, "one item went into it");
    let evs = drain(&mut rx);
    // A Java client took the item for a thing that places nothing: the server plays the
    // sound and swings the arm.
    assert!(evs.iter().any(|e| matches!(&**e, Event::Sound { java: "block.stone.place", .. })), "the place sound");
    assert!(evs.iter().any(|e| matches!(&**e, Event::Swing { id: i, offhand: false, own: true, .. } if *i == id)), "the arm swing");
    // it gives off its light
    assert_eq!(registry().info(state).emission, 7);

    // A creative player picks it: the item appears in the hand, and is found again
    // among other plugin items, which are all the same vanilla item underneath.
    mode(&mut s, id, 1);
    let shard = c.stack(c.item("flint_test:shard").unwrap(), 5);
    hold(&mut s, id, shard.clone());
    s.pick_block(id, [0, -60, 0], false);
    let p = &s.players[&id];
    assert_eq!(c.of(p.inv.held()).map(|i| i.id.as_str()), Some(TEST_STONE));
    let block_slot = p.inv.selected;
    assert!(p.inv.slots.iter().any(|x| x.stacks_with(&shard)), "the shards are still there");
    // pick again: the same slot, no second stack
    s.pick_block(id, [0, -60, 0], false);
    let p = &s.players[&id];
    assert_eq!(p.inv.selected, block_slot);
    assert_eq!(p.inv.slots.iter().filter(|x| c.of(x).is_some_and(|i| i.id == TEST_STONE)).count(), 1);
    // a vanilla block is still picked by its item
    s.pick_block(id, [0, -61, 0], false);
    assert_eq!(s.players[&id].inv.held().info().name, "grass_block");
}

/// A plugin block that turns (the test crate turns six ways, as a dispenser does) is placed
/// with its front toward the player, and commands name the way it faces as vanilla's.
#[test]
fn a_plugin_block_that_turns_faces_the_player_who_placed_it() {
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let krate = c.block(TEST_CRATE).unwrap();
    let mut s = sim("plugin_block_turn");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    mode(&mut s, id, 1);
    hold(&mut s, id, c.stack(&c.items[krate.item], 8));
    let look = |s: &mut Sim, yaw: f32, pitch: f32| {
        let p = s.players.get_mut(&id).unwrap();
        (p.snap.pos.yaw, p.snap.pos.pitch) = (yaw, pitch);
    };
    let facing = |s: &Sim, at: [i32; 3]| {
        let b = s.bs(at);
        (registry().block_of(b).name, registry().prop(b, "facing"))
    };
    // Looking north along the ground: the front faces south, back at the player.
    look(&mut s, 180.0, 20.0);
    s.use_item_on(id, 0, 0, -61, -2, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(facing(&s, [0, -60, -2]), (TEST_CRATE, Some("south")));
    // Looking east: it faces west.
    look(&mut s, -90.0, 20.0);
    s.use_item_on(id, 0, 2, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(facing(&s, [2, -60, 0]), (TEST_CRATE, Some("west")));
    // Looking almost straight down: it faces up.
    look(&mut s, 0.0, 80.0);
    s.use_item_on(id, 0, 0, -61, 2, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(facing(&s, [0, -60, 2]), (TEST_CRATE, Some("up")));
    // Commands take and give the way it faces.
    s.console_command(&format!("setblock 4 -60 4 {TEST_CRATE}[facing=down]"), false);
    assert_eq!(s.bs([4, -60, 4]), st(TEST_CRATE, &[("facing", "down")]));
    let tested = s.console_command(&format!("execute if block 4 -60 4 {TEST_CRATE}[facing=down]"), false).join(" ");
    assert!(tested.contains("pass"), "{tested}");
    // Every way it stands is the same block to the plugin content.
    assert!((0..6).all(|k| c.block_at(registry().block(TEST_CRATE).unwrap().base + k).is_some_and(|b| b.id == TEST_CRATE)));
}

/// A plugin block that gives off redstone (the test crate does) powers what is around it as
/// its plugin says, dust leads to it, the power coming into a block can be read, and what
/// it gave goes with it.
#[test]
fn plugin_blocks_give_and_read_redstone() {
    use crate::plugin::{BlockPos, Dimension, Host};
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_redstone");
    let (_id, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
    let pos = |p: [i32; 3]| BlockPos { dimension: Dimension::Overworld, x: p[0], y: p[1], z: p[2] };
    let prop = |s: &Sim, p: [i32; 3], k: &str| registry().prop(s.bs(p), k).map(str::to_string);
    let (at, lamp, dust) = ([0, -60, 0], [1, -60, 0], [0, -60, 1]);
    s.console_command(&format!("setblock 0 -60 0 {TEST_CRATE}"), false);
    s.console_command("setblock 1 -60 0 minecraft:redstone_lamp", false);
    s.console_command("setblock 0 -60 1 minecraft:redstone_wire", false);
    assert_eq!(prop(&s, dust, "north").as_deref(), Some("side"), "dust leads to a block that gives off redstone");

    Host::set_redstone_output(&mut *s, pos(at), 15).unwrap();
    assert_eq!((prop(&s, lamp, "lit").as_deref(), prop(&s, dust, "power").as_deref()), (Some("true"), Some("15")), "the lamp lights and the dust carries it");
    assert_eq!(Host::redstone_power(&mut *s, pos(lamp)), 15);
    assert!(Host::set_redstone_output(&mut *s, pos(lamp), 15).is_err(), "a vanilla block gives off nothing on a plugin's word");
    Host::set_redstone_output(&mut *s, pos(at), 0).unwrap();
    s.run(6);
    assert_eq!((prop(&s, lamp, "lit").as_deref(), prop(&s, dust, "power").as_deref()), (Some("false"), Some("0")));
    // A lever beside it: the block hears 15 coming in.
    s.console_command("setblock -1 -60 0 minecraft:lever[face=floor,powered=true]", false);
    assert_eq!(Host::redstone_power(&mut *s, pos(at)), 15);
    // Gone with its power: the dust goes dark and nothing is kept.
    Host::set_redstone_output(&mut *s, pos(at), 9).unwrap();
    assert_eq!(prop(&s, dust, "power").as_deref(), Some("9"));
    s.console_command("setblock 0 -60 0 minecraft:air", false);
    assert_eq!(prop(&s, dust, "power").as_deref(), Some("0"));
    assert!(s.plugins.redstone.given.is_empty() && s.plugins.redstone.heard.is_empty());
}

/// One side of a plugin block gives power to the block on that side only, strongly (as a
/// repeater's front): a lamp there lights, one on another side does not, a stone in front
/// passes it on to dust behind it, and the power coming in from each side can be read.
#[test]
fn plugin_blocks_give_redstone_from_one_side() {
    use crate::plugin::{BlockPos, Dimension, Direction, Host};
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_side_redstone");
    let (_id, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
    let pos = |p: [i32; 3]| BlockPos { dimension: Dimension::Overworld, x: p[0], y: p[1], z: p[2] };
    let prop = |s: &Sim, p: [i32; 3], k: &str| registry().prop(s.bs(p), k).map(str::to_string);
    let at = [0, -60, 0];
    s.console_command(&format!("setblock 0 -60 0 {TEST_CRATE}"), false);
    s.console_command("setblock 1 -60 0 minecraft:redstone_lamp", false);
    s.console_command("setblock -1 -60 0 minecraft:redstone_lamp", false);
    s.console_command("setblock 0 -60 1 minecraft:stone", false);
    s.console_command("setblock 0 -60 2 minecraft:redstone_wire", false);

    Host::set_side_redstone_output(&mut *s, pos(at), Direction::East, 15).unwrap();
    assert_eq!(prop(&s, [1, -60, 0], "lit").as_deref(), Some("true"), "the lamp on the east lights");
    assert_eq!(prop(&s, [-1, -60, 0], "lit").as_deref(), Some("false"), "the lamp on the west does not");
    assert_eq!(Host::side_redstone_power(&mut *s, pos([1, -60, 0]), Direction::West), 15);
    assert_eq!(Host::side_redstone_power(&mut *s, pos([-1, -60, 0]), Direction::East), 0);

    Host::set_side_redstone_output(&mut *s, pos(at), Direction::South, 12).unwrap();
    assert_eq!(prop(&s, [0, -60, 2], "power").as_deref(), Some("12"), "the stone it powers strongly passes its 12 to the dust behind it");

    Host::set_side_redstone_output(&mut *s, pos(at), Direction::East, 0).unwrap();
    s.run(6);
    assert_eq!(prop(&s, [1, -60, 0], "lit").as_deref(), Some("false"));
    // Power coming in from one side only.
    s.console_command("setblock 0 -60 -1 minecraft:lever[face=floor,powered=true]", false);
    assert_eq!(Host::side_redstone_power(&mut *s, pos(at), Direction::North), 15);
    assert_eq!(Host::side_redstone_power(&mut *s, pos(at), Direction::West), 0);
    s.console_command("setblock 0 -60 0 minecraft:air", false);
    assert!(s.plugins.redstone.sides.is_empty());
    // The dust behind the stone goes out with the block.
    s.run(2);
    assert_eq!(prop(&s, [0, -60, 2], "power").as_deref(), Some("0"));
}

#[test]
fn it_is_dug_at_its_own_speed_with_its_own_tool() {
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let state = st(TEST_STONE, &[]);
    let mut s = sim("plugin_block_dig");
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    mode(&mut s, id, 0);

    // Hardness 3 with an iron pickaxe (speed 6): 6 / 3 / 30 = a fifteenth a tick. The
    // dig is asked to finish by itself as soon as it is through, as the Java connection
    // asks for a plugin's block (the client cannot know when).
    s.set_block_flags([0, -60, 0], state, fl::ALL);
    hold_item(&mut s, id, "iron_pickaxe");
    drain(&mut rx);
    s.dig(id, Dig::Start, 0, -60, 0);
    s.dig(id, Dig::WhenDue, 0, -60, 0);
    ticks(&mut s, id, 13);
    assert_eq!(s.bs([0, -60, 0]), state, "not through after 13 ticks");
    ticks(&mut s, id, 2);
    assert_eq!(s.bs([0, -60, 0]), ids::AIR, "through after 15");
    let evs = drain(&mut rx);
    let stages: Vec<i8> = evs
        .iter()
        .filter_map(|e| match &**e {
            Event::BreakProgress { by, stage, .. } if *by == id => Some(*stage),
            _ => None,
        })
        .collect();
    assert_eq!(stages, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, -1], "the cracks grow, and go with the block");
    assert!(evs.iter().any(|e| matches!(&**e, Event::BlockBroken { by, state: st, .. } if *by == id && *st == state)));
    // it drops itself: the item that places it
    let drops = dropped(&s);
    assert_eq!(drops.len(), 1, "{drops:?}");
    assert_eq!((c.of(&drops[0]).map(|i| i.id.as_str()), drops[0].count), (Some(TEST_STONE), 1));
    assert!(drops[0].stacks_with(&c.block_item(c.block(TEST_STONE).unwrap())));
    clear_drops(&mut s);

    // Whoever lets go keeps the block, and one who goes on with another digs that one.
    for x in [0, 1] {
        s.set_block_flags([x, -60, 0], state, fl::ALL);
    }
    s.dig(id, Dig::Start, 0, -60, 0);
    s.dig(id, Dig::WhenDue, 0, -60, 0);
    ticks(&mut s, id, 10);
    s.dig(id, Dig::Abort, 0, -60, 0);
    ticks(&mut s, id, 20);
    assert_eq!(s.bs([0, -60, 0]), state, "given up");
    for x in [0, 1] {
        s.dig(id, Dig::Start, x, -60, 0);
        s.dig(id, Dig::WhenDue, x, -60, 0);
        ticks(&mut s, id, 10);
    }
    ticks(&mut s, id, 10);
    assert_eq!([0, 1].map(|x| s.bs([x, -60, 0])), [state, ids::AIR], "only the one it stayed with");
    clear_drops(&mut s);

    // A stone pickaxe is not enough: slower (4 / 3 / 100 a tick, 75 ticks) and no drop.
    s.set_block_flags([0, -60, 0], state, fl::ALL);
    hold_item(&mut s, id, "stone_pickaxe");
    s.dig(id, Dig::Start, 0, -60, 0);
    s.dig(id, Dig::WhenDue, 0, -60, 0);
    ticks(&mut s, id, 73);
    assert_eq!(s.bs([0, -60, 0]), state);
    ticks(&mut s, id, 2);
    assert_eq!(s.bs([0, -60, 0]), ids::AIR);
    assert!(dropped(&s).is_empty(), "nothing drops without an iron pickaxe");

    // The planks need no tool and drop what the plugin said: two of its own items.
    let planks = st(TEST_PLANKS, &[]);
    s.set_block_flags([0, -60, 0], planks, fl::ALL);
    hold(&mut s, id, ItemStack::EMPTY);
    s.destroy_block(id, 0, -60, 0);
    assert_eq!(s.bs([0, -60, 0]), ids::AIR);
    let drops = dropped(&s);
    assert_eq!(drops.len(), 1, "{drops:?}");
    assert_eq!((c.of(&drops[0]).map(|i| i.id.as_str()), drops[0].count), (Some("flint_test:shard"), 2));
}

#[test]
fn pistons_push_it_and_explosions_break_it() {
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let state = st(TEST_STONE, &[]);
    let mut s = sim("plugin_block_piston");
    s.set_block_flags([0, -60, 0], st("piston", &[("facing", "east")]), fl::ALL);
    s.set_block_flags([1, -60, 0], state, fl::ALL);
    s.set_block_flags([-1, -60, 0], st("redstone_block", &[]), fl::ALL);
    s.run(4);
    assert_eq!(s.prop([0, -60, 0], "extended"), "true");
    assert_eq!(s.bs([2, -60, 0]), state, "the piston pushed it along");

    // An explosion breaks it and it drops as itself (when it survives).
    let mut found = false;
    for _ in 0..40 {
        s.set_block_flags([8, -60, 8], state, fl::ALL);
        s.explode([8.5, -59.0, 8.5], 4.0, false, Interaction::Tnt, None, None);
        assert_eq!(s.bs([8, -60, 8]), ids::AIR);
        found |= dropped(&s).iter().any(|d| c.of(d).is_some_and(|i| i.id == TEST_STONE));
    }
    assert!(found, "TNT keeps what it breaks");
}

#[test]
fn worlds_keep_it_under_its_own_name() {
    use crate::nbt::Tag;
    use crate::world::chunk::{Chunk, flat_template, palette_entry, state_nbt};
    let state = st(TEST_STONE, &[]);
    let saved = state_nbt(state);
    assert_eq!(saved.str("id"), Some(TEST_STONE));
    assert_eq!(palette_entry(&Tag::Compound(saved)), Some(state));
    assert_eq!(palette_entry(&Tag::String(TEST_PLANKS.into())), Some(st(TEST_PLANKS, &[])));
    // a block of a plugin that is gone is nothing the server knows
    assert_eq!(palette_entry(&Tag::String("gone:block".into())), None);

    // a block that turns keeps the way it faces
    let up = st(TEST_CRATE, &[("facing", "up")]);
    assert_eq!(palette_entry(&Tag::Compound(state_nbt(up))), Some(up));

    let mut chunk = flat_template();
    chunk.set(3, 4, 5, state);
    chunk.set(4, 4, 5, st(TEST_PLANKS, &[]));
    chunk.set(5, 4, 5, up);
    let back = Chunk::from_nbt(&chunk.to_nbt(0, 0)).expect("the chunk reads back");
    assert_eq!(back.get(3, 4, 5), state);
    assert_eq!(back.get(4, 4, 5), st(TEST_PLANKS, &[]));
    assert_eq!(back.get(5, 4, 5), up);
    assert_eq!(back.get(3, 3, 5), ids::GRASS_BLOCK);
}

/// A plugin that is not here for a while takes nothing with it: its blocks stand as bedrock
/// and are saved as what they were.
#[test]
fn worlds_keep_blocks_of_plugins_that_are_missing() {
    use crate::nbt::{Compound, Tag};
    use crate::world::chunk::{Chunk, flat_template, state_nbt};
    use crate::world::missing;
    let own = |name: &str, props: &[(&str, &str)]| {
        let mut c = Compound::new();
        c.insert("id", Tag::String(name.into()));
        if !props.is_empty() {
            let mut p = Compound::new();
            props.iter().for_each(|(k, v)| p.insert(*k, Tag::String(v.to_string())));
            c.insert("properties", Tag::Compound(p));
        }
        Tag::Compound(c)
    };
    // Write a world as it was while the plugin was there: put its names in the place of
    // blocks of the game's own.
    let (shaft, cog) = (own("gone:shaft", &[("axis", "x")]), own("gone:cog", &[]));
    let mut chunk = flat_template();
    chunk.set(3, 4, 5, st("gold_block", &[]));
    chunk.set(4, 4, 5, st("gold_block", &[]));
    chunk.set(15, 9, 15, st("emerald_block", &[]));
    chunk.set(6, 4, 6, ids::BEDROCK);
    for (x, y, z) in (0..4096).map(|i| (i & 15, i >> 8, (i >> 4) & 15)) {
        chunk.set(x, 32 + y, z, st("emerald_block", &[]));
    }
    let mut held = Compound::new();
    for (k, v) in [("x", 3), ("y", -60), ("z", 5)] {
        held.insert(k, Tag::Int(v));
    }
    held.insert("id", Tag::String("flint:block".into()));
    held.insert("power", Tag::Int(7));
    chunk.block_entities.insert(crate::world::chunk::be_key(3, -60, 5), held);
    let rename = |c: &mut Compound| {
        fn walk(t: &mut Tag, from: &Tag, to: &Tag) {
            if t == from {
                *t = to.clone();
                return;
            }
            match t {
                Tag::Compound(c) => c.0.iter_mut().for_each(|(_, t)| walk(t, from, to)),
                Tag::List(_, l) => l.iter_mut().for_each(|t| walk(t, from, to)),
                _ => {}
            }
        }
        let mut t = Tag::Compound(std::mem::take(c));
        walk(&mut t, &Tag::Compound(state_nbt(st("gold_block", &[]))), &shaft);
        walk(&mut t, &Tag::Compound(state_nbt(st("emerald_block", &[]))), &cog);
        let Tag::Compound(back) = t else { unreachable!() };
        *c = back;
    };
    let mut saved = chunk.to_nbt(0, 0);
    rename(&mut saved);

    // Without the plugin.
    let mut here = Chunk::from_nbt(&saved).unwrap();
    assert!([here.get(3, 4, 5), here.get(4, 4, 5), here.get(15, 9, 15), here.get(0, 40, 0)].iter().all(|&s| s == missing::STAND_IN));
    assert_eq!((here.get(3, 3, 5), here.get(5, 4, 5)), (ids::GRASS_BLOCK, ids::AIR));
    assert!(missing::whose().contains(&"gone".to_string()));
    // One of them is taken away meanwhile and something is built next to them.
    here.set(4, 4, 5, ids::AIR);
    here.set(5, 4, 5, st("oak_planks", &[]));
    let again = here.to_nbt(0, 0);
    // (Also when the chunk was not touched for some starts.)
    let again = Chunk::from_nbt(&again).unwrap().to_nbt(0, 0);

    // The plugin is back: what was never touched is there as it was.
    let mut back = again.clone();
    fn renamed(t: &mut Tag, from: &Tag, to: &Tag) {
        if t == from {
            *t = to.clone();
        }
        match t {
            Tag::Compound(c) => c.0.iter_mut().for_each(|(_, t)| renamed(t, from, to)),
            Tag::List(_, l) => l.iter_mut().for_each(|t| renamed(t, from, to)),
            _ => {}
        }
    }
    let mut t = Tag::Compound(std::mem::take(&mut back));
    renamed(&mut t, &shaft, &Tag::Compound(state_nbt(st("gold_block", &[]))));
    renamed(&mut t, &cog, &Tag::Compound(state_nbt(st("emerald_block", &[]))));
    let Tag::Compound(back) = t else { unreachable!() };
    let back = Chunk::from_nbt(&back).unwrap();
    assert!(back.missing.is_none());
    assert_eq!((back.get(3, 4, 5), back.get(4, 4, 5), back.get(5, 4, 5)), (st("gold_block", &[]), ids::AIR, st("oak_planks", &[])));
    assert_eq!((back.get(15, 9, 15), back.get(6, 4, 6)), (st("emerald_block", &[]), ids::BEDROCK));
    assert!((0..4096).all(|i| back.get(i & 15, 32 + (i >> 8), (i >> 4) & 15) == st("emerald_block", &[])));
    assert_eq!(back.block_entities.values().next().and_then(|b| b.int("power")), Some(7));
}

/// The block palette of a Java chunk's first section.
fn java_palette(tail: &[u8]) -> Vec<i32> {
    let mut r = crate::net::buf::Reader::new(tail);
    assert_eq!(r.var().unwrap(), 3, "three heightmaps");
    for _ in 0..3 {
        r.var().unwrap();
        let longs = r.var().unwrap() as usize;
        r.take(longs * 8).unwrap();
    }
    r.var().unwrap(); // the sections' length
    r.take(4).unwrap(); // block and fluid counts
    let bits = r.u8().unwrap();
    assert!((1..=8).contains(&bits), "a section with a palette");
    let n = r.var().unwrap();
    (0..n).map(|_| r.var().unwrap()).collect()
}

#[test]
fn a_java_client_is_sent_states_it_knows() {
    use crate::data::java_blocks::shown;
    use crate::world::chunk::flat_template;
    let reg = registry();
    let (stone, planks) = (st(TEST_STONE, &[]), st(TEST_PLANKS, &[]));
    let note = st("note_block", &[("instrument", "bass"), ("note", "9"), ("powered", "true")]);
    let mut chunk = flat_template();
    chunk.set(1, 4, 1, stone);
    chunk.set(2, 4, 1, planks);
    chunk.set(3, 4, 1, note);
    let palette = java_palette(&crate::world::encode::java_tail(&chunk));
    assert!(palette.iter().all(|&s| (s as usize) < reg.vanilla_states), "only vanilla states: {palette:?}");
    for (what, state) in [("the glowing stone", stone), ("the planks", planks)] {
        let sent = shown(state);
        assert!(palette.contains(&(sent as i32)), "{what} is in the chunk as {sent}");
        assert_eq!(reg.block_of(sent).name, "note_block");
        assert!(reg.prop(sent, "instrument") != Some("harp") || reg.prop(sent, "powered") != Some("false"), "a state no real note block is shown as");
    }
    // the real note block keeps its note (the colour of its particle) and nothing else
    let sent = shown(note);
    assert!(palette.contains(&(sent as i32)) && !palette.contains(&(note as i32)));
    assert_eq!((reg.prop(sent, "instrument"), reg.prop(sent, "note"), reg.prop(sent, "powered")), (Some("harp"), Some("9"), Some("false")));
    // vanilla's blocks are sent as they are
    assert!(palette.contains(&(ids::GRASS_BLOCK as i32)) && palette.contains(&(ids::BEDROCK as i32)));
}

/// A plugin block that can be seen through, or is not drawn at all, is to the game what
/// glass is, and to the light what leaves are (which is what a Java client is shown).
#[test]
fn light_goes_through_an_open_plugin_block_and_redstone_does_not() {
    use crate::data::java_blocks::shown;
    use crate::game::mob::blocks::{SpawnClass, valid_spawn};
    let reg = registry();
    let (planks, window, shaft) = (st(TEST_PLANKS, &[]), st(TEST_WINDOW, &[]), st(TEST_SHAFT, &[("axis", "x")]));
    let (leaves, glass) = (st("spruce_leaves", &[]), st("glass", &[]));
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_open");
    let (id, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
    let put = |s: &mut Sim, at: [i32; 3], state: u16| {
        s.set_block_flags(at, state, fl::ALL);
        s.send_block_changes();
    };

    // Under the open sky, and beside a torch in a sealed room of stone: in the block and
    // behind it the light is what it is in leaves.
    let mut seen = Vec::new();
    for (i, state) in [planks, window, shaft, leaves].into_iter().enumerate() {
        let x = i as i32 * 8 - 8;
        put(&mut s, [x, -58, 0], state);
        let sky = (s.world.sky_light(x, -58, 0), s.world.sky_light(x, -59, 0));
        for dx in -1..=3 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let inside = (0..=2).contains(&dx) && (dy, dz) == (0, 0);
                    put(&mut s, [x + dx, -50 + dy, dz], if inside { ids::AIR } else { ids::STONE });
                }
            }
        }
        put(&mut s, [x + 1, -50, 0], state);
        put(&mut s, [x, -50, 0], st("glowstone", &[]));
        seen.push((sky, s.world.block_light(x + 1, -50, 0), s.world.block_light(x + 2, -50, 0)));
    }
    assert_eq!(seen[0], ((0, 14), 0, 0), "nothing goes through planks");
    assert_eq!(seen[3], ((14, 14), 14, 13), "leaves");
    assert_eq!((seen[1], seen[2]), (seen[3], seen[3]));

    // Redstone goes through planks, not through these: a lever on top, a lamp beside.
    for (z, state, on) in [(20, planks, true), (24, window, false), (28, shaft, false), (32, glass, false)] {
        put(&mut s, [0, -60, z], state);
        put(&mut s, [0, -59, z], st("lever", &[("face", "floor"), ("powered", "true")]));
        put(&mut s, [1, -60, z], st("redstone_lamp", &[]));
        assert_eq!(s.best_neighbor_signal([1, -60, z]) > 0, on, "{}", reg.block_of(state).name);
    }
    // No mob spawns on them, nobody suffocates in them, and a torch stands on them.
    for (state, solid) in [(planks, true), (window, false), (shaft, false), (glass, false)] {
        let name = reg.block_of(state).name;
        assert_eq!(valid_spawn(state, SpawnClass::Normal), solid, "{name}");
        assert_eq!(conductor(state), solid, "{name}");
        assert!(sturdy(state, crate::data::behavior::UP), "{name}");
    }
    // Lying another way it is another state here, and the same nothing to a Java client.
    let c = content::get().unwrap();
    mode(&mut s, id, 1);
    hold(&mut s, id, c.block_item(c.block(TEST_SHAFT).unwrap()));
    s.use_item_on(id, 0, 8, -61, 10, 1, [0.5, 1.0, 0.5], false);
    s.use_item_on(id, 0, 8, -60, 10, 5, [1.0, 0.5, 0.5], false);
    assert_eq!((s.bs([8, -60, 10]), s.bs([9, -60, 10])), (st(TEST_SHAFT, &[("axis", "y")]), shaft));
    assert_eq!(shown(s.bs([8, -60, 10])), shown(shaft));
    assert_eq!(reg.block_of(shown(shaft)).name, "spruce_leaves");
    // Beside it a note block plays what its wood plays, not glass's note.
    assert_eq!(crate::data::behavior::instrument(shaft), crate::data::behavior::instrument(planks));
}

/// The light updates among a player's events: for each, the chunks with their heights.
/// Blocks that are not full cubes: what is walked against, stood on and pointed at is what
/// the block borrowed for a Java client has.
#[test]
fn a_plugin_block_can_be_a_slab_or_a_rod() {
    use crate::data::java_blocks::shown;
    use crate::game::mob::blocks::{SpawnClass, valid_spawn};
    let reg = registry();
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let mut s = sim("plugin_block_shapes");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    mode(&mut s, id, 1);
    // A rod lies along the face it is placed against, as a log does.
    hold(&mut s, id, c.block_item(c.block(TEST_AXLE).unwrap()));
    s.use_item_on(id, 0, 3, -61, 0, 1, [0.5, 1.0, 0.5], false);
    let up = s.bs([3, -60, 0]);
    assert_eq!(up, st(TEST_AXLE, &[("axis", "y")]));
    // Against the side of the first, which one reaches at the rod's own edge.
    s.use_item_on(id, 0, 3, -60, 0, 5, [0.625, 0.5, 0.5], false);
    let along = s.bs([4, -60, 0]);
    assert_eq!(along, st(TEST_AXLE, &[("axis", "x")]));
    // A slab's front faces the player who placed it.
    (s.players.get_mut(&id).unwrap().snap.pos.yaw, s.players.get_mut(&id).unwrap().snap.pos.pitch) = (180.0, 20.0);
    hold(&mut s, id, c.block_item(c.block(TEST_STEP).unwrap()));
    s.use_item_on(id, 0, 0, -61, -3, 1, [0.5, 1.0, 0.5], false);
    let step = s.bs([0, -60, -3]);
    assert_eq!(step, st(TEST_STEP, &[("facing", "south")]));

    for (state, want) in [(up, [0.375, 0.0, 0.375, 0.625, 1.0, 0.625]), (along, [0.0, 0.375, 0.375, 1.0, 0.625, 0.625]), (step, [0.0, 0.0, 0.0, 1.0, 0.5, 1.0])]
    {
        let name = reg.block_of(state).name;
        for s in [state, shown(state)] {
            assert_eq!(reg.shapes[reg.info(s).shape as usize].iter().map(|b| b.map(|v| v as f64)).collect::<Vec<_>>(), [want], "{name}");
            assert_eq!(crate::data::outlines::boxes(s, [0; 3]).collect::<Vec<_>>(), [want], "{name}");
        }
        assert!(!conductor(state) && !valid_spawn(state, SpawnClass::Normal), "{name}");
    }
    // An item falls onto the slab, not through it and not onto a full block's top.
    s.console_command("summon item 0.5 -58 -2.5 {Item:{id:\"minecraft:stone\",count:1},PickupDelay:100}", false);
    for _ in 0..30 {
        s.tick += 1;
        s.tick_entities();
    }
    let y = s.entities.values().find(|e| matches!(e.body, Body::Item { .. })).unwrap().pos[1];
    assert!((y + 59.5).abs() < 1e-3, "it lies at {y}");
    // The slab did not ask for water, so it has no property for it.
    assert_eq!(reg.props(step).map(|(k, _)| k).collect::<Vec<_>>(), ["facing"]);
}

/// A block that can stand in water does as a vanilla slab does: water stays where it is
/// placed, flows into it and comes out of it, and buckets fill and empty it.
#[test]
fn a_plugin_block_can_stand_in_water() {
    use crate::data::java_blocks::shown;
    let reg = registry();
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let mut s = sim("plugin_block_water");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    mode(&mut s, id, 1);
    let air = crate::data::generated::AIR;
    let water = crate::data::generated::WATER;
    let window = |wet| st(TEST_WINDOW, &[("waterlogged", wet)]);
    // Placed on dry ground it is dry, placed into a pool it is not.
    hold(&mut s, id, c.block_item(c.block(TEST_WINDOW).unwrap()));
    s.use_item_on(id, 0, 3, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(s.bs([3, -60, 0]), window("false"));
    s.set_block_flags([2, -61, 2], water, fl::ALL);
    s.use_item_on(id, 0, 2, -62, 2, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(s.bs([2, -61, 2]), window("true"));
    // To a Java client a wet block is a wet one of its own; to Bedrock it is the same block
    // with water in the second layer.
    let sent = shown(window("true"));
    assert_eq!((reg.block_of(sent).name, reg.prop(sent, "waterlogged")), ("spruce_leaves", Some("true")));
    let bedrock = crate::data::java_to_bedrock();
    assert_eq!(bedrock[window("true") as usize], bedrock[window("false") as usize]);
    assert!(crate::world::encode::bedrock_water_layer(window("true")) && !crate::world::encode::bedrock_water_layer(window("false")));
    // Broken it leaves its water.
    s.destroy_block_world([2, -61, 2], false, 512);
    assert_eq!(s.bs([2, -61, 2]), water);
    s.set_block_flags([2, -61, 2], st("dirt", &[]), fl::ALL);

    // A bucket of water fills it, and an empty one takes the water back.
    hold_item(&mut s, id, "water_bucket");
    (s.players.get_mut(&id).unwrap().snap.pos.yaw, s.players.get_mut(&id).unwrap().snap.pos.pitch) = (-90.0, 26.0);
    s.use_item(id, 0);
    assert_eq!(s.bs([3, -60, 0]), window("true"));
    // A full cube keeps its water in, as vanilla's leaves do.
    s.run(12);
    assert_eq!((s.bs([4, -60, 0]), s.bs([3, -60, 1])), (air, air));
    hold_item(&mut s, id, "bucket");
    s.use_item(id, 0);
    assert_eq!(s.bs([3, -60, 0]), window("false"));

    // A rod between two sources lets their water in; its own way is kept.
    let axle = |wet| st(TEST_AXLE, &[("axis", "z"), ("waterlogged", wet)]);
    s.set_block_flags([-5, -60, 0], axle("false"), fl::ALL);
    s.set_block_flags([-6, -60, 0], water, fl::ALL);
    s.set_block_flags([-4, -60, 0], water, fl::ALL);
    s.run(12);
    assert_eq!(s.bs([-5, -60, 0]), axle("true"));
    // Its water flows on over the ground, past the rod.
    assert_eq!(reg.prop(s.bs([-5, -60, 1]), "level"), Some("1"));
    // The slab, which did not ask for it, keeps water out.
    s.set_block_flags([-3, -60, 0], st(TEST_STEP, &[]), fl::ALL);
    s.run(12);
    assert_eq!(s.bs([-3, -60, 0]), st(TEST_STEP, &[]));
    // A piston pushes it dry, as it does a vanilla slab.
    s.set_block_flags([10, -60, 10], window("true"), fl::ALL);
    s.set_block_flags([9, -60, 10], st("piston", &[("facing", "east")]), fl::ALL);
    s.set_block_flags([8, -60, 10], st("redstone_block", &[]), fl::ALL);
    s.run(6);
    assert_eq!(s.bs([11, -60, 10]), window("false"));

    // Commands know the property.
    s.console_command(&format!("setblock 20 -60 20 {TEST_WINDOW}[waterlogged=true]"), false);
    assert_eq!(s.bs([20, -60, 20]), window("true"));
}

fn light_events(evs: &[Arc<Event>]) -> Vec<Vec<(ChunkPos, i32, i32)>> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::BlockLight(list) => Some(list.clone()),
            _ => None,
        })
        .collect()
}

/// A plain Java client takes a glowing plugin block for a note block and would leave it
/// dark, or make it dark again when light changes next to it: the server sends its own
/// light whenever that can happen, and only then.
#[test]
fn its_glow_is_sent_to_clients_that_cannot_work_it_out() {
    use crate::data::java_blocks::{faintest_glow, hidden_glow};
    let (stone, planks, glowstone) = (st(TEST_STONE, &[]), st(TEST_PLANKS, &[]), st("glowstone", &[]));
    assert_eq!((hidden_glow(stone), hidden_glow(planks), hidden_glow(glowstone)), (Some((7, 7)), None, None));
    // A dim lantern is shown as a bright one: its light is wrong wherever any is.
    assert_eq!((hidden_glow(st(TEST_LANTERN, &[])), faintest_glow()), (Some((4, 15)), Some(4)));

    let mut s = sim("plugin_block_glow");
    let (_, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    fn change(s: &mut Sim, rx: &mut Rx, at: [i32; 3], state: u16) -> Vec<Vec<(ChunkPos, i32, i32)>> {
        drain(rx);
        s.set_block_flags(at, state, fl::ALL);
        s.send_block_changes();
        let evs = drain(rx);
        let changed = evs.iter().position(|e| matches!(**e, Event::BlockChanged { x, y, z, .. } if [x, y, z] == at));
        let lit = evs.iter().position(|e| matches!(**e, Event::BlockLight(_)));
        assert!(changed.is_some() && lit.is_none_or(|l| l > changed.unwrap()), "light follows the block it belongs to");
        light_events(&evs)
    }
    let rx = &mut rx;

    // A block that does not glow, and a vanilla block that does, need nothing.
    assert!(change(&mut s, rx, [40, -58, 40], planks).is_empty());
    assert!(change(&mut s, rx, [41, -58, 40], glowstone).is_empty());
    change(&mut s, rx, [41, -58, 40], ids::AIR);

    // The glowing block, three blocks from the corner where four chunks meet: light 7
    // reaches six blocks, so all four chunks, from six below it to six above.
    let at = [3, -58, 3];
    let lit = change(&mut s, rx, at, stone);
    let four: Vec<(ChunkPos, i32, i32)> = [(-1, -1), (-1, 0), (0, -1), (0, 0)].iter().map(|&(x, z)| (ChunkPos { x, z }, -64, -52)).collect();
    assert_eq!(lit, vec![four.clone()]);
    assert_eq!(s.world.block_light(4, -58, 3), 6, "the server lit it");

    // A change is close enough to wipe light 7 when it is at most 8 blocks away.
    assert_eq!(change(&mut s, rx, [3 + 8, -58, 3], planks), vec![four.clone()], "eight blocks away");
    assert_eq!(change(&mut s, rx, [3 + 4, -58 + 2, 3 - 2], planks), vec![four.clone()], "eight blocks away around corners");
    assert!(change(&mut s, rx, [3 + 9, -58, 3], planks).is_empty(), "nine blocks away");
    assert!(change(&mut s, rx, [3 + 4, -58 + 3, 3 - 2], planks).is_empty(), "nine blocks away around corners");
    // Taking the block away needs nothing: the client finds light without a source.
    assert!(change(&mut s, rx, at, ids::AIR).is_empty());
    assert!(change(&mut s, rx, [3, -58, 4], planks).is_empty(), "and nothing is left to keep lit");

    // Many in one section count as the box around them, so a wall costs no more.
    for i in 0..20 {
        s.set_block_flags([32 + i % 5, -58 + i / 5, 40], stone, fl::ALL);
    }
    s.send_block_changes();
    drain(rx);
    let lit = change(&mut s, rx, [34, -58, 44], planks);
    assert_eq!(lit.len(), 1);
    assert!(lit[0].contains(&(ChunkPos { x: 2, z: 2 }, -64, -49)), "{lit:?}");
    // To look for them makes no light: that of many changes in a row is made once, when somebody asks for it.
    let lit = |s: &Sim| s.world.blocks_if_loaded(ChunkPos { x: 2, z: 2 }).unwrap().1;
    assert!(!lit(&s), "it waits");
    assert_eq!(s.world.block_light(37, -58, 40), 6);
    assert!(lit(&s));

    // What a Java client is then sent: block light alone, for the sections asked for.
    // Here that is the lowest section of the world (light section 1: bit 1).
    let body = s.world.java_block_light(ChunkPos { x: 2, z: 2 }, -64, -49).unwrap();
    assert_eq!(&body[..7], &[0, 1, 0b010, 0, 0, 0, 1], "no sky light, one block light section, none empty");
    assert_eq!(&body[7..9], &[0x80, 0x10], "an array of 2048 bytes");
    assert_eq!(body.len(), 9 + 2048);
    // The block at x 32 (0 in the chunk), y -58 (6 in the section), z 40 (8) holds 7.
    let nibble = (6 << 8) | (8 << 4);
    assert_eq!(body[9 + nibble / 2] & 15, 7);
    // A wider range: the section under the world is dark, which the client is told too
    // (bit 0 of the last mask).
    let body = s.world.java_block_light(ChunkPos { x: 2, z: 2 }, -80, -49).unwrap();
    assert_eq!(&body[..10], &[0, 1, 0b10, 0, 1, 0b01, 0, 1, 0x80, 0x10]);
    assert_eq!(body.len(), 10 + 2048);
    assert!(s.world.java_block_light(ChunkPos { x: 900, z: 900 }, -64, -49).is_none(), "a chunk that is not loaded");
}

/// Commands take a plugin's blocks and items by their own ids.
#[test]
fn commands_take_plugin_ids() {
    let _content = with_test_blocks();
    let c = content::get().unwrap();
    let mut s = sim("plugin_block_commands");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    let name = s.players[&id].snap.name.to_string();
    let (stone, planks) = (st(TEST_STONE, &[]), st(TEST_PLANKS, &[]));
    // The console's answer to a command, as one line.
    let run = |s: &mut Sim, line: String| s.console_command(&line, false).join(" | ");
    let shards =
        |s: &Sim| s.players[&id].inv.slots.iter().filter(|i| c.of(i).is_some_and(|it| it.id == "flint_test:shard")).map(|i| i.count as u32).sum::<u32>();

    run(&mut s, format!("setblock 0 -60 0 {TEST_STONE}"));
    assert_eq!(s.bs([0, -60, 0]), stone);
    let (yes, no) = (run(&mut s, format!("execute if block 0 -60 0 {TEST_STONE}")), run(&mut s, format!("execute if block 0 -60 0 {TEST_PLANKS}")));
    assert!(yes.contains("pass") && no.contains("fail"), "{yes} / {no}");
    run(&mut s, format!("fill 1 -60 0 3 -60 0 {TEST_PLANKS} replace minecraft:air"));
    assert_eq!([s.bs([1, -60, 0]), s.bs([3, -60, 0]), s.bs([4, -60, 0])], [planks, planks, 0]);
    run(&mut s, format!("fill 0 -60 0 3 -60 0 minecraft:air replace {TEST_PLANKS}"));
    assert_eq!([s.bs([0, -60, 0]), s.bs([1, -60, 0]), s.bs([3, -60, 0])], [stone, 0, 0]);
    // a plugin's name is no vanilla block, and a vanilla name no plugin's
    run(&mut s, "setblock 0 -59 0 flint_test:stone".into());
    run(&mut s, "setblock 0 -59 0 minecraft:glow_stone".into());
    assert_eq!(s.bs([0, -59, 0]), 0);

    // items: /give hands out the plugin's item, /clear and item tests find it
    run(&mut s, format!("give {name} flint_test:shard 5"));
    run(&mut s, format!("give {name} {TEST_STONE} 2"));
    let held: Vec<(String, u8)> = s.players[&id].inv.slots.iter().filter_map(|i| c.of(i).map(|it| (it.id.clone(), i.count))).collect();
    assert_eq!(held, [("flint_test:shard".to_string(), 5), (TEST_STONE.to_string(), 2)]);
    let found = run(&mut s, format!("execute if items entity {name} container.* flint_test:shard"));
    assert!(found.contains("pass") && found.contains('5'), "{found}");
    run(&mut s, format!("clear {name} flint_test:shard 2"));
    assert_eq!(shards(&s), 3);
    assert_eq!(held_blocks(&s, id, c), 2, "the block's items are another item");
    // what is typed after the id is added to the item, which stays the plugin's
    run(&mut s, format!("give {name} flint_test:shard[custom_data={{quest:1b}},custom_name=\"Odd shard\"] 1"));
    assert_eq!(shards(&s), 4);
    let odd = s.players[&id].inv.slots.iter().find(|i| i.component("custom_name").is_some()).cloned().expect("the named shard");
    assert!(matches!(odd.component("custom_data"), Some(crate::nbt::Tag::Compound(d)) if d.get("quest").is_some() && d.get(content::MARK).is_some()));
    run(&mut s, "give @a flint_test:nothing".into());
    assert_eq!(shards(&s), 4);
}

fn held_blocks(s: &Sim, id: i32, c: &content::Registry) -> u32 {
    s.players[&id].inv.slots.iter().filter(|i| c.of(i).is_some_and(|it| it.id == TEST_STONE)).map(|i| i.count as u32).sum()
}

/// The items in a plugin block that holds some, as (slot, id, count).
fn inside(s: &mut Sim, p: [i32; 3]) -> Vec<(usize, String, u8)> {
    use crate::plugin::Host;
    let at = crate::plugin::BlockPos { dimension: crate::plugin::Dimension::Overworld, x: p[0], y: p[1], z: p[2] };
    s.container(at).unwrap().into_iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x.id, x.count))).collect()
}

/// To a Java client a plugin's block is one that takes no clicks. After one that it took the client
/// goes on with what is in its hands, which the server lets it do no more than with a chest.
#[test]
fn a_click_that_a_plugin_block_took_is_over() {
    use crate::data::blocks::TEST_BIN;
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_click_over");
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    mode(&mut s, id, 0);
    s.set_block_flags([0, -60, 0], st(TEST_BIN, &[]), fl::ALL);
    s.set_block_flags([0, -60, 1], st("stone", &[]), fl::ALL);
    let on = |s: &mut Sim, hand: u8, z: i32, seq: i32| s.handle(ToGame::UseItemOn { id, hand, x: 0, y: -60, z, face: 5, cursor: [1.0, 0.5, 0.5], sneaking: false, seq });
    let give = |s: &mut Sim| {
        let p = s.players.get_mut(&id).unwrap();
        p.inv.set(p.inv.selected, stack("apple", 5));
        p.inv.set(inventory::OFFHAND, stack("torch", 5));
        (p.food, p.inv.dirty) = (10, 0);
    };
    let torches = |s: &Sim| s.players[&id].inv.slots[inventory::OFFHAND].count;
    let front = |s: &Sim, z: i32| registry().block_of(s.world.get_block(1, -60, z)).name;

    give(&mut s);
    on(&mut s, 0, 0, 1);
    assert_ne!(s.players[&id].menu.kind, menu::MenuKind::Inventory);
    drain(&mut rx);
    s.handle(ToGame::UseItem { id, hand: 0, seq: 2 });
    on(&mut s, 1, 0, 3);
    s.handle(ToGame::UseItem { id, hand: 1, seq: 4 });
    let dirty = s.players[&id].inv.dirty;
    s.flush();
    let acks: Vec<i32> = drain(&mut rx).iter().filter_map(|e| if let Event::BlockAck(n) = &**e { Some(*n) } else { None }).collect();
    let p = &s.players[&id];
    assert_eq!((torches(&s), front(&s, 0), p.using.is_none(), acks.last()), (5, "air", true, Some(&4)));
    // The client may have done all that by itself: it gets both hands anew.
    assert_eq!(dirty & (1 << p.inv.selected | 1 << inventory::OFFHAND), 1 << p.inv.selected | 1 << inventory::OFFHAND);

    // The next press is another click, wherever it goes.
    s.handle(ToGame::CloseScreen { id });
    give(&mut s);
    on(&mut s, 0, 1, 5);
    on(&mut s, 1, 1, 7);
    assert_eq!((torches(&s), front(&s, 1)), (4, "wall_torch"));
    // And one with the other hand alone (the main hand's was on something else).
    on(&mut s, 1, 0, 8);
    assert_eq!((torches(&s), front(&s, 0)), (3, "wall_torch"));
}

/// A plugin block that holds items is a container like vanilla's: it opens on a click, with
/// its name on the screen, commands and comparators read it, its items are saved with the
/// world, and they spill when it breaks. Clients are told of no block entity.
#[test]
fn a_plugin_block_that_holds_items_opens_and_keeps_them() {
    use crate::data::blocks::TEST_BIN;
    use crate::plugin::Ev;
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_holds");
    s.plugins.want(Ev::ContentsChange);
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    mode(&mut s, id, 0);
    let (bin, at) = (st(TEST_BIN, &[]), [0, -60, 0]);
    s.set_block_flags(at, bin, fl::ALL);
    let told = |s: &mut Sim| std::mem::take(&mut s.plugins.contents).into_iter().map(|(_, p)| p).collect::<Vec<_>>();
    assert!(inside(&mut s, at).is_empty() && told(&mut s).is_empty());

    // It opens as a chest of its two rows, with nothing for a Bedrock client to look for.
    hold_item(&mut s, id, "apple");
    drain(&mut rx);
    s.use_item_on(id, 0, 0, -60, 0, 5, [1.0, 0.5, 0.5], false);
    let opened = drain(&mut rx).iter().find_map(|e| match &**e {
        Event::OpenScreen { kind, block, entity, title, .. } => Some((*kind, *block, *entity, title.as_ref().and_then(|t| t.as_str()).map(String::from))),
        _ => None,
    });
    assert_eq!(opened, Some((menu::MenuKind::Chest(2), None, None, Some("Wood Bin".into()))));
    // The apple goes in with a shift-click (the hotbar's first slot is 18 + 27).
    let window = s.players[&id].menu.window;
    s.handle(ToGame::Click { id, window, state_id: 0, slot: 45, button: 0, mode: 1 });
    assert_eq!(inside(&mut s, at), [(0, "minecraft:apple".to_string(), 1)]);
    assert_eq!(told(&mut s), [at], "the plugins hear of it");
    s.check_screens();
    assert_eq!(s.players[&id].menu.sources.len(), 1, "it stays open");

    // Commands reach every slot, and no other; a comparator reads how full it is.
    let run = |s: &mut Sim, line: &str| s.console_command(line, false).join(" | ");
    let said = run(&mut s, "item replace block 0 -60 0 container.17 with minecraft:dirt 64");
    assert!(said.contains("Replaced"), "{said}");
    let said = run(&mut s, "item replace block 0 -60 0 container.18 with minecraft:dirt 64");
    assert!(!said.contains("Replaced"), "{said}");
    assert_eq!(inside(&mut s, at), [(0, "minecraft:apple".to_string(), 1), (17, "minecraft:dirt".to_string(), 64)]);
    assert_eq!(told(&mut s), [at]);
    assert!(crate::data::behavior::analog_output(bin) && !crate::data::behavior::analog_output(st(TEST_PLANKS, &[])));
    assert_eq!(s.analog_signal(bin, at), 1);
    for i in 0..18 {
        run(&mut s, &format!("item replace block 0 -60 0 container.{i} with minecraft:dirt {}", if i < 9 { 64 } else { 1 }));
    }
    assert_eq!(s.analog_signal(bin, at), 8);
    run(&mut s, "item replace block 0 -60 0 container.3 with minecraft:apple 5");

    // The world keeps it all under the block's own id, and says nothing of it to clients.
    s.close_screen(id, true);
    s.containers.clear();
    let be = s.world.block_entity(0, -60, 0).unwrap();
    assert_eq!((be.str("id"), be.list("Items").map(|l| l.len())), (Some(TEST_BIN), Some(18)));
    assert_eq!(inside(&mut s, at)[3], (3, "minecraft:apple".to_string(), 5));
    let data = run(&mut s, "data get block 0 -60 0 Items[3].id");
    assert!(data.contains("minecraft:apple"), "{data}");
    let tail = |s: &Sim| s.world.with_loaded_chunk(ChunkPos { x: 0, z: 0 }, crate::world::encode::java_tail).unwrap().len();
    let with = tail(&s);
    s.world.set_block_entity(1, -60, 0, "chest", Default::default());
    assert!(tail(&s) > with, "a vanilla one is sent");
    // When its chunk comes into play the plugins hear that there is something in it.
    told(&mut s);
    s.plugin_chunks(vec![(0, 0, false), (1, 0, false)], Vec::new());
    assert_eq!(told(&mut s), [at]);

    // Pistons leave it where it is, and what it holds spills when it breaks.
    s.set_block_flags([1, -60, 0], st("piston", &[("facing", "west"), ("extended", "false")]), fl::ALL);
    s.set_block_flags([1, -59, 0], st("redstone_block", &[]), fl::ALL);
    s.run(6);
    assert_eq!(s.bs(at), bin);
    clear_drops(&mut s);
    run(&mut s, "setblock 0 -60 0 minecraft:air destroy");
    let out = dropped(&s);
    let count = |name: &str| out.iter().filter(|i| i.info().name == name).map(|i| i.count as u32).sum::<u32>();
    assert_eq!((count("dirt"), count("apple")), (8 * 64 + 9, 5));
    assert!(out.iter().any(|i| content::get().unwrap().of(i).is_some_and(|i| i.id == TEST_BIN)), "and the block itself");
    assert!(s.world.block_entity(0, -60, 0).is_none());
}

/// A plugin changes the property its block has of its own: the rest of the state, the items
/// and an open screen stay, and the light follows.
#[test]
fn a_plugin_block_changes_its_own_property_and_stays_itself() {
    use crate::data::blocks::TEST_BIN;
    use crate::plugin::Host;
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_property");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    mode(&mut s, id, 0);
    let at = [0, -60, 0];
    // Placed by a player it faces them, with the property's first value.
    let c = content::get().unwrap();
    hold(&mut s, id, c.block_item(c.block(TEST_BIN).unwrap()));
    s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
    let placed = s.bs(at);
    assert_eq!(registry().block_of(placed).name, TEST_BIN);
    assert_eq!(registry().prop(placed, "lit"), Some("false"));
    let way = registry().prop(placed, "facing").unwrap();

    let pos = crate::plugin::BlockPos { dimension: crate::plugin::Dimension::Overworld, x: 0, y: -60, z: 0 };
    s.console_command("item replace block 0 -60 0 container.4 with minecraft:apple 5", false);
    s.use_item_on(id, 0, 0, -60, 0, 5, [1.0, 0.5, 0.5], false);
    assert_eq!(s.players[&id].menu.sources.len(), 1);
    let light = |s: &Sim| s.world.block_light(1, -60, 0);
    assert_eq!(light(&s), 0);
    s.set_block_property(pos, "lit", "true").unwrap();
    let lit = s.bs(at);
    assert_eq!((registry().block_of(lit).name, registry().prop(lit, "lit"), registry().prop(lit, "facing")), (TEST_BIN, Some("true"), Some(way)));
    assert_eq!(s.get_block(pos), format!("{TEST_BIN}[facing={way},lit=true]"));
    assert_eq!(light(&s), 8, "one less than the block gives off");
    s.check_screens();
    assert_eq!(s.players[&id].menu.sources.len(), 1, "its screen stays open");
    assert_eq!(inside(&mut s, at), [(4, "minecraft:apple".to_string(), 5)]);
    s.close_screen(id, true);
    s.set_block_property(pos, "lit", "false").unwrap();
    assert_eq!((s.bs(at), light(&s)), (placed, 0));
    assert_eq!(inside(&mut s, at), [(4, "minecraft:apple".to_string(), 5)]);

    // Vanilla's blocks too, and nothing that is not there.
    s.set_block_flags([4, -60, 0], st("furnace", &[]), fl::ALL);
    let furnace = crate::plugin::BlockPos { x: 4, ..pos };
    s.set_block_property(furnace, "lit", "true").unwrap();
    assert_eq!(registry().prop(s.bs([4, -60, 0]), "lit"), Some("true"));
    let why = s.set_block_property(pos, "age", "1").unwrap_err();
    assert_eq!(why, "flint_test:wood_bin has no property age");
    let why = s.set_block_property(pos, "lit", "maybe").unwrap_err();
    assert_eq!(why, "the property lit of flint_test:wood_bin cannot be maybe: it is one of false, true");
    let why = s.set_block_property(crate::plugin::BlockPos { x: 9, ..pos }, "lit", "true").unwrap_err();
    assert_eq!(why, "minecraft:air has no property lit");
}

/// Hoppers fill the slots a plugin says are for that and empty the others.
#[test]
fn hoppers_fill_and_empty_a_plugin_block() {
    use crate::data::blocks::TEST_BIN;
    use crate::plugin::{Direction, Host};
    let _content = with_test_blocks();
    let mut s = sim("plugin_block_hoppers");
    let (above, at, below) = ([0, -58, 0], [0, -59, 0], [0, -60, 0]);
    s.set_block_flags(at, st(TEST_BIN, &[]), fl::ALL);
    s.set_block_flags(below, st("hopper", &[("facing", "down"), ("enabled", "true")]), fl::ALL);
    s.set_block_flags(above, st("hopper", &[("facing", "down"), ("enabled", "true")]), fl::ALL);
    let run = |s: &mut Sim, line: &str| s.console_command(line, false).join(" | ");
    run(&mut s, "item replace block 0 -58 0 container.0 with minecraft:cobblestone 3");
    for _ in 0..40 {
        s.tick += 1;
        super::interact_tests::tick_block_entities(&mut s);
    }
    // It went into the upper row, which no hopper empties.
    assert_eq!(inside(&mut s, at), [(0, "minecraft:cobblestone".to_string(), 3)]);
    assert!(inside(&mut s, below).is_empty());
    run(&mut s, "item replace block 0 -59 0 container.12 with minecraft:diamond 2");
    for _ in 0..40 {
        s.tick += 1;
        super::interact_tests::tick_block_entities(&mut s);
    }
    assert_eq!(inside(&mut s, at), [(0, "minecraft:cobblestone".to_string(), 3)]);
    assert_eq!(inside(&mut s, below), [(0, "minecraft:diamond".to_string(), 2)]);
    // Other plugins' machines are held to the same slots.
    let pos = crate::plugin::BlockPos { dimension: crate::plugin::Dimension::Overworld, x: 0, y: -59, z: 0 };
    assert_eq!(s.extract_item(pos, None, 64, Some(Direction::Down)).unwrap().map(|i| i.id), None);
    let stone =
        crate::plugin::ItemStack { id: "minecraft:stone".into(), count: 64, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    for _ in 0..8 {
        assert!(s.insert_item(pos, &stone, Some(Direction::Up)).unwrap().is_none());
    }
    assert_eq!(s.insert_item(pos, &stone, Some(Direction::Up)).unwrap().map(|i| i.count), Some(64), "the lower row stays free");
}

/// `shard` is the plugin's own `flint_test:shard` while it asks, and `glow_stone` its block. What the game has is the
/// game's, and nobody else's names are found.
#[test]
fn a_plugin_calls_its_own_things_by_their_short_names() {
    use crate::plugin::{Host, own_names};
    let _content = with_test_blocks();
    let mut s = sim("plugin_short_names");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    let some = |id: &str| crate::plugin::ItemStack { id: id.into(), count: 3, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None };
    let at = |x| crate::plugin::BlockPos { dimension: crate::plugin::Dimension::Overworld, x, y: -60, z: 0 };
    assert_eq!(s.give_item(id, &some("shard")), Err("unknown item shard: did you mean flint_test:shard?".into()));

    let before = own_names::asks(own_names::whose("flint_test"));
    s.give_item(id, &some("shard")).unwrap();
    assert_eq!((s.count_items(id, "shard"), s.count_items(id, "flint_test:shard"), s.take_item(id, "shard", 1), s.count_items(id, "shard")), (3, 3, 1, 2));
    s.set_item_cooldown(id, "shard", 40).unwrap();
    assert_eq!((s.item_cooldown(id, "shard"), s.item_cooldown(id, "flint_test:shard"), s.item_cooldown(id, "stick")), (40, 40, 0));
    for (x, block) in [(0, "glow_stone"), (1, "herb"), (2, "stone"), (3, "glow_stone")] {
        Host::set_block(&mut *s, at(x), block).unwrap();
    }
    let there = [0, 1, 2, 3].map(|x| s.bs([x, -60, 0]));
    assert_eq!(there, [st(TEST_STONE, &[]), st("flint_test:herb", &[]), st("stone", &[]), st(TEST_STONE, &[])]);
    assert!(s.block_hardness("glow_stone").is_some());
    let shown = [crate::plugin::ShownBlock { pos: at(0), block: Some("herb".into()) }];
    s.show_blocks(id, &shown).unwrap();

    // Another plugin has no shard.
    own_names::asks(own_names::whose("other"));
    assert!(s.give_item(id, &some("shard")).is_err() && Host::set_block(&mut *s, at(0), "glow_stone").is_err());
    assert_eq!(s.show_blocks(id, &shown), Err("unknown block herb: did you mean flint_test:herb?".into()));
    own_names::asks(before);
}
