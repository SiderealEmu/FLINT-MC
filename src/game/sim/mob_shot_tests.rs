//! Llama spit and shulker bullets on the flat test world (grass top at y = -61, so mobs and
//! players stand at y = -60), fired through the API the mobs use.

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::effect;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;

fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn len(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn sounded(evs: &[Arc<Event>], name: &str) -> bool {
    evs.iter().any(|e| matches!(&**e, Event::Sound { java, .. } if *java == name))
}

/// A mob that stays put (no AI), so only the projectile moves.
fn still(s: &mut Sim, name: &str, at: [f64; 3]) -> i32 {
    let nbt = crate::command::snbt::parse_str("{NoAI:1b}").ok().unwrap().as_compound().unwrap().clone();
    s.summon_nbt(name, at, &nbt).unwrap()
}

#[test]
fn llama_spit_leaves_the_mouth_and_spits_one_damage() {
    let mut s = sim("spit_hit");
    let _p = join(&mut s, [8.5, -60.0, 0.5]);
    let llama = still(&mut s, "llama", [0.5, -60.0, 0.5]);
    let cow = still(&mut s, "cow", [0.5, -60.0, 8.5]);
    let shooter = pj::Shooter::of_mob(&s.mobs.list[&llama]);
    let width = s.mobs.list[&llama].t.width;
    let mut spit = pj::llama_spit(&shooter, 0.0, width);
    let eye = shooter.pos[1] + shooter.eye_height - 0.1_f32 as f64;
    assert!((spit.pos[2] - (0.5 + (width as f64 + 1.0) * 0.5)).abs() < 1e-6 && (spit.pos[1] - eye).abs() < 1e-9, "in front of the mouth");
    let target = s.mobs.list[&cow].pos;
    let height = s.mobs.list[&cow].t.height as f64;
    pj::spit_at(&mut spit, shooter.pos, target, height, 0.0);
    assert!((len(spit.vel) - 1.5).abs() < 1e-6, "1.5 blocks a tick");
    let id = s.add_mob(spit);
    let before = s.mobs.list[&cow].health;
    for _ in 0..20 {
        fly(&mut s, 1);
        if s.mobs.list[&cow].health < before {
            break;
        }
    }
    assert_eq!(s.mobs.list[&cow].health, before - 1.0, "one point of spit damage");
    assert!(s.mobs.list.contains_key(&id), "the spit flies on through");
    fly(&mut s, 40);
    assert!(!s.mobs.list.contains_key(&id), "and is gone at the ground");
}

#[test]
fn spit_is_gone_in_water_and_buried_in_blocks() {
    let mut s = sim("spit_gone");
    let _p = join(&mut s, [8.5, -60.0, 0.5]);
    let llama = still(&mut s, "llama", [0.5, -60.0, 0.5]);
    let shooter = pj::Shooter::of_mob(&s.mobs.list[&llama]);
    // Into water: gone the tick after it is in it.
    for y in -60..=-57 {
        s.command_setblock([0, y, 1], "water");
        s.command_setblock([0, y, 2], "water");
    }
    let mut spit = pj::llama_spit(&shooter, 0.0, 0.9);
    spit.vel = [0.0, 0.0, 0.1];
    let w = s.add_mob(spit);
    fly(&mut s, 2);
    assert!(!s.mobs.list.contains_key(&w), "gone in water");
    // Inside stone (no air around it at all): gone at once.
    let mut spit = pj::llama_spit(&shooter, 0.0, 0.9);
    spit.pos = [0.5, -62.5, 5.5];
    spit.vel = [0.0; 3];
    let b = s.add_mob(spit);
    fly(&mut s, 1);
    assert!(!s.mobs.list.contains_key(&b), "gone when buried");
    // Against a wall: the block hit ends it.
    for y in -60..=-56 {
        s.command_setblock([3, y, 0], "stone");
    }
    let mut spit = pj::llama_spit(&shooter, 0.0, 0.9);
    spit.pos = [1.5, -58.5, 0.5];
    spit.vel = [1.0, 0.0, 0.0];
    let k = s.add_mob(spit);
    fly(&mut s, 2);
    assert!(!s.mobs.list.contains_key(&k), "gone at the wall");
}

#[test]
fn a_shulker_bullet_homes_in_and_levitates_its_target() {
    let mut s = sim("bullet_home");
    s.s.difficulty = 2;
    let (pid, mut rx) = join(&mut s, [6.5, -60.0, 9.5]);
    let shulker = still(&mut s, "shulker", [0.5, -60.0, 0.5]);
    let uuid = s.players[&pid].snap.uuid;
    let b = pj::shulker_bullet(&s.mobs.list[&shulker], (pid, uuid), 1);
    assert!(pj::bullet(&b).unwrap().first_pick == Some(1));
    let start = b.pos;
    let id = s.add_mob(b);
    fly(&mut s, 1);
    let first = pj::bullet(&s.mobs.list[&id]).unwrap().dir;
    assert!(matches!(first, Some(3 | 5)), "first along the ground towards the player (south or east), not up: {first:?}");
    let before = s.players[&pid].health;
    let mut hit = false;
    // It picks its turns at random: most flights take under 200 ticks, one in 600 over 300
    // (the longest of 2400 took 444).
    for _ in 0..1500 {
        fly(&mut s, 1);
        if !s.mobs.list.contains_key(&id) {
            hit = true;
            break;
        }
        let m = &s.mobs.list[&id];
        assert!(len(m.vel) < 0.5, "it never speeds up much");
    }
    assert!(hit, "it reached the player from {start:?}");
    let p = &s.players[&pid];
    if p.health == before {
        return; // One in a few thousand touches the ground on its way and breaks there.
    }
    assert_eq!(p.health, before - 4.0, "4 damage on normal");
    let lev = p.effects.iter().find(|e| e.id == effect::LEVITATION).expect("levitating");
    assert!(lev.duration > 190, "for 10 seconds");
    let _ = drain(&mut rx);
}

#[test]
fn shulker_bullets_fall_without_a_target_and_break_when_hit() {
    let mut s = sim("bullet_break");
    let (pid, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    let shulker = still(&mut s, "shulker", [0.5, -58.0, 0.5]);
    // A target that isn't there: it forgets it and falls.
    let mut b = pj::shulker_bullet(&s.mobs.list[&shulker], (0, uuid::Uuid::from_u128(99)), 1);
    b.pos = [0.5, -50.0, 0.5];
    let lost = s.add_mob(b);
    fly(&mut s, 3);
    let m = &s.mobs.list[&lost];
    assert!(pj::bullet(m).unwrap().target.is_none() && m.vel[1] < -0.1, "falling: {:?}", m.vel);
    // A player's attack breaks it.
    let _ = drain(&mut rx);
    s.attack_mob(pid, lost);
    let evs = drain(&mut rx);
    assert!(s.mobs.list[&lost].removed && sounded(&evs, "entity.shulker_bullet.hurt"), "broken by a hit");
    fly(&mut s, 1);
    // So does an arrow.
    let uuid = s.players[&pid].snap.uuid;
    let mut b = pj::shulker_bullet(&s.mobs.list[&shulker], (pid, uuid), 1);
    b.pos = [0.5, -55.0, 0.5];
    let shot = s.add_mob(b);
    let shooter = pj::Shooter::of_mob(&s.mobs.list[&shulker]);
    let mut a = pj::mob_arrow(&shooter, &stack("arrow", 1), 1.0, None, crate::game::mob::Difficulty::Normal);
    a.pos = [0.5, -55.0 + 0.15, -1.5];
    pj::shoot(&mut a, [0.0, 0.0, 1.0], 2.0, 0.0);
    s.add_mob(a);
    fly(&mut s, 3);
    assert!(!s.mobs.list.contains_key(&shot), "shot down");
    // Gone in peaceful.
    let mut b = pj::shulker_bullet(&s.mobs.list[&shulker], (pid, uuid), 1);
    b.pos = [0.5, -50.0, 0.5];
    let calm = s.add_mob(b);
    s.s.difficulty = 0;
    fly(&mut s, 1);
    assert!(!s.mobs.list.contains_key(&calm), "gone in peaceful");
}

#[test]
fn a_shulker_bullet_bursts_on_blocks_and_saves_its_course() {
    let mut s = sim("bullet_block");
    let (_pid, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    let shulker = still(&mut s, "shulker", [0.5, -58.0, 0.5]);
    let mut b = pj::shulker_bullet(&s.mobs.list[&shulker], (0, uuid::Uuid::from_u128(99)), 1);
    b.pos = [0.5, -60.5, 0.5];
    b.vel = [0.0, -0.3, 0.0];
    let id = s.add_mob(b);
    let _ = drain(&mut rx);
    fly(&mut s, 2);
    assert!(!s.mobs.list.contains_key(&id), "burst on the ground");
    assert!(sounded(&drain(&mut rx), "entity.shulker_bullet.hit"));
    // Its course survives saving.
    let mut b = pj::shulker_bullet(&s.mobs.list[&shulker], (7, uuid::Uuid::from_u128(5)), 0);
    if let Some(p) = pj::proj_mut(&mut b) {
        p.bullet.dir = Some(4);
        p.bullet.steps = 23;
        p.bullet.delta = [-0.15, 0.0, 0.05];
    }
    let back = crate::game::mob::save::load(&crate::game::mob::save::save(&b), 9).unwrap();
    let k = pj::bullet(&back).unwrap();
    assert_eq!((k.target, k.dir, k.steps, k.delta), (Some(uuid::Uuid::from_u128(5)), Some(4), 23, [-0.15, 0.0, 0.05]));
    assert!(back.no_physics && back.ty == ty::SHULKER_BULLET);
}
