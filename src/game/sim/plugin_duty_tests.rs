//! What plugins have mobs and persons do (`mob::duty`): tasks, and orders to fight. On the flat
//! test world (grass top at y = -61).

use super::brain_tests::{calm, run};
use super::environment_tests::join;
use super::plugin_mob_tests::new;
use super::redstone_tests::{TestSim, sim, st};
use super::update::fl;
use super::*;
use crate::game::DamageKind;
use crate::game::mob::types_gen::{TYPES, base};
use crate::game::mob::{duty, errand, nav, save};
use crate::plugin::{self as pl, Host};

const KINDS: [&str; 4] = ["minecraft:zombie", "minecraft:cow", "minecraft:villager", "minecraft:mannequin"];
/// One that fights nobody.
const NOBODY: pl::Fighter =
    pl::Fighter { foes: Vec::new(), sight: 16.0, strikes_back: false, defends: None, natural_foes: false, way: pl::FightWay::OwnWay, every: 20, speed: 1.0 };

fn world(name: &str) -> (TestSim, i32, impl Sized) {
    let mut s = sim(name);
    calm(&mut s);
    // Morning, so that nobody burns.
    let (p, rx) = join(&mut s, [0.5, -60.0, 28.5]);
    s.players.get_mut(&p).unwrap().gamemode = 3;
    (s, p, rx)
}

