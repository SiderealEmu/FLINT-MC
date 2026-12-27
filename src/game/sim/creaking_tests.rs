//! Creakings (mob/kinds/creaking.rs) and creaking hearts (creaking_heart.rs) on the flat test
//! world (players stand at y = -60 on grass; a yaw of 0 looks towards +z).

use super::brain_tests::{calm, nbt, of_type};
use super::environment_tests::join;
use super::interact_tests::{block, drain, survival, tick_block_entities};
use super::redstone_tests::{TestSim, sim, stack};
use super::shulker_tests::run;
use super::update::P;
use super::*;
use crate::game::mob::kinds::creaking as ck;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::nbt::Tag;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// Where the tests' heart sits: between two logs, one more on each end.
const HEART: P = [0, -58, 0];

fn quiet(name: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    t.s.difficulty = 2;
    t
}

fn at(t: &Sim, id: i32) -> &mob::Mob {
    &t.mobs.list[&id]
}

fn creaking(t: &mut Sim, pos: [f64; 3], tag: &str) -> i32 {
    t.summon_nbt("creaking", pos, &nbt(tag)).unwrap()
}

fn victim(t: &mut Sim, pos: [f64; 3]) -> (i32, Rx) {
    let (p, rx) = join(t, pos);
    survival(t, p);
    (p, rx)
}

fn turn(t: &mut Sim, p: i32, yaw: f32) {
    t.players.get_mut(&p).unwrap().snap.pos.yaw = yaw;
}

fn heard(ev: &[Arc<Event>], name: &str) -> usize {
    ev.iter().filter(|e| matches!(&***e, Event::MobSound { java, .. } | Event::Sound { java, .. } if *java == name)).count()
}

/// Mobs, blocks and scheduled ticks.
fn live(t: &mut TestSim, n: u32) {
    for _ in 0..n {
        run(t, 1);
        t.tick_level();
        tick_block_entities(t);
    }
}

fn build(t: &mut TestSim) {
    for y in [-60, -59, -57, -56] {
        t.command_setblock([0, y, 0], "pale_oak_log");
    }
    t.command_setblock(HEART, "creaking_heart[natural=true]");
}

/// The experience lying about.
fn experience(t: &Sim) -> u32 {
    t.entities.values().map(|e| if let Body::Xp { value, .. } = &e.body { *value as u32 } else { 0 }).sum()
}

