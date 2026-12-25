//! End gateways (gateway.rs).

use super::environment_tests::join;
use super::gateway::Gateway;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::nbt::{Compound, Tag};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// A gateway block at `at` leading to `exit`.
fn gateway(s: &mut Sim, at: P, exit: Option<P>, exact: bool) {
    s.set_block_flags(at, st("end_gateway", &[]), fl::CLIENTS | fl::KNOWN_SHAPE);
    let mut c = Compound::new();
    Gateway { age: 0, cooldown: 0, exit, exact }.save(&mut c);
    s.world.set_block_entity(at[0], at[1], at[2], "end_gateway", c);
}

/// A player's game tick as the level runs it (environment, then the portal timer).
fn tick(s: &mut Sim, id: i32) {
    s.enter_player(id);
    s.player_environment(id);
    s.player_portal_tick(id);
    s.flush();
}

fn put(s: &mut Sim, id: i32, at: [f64; 3]) {
    let p = s.players.get_mut(&id).unwrap();
    p.snap.pos.x = at[0];
    p.snap.pos.y = at[1];
    p.snap.pos.z = at[2];
}

fn pos(s: &Sim, id: i32) -> [f64; 3] {
    let p = s.players[&id].snap.pos;
    [p.x, p.y, p.z]
}

fn beams(evs: &[Arc<Event>], at: P) -> usize {
    evs.iter().filter(|e| matches!(***e, Event::BlockAction { x, y, z, action: 1, .. } if [x, y, z] == at)).count()
}

#[test]
fn walking_into_a_gateway_and_its_cooldown() {
    let mut t = sim("gateway-trip");
    let at = [3, -58, 3];
    gateway(&mut t, at, Some([40, -60, 3]), true);
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut t, [0.5, -60.0, 0.5]);
    drain(&mut ra);
    // Exact gateways put the traveller right at the exit, rotation kept.
    t.players.get_mut(&a).unwrap().snap.pos.yaw = 33.0;
    put(&mut t, a, [3.5, -58.5, 3.5]);
    tick(&mut t, a);
    assert_eq!(pos(&t, a), [40.5, -60.0, 3.5], "through at once");
    assert_eq!(t.players[&a].snap.pos.yaw, 33.0);
    t.tick_level();
    let evs = drain(&mut ra);
    assert_eq!(beams(&evs, at), 0, "the beam doesn't flash for someone taller than the gateway");
    assert!(!evs.iter().any(|e| matches!(**e, Event::PortalTravel)), "gateways make no portal sound");

    // For 40 ticks after, nobody else gets through.
    put(&mut t, b, [3.5, -58.5, 3.5]);
    for _ in 0..39 {
        t.tick_gateway(at);
        tick(&mut t, b);
        assert_eq!(pos(&t, b), [3.5, -58.5, 3.5], "the gateway is cooling down");
    }
    t.tick_gateway(at);
    t.tick_gateway(at);
    tick(&mut t, b);
    assert_eq!(pos(&t, b), [40.5, -60.0, 3.5], "then it lets the next one through");

    // It does for something small, and its block event starts the wait anew.
    for _ in 0..41 {
        t.tick_gateway(at);
    }
    drain(&mut ra);
    put(&mut t, a, [3.5, -58.5, 12.5]);
    assert!(t.gateway_admits(at, Aabb::at([3.5, -57.9, 3.5], 0.25, 0.25), [0.0; 3]));
    t.tick_gateway(at);
    t.tick_level();
    assert_eq!(beams(&drain(&mut ra), at), 1, "the beam flashes (block event 1)");
    for _ in 0..40 {
        assert!(!t.gateway_admits(at, Aabb::at([3.5, -57.9, 3.5], 0.25, 0.25), [0.0; 3]));
        t.tick_gateway(at);
    }
    assert!(t.gateway_admits(at, Aabb::at([3.5, -57.9, 3.5], 0.25, 0.25), [0.0; 3]));
}

