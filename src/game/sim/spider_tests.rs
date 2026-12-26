//! Spiders and cave spiders (mob/kinds/spider.rs).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::effect;
use crate::game::mob::goals::combat::MeleeAttack;
use crate::game::mob::kinds::spider::is_climbing;
use crate::game::mob::spawn::Group;
use crate::game::mob::types_gen::{attr, id as ty};
use crate::game::mob::view::Region;
use crate::game::mob::{Jockey, Mob, SpawnReason};

fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    // No natural spawns: a creeper wandering in could blow the test's mobs up.
    s.rules.set("spawn_mobs", 0);
}

fn noon(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 6000);
}

/// Mob ticks, game time moving on (goals read it).
fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

/// New spiders set up as natural spawns, each in a group of its own (or in `group`), until
/// one passes `want`.
fn roll(t: &Sim, ty: u16, tries: usize, group: Option<Group>, want: impl Fn(&Mob) -> bool) -> Option<Mob> {
    let (env, scene, world) = (t.mob_env(), t.mob_scene(), t.world.clone());
    let region = Region::new(&world);
    let mut out = Vec::new();
    let mut cx = env.cx(&region, &scene, &mut out);
    for _ in 0..tries {
        let mut m = Mob::new(ty, 0, [0.5, -60.0, 0.5], SpawnReason::Natural);
        let b = m.b;
        let mut g = group.clone().unwrap_or_default();
        b.finalize_spawn(&mut m, &mut cx, &mut g);
        if want(&m) {
            return Some(m);
        }
    }
    None
}

#[test]
fn spiders_climb_walls() {
    let mut t = sim("spider-climb");
    night(&mut t);
    // A wall four blocks high between the spider and a player standing on top of it.
    for y in -60..-56 {
        for z in -3..=3 {
            t.set_block(2, y, z, st("stone", &[]), false);
        }
    }
    let (p, _rp) = join(&mut t, [2.5, -56.0, 0.5]);
    let sp = t.summon("spider", [0.5, -60.0, 0.5]).unwrap();
    let (mut climbed, mut top) = (false, -60.0f64);
    // (It may stroll about for a while before it goes for the player.)
    for _ in 0..1200 {
        run(&mut t, 1);
        let Some(m) = t.mobs.list.get(&sp) else { break };
        climbed |= is_climbing(m);
        top = top.max(m.pos[1]);
        if climbed && top >= -57.0 {
            break;
        }
        t.players.get_mut(&p).unwrap().health = 20.0;
    }
    assert!(climbed, "climbing flag set against the wall");
    assert!(top >= -57.0, "went up the wall: top y {top}");
}

#[test]
fn spiders_walk_through_cobwebs() {
    let mut t = sim("spider-cobweb");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 8.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.set_block(0, -60, 0, st("cobweb", &[]), false);
    t.set_block(4, -60, 0, st("cobweb", &[]), false);
    let sp = t.summon("cave_spider", [0.5, -60.0, 0.5]).unwrap();
    let z = t.summon("zombie", [4.5, -60.0, 0.5]).unwrap();
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&sp].stuck, [0.0; 3], "cobwebs don't hold spiders");
    assert_ne!(t.mobs.list[&z].stuck, [0.0; 3], "they do hold zombies");
}

#[test]
fn spiders_hunt_only_in_the_dark() {
    let mut t = sim("spider-dark");
    noon(&mut t);
    let (p, _rp) = join(&mut t, [5.5, -60.0, 0.5]);
    // (A plain one: one in a hundred would carry a skeleton, and leave the fighting to it.)
    let sp = t.summon_nbt("spider", [0.5, -60.0, 0.5], &Default::default()).unwrap();
    run(&mut t, 200);
    assert_eq!(t.mobs.list[&sp].target, None, "no new targets in daylight");
    night(&mut t);
    // It strolled about all day: back within sight of the player (16 blocks is its limit).
    let m = t.mobs.list.get_mut(&sp).unwrap();
    m.pos = [0.5, -60.0, 0.5];
    m.vel = [0.0; 3];
    let mut hunted = false;
    for _ in 0..400 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        if t.mobs.list[&sp].target == Some(p) {
            hunted = true;
            break;
        }
    }
    assert!(hunted, "hunts the player at night (spider at {:?})", t.mobs.list[&sp].pos);
    // In bright light the chase ends one time in a hundred (and no new target is taken). It is
    // asked every other tick: it takes 220 ticks on average, and one spider in a thousand more than 1,500.
    noon(&mut t);
    let mut gave_up = false;
    for _ in 0..6000 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        if t.mobs.list[&sp].target.is_none() {
            gave_up = true;
            break;
        }
    }
    assert!(gave_up, "lost interest in daylight");
}

