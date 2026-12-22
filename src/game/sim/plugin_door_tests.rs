//! Doors, trapdoors and fence gates of plugins' own, in the game: placed, opened by hand and by
//! redstone, joined by fences and broken as vanilla's are. (`data::blocks::TEST_DOOR`,
//! `TEST_GATE` and `TEST_HATCH`, on the flat test world: grass top at y = -61.)

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::data::behavior::{self, Push};
use crate::data::blocks::{TEST_DOOR, TEST_GATE, TEST_HATCH, TEST_PLANKS};
use crate::plugin::content::{self, tests::with_test_blocks};

type Events = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A player at a place who holds some of a plugin block and looks north.
fn builder(s: &mut Sim, block: &str, at: [f64; 3], gamemode: u8) -> (i32, Events) {
    let c = content::get().unwrap();
    let (id, rx) = join(s, at);
    hold(s, id, c.stack(&c.items[c.block(block).unwrap().item], 8));
    s.players.get_mut(&id).unwrap().gamemode = gamemode;
    look(s, id, 180.0);
    (id, rx)
}

fn hold(s: &mut Sim, id: i32, stack: ItemStack) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack);
}

fn look(s: &mut Sim, id: i32, yaw: f32) {
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.yaw, p.snap.pos.pitch) = (yaw, 20.0);
}

fn says(s: &Sim, at: P, names: &[&str]) -> Vec<&'static str> {
    names.iter().map(|k| registry().prop(s.bs(at), k).unwrap_or("?")).collect()
}

/// The sounds a player has been told of since the last time.
fn heard(rx: &mut Events) -> Vec<&'static str> {
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::Sound { java, .. } = *e { Some(java) } else { None }).collect()
}

/// The blocks lying about as items, with how many, and take them away.
fn dropped(s: &mut Sim) -> Vec<(String, u8)> {
    let c = content::get().unwrap();
    let mut out = Vec::new();
    s.entities.retain(|_, e| match &e.body {
        Body::Item { stack, .. } => {
            out.push((c.of(stack).map(|i| i.id.clone()).unwrap_or_default(), stack.count));
            false
        }
        _ => true,
    });
    out
}

#[test]
fn a_door_of_a_plugin_is_a_door() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_door");
    let (id, _rx) = builder(&mut s, TEST_DOOR, [0.5, -60.0, 8.5], 0);
    let (_, mut other) = join(&mut s, [3.5, -60.0, 8.5]);
    let of = ["facing", "half", "hinge", "open", "powered"];
    // Both halves of it stand, its hinge on the side of the wall beside it.
    s.set_block_flags([1, -60, 5], st("stone", &[]), fl::ALL);
    s.use_item_on(id, 0, 0, -61, 5, 1, [0.5, 1.0, 0.5], false);
    let (lower, upper) = ([0, -60, 5], [0, -59, 5]);
    assert_eq!((says(&s, lower, &of), says(&s, upper, &of[..3])), (vec!["north", "lower", "right", "false", "false"], vec!["north", "upper", "right"]));
    assert_eq!(s.players[&id].inv.held().count, 7);
    // A hand opens it, by either half, and it sounds like wood.
    let open = |s: &Sim| (says(s, lower, &["open"])[0] == "true", says(s, upper, &["open"])[0] == "true");
    heard(&mut other);
    s.use_item_on(id, 0, 0, -59, 5, 3, [0.5, 0.5, 1.0], false);
    s.run(1);
    assert_eq!((open(&s), heard(&mut other).contains(&"block.wooden_door.open")), ((true, true), true));
    s.use_item_on(id, 0, 0, -60, 5, 3, [0.5, 0.5, 1.0], false);
    s.run(1);
    assert_eq!((open(&s), heard(&mut other).contains(&"block.wooden_door.close")), ((false, false), true));
    // So does redstone.
    s.set_block_flags([-1, -60, 5], st("redstone_block", &[]), fl::ALL);
    s.run(1);
    assert_eq!((open(&s), says(&s, lower, &["powered"])), ((true, true), vec!["true"]));
    s.set_block_flags([-1, -60, 5], ids::AIR, fl::ALL);
    s.run(1);
    assert_eq!(open(&s), (false, false));
    // Broken by either half it goes as a whole and drops once.
    dropped(&mut s);
    s.destroy_block_world(lower, true, 512);
    s.run(2);
    assert_eq!((s.bs(lower), s.bs(upper), dropped(&mut s)), (ids::AIR, ids::AIR, vec![(TEST_DOOR.to_string(), 1)]));
    s.set_block_flags(lower, st(TEST_DOOR, &[("half", "lower"), ("facing", "east")]), fl::ALL);
    s.set_block_flags(upper, st(TEST_DOOR, &[("half", "upper"), ("facing", "east")]), fl::ALL);
    s.destroy_block_world(upper, true, 512);
    s.run(2);
    assert_eq!((s.bs(lower), dropped(&mut s)), (ids::AIR, vec![(TEST_DOOR.to_string(), 1)]));
    // It needs room for two, and ground.
    s.set_block_flags(upper, st("stone", &[]), fl::ALL);
    s.use_item_on(id, 0, 0, -61, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((s.bs(lower), s.players[&id].inv.held().count), (ids::AIR, 7));
}

