//! Conduits: waking up in water with a frame, the power they give, the monsters they hunt.

use super::environment_tests::join;
use super::interact_tests::*;
use super::redstone_tests::sim;
use super::update::P;
use super::*;
use crate::nbt::{Compound, Tag};

/// The conduit, high enough above the flat ground for its frame to fit under it.
const C: P = [8, -57, 8];

fn at(o: [i32; 3]) -> P {
    [C[0] + o[0], C[1] + o[1], C[2] + o[2]]
}

/// Water three by three around the conduit's spot in a box of glass, the floor of glass,
/// and the ring of prismarine around the middle layer (sixteen blocks).
fn build(s: &mut Sim) {
    for x in -2i32..=2 {
        for z in -2i32..=2 {
            for y in -2..=1 {
                let inside = x.abs() <= 1 && z.abs() <= 1 && y >= -1;
                s.command_setblock(at([x, y, z]), if inside { "water" } else { "glass" });
            }
            if x.abs() == 2 || z.abs() == 2 {
                s.command_setblock(at([x, 0, z]), "prismarine");
            }
        }
    }
    s.command_setblock(C, "conduit[waterlogged=true]");
}

/// The other two rings: with them the frame is whole (forty-two blocks).
fn whole_frame(s: &mut Sim) {
    for a in -2i32..=2 {
        for b in -2i32..=2 {
            if a.abs() == 2 || b.abs() == 2 {
                s.command_setblock(at([0, a, b]), "dark_prismarine");
                s.command_setblock(at([a, b, 0]), "sea_lantern");
            }
        }
    }
}

/// One game tick of the level, the mobs and the block entities.
fn tick(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.tick_entities();
        s.tick_mobs();
        tick_block_entities(s);
        s.send_block_changes();
    }
}

/// Ticks up to and including the next conduit check (every forty ticks of game time).
fn to_check(s: &mut Sim) {
    tick(s, 1);
    while s.world.game_time() % 40 != 0 {
        tick(s, 1);
    }
}

fn shown(evs: &[Arc<Event>]) -> Option<Compound> {
    evs.iter().rev().find_map(|e| match &**e {
        Event::BlockEntityData { ty: "conduit", data, .. } => Some((**data).clone()),
        _ => None,
    })
}

/// A player in the water beside the box, near enough to be heard.
fn diver(s: &mut Sim) -> (i32, Rx) {
    let (id, rx) = join(s, [C[0] as f64 + 4.5, -60.0, C[2] as f64 + 0.5]);
    s.players.get_mut(&id).unwrap().env.in_water = true;
    (id, rx)
}

#[test]
fn a_conduit_in_water_with_sixteen_frame_blocks_wakes_up() {
    let mut s = sim("conduit_wake");
    build(&mut s);
    let (id, mut rx) = diver(&mut s);
    s.send_block_changes();
    to_check(&mut s);
    let evs = drain(&mut rx);
    let heard = sounds(&evs);
    assert!(heard.contains(&"block.conduit.activate"), "{heard:?}");
    assert!(heard.contains(&"block.conduit.ambient.short"), "the short hum starts at once: {heard:?}");
    let power = s.players[&id].effect(effect::CONDUIT_POWER).cloned().expect("the player in water gets the power");
    assert_eq!((power.duration, power.amplifier, power.ambient), (260, 0, true));
    assert!(s.bx.conduits[&C].awake);
    // Two seconds later nothing new is said, the power is only renewed for a player in the
    // water (or the rain).
    s.players.get_mut(&id).unwrap().effects.clear();
    s.players.get_mut(&id).unwrap().env.in_water = false;
    to_check(&mut s);
    let heard = sounds(&drain(&mut rx));
    assert!(!heard.contains(&"block.conduit.activate"), "{heard:?}");
    assert!(s.players[&id].effect(effect::CONDUIT_POWER).is_none(), "out of the water and the rain: no power");
}

#[test]
fn without_water_or_with_fifteen_frame_blocks_it_sleeps() {
    let mut s = sim("conduit_sleep");
    build(&mut s);
    s.command_setblock(at([-2, 0, 0]), "glass");
    let (id, mut rx) = diver(&mut s);
    to_check(&mut s);
    assert!(!sounds(&drain(&mut rx)).contains(&"block.conduit.activate"));
    assert!(s.players[&id].effect(effect::CONDUIT_POWER).is_none());
    s.command_setblock(at([-2, 0, 0]), "prismarine_bricks");
    to_check(&mut s);
    assert!(sounds(&drain(&mut rx)).contains(&"block.conduit.activate"), "prismarine bricks count too");
    // A block of the water gone: it goes to sleep.
    s.command_setblock(at([1, 1, 1]), "glass");
    to_check(&mut s);
    let heard = sounds(&drain(&mut rx));
    assert!(heard.contains(&"block.conduit.deactivate"), "{heard:?}");
    assert!(!s.bx.conduits[&C].awake);
}