#[test]
fn cave_spiders_poison_what_they_bite() {
    for (difficulty, secs) in [(2u8, 7), (3, 15)] {
        let mut t = sim(&format!("spider-poison-{difficulty}"));
        t.s.difficulty = difficulty;
        night(&mut t);
        let (p, _rp) = join(&mut t, [1.5, -60.0, 0.5]);
        let sp = t.summon("cave_spider", [0.5, -60.0, 0.5]).unwrap();
        let mut poison = None;
        for _ in 0..200 {
            run(&mut t, 1);
            if let Some(e) = t.players[&p].effects.iter().find(|e| e.id == effect::POISON) {
                poison = Some(e.duration);
                break;
            }
        }
        let d = poison.unwrap_or_else(|| panic!("bitten on difficulty {difficulty}: health {}", t.players[&p].health));
        assert!(d > secs * 20 - 3 && d <= secs * 20, "difficulty {difficulty}: {d} ticks of poison");
        let _ = sp;
    }
}

#[test]
fn cave_spiders_skip_the_spawn_extras() {
    let t = sim("spider-cave-spawn");
    let m = roll(&t, ty::CAVE_SPIDER, 1, None, |_| true).unwrap();
    assert!(m.attrs.modifier(attr::FOLLOW_RANGE, "minecraft:random_spawn_bonus").is_none(), "no Mob.finalizeSpawn");
    assert!(m.jockey.is_none() && m.effects.is_empty());
    let s = roll(&t, ty::SPIDER, 1, None, |_| true).unwrap();
    assert!(s.attrs.modifier(attr::FOLLOW_RANGE, "minecraft:random_spawn_bonus").is_some());
}

#[test]
fn hard_spider_groups_share_an_effect() {
    let mut t = sim("spider-effects");
    t.s.difficulty = 3;
    // Late in the world's life under a full moon: a high special multiplier.
    t.set_clock(crate::game::time::OVERWORLD, 1_536_000 + 18000);
    let m = roll(&t, ty::SPIDER, 500, None, |m| !m.effects.is_empty()).expect("a hard spider got an effect");
    let e = &m.effects[0];
    assert!([effect::SPEED, effect::STRENGTH, effect::REGENERATION, effect::INVISIBILITY].contains(&e.id));
    assert!(e.infinite(), "lasts forever");
    // The rest of a group get the same one.
    let g = Group { started: true, variant: effect::STRENGTH as i32 + 1, ..Group::default() };
    let n = roll(&t, ty::SPIDER, 1, Some(g), |_| true).unwrap();
    assert!(n.effects.iter().any(|e| e.id == effect::STRENGTH && e.infinite()));
    // Normal difficulty: never.
    t.s.difficulty = 2;
    assert!(roll(&t, ty::SPIDER, 300, None, |m| !m.effects.is_empty()).is_none());
}

#[test]
fn spider_jockeys_spawn_with_a_skeleton_steering() {
    let mut t = sim("spider-jockey");
    night(&mut t);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let m = roll(&t, ty::SPIDER, 3000, None, |m| matches!(m.jockey, Some(Jockey::Carry(_)))).expect("one spider in a hundred brings a skeleton");
    let spider = t.add_mob(m);
    let riders = t.passengers_of(spider);
    assert_eq!(riders.len(), 1);
    let sk = &t.mobs.list[&riders[0]];
    assert_eq!(sk.ty, ty::SKELETON);
    assert_eq!(sk.equipment[mob::slot::MAINHAND].info().name, "bow", "a finalized skeleton");
    let v = &t.mobs.list[&spider];
    assert!(v.controlled_by_mob && v.controller == Some(riders[0]), "the skeleton steers");
    // The skeleton sits on the spider's seat (0.765 up) by its riding point (0.7 up its
    // legs, which hang down the spider's sides).
    run(&mut t, 1);
    let (vy, sy) = (t.mobs.list[&spider].pos[1], t.mobs.list[&riders[0]].pos[1]);
    assert!((sy - vy - 0.065).abs() < 0.01, "seat height {}", sy - vy);
    // A spider carrying a rider leaves the fighting to it. (The pair may ride out of the skeleton's
    // sight of 16 blocks again: it is enough that it has seen its prey.)
    let mut hunts = false;
    for _ in 0..100 {
        run(&mut t, 1);
        hunts |= t.mobs.list[&riders[0]].target == Some(p);
        t.players.get_mut(&p).unwrap().health = 20.0;
        assert!(!t.mobs.list[&spider].ai.goals.running::<MeleeAttack>(), "no spider melee with a rider");
    }
    // (It looks around for somebody now and then, by chance: twice in 10,000 times it had not yet.)
    for _ in 0..1000 {
        if hunts {
            break;
        }
        run(&mut t, 1);
        hunts = t.mobs.list[&riders[0]].target == Some(p);
        t.players.get_mut(&p).unwrap().health = 20.0;
    }
    assert!(hunts, "the skeleton hunts");
    // The pair saves as one stack.
    let c = t.mob_nbt(spider).unwrap();
    assert!(c.list("Passengers").is_some_and(|l| l.len() == 1));
}