#[test]
fn a_trapdoor_of_a_plugin_can_open_by_redstone_alone() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_hatch");
    let (id, _rx) = builder(&mut s, TEST_HATCH, [0.5, -60.0, 8.5], 1);
    let (_, mut other) = join(&mut s, [3.5, -60.0, 8.5]);
    let of = ["facing", "half", "open", "powered", "waterlogged"];
    s.use_item_on(id, 0, 0, -61, 5, 1, [0.5, 1.0, 0.5], false);
    let at = [0, -60, 5];
    assert_eq!(says(&s, at, &of), ["south", "bottom", "false", "false", "false"]);
    // No hand opens it: what one holds is put against it.
    hold(&mut s, id, ItemStack::new(items::item_id("stone").unwrap(), 1));
    s.use_item_on(id, 0, 0, -60, 5, 1, [0.5, 0.2, 0.5], false);
    assert_eq!((says(&s, at, &["open"]), registry().block_of(s.bs([0, -59, 5])).name), (vec!["false"], "stone"));
    heard(&mut other);
    s.set_block_flags([1, -60, 5], st("redstone_block", &[]), fl::ALL);
    s.run(1);
    assert_eq!((says(&s, at, &["open"]), heard(&mut other).contains(&"block.iron_trapdoor.open")), (vec!["true"], true));
    // Water stands in it.
    s.set_block_flags([4, -61, 5], crate::data::generated::WATER, fl::ALL);
    let c = content::get().unwrap();
    hold(&mut s, id, c.stack(&c.items[c.block(TEST_HATCH).unwrap().item], 1));
    s.use_item_on(id, 0, 4, -62, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(says(&s, [4, -61, 5], &of[4..]), ["true"]);
    // A mob climbs through an open one above a ladder that faces the same way.
    let ladder = [10, -60, 10];
    s.set_block_flags([10, -60, 9], st("stone", &[]), fl::ALL);
    s.set_block_flags(ladder, st("ladder", &[("facing", "south")]), 2 | 16);
    let mut climbs = |facing, open| {
        s.set_block_flags([10, -59, 10], st(TEST_HATCH, &[("facing", facing), ("open", open)]), 2 | 16);
        crate::game::mob::motion::climbs_at(&crate::game::mob::view::Region::new(&s.world), [10, -59, 10], false)
    };
    assert_eq!((climbs("south", "true"), climbs("south", "false"), climbs("north", "true")), (true, false, false));
}