#[test]
fn the_power_reaches_sixteen_blocks_for_every_seven_frame_blocks() {
    let mut s = sim("conduit_range");
    build(&mut s);
    // Sixteen frame blocks: 32 blocks. One player 31 blocks away, one 32.
    let (near, _a) = join(&mut s, [C[0] as f64 + 31.5, -60.0, C[2] as f64 + 0.5]);
    let (far, _b) = join(&mut s, [C[0] as f64 + 32.5, -60.0, C[2] as f64 + 0.5]);
    for id in [near, far] {
        s.players.get_mut(&id).unwrap().env.in_water = true;
    }
    to_check(&mut s);
    assert!(s.players[&near].effect(effect::CONDUIT_POWER).is_some());
    assert!(s.players[&far].effect(effect::CONDUIT_POWER).is_none());
}

#[test]
fn with_the_whole_frame_it_hunts_a_monster_in_the_water() {
    let mut s = sim("conduit_hunt");
    build(&mut s);
    whole_frame(&mut s);
    let (_id, mut rx) = diver(&mut s);
    // A zombie in the conduit's own water, and a cow beside it (not a monster).
    let zombie = s.spawn_mob(crate::game::mob::types_gen::id::ZOMBIE, [C[0] as f64 + 1.5, C[1] as f64 - 1.0, C[2] as f64 + 0.5], mob::SpawnReason::Command, None);
    let cow = s.spawn_mob(crate::game::mob::types_gen::id::COW, [C[0] as f64 - 0.5, C[1] as f64 - 1.0, C[2] as f64 + 0.5], mob::SpawnReason::Command, None);
    to_check(&mut s);
    let evs = drain(&mut rx);
    assert_eq!(s.bx.conduits[&C].target, Some(zombie), "the zombie is picked, the cow is not");
    assert!(sounds(&evs).contains(&"block.conduit.attack.target"));
    let hp = s.mobs.list[&zombie].health;
    assert!(hp <= 16.0, "hit for four: {hp}");
    assert_eq!(s.mobs.list[&cow].health, s.mobs.list[&cow].max_health());
    // Clients are told the target: Java its UUID, Bedrock its unique id.
    let tag = shown(&evs).expect("the block entity goes out again");
    let uuid = super::conduit::uuid_ints(s.mobs.list[&zombie].uuid);
    assert_eq!(tag.get("Target"), Some(&Tag::IntArray(uuid.clone())));
    let java = crate::world::encode::java_update_tag("conduit", &tag);
    assert_eq!(java.0.len(), 1, "a Java client is only told the target: {java:?}");
    let bedrock = crate::world::encode::bedrock_block_actor(C[0], C[1], C[2], s.bs(C), Some(&tag)).unwrap();
    assert_eq!(bedrock.str("id"), Some("Conduit"));
    assert_eq!((bedrock.get("Active"), bedrock.get("Target")), (Some(&Tag::Byte(1)), Some(&Tag::Long(zombie as i64))));
    // The target is saved with the conduit.
    assert_eq!(s.world.block_entity(C[0], C[1], C[2]).unwrap().get("Target"), Some(&Tag::IntArray(uuid)));
    // Every two seconds another hit, until the frame is broken: the target is let go.
    to_check(&mut s);
    assert!(s.mobs.list.get(&zombie).is_none_or(|m| m.health <= 12.0));
    s.command_setblock(at([0, 2, 0]), "glass");
    drain(&mut rx);
    to_check(&mut s);
    let evs = drain(&mut rx);
    assert_eq!(s.bx.conduits[&C].target, None);
    let tag = shown(&evs).expect("told that it hunts nothing");
    assert!(tag.get("Target").is_none());
    let bedrock = crate::world::encode::bedrock_block_actor(C[0], C[1], C[2], s.bs(C), Some(&tag)).unwrap();
    assert_eq!(bedrock.get("Target"), Some(&Tag::Long(-1)));
}

#[test]
fn a_new_conduit_tells_bedrock_it_sleeps() {
    let mut s = sim("conduit_actor");
    build(&mut s);
    let be = s.conduit_shown(C);
    let bedrock = crate::world::encode::bedrock_block_actor(C[0], C[1], C[2], s.bs(C), Some(&be)).unwrap();
    assert_eq!((bedrock.get("Active"), bedrock.get("Target"), bedrock.int("BlockEntityVersion")), (Some(&Tag::Byte(0)), Some(&Tag::Long(-1)), Some(0)));
    // Broken, it forgets what it knew.
    to_check(&mut s);
    assert!(s.bx.conduits.contains_key(&C));
    assert!(s.world.block_entity(C[0], C[1], C[2]).is_some(), "it has a block entity to be saved with, so it ticks after a restart");
    assert!(s.world.tickers().iter().any(|(_, l)| l.iter().any(|(_, p)| *p == C)));
    s.command_setblock(C, "water");
    assert!(!s.bx.conduits.contains_key(&C));
}