/// A heart in the night with its creaking out, and a survival player (looking away) near it.
fn haunted(name: &str) -> (TestSim, i32, Rx, i32) {
    let mut t = quiet(name);
    let (p, rx) = victim(&mut t, [10.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().all_ears = true;
    turn(&mut t, p, -90.0);
    t.time.set_clock(crate::game::time::OVERWORLD, 18000, false);
    build(&mut t);
    t.rules.set("spawn_mobs", 1);
    for _ in 0..40 {
        live(&mut t, 5);
        if let [c] = of_type(&t, ty::CREAKING)[..] {
            calm(&mut t);
            let others: Vec<i32> = t.mobs.list.keys().copied().filter(|&id| id != c).collect();
            others.iter().for_each(|id| drop(t.mobs.list.remove(id)));
            return (t, p, rx, c);
        }
    }
    panic!("no creaking came: {}", block(&t, HEART));
}

/// Put the player where it hears the creaking.
fn stand_by(t: &mut TestSim, p: i32, c: i32) {
    let [x, _, z] = at(t, c).pos;
    let pl = &mut t.players.get_mut(&p).unwrap().snap.pos;
    (pl.x, pl.z) = (x + 6.0, z);
}

#[test]
fn creakings_stand_still_while_looked_at() {
    let mut t = quiet("creaking-look");
    let (p, mut rx) = victim(&mut t, [0.5, -60.0, 0.5]);
    turn(&mut t, p, 180.0);
    let c = creaking(&mut t, [0.5, -60.0, 8.5], "{}");
    run(&mut t, 30);
    assert!(!ck::active(at(&t, c)) && ck::can_move(at(&t, c)), "nobody looked yet");
    t.mobs.list.get_mut(&c).unwrap().pos = [0.5, -60.0, 8.5];
    turn(&mut t, p, 0.0);
    drain(&mut rx);
    run(&mut t, 1);
    assert!(ck::active(at(&t, c)) && !ck::can_move(at(&t, c)));
    let ev = drain(&mut rx);
    assert_eq!((heard(&ev, "entity.creaking.activate"), heard(&ev, "entity.creaking.freeze")), (1, 1));
    let (pos, yaw) = (at(&t, c).pos, at(&t, c).body_yaw);
    t.with_mob(c, |m, _| {
        assert!(m.b.frozen(m) && !m.b.pushable(m));
        mob::combat::knockback(m, 1.0, 1.0, 1.0, None);
    });
    run(&mut t, 60);
    assert_eq!((at(&t, c).pos, at(&t, c).body_yaw), (pos, yaw), "it does not budge");
    // Turned away from, it comes and hits.
    turn(&mut t, p, 180.0);
    let health = t.players[&p].health;
    run(&mut t, 1);
    assert_eq!(heard(&drain(&mut rx), "entity.creaking.unfreeze"), 1);
    // (Vanilla's quirk: while the player is within 2 blocks of where it was strolling to, it
    // keeps the stroll's slow pace, for as long as that walk lasts.)
    let hit = (0..500).any(|_| (run(&mut t, 1), heard(&drain(&mut rx), "entity.creaking.attack") > 0).1);
    assert!(hit, "no blow: it is at {:?}", at(&t, c).pos);
    assert_eq!(t.players[&p].health, health - 3.0);
    assert!(at(&t, c).dist_sqr([0.5, -60.0, 0.5]) < 9.0);
    // One look stops it again, unless it comes from under a carved pumpkin.
    turn(&mut t, p, 0.0);
    t.mobs.list.get_mut(&c).unwrap().pos = [0.5, -60.0, 4.5];
    run(&mut t, 1);
    assert!(!ck::can_move(at(&t, c)) && at(&t, c).vel[2] == 0.0);
    t.players.get_mut(&p).unwrap().inv.slots[inventory::HEAD] = stack("carved_pumpkin", 1);
    run(&mut t, 2);
    assert!(ck::can_move(at(&t, c)));
}

#[test]
fn only_a_look_from_nearby_wakes_a_creaking() {
    let mut t = quiet("creaking-wake");
    let (p, mut rx) = victim(&mut t, [0.5, -60.0, 0.5]);
    let c = creaking(&mut t, [0.5, -60.0, 13.5], "{}");
    let stay = |t: &mut Sim, n: u32| {
        for _ in 0..n {
            run(t, 1);
            t.mobs.list.get_mut(&c).unwrap().pos = [0.5, -60.0, 13.5];
        }
    };
    stay(&mut t, 40);
    assert!(!ck::active(at(&t, c)), "12 blocks at most");
    // Nor one through a wall; one through glass and fences does.
    let wall = |t: &mut TestSim, with: &str| {
        for x in -3..=3 {
            for y in -60..=-56 {
                t.command_setblock([x, y, 6], with);
            }
        }
    };
    wall(&mut t, "stone");
    t.players.get_mut(&p).unwrap().snap.pos.z = 3.5;
    stay(&mut t, 40);
    assert!(!ck::active(at(&t, c)));
    wall(&mut t, "glass");
    stay(&mut t, 2);
    assert!(ck::active(at(&t, c)) && !ck::can_move(at(&t, c)));
    // It calms down when there is nobody left to attack.
    drain(&mut rx);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    stay(&mut t, 2);
    assert!(!ck::active(at(&t, c)) && ck::can_move(at(&t, c)));
    assert_eq!(heard(&drain(&mut rx), "entity.creaking.deactivate"), 1);
}

#[test]
fn a_heart_sends_out_a_creaking_at_night() {
    let (mut t, p, mut rx, c) = haunted("creaking-heart");
    let m = at(&t, c);
    assert_eq!(ck::home(m), Some(HEART));
    assert!(m.pos[0].abs() <= 17.0 && m.pos[2].abs() <= 17.0);
    assert!(m.fire_immune() && !m.on_fire());
    let uuid = m.uuid;
    assert!(block(&t, HEART).contains("creaking_heart_state=awake"), "{}", block(&t, HEART));
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "block.creaking_heart.spawn"), 1);
    // Its own cry carries 16 blocks, and it may have come up farther from the player.
    let far = (at(&t, c).pos[0] - 10.5).hypot(at(&t, c).pos[2] - 0.5) > 14.0;
    assert!(heard(&ev, "entity.creaking.spawn") == 1 || far);
    // It is saved with the heart, and the heart with it.
    let be = t.world.block_entity(HEART[0], HEART[1], HEART[2]).unwrap();
    assert_eq!(be.get("creaking"), Some(&Tag::IntArray(conduit::uuid_ints(uuid))));
    let mut c1 = crate::nbt::Compound::new();
    let m = at(&t, c);
    m.b.save(m, &mut c1);
    assert_eq!(c1.get("home_pos"), Some(&Tag::IntArray(HEART.to_vec())));
    // A comparator reads how near it is.
    live(&mut t, 1);
    let state = t.bs(HEART);
    let near = |t: &mut TestSim, d: f64| {
        t.mobs.list.get_mut(&c).unwrap().pos = [0.5 + d, -58.0, 0.5];
        tick_block_entities(t);
        t.analog_signal(state, HEART)
    };
    assert_eq!([near(&mut t, 1.0), near(&mut t, 16.0), near(&mut t, 31.9)], [15, 8, 1]);
    // Back from disk the heart looks for the same creaking.
    t.creaking_heart_left(HEART);
    live(&mut t, 40);
    assert_eq!(of_type(&t, ty::CREAKING), [c]);
    // By day it falls apart, and the heart sleeps.
    stand_by(&mut t, p, c);
    t.time.set_clock(crate::game::time::OVERWORLD, 1000, false);
    drain(&mut rx);
    live(&mut t, 26);
    assert!(of_type(&t, ty::CREAKING).is_empty());
    assert!(block(&t, HEART).contains("creaking_heart_state=dormant"));
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "entity.creaking.death"), 1);
    assert!(ev.iter().any(|e| matches!(&**e, Event::BedrockLevelEvent { id: 16478, .. })));
    // Without its logs it is only a block.
    t.command_setblock([0, -57, 0], "pale_oak_log[axis=x]");
    live(&mut t, 26);
    assert!(block(&t, HEART).contains("creaking_heart_state=uprooted"));
    t.command_setblock([0, -57, 0], "pale_oak_log");
    live(&mut t, 2);
    assert!(block(&t, HEART).contains("creaking_heart_state=dormant"));
    let _ = p;
}