fn put(s: &mut Sim, kind: &str, x: f64, z: f64) -> i32 {
    // (It may not wander into the dark part of the world, nor burn.)
    let data = match kind {
        "minecraft:zombie" => Some(r#"{IsBaby:0b,equipment:{head:{id:"minecraft:iron_helmet"}}}"#),
        // (As fast as the persons plugins make. By itself it has the speed of whatever has none
        // of its own, a block a tick, and is with whom it follows before it can leap there.)
        "minecraft:mannequin" => Some(r#"{attributes:[{id:"minecraft:movement_speed",base:0.31}]}"#),
        _ => None,
    };
    new(s, kind, x, z, data)
}

fn at(s: &Sim, id: i32) -> [f64; 3] {
    s.mobs.list[&id].pos
}

fn apart(s: &Sim, a: i32, b: [f64; 3]) -> f64 {
    let a = at(s, a);
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn vec3(x: f64, z: f64) -> pl::Vec3 {
    pl::Vec3 { x, y: -60.0, z }
}

fn follow(whom: String, jumps_after: Option<f32>) -> pl::MobTask {
    pl::MobTask::Follow(pl::FollowTask { whom, near: 3.0, far: 6.0, jumps_after, speed: 1.0 })
}

/// They set out when somebody is far, stand when they are near, and do as they like meanwhile.
#[test]
fn mobs_and_persons_follow() {
    let (mut s, _, _rx) = world("duty-follow");
    let (p, _rx) = join(&mut s, [12.5, -60.0, 0.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let uuid = s.players[&p].snap.uuid.to_string();
    for kind in KINDS {
        let id = put(&mut s, kind, 0.5, 0.5);
        Host::set_fighter(&mut *s, id, Some(&NOBODY)).ok();
        s.players.get_mut(&p).unwrap().snap.pos.x = 12.5;
        Host::set_task(&mut *s, id, Some(&follow(uuid.clone(), None))).unwrap();
        run(&mut s, 200);
        let far = apart(&s, id, [12.5, -60.0, 0.5]);
        assert!(far < 6.5, "{kind} is {far} away");
        // It does as it likes once it is near. (It may have strolled off, and be coming back just now.)
        for _ in 0..200 {
            if duty::holds(&s.mobs.list[&id]) {
                run(&mut s, 1);
            }
        }
        assert!(!duty::holds(&s.mobs.list[&id]), "{kind}");
        s.players.get_mut(&p).unwrap().snap.pos.x = -8.5;
        run(&mut s, 400);
        let far = apart(&s, id, [-8.5, -60.0, 0.5]);
        assert!(far < 6.5, "{kind} is {far} away");
        // Pets appear next to whom they lost.
        Host::set_task(&mut *s, id, Some(&follow(uuid.clone(), Some(12.0)))).unwrap();
        s.players.get_mut(&p).unwrap().snap.pos.x = 24.5;
        // (Now and then, as pets do, it finds no place there at once.)
        let mut leapt = false;
        for _ in 0..150 {
            let before = at(&s, id);
            run(&mut s, 1);
            leapt |= apart(&s, id, before) > 5.0;
        }
        let far = apart(&s, id, [24.5, -60.0, 0.5]);
        assert!(leapt && far < 6.5, "{kind} is {far} away");
        // On a lead it waits.
        Host::set_task(&mut *s, id, None).unwrap();
        assert!(Host::get_task(&mut *s, id).is_none() && s.mobs.list[&id].duty.as_ref().is_none_or(|d| d.fighter.is_some()));
        s.mobs.list.remove(&id);
    }
}

#[test]
fn they_stay_near_a_place() {
    let (mut s, _, _rx) = world("duty-stay");
    for kind in KINDS {
        let id = put(&mut s, kind, 14.5, 0.5);
        let stay = |radius| pl::MobTask::StayNear(pl::StayTask { at: vec3(0.5, 0.5), radius, speed: 1.0 });
        Host::set_task(&mut *s, id, Some(&stay(5.0))).unwrap();
        run(&mut s, 300);
        let mut farthest = 0f64;
        for _ in 0..600 {
            run(&mut s, 1);
            farthest = farthest.max(apart(&s, id, [0.5, -60.0, 0.5]));
        }
        assert!(farthest < 7.0, "{kind} went {farthest} away");
        // One with no room stands there.
        Host::set_task(&mut *s, id, Some(&stay(0.0))).unwrap();
        run(&mut s, 200);
        for _ in 0..300 {
            run(&mut s, 1);
            let far = apart(&s, id, [0.5, -60.0, 0.5]);
            assert!(far < 1.0, "{kind} went {far} away");
        }
        // Whoever pushes it off sees it come back.
        s.mobs.list.get_mut(&id).unwrap().pos[0] += 4.0;
        run(&mut s, 200);
        assert!(apart(&s, id, [0.5, -60.0, 0.5]) < 1.0, "{kind} did not come back");
        // It can be sent away meanwhile, and goes back.
        Host::walk_to(&mut *s, id, vec3(8.5, 8.5), 1.0).unwrap();
        while Host::is_walking(&mut *s, id) {
            run(&mut s, 1);
        }
        assert!(apart(&s, id, [8.5, -60.0, 8.5]) < 1.0, "{kind}");
        run(&mut s, 250);
        assert!(apart(&s, id, [0.5, -60.0, 0.5]) < 1.0, "{kind} did not come back");
        s.mobs.list.remove(&id);
    }
}

/// Ways end somewhere in the block somebody is sent to. Those who are sent to its edge do not stand about
/// before they know that they are there.
#[test]
fn they_arrive_at_the_edges_of_blocks() {
    let (mut s, _, _rx) = world("duty-edges");
    for kind in ["minecraft:zombie", "minecraft:cow", "minecraft:villager", "minecraft:spider", "minecraft:ravager"] {
        for [x, z] in [[6.02, 0.98], [6.98, 6.02], [0.02, 6.02], [-6.98, -6.98], [0.98, 0.98]] {
            let id = put(&mut s, kind, 1.5, 3.5);
            run(&mut s, 5);
            assert!(Host::walk_to(&mut *s, id, vec3(x, z), 1.0).unwrap(), "{kind}");
            let (mut was, mut stood) = (at(&s, id), 0);
            while Host::is_walking(&mut *s, id) {
                run(&mut s, 1);
                stood = if apart(&s, id, was) < 0.005 { stood + 1 } else { 0 };
                was = at(&s, id);
            }
            let (far, wide) = (apart(&s, id, [x, -60.0, z]), s.mobs.list[&id].width());
            assert!(stood <= 40, "{kind} stood for {stood} ticks, {far} from {x} {z}");
            assert!(far < 0.9 + wide, "{kind} is {far} from {x} {z}");
            s.mobs.list.remove(&id);
        }
    }
}

/// In which order somebody comes to these places.
fn rounds(s: &mut Sim, id: i32, places: &[pl::Vec3], ticks: u32) -> Vec<usize> {
    let mut seen: Vec<usize> = Vec::new();
    for _ in 0..ticks {
        run(s, 1);
        let there = places.iter().position(|p| errand::there(&s.mobs.list[&id], [p.x, p.y, p.z], 0.0));
        if let Some(i) = there.filter(|i| seen.last() != Some(i)) {
            seen.push(i);
        }
    }
    seen
}

#[test]
fn they_walk_their_rounds() {
    let (mut s, _, _rx) = world("duty-patrol");
    let places = [vec3(-6.5, 0.5), vec3(0.5, 0.5), vec3(0.5, 7.5)];
    for kind in KINDS {
        let id = put(&mut s, kind, 1.5, 1.5);
        let round = |back_and_forth| pl::MobTask::Patrol(pl::PatrolTask { places: places.to_vec(), rest: 20, back_and_forth, speed: 1.0 });
        Host::set_task(&mut *s, id, Some(&round(false))).unwrap();
        let seen = rounds(&mut s, id, &places, 1500);
        assert!(seen.len() > 4 && seen.starts_with(&[1, 2]) && seen.windows(2).all(|w| w[1] == (w[0] + 1) % 3 || w[1] == 1), "{kind}: {seen:?}");
        assert!(seen.windows(2).any(|w| w == [2, 0]) || seen.windows(3).any(|w| w == [2, 1, 0]), "{kind}: {seen:?}");
        Host::set_task(&mut *s, id, Some(&round(true))).unwrap();
        let seen = rounds(&mut s, id, &places, 1500);
        assert!(seen.len() > 4 && seen.windows(2).all(|w| w[0].abs_diff(w[1]) == 1), "{kind}: {seen:?}");
        assert!(seen.contains(&0) && seen.contains(&2), "{kind}: {seen:?}");
        s.mobs.list.remove(&id);
    }
    let one = pl::MobTask::Patrol(pl::PatrolTask { places: vec![vec3(0.5, 0.5)], rest: 0, back_and_forth: false, speed: 1.0 });
    let id = put(&mut s, "minecraft:cow", 0.5, 0.5);
    assert!(Host::set_task(&mut *s, id, Some(&one)).is_err());
}

#[test]
fn they_run_from_others() {
    let (mut s, _, _rx) = world("duty-avoid");
    for kind in KINDS {
        let id = put(&mut s, kind, 0.5, 0.5);
        let run_from = |k: &str| pl::MobTask::Avoid(pl::AvoidTask { kinds: vec![k.into()], distance: 6.0, speed: 1.25 });
        assert!(Host::set_task(&mut *s, id, Some(&run_from("minecraft:nothing"))).is_err());
        assert!(Host::set_task(&mut *s, id, Some(&run_from("#minecraft:nothing"))).is_err());
        Host::set_task(&mut *s, id, Some(&run_from("#flint:animals"))).unwrap();
        let pig = new(&mut s, "minecraft:pig", 2.5, 0.5, Some("{NoAI:1b}"));
        let mut far = |ticks| {
            run(&mut s, ticks);
            apart(&s, id, [2.5, -60.0, 0.5])
        };
        let gone = (0..120).find(|_| far(1) > 6.0);
        assert!(gone.is_some(), "{kind} is still {} away", far(1));
        // (It strolls back now and then, and turns round once it is near.)
        let nearest = (0..200).map(|_| far(1)).fold(9.0, f64::min);
        assert!(nearest > 2.5, "{kind} came back, {nearest} away");
        s.mobs.list.remove(&pig);
        s.mobs.list.remove(&id);
    }
}

/// As before the first blow (players have no turns of their own here).
fn heal(s: &mut Sim, p: i32) {
    let p = s.players.get_mut(&p).unwrap();
    (p.health, p.invulnerable) = (20.0, 0);
}

/// Whether somebody hurts them in the next 20 seconds. (It may have strolled off, and has some way to go.)
fn is_hurt(s: &mut Sim, p: i32) -> bool {
    (0..400).any(|_| {
        run(s, 1);
        s.players[&p].health < 20.0
    })
}

/// Zombies leave alone whom they are told to, and are friends with nobody else for it.
#[test]
fn fighters_go_after_whom_they_are_told_to() {
    let (mut s, _, _rx) = world("duty-foes");
    let (p, _rx) = join(&mut s, [4.5, -60.0, 0.5]);
    s.rules.set("natural_health_regeneration", 0);
    let zombie = put(&mut s, "minecraft:zombie", 0.5, 0.5);
    Host::set_fighter(&mut *s, zombie, Some(&NOBODY)).unwrap();
    run(&mut s, 200);
    assert_eq!((s.players[&p].health, Host::attack_target(&mut *s, zombie)), (20.0, None));
    // By nature it does, also with orders that name others.
    Host::set_fighter(&mut *s, zombie, Some(&pl::Fighter { natural_foes: true, foes: vec!["minecraft:pig".into()], ..NOBODY })).unwrap();
    assert!(is_hurt(&mut s, p));
    assert_eq!(Host::attack_target(&mut *s, zombie), Some(p));
    Host::set_fighter(&mut *s, zombie, Some(&NOBODY)).unwrap();
    assert_eq!(Host::attack_target(&mut *s, zombie), None);
    heal(&mut s, p);
    run(&mut s, 100);
    assert_eq!(s.players[&p].health, 20.0);
    // Whom a plugin sets it on, it goes after.
    heal(&mut s, p);
    Host::set_attack_target(&mut *s, zombie, Some(p)).unwrap();
    assert!(is_hurt(&mut s, p));
    Host::set_attack_target(&mut *s, zombie, None).unwrap();
    assert_eq!(Host::attack_target(&mut *s, zombie), None);
    // Without orders it is a zombie again.
    heal(&mut s, p);
    Host::set_fighter(&mut *s, zombie, None).unwrap();
    assert!(is_hurt(&mut s, p) && s.mobs.list[&zombie].duty.is_none());
}

/// Those that never fight do, with the blows and arrows they are given.
#[test]
fn everybody_can_fight() {
    let (mut s, _, _rx) = world("duty-blows");
    for kind in ["minecraft:pig", "minecraft:zombie", "minecraft:villager", "minecraft:mannequin", "minecraft:creeper", "minecraft:goat"] {
        for way in [pl::FightWay::Blows(5.0), pl::FightWay::Arrows(5.0)] {
            let id = put(&mut s, kind, 0.5, 0.5);
            let foe = new(&mut s, "minecraft:husk", 9.5, 0.5, Some("{NoAI:1b}"));
            let orders = pl::Fighter { foes: vec!["#flint:monsters".into()], way, ..NOBODY };
            Host::set_fighter(&mut *s, id, Some(&orders)).unwrap();
            let (mut ticks, mut hits, mut health) = (0, Vec::new(), 20.0);
            while s.mobs.list.get(&foe).is_some_and(|m| !m.dead) && ticks < 600 {
                run(&mut s, 1);
                ticks += 1;
                let now = s.mobs.list.get(&foe).map_or(0.0, |m| m.health);
                if now < health {
                    hits.push((ticks, health - now));
                    health = now;
                }
            }
            assert!(s.mobs.list.get(&foe).is_none_or(|m| m.dead), "{kind} with {way:?} did not win: {hits:?}");
            // (A husk's skin is worth 2 points of armour. An arrow flies a little faster or slower by chance, and its harm is rounded up.)
            let most = if matches!(way, pl::FightWay::Blows(_)) { 5.0 } else { 6.0 };
            assert!(hits[0].1 > 4.0 && hits[0].1 <= most, "{kind} with {way:?}: {hits:?}");
            if matches!(way, pl::FightWay::Blows(_)) {
                assert!(hits.windows(2).all(|w| w[1].0 - w[0].0 >= 20), "{kind}: {hits:?}");
            } else {
                assert!(apart(&s, id, [9.5, -60.0, 0.5]) > 4.0, "{kind} went near");
            }
            run(&mut s, 30);
            assert_eq!(Host::attack_target(&mut *s, id), None, "{kind}");
            let m = &s.mobs.list[&id];
            assert!(!duty::strikes(m) && !m.is_using_item() && !(m.t.is_a(base::MOB) && m.aggressive()), "{kind}");
            s.mobs.list.retain(|_, _| false);
        }
    }
    for kind in ["minecraft:pig", "minecraft:goat"] {
        let id = put(&mut s, kind, 0.5, 0.5);
        assert!(Host::set_fighter(&mut *s, id, Some(&NOBODY)).unwrap_err().contains("no way of its own to fight"));
    }
    let slime = put(&mut s, "minecraft:slime", 0.5, 0.5);
    assert!(Host::set_fighter(&mut *s, slime, Some(&pl::Fighter { way: pl::FightWay::Blows(1.0), ..NOBODY })).is_err());
}

/// They strike back, guard others, and spare their friends.
#[test]
fn guards_know_who_is_who() {
    let (mut s, _, _rx) = world("duty-guards");
    let (p, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    s.players.get_mut(&p).unwrap().gamemode = 0;
    let uuid = s.players[&p].snap.uuid.to_string();
    let guard = put(&mut s, "minecraft:mannequin", 0.5, 0.5);
    let blows = pl::Fighter { way: pl::FightWay::Blows(3.0), ..NOBODY };
    // It strikes back only if it is to.
    let cow = new(&mut s, "minecraft:cow", 4.5, 0.5, Some("{NoAI:1b}"));
    let hit = |s: &mut Sim, whom: i32, by: i32| {
        run(s, 20);
        s.hurt_mob(whom, 1.0, DamageKind::MobAttack, Some(by));
        run(s, 3);
    };
    Host::set_fighter(&mut *s, guard, Some(&blows)).unwrap();
    hit(&mut s, guard, cow);
    assert_eq!(Host::attack_target(&mut *s, guard), None);
    Host::set_fighter(&mut *s, guard, Some(&pl::Fighter { strikes_back: true, ..blows.clone() })).unwrap();
    run(&mut s, 5);
    assert_eq!(Host::attack_target(&mut *s, guard), None, "what was before does not count");
    hit(&mut s, guard, cow);
    assert_eq!(Host::attack_target(&mut *s, guard), Some(cow));
    // It goes after those who hurt whom it guards, and those they hurt.
    Host::set_fighter(&mut *s, guard, Some(&pl::Fighter { defends: Some(uuid.clone()), foes: vec!["minecraft:player".into()], ..blows.clone() })).unwrap();
    run(&mut s, 30);
    assert_eq!(Host::attack_target(&mut *s, guard), None, "whom it guards is a player, but no foe");
    s.hurt(p, 1.0, DamageKind::MobAttack, Some(cow), 0.0);
    run(&mut s, 3);
    assert_eq!(Host::attack_target(&mut *s, guard), Some(cow));
    s.mobs.list.remove(&cow);
    run(&mut s, 3);
    let sheep = new(&mut s, "minecraft:sheep", 4.5, 0.5, Some("{NoAI:1b}"));
    s.attack_mob(p, sheep);
    run(&mut s, 3);
    assert_eq!(Host::attack_target(&mut *s, guard), Some(sheep));
    s.mobs.list.remove(&sheep);
    // Friends are those of its team.
    let zombie = new(&mut s, "minecraft:zombie", 4.5, 0.5, Some("{NoAI:1b}"));
    for line in ["team add town", "team join town @e[type=minecraft:mannequin]", "team join town @e[type=minecraft:zombie]"] {
        s.console_command(line, false);
    }
    Host::set_fighter(&mut *s, guard, Some(&pl::Fighter { foes: vec!["minecraft:zombie".into()], ..blows.clone() })).unwrap();
    run(&mut s, 40);
    assert_eq!(Host::attack_target(&mut *s, guard), None);
    s.console_command("team leave @e[type=minecraft:zombie]", false);
    run(&mut s, 40);
    assert_eq!(Host::attack_target(&mut *s, guard), Some(zombie));
}

/// One with a task goes back to it, and does not chase anybody to the end of the world.
#[test]
fn a_task_goes_on_after_a_fight() {
    let (mut s, _, _rx) = world("duty-both");
    let guard = put(&mut s, "minecraft:mannequin", 0.5, 0.5);
    Host::set_task(&mut *s, guard, Some(&pl::MobTask::StayNear(pl::StayTask { at: vec3(0.5, 0.5), radius: 0.0, speed: 1.0 }))).unwrap();
    let orders = pl::Fighter { foes: vec!["minecraft:husk".into()], sight: 8.0, way: pl::FightWay::Blows(20.0), ..NOBODY };
    Host::set_fighter(&mut *s, guard, Some(&orders)).unwrap();
    let foe = new(&mut s, "minecraft:husk", 6.5, 0.5, Some("{NoAI:1b}"));
    let mut farthest = 0f64;
    for _ in 0..200 {
        run(&mut s, 1);
        farthest = farthest.max(apart(&s, guard, [0.5, -60.0, 0.5]));
    }
    assert!(s.mobs.list.get(&foe).is_none_or(|m| m.dead) && farthest > 3.0, "{farthest}");
    assert!(apart(&s, guard, [0.5, -60.0, 0.5]) < 1.0, "it is back");
    // Somebody it cannot catch leads it no farther than it sees.
    let foe = new(&mut s, "minecraft:husk", 6.5, 0.5, Some("{NoAI:1b}"));
    farthest = 0.0;
    for _ in 0..400 {
        run(&mut s, 1);
        let g = at(&s, guard);
        if s.mobs.list[&guard].duty.is_some() && duty::foe(&s.mobs.list[&guard]) == Some(foe) {
            s.mobs.list.get_mut(&foe).unwrap().pos = [g[0] + 4.0, -60.0, g[2]];
        }
        farthest = farthest.max(apart(&s, guard, [0.5, -60.0, 0.5]));
    }
    assert!((8.0..11.0).contains(&farthest), "{farthest}");
    s.mobs.list.remove(&foe);
    run(&mut s, 200);
    assert!(apart(&s, guard, [0.5, -60.0, 0.5]) < 1.0, "it is back");
}

/// They do it still after they were saved, and tell a plugin what they do.
#[test]
fn what_they_do_is_saved() {
    let (mut s, _, _rx) = world("duty-saved");
    let id = put(&mut s, "minecraft:cow", 0.5, 0.5);
    assert!(Host::get_task(&mut *s, id).is_none() && Host::get_fighter(&mut *s, id).is_none());
    let whom = uuid::Uuid::from_u128(77).to_string();
    let tasks = [
        follow(whom.clone(), None),
        follow(whom.clone(), Some(12.5)),
        pl::MobTask::StayNear(pl::StayTask { at: vec3(1.25, 0.5), radius: 5.5, speed: 1.5 }),
        pl::MobTask::Patrol(pl::PatrolTask { places: vec![vec3(1.5, 0.5), vec3(9.5, -3.5)], rest: 60, back_and_forth: true, speed: 0.75 }),
        pl::MobTask::Avoid(pl::AvoidTask { kinds: vec!["minecraft:wolf".into(), "#minecraft:raiders".into()], distance: 6.0, speed: 1.25 }),
    ];
    let way = [pl::FightWay::Blows(2.5), pl::FightWay::Arrows(4.0)];
    for (i, task) in tasks.iter().enumerate() {
        let orders = pl::Fighter {
            foes: vec!["#flint:monsters".into()],
            sight: 20.0,
            strikes_back: i == 1,
            defends: (i > 2).then(|| whom.clone()),
            way: way[i % 2],
            every: 30,
            speed: 1.25,
            natural_foes: i == 2,
        };
        Host::set_task(&mut *s, id, Some(task)).unwrap();
        Host::set_fighter(&mut *s, id, Some(&orders)).unwrap();
        let saved = save::save(&s.mobs.list[&id]);
        let again = save::load(&saved, 5000).unwrap();
        s.mobs.list.insert(5000, Box::new(again));
        for id in [id, 5000] {
            assert_eq!(format!("{:?}", Host::get_task(&mut *s, id).unwrap()), format!("{task:?}"));
            assert_eq!(format!("{:?}", Host::get_fighter(&mut *s, id).unwrap()), format!("{orders:?}"));
        }
        s.mobs.list.remove(&5000);
    }
    Host::set_task(&mut *s, id, None).unwrap();
    Host::set_fighter(&mut *s, id, None).unwrap();
    assert!(s.mobs.list[&id].custom_data.is_none() && s.mobs.list[&id].duty.is_none());
    // What makes no sense is refused.
    let own = s.mobs.list[&id].uuid.to_string();
    for task in [
        follow(own, None),
        follow("nobody".into(), None),
        pl::MobTask::Follow(pl::FollowTask { whom: whom.clone(), near: 8.0, far: 3.0, jumps_after: None, speed: 1.0 }),
        pl::MobTask::StayNear(pl::StayTask { at: vec3(f64::NAN, 0.0), radius: 5.5, speed: 1.0 }),
        pl::MobTask::StayNear(pl::StayTask { at: vec3(0.0, 0.0), radius: 5.5, speed: f64::NAN }),
    ] {
        assert!(Host::set_task(&mut *s, id, Some(&task)).is_err(), "{task:?}");
    }
    assert!(Host::set_fighter(&mut *s, id, Some(&pl::Fighter { way: pl::FightWay::Blows(-1.0), ..NOBODY })).is_err());
    assert!(Host::set_fighter(&mut *s, id, Some(&pl::Fighter { way: pl::FightWay::Blows(1.0), sight: 0.0, ..NOBODY })).is_err());
    s.set_block_flags([0, -61, 0], st("stone", &[]), fl::ALL);
}

/// Which kinds do something to whom they are set on, by trying it with each.
#[test]
fn who_fights_by_nature() {
    // These need a weapon, water, night or somebody smaller for it, or do no harm to a villager. A
    // goat may ram it and a pufferfish may sting it, but not because they were told to.
    const DEPENDS: [&str; 9] = ["dolphin", "drowned", "goat", "illusioner", "magma_cube", "pillager", "pufferfish", "slime", "snow_golem"];
    let mut wrong = Vec::new();
    for (i, t) in TYPES.iter().enumerate().filter(|(_, t)| t.is_a(base::MOB)) {
        if matches!(t.name, "ender_dragon" | "wither" | "giant") || DEPENDS.contains(&t.name) {
            continue;
        }
        let name = format!("duty-kind-{i}");
        let (mut s, _, _rx) = world(&name);
        let kind = format!("minecraft:{}", t.name);
        let id = new(&mut s, &kind, 0.5, 0.5, Some("{IsImmuneToZombification:1b,PersistenceRequired:1b,Invulnerable:1b}"));
        let says = duty::fights_by_itself(&s.mobs.list[&id]);
        // (A breeze goes for players and golems only.)
        let foe = new(&mut s, if t.name == "breeze" { "iron_golem" } else { "villager" }, 5.5, 0.5, Some("{NoAI:1b}"));
        let mut did = false;
        // (Whoever fights does it soon, as a rule.)
        for n in 1..=if says { 400 } else { 60 } {
            if Host::attack_target(&mut *s, id) != Some(foe) {
                let _ = Host::set_attack_target(&mut *s, id, Some(foe));
            }
            run(&mut s, 10);
            if s.mobs.list.get(&foe).is_none_or(|m| m.health < m.max_health()) || !s.mobs.list.contains_key(&id) {
                did = true;
                break;
            }
            // A vex that wants to get to where its foe stands still is pushed back for ever.
            if n % 40 == 0 {
                s.mobs.list.get_mut(&id).unwrap().ai.mover.op = nav::Op::Wait;
            }
        }
        if did != says {
            wrong.push((t.name, did));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