#[test]
fn a_gate_of_a_plugin_swings_away_and_fences_join_it() {
    let _content = with_test_blocks();
    let mut s = sim("plugin_gate");
    let (id, _rx) = builder(&mut s, TEST_GATE, [0.5, -60.0, 8.5], 1);
    let (_, mut other) = join(&mut s, [3.5, -60.0, 8.5]);
    let at = [0, -60, 5];
    s.use_item_on(id, 0, 0, -61, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(says(&s, at, &["facing", "in_wall", "open"]), ["north", "false", "false"]);
    // A fence beside it reaches for it, one before it does not.
    hold(&mut s, id, ItemStack::new(items::item_id("oak_fence").unwrap(), 8));
    s.use_item_on(id, 0, 1, -61, 5, 1, [0.5, 1.0, 0.5], false);
    s.use_item_on(id, 0, 0, -61, 6, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((says(&s, [1, -60, 5], &["west"]), says(&s, [0, -60, 6], &["north"])), (vec!["true"], vec!["false"]));
    s.set_block_flags([0, -60, 6], ids::AIR, fl::ALL);
    // It opens away from the player, whichever side that is.
    hold(&mut s, id, ItemStack::EMPTY);
    heard(&mut other);
    look(&mut s, id, 0.0);
    s.use_item_on(id, 0, 0, -60, 5, 2, [0.5, 0.5, 0.4], false);
    s.run(1);
    assert_eq!((says(&s, at, &["facing", "open"]), heard(&mut other).contains(&"block.fence_gate.open")), (vec!["south", "true"], true));
    // Between walls it sits lower.
    hold(&mut s, id, ItemStack::new(items::item_id("cobblestone_wall").unwrap(), 8));
    s.use_item_on(id, 0, -1, -61, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(says(&s, at, &["in_wall"]), ["true"]);
    // Shut it is too high to jump over, and open it stops nobody.
    let boxes = |open| {
        let shape = registry().info(st(TEST_GATE, &[("open", open)])).shape as usize;
        registry().shapes[shape].iter().map(|b| b[4]).collect::<Vec<_>>()
    };
    assert_eq!((boxes("false"), boxes("true")), (vec![1.5], vec![]));
}

/// What the rest of the game goes by: tags, pistons, fire, and the ids Bedrock knows them by.
#[test]
fn the_game_takes_them_for_vanillas() {
    let _content = with_test_blocks();
    let r = registry();
    let tagged = |tag: &str, name: &str| crate::data::items::tags().block(tag).unwrap().contains(r.block_index(r.block(name).unwrap().default));
    for (name, like) in [(TEST_DOOR, "oak_door"), (TEST_GATE, "oak_fence_gate"), (TEST_HATCH, "iron_trapdoor")] {
        for tag in ["doors", "wooden_doors", "mob_interactable_doors", "trapdoors", "wooden_trapdoors", "fence_gates", "unstable_bottom_center"] {
            assert_eq!(tagged(tag, name), tagged(tag, like), "{name} {tag}");
        }
        let (ours, theirs) = (r.block(name).unwrap(), r.block(like).unwrap());
        assert_eq!((r.acts_as(ours.base), r.kin_of(r.block_index(ours.base))), (like, Some(r.block_index(theirs.base))));
        for (a, b) in (ours.base..ours.base + ours.state_count()).zip(theirs.base..) {
            assert_eq!(r.props(a).collect::<Vec<_>>(), r.props(b).collect::<Vec<_>>());
            assert_eq!((behavior::push(a), r.info(a).dampening, r.info(a).shape), (behavior::push(b), r.info(b).dampening, r.info(b).shape));
        }
        let fire = |b: u16| (behavior::ignite_odds(b), behavior::burn_odds(b), behavior::liquid_container(b));
        assert_eq!(fire(r.block_index(ours.base)), fire(r.block_index(theirs.base)), "{name}");
    }
    assert_eq!(behavior::push(st(TEST_DOOR, &[])), Push::Destroy);
    // Bedrock is not told of redstone power or water: a state for each way they look.
    let bedrock = crate::data::java_to_bedrock();
    for (name, looks) in [(TEST_DOOR, 32), (TEST_GATE, 16), (TEST_HATCH, 16)] {
        let b = r.block(name).unwrap();
        let ids: std::collections::BTreeSet<u32> = (b.base..b.base + b.state_count()).map(|s| bedrock[s as usize]).collect();
        assert_eq!(ids.len(), looks, "{name}");
    }
    assert_eq!(r.acts_as(st(TEST_PLANKS, &[])), TEST_PLANKS);
}