#[test]
fn a_blow_at_a_hearts_creaking_makes_the_heart_bleed_resin() {
    let (mut t, p, mut rx, c) = haunted("creaking-sway");
    let resin = |t: &Sim| {
        let mut n = 0;
        for x in -1..=1 {
            for y in -61..=-55 {
                for z in -1..=1 {
                    n += block(t, [x, y, z]).matches("=true").count() * block(t, [x, y, z]).contains("resin_clump") as usize;
                }
            }
        }
        n
    };
    let d = mob::Damage::by(DamageKind::PlayerAttack, p);
    t.mobs.list.get_mut(&c).unwrap().pos = [3.5, -60.0, 0.5];
    drain(&mut rx);
    assert_eq!(t.with_mob(c, |m, cx| mob::combat::hurt(m, cx, d, 5.0)), Some(true));
    assert_eq!(at(&t, c).health, 1.0);
    assert!((2..=3).contains(&resin(&t)), "{} faces of resin", resin(&t));
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "entity.creaking.sway"), 1);
    assert_eq!(heard(&ev, "block.resin.place"), resin(&t));
    // It sways for eight ticks; the heart hurts for a hundred and bleeds no more meanwhile.
    assert_eq!(t.with_mob(c, |m, cx| mob::combat::hurt(m, cx, d, 5.0)), Some(false));
    let before = resin(&t);
    live(&mut t, 8);
    assert_eq!(t.with_mob(c, |m, cx| mob::combat::hurt(m, cx, d, 5.0)), Some(true));
    live(&mut t, 100);
    assert_eq!(resin(&t), before);
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "block.creaking_heart.hurt"), 10);
    let trails = ev.iter().filter(|e| matches!(&***e, Event::BedrockLevelEventNbt { id: 9816, .. })).count();
    assert_eq!(trails, 50);
    // Falls and fire do nothing to it, /kill does.
    assert_eq!(t.with_mob(c, |m, cx| mob::combat::hurt(m, cx, mob::Damage::of(DamageKind::Lava), 5.0)), Some(false));
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.hurt_mob(c, f32::MAX, DamageKind::Kill, None);
    live(&mut t, 21);
    assert!(!t.mobs.list.contains_key(&c));
}