#[test]
fn gateways_land_travellers_on_the_tallest_block_beside_the_exit() {
    let mut t = sim("gateway-land");
    let exit = [30, -50, 0];
    gateway(&mut t, [3, -58, 3], Some(exit), false);
    // A stone pillar up to y -45 two blocks from the exit, and bedrock (never chosen) higher.
    for y in -60..=-45 {
        t.set_block_flags([32, y, 1], st("stone", &[]), fl::CLIENTS);
    }
    t.set_block_flags([27, -40, 0], st("bedrock", &[]), fl::CLIENTS);
    // The exit's own column doesn't count either.
    t.set_block_flags([30, -30, 0], st("stone", &[]), fl::CLIENTS);
    let (a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    put(&mut t, a, [3.5, -58.0, 3.5]);
    tick(&mut t, a);
    assert_eq!(pos(&t, a), [32.5, -44.0, 1.5], "on top of the pillar");

    // An item goes through too (and the gateway's cooldown stops a second one).
    t.tick_level();
    for _ in 0..41 {
        t.tick_gateway([3, -58, 3]);
    }
    let item = t.spawn_entity([3.5, -58.0, 3.5], [0.0; 3], Body::Item { stack: crate::game::item::ItemStack::new(1, 1), pickup_delay: 10 });
    t.tick_entities();
    t.simple_portals(&[item]);
    let e = &t.entities[&item];
    assert_eq!(e.pos, [32.5, -44.0, 1.5], "the item came out on the pillar");
}

#[test]
fn age_beam_flashes_and_saving() {
    let mut t = sim("gateway-age");
    let at = [3, -58, 3];
    gateway(&mut t, at, None, false);
    let (_a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    for _ in 0..199 {
        t.tick_gateway(at);
    }
    assert_eq!(t.world.block_entity(at[0], at[1], at[2]).unwrap().int("Age"), Some(0), "the chunk keeps the age it had while the gateway is new");
    assert_eq!(t.block_entity_view(at).unwrap().int("Age"), Some(199), "who asks for its data is told the age it has");
    t.tick_gateway(at);
    assert_eq!(t.world.block_entity(at[0], at[1], at[2]).unwrap().int("Age"), Some(200), "then gets it once the spawning beam is over");
    drain(&mut ra);
    for _ in 200..2399 {
        t.tick_gateway(at);
    }
    t.tick_level();
    assert_eq!(beams(&drain(&mut ra), at), 0);
    t.tick_gateway(at);
    t.tick_level();
    assert_eq!(beams(&drain(&mut ra), at), 1, "every 2400 ticks of age the beam flashes on its own");
    t.store_gateway(at, true);
    let c = t.world.block_entity(at[0], at[1], at[2]).unwrap();
    assert_eq!(c.int("Age"), Some(2400));
    assert!(c.get("exit_portal").is_none() && c.get("ExactTeleport").is_none());
    // Without an exit outside the End, nothing happens.
    let (b, _rb) = join(&mut t, [0.5, -60.0, 0.5]);
    for _ in 0..41 {
        t.tick_gateway(at);
    }
    put(&mut t, b, [3.5, -58.0, 3.5]);
    tick(&mut t, b);
    assert_eq!(pos(&t, b), [3.5, -58.0, 3.5]);
}

#[test]
fn save_format() {
    let mut c = Compound::new();
    c.insert("exit_portal", Tag::IntArray(vec![1, 2, 3]));
    c.insert("Age", Tag::Long(77));
    c.insert("ExactTeleport", Tag::Byte(1));
    let g = Gateway::load(&c);
    assert_eq!(g, Gateway { age: 77, cooldown: 0, exit: Some([1, 2, 3]), exact: true });
    let mut far = Compound::new();
    far.insert("exit_portal", Tag::IntArray(vec![40_000_000, 2, 3]));
    assert_eq!(Gateway::load(&far).exit, None, "outside the spawnable bounds");
    let mut out = Compound::new();
    g.save(&mut out);
    assert_eq!(Gateway::load(&out), g);
}

/// The first trip through one of the dragon fight's gateways finds land 1024 blocks out (or
/// makes an island), builds a gateway there leading back, and remembers it.
#[test]
fn the_first_trip_builds_the_far_gateway() {
    let mut t = sim("gateway-far");
    let entry = [96, 75, 0];
    t.enter(Dim::End);
    gateway(&mut t, entry, None, false);
    t.enter(Dim::Overworld);
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.console_command(&format!("execute in minecraft:the_end run tp p{a} 96.5 75 0.5"), false);
    drain(&mut ra);
    tick(&mut t, a);
    let at = pos(&t, a);
    assert!(at[0] > 700.0 && at[0] < 1400.0 && at[2].abs() < 48.0, "out along +x: {at:?}");
    t.enter(Dim::End);
    let back = t.world.block_entity(entry[0], entry[1], entry[2]).and_then(|c| match c.get("exit_portal") {
        Some(Tag::IntArray(v)) => Some([v[0], v[1], v[2]]),
        _ => None,
    });
    let far = back.expect("the entry gateway remembers the far one");
    assert_eq!(registry().block_of(t.world.get_block(far[0], far[1], far[2])).name, "end_gateway");
    let c = t.world.block_entity(far[0], far[1], far[2]).expect("the far gateway's block entity");
    assert_eq!(c.get("exit_portal"), Some(&Tag::IntArray(entry.to_vec())), "which leads back");
    assert_eq!(registry().block_of(t.world.get_block(far[0], far[1] + 2, far[2])).name, "bedrock");
}