#[test]
fn a_creaking_twitches_and_crumbles_when_its_heart_breaks() {
    let (mut t, p, mut rx, c) = haunted("creaking-break");
    stand_by(&mut t, p, c);
    drain(&mut rx);
    t.destroy_block(p, HEART[0], HEART[1], HEART[2]);
    let m = at(&t, c);
    assert!(m.dead && m.health == 0.0 && m.data.get(meta::CREAKING_IS_TEARING_DOWN).as_bool());
    assert!((20..=24).contains(&experience(&t)), "{} experience", experience(&t));
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "entity.creaking.twitch"), 1);
    live(&mut t, 45);
    assert!(t.mobs.list.contains_key(&c));
    live(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&c));
    assert_eq!(heard(&drain(&mut rx), "entity.creaking.death"), 1);
}

#[test]
fn a_heart_broken_by_something_else_drops_its_creaking_at_once() {
    let (mut t, p, mut rx, c) = haunted("creaking-setblock");
    stand_by(&mut t, p, c);
    drain(&mut rx);
    t.set_and_update(HEART, super::ids::STONE);
    run(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&c));
    assert_eq!(heard(&drain(&mut rx), "entity.creaking.death"), 1);
    // One whose heart is gone, or isn't its own, dies.
    let stray = creaking(&mut t, [5.5, -60.0, 5.5], "{home_pos:[I;0,-58,0]}");
    run(&mut t, 2);
    assert_eq!(at(&t, stray).health, 0.0);
}

/// `/setblock`, `/fill` and strict templates tell nobody what they do to a heart.
#[test]
fn a_creaking_dies_of_a_heart_that_went_quietly() {
    use super::update::fl;
    let (mut t, p, mut rx, c) = haunted("creaking-quiet");
    stand_by(&mut t, p, c);
    drain(&mut rx);
    t.set_block_flags(HEART, super::ids::STONE, fl::CLIENTS | fl::SKIP_BE_SIDE_EFFECTS);
    assert_eq!(at(&t, c).health, 1.0);
    run(&mut t, 1);
    let m = at(&t, c);
    assert!(m.health == 0.0 && !m.data.get(meta::CREAKING_IS_TEARING_DOWN).as_bool());
    // (As others die: its body lies there for a second.)
    run(&mut t, 18);
    assert!(t.mobs.list.contains_key(&c));
    run(&mut t, 2);
    assert!(!t.mobs.list.contains_key(&c));
    assert_eq!(heard(&drain(&mut rx), "entity.creaking.death"), 0);
}

#[test]
fn a_blown_up_heart_makes_its_creaking_twitch() {
    let (mut t, p, mut rx, c) = haunted("creaking-tnt");
    t.mobs.list.get_mut(&c).unwrap().pos = [20.5, -60.0, 0.5];
    drain(&mut rx);
    // (Right beside it: from two blocks away a blast leaves the heart whole once in 500 times.)
    t.explode([0.5, -57.5, 1.25], 4.0, false, explosion::Interaction::Tnt, None, Some(p));
    run(&mut t, 1);
    assert_eq!(block(&t, HEART), "air");
    let ev = drain(&mut rx);
    let (creaking, player) = (t.mobs.list.get(&c).map(|m| (m.pos, m.health, m.removed)), t.players[&p].snap.pos);
    assert_eq!((heard(&ev, "entity.creaking.twitch"), heard(&ev, "entity.creaking.death")), (1, 0), "{creaking:?} {player:?}");
    assert!((20..=24).contains(&experience(&t)), "{} experience", experience(&t));
    run(&mut t, 45);
    assert_eq!(heard(&drain(&mut rx), "entity.creaking.death"), 1);
    assert!(!t.mobs.list.contains_key(&c));
}
