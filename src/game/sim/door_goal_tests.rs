//! Mobs at doors (mob/goals/door.rs), zombies walking through villages and stamping on
//! turtle eggs (mob/goals/zombie.rs), on the flat test world (y = -60 on grass).

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::interact_tests::survival;
use super::raid_tests::{Rx, events, start_raid, step, step_until, village};
use super::redstone_tests::{TestSim, st};
use super::*;
use crate::data::blocks::registry;
use crate::game::mob::goals::zombie::MoveThroughVillage;

const X: i32 = 12;
/// The upper half of the corridor's door.
const DOOR: [i32; 3] = [X, -59, 5];

/// A corridor one block wide along z = 2..=8 at x = 12 (walls two high), shut by an oak
/// door in the middle.
fn corridor(t: &mut Sim) {
    let stone = st("stone", &[]);
    for z in 1..=9 {
        for x in X - 1..=X + 1 {
            if x != X || z == 1 || z == 9 {
                t.set_and_update([x, -60, z], stone);
                t.set_and_update([x, -59, z], stone);
            }
        }
    }
    // Both halves at once, as an item places them.
    let half = |half: &'static str| st("oak_door", &[("half", half), ("facing", "north")]);
    t.set_block_flags([X, -60, 5], half("lower"), 2 | 16);
    t.set_block_flags(DOOR, half("upper"), 2 | 16);
}

fn door(t: &Sim) -> Option<bool> {
    let r = registry();
    let s = t.bs(DOOR);
    (r.block_of(s).name == "oak_door").then(|| r.prop(s, "open") == Some("true"))
}

/// A survival player that cannot die at the corridor's near end, the mobs' quarry.
fn quarry(t: &mut Sim) -> (i32, Rx) {
    let (p, rx) = join(t, [X as f64 + 0.5, -60.0, 2.5]);
    survival(t, p);
    (p, rx)
}

/// One tick with `m` after `p` (it cannot see through the door) and the player whole.
fn chase(t: &mut Sim, m: i32, p: i32) {
    t.mobs.list.get_mut(&m).unwrap().target = Some(p);
    t.players.get_mut(&p).unwrap().health = 20.0;
    step(t, 1);
}

fn zombie_at_the_door(t: &mut TestSim, breaks: bool) -> i32 {
    corridor(t);
    let data = format!("{{PersistenceRequired:1b,CanBreakDoors:{}b}}", breaks as i8);
    t.summon_nbt("zombie", [X as f64 + 0.5, -60.0, 7.5], &nbt(&data)).unwrap()
}

#[test]
fn a_zombie_breaks_a_door_down_on_hard() {
    let mut t = village("door-zombie");
    t.s.difficulty = 3;
    let z = zombie_at_the_door(&mut t, true);
    let (p, mut rx) = quarry(&mut t);
    let (mut started, mut broken) = (None, None);
    let (mut blows, mut stages) = (0, Vec::new());
    for tick in 0..1500 {
        chase(&mut t, z, p);
        for e in events(&mut rx) {
            match *e {
                Event::LevelEvent { x, y, z, java: 1019, bedrock: 1010, .. } if [x, y, z] == DOOR => blows += 1,
                Event::LevelEvent { x, y, z, java: 1021, bedrock: 1012, .. } if [x, y, z] == DOOR => broken = Some(tick),
                Event::BreakProgress { by, stage, .. } if by == z => {
                    started.get_or_insert(tick);
                    stages.push(stage);
                }
                _ => {}
            }
        }
        if broken.is_some() {
            break;
        }
    }
    let (started, broken) = (started.expect("it beats on the door"), broken.expect("and breaks it"));
    assert_eq!(broken - started, 239, "in twelve seconds");
    assert_eq!(stages, (0..=10).collect::<Vec<i8>>(), "ever deeper cracks");
    assert!(blows > 0, "with a bang now and then");
    assert_eq!(door(&t), None);
    assert_eq!(t.bs([X, -60, 5]), 0, "the lower half went with it");
    assert!(
        (0..200).any(|_| {
            chase(&mut t, z, p);
            t.mobs.list[&z].pos[2] < 5.0
        }),
        "it walks through"
    );
}

#[test]
fn doors_hold_against_other_zombies() {
    for (name, difficulty, breaks, griefing) in [("door-normal", 2, true, true), ("door-cannot", 3, false, true), ("door-rule", 3, true, false)] {
        let mut t = village(name);
        t.s.difficulty = difficulty;
        t.rules.set("mob_griefing", griefing as i32);
        let z = zombie_at_the_door(&mut t, breaks);
        let (p, mut rx) = quarry(&mut t);
        for _ in 0..400 {
            chase(&mut t, z, p);
        }
        assert_eq!(door(&t), Some(false), "{name}");
        assert!(!events(&mut rx).iter().any(|e| matches!(**e, Event::BreakProgress { .. })), "{name}");
        assert!(t.mobs.list[&z].pos[2] > 5.0, "{name}");
    }
}

/// A raid far from its first wave, with a vindicator of it behind the door.
fn vindicator_at_the_door(name: &str, difficulty: u8) -> (TestSim, i32, i32) {
    let mut t = village(name);
    t.s.difficulty = difficulty;
    corridor(&mut t);
    let (p, _rx, raid) = start_raid(&mut t, 0);
    t.raid_set_cooldown(raid, 1_000_000);
    let pos = &mut t.players.get_mut(&p).unwrap().snap.pos;
    (pos.x, pos.y, pos.z) = (X as f64 + 0.5, -60.0, 2.5);
    let v = t.summon_nbt("vindicator", [X as f64 + 0.5, -60.0, 7.5], &nbt("{PersistenceRequired:1b,CanJoinRaid:1b}")).unwrap();
    (t, v, p)
}

#[test]
fn vindicators_in_a_raid_open_doors_and_break_them_down_on_normal() {
    // Easy: it opens the door, and lets it fall shut at once.
    let (mut t, v, p) = vindicator_at_the_door("door-vindicator", 1);
    let mut opened = false;
    for _ in 0..600 {
        chase(&mut t, v, p);
        opened |= door(&t) == Some(true);
        assert!(door(&t).is_some(), "nobody breaks doors on Easy");
    }
    assert!(opened, "it opens the door");
    // Normal: some of the times it comes to the door it beats on it instead.
    let (mut t, v, p) = vindicator_at_the_door("door-vindicator-2", 2);
    for _ in 0..8000 {
        chase(&mut t, v, p);
        if door(&t).is_none() {
            return;
        }
        // Back behind the door if it slipped through.
        let m = t.mobs.list.get_mut(&v).unwrap();
        if m.pos[2] < 5.0 {
            m.pos = [X as f64 + 0.5, -60.0, 7.5];
        }
    }
    panic!("it never broke the door");
}

#[test]
fn zombies_stamp_on_turtle_eggs() {
    let mut t = village("zombie-eggs");
    let (_p, mut rx) = join(&mut t, [0.5, -60.0, 2.5]);
    for p in t.players.values_mut() {
        p.gamemode = 1;
    }
    let egg = [6, -60, 6];
    t.set_and_update(egg, st("turtle_egg", &[("eggs", "3")]));
    t.summon_nbt("zombie", [2.5, -60.0, 4.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    // Walking on the eggs may crush one now and then (`TurtleEggBlock.stepOn`, one in a
    // hundred); what is left goes at once.
    let left = std::cell::Cell::new(3);
    let gone = |t: &Sim| {
        let now = t.bs(egg);
        left.set((1..=3).find(|n| now == st("turtle_egg", &[("eggs", &n.to_string())])).unwrap_or(left.get()));
        now == 0
    };
    assert!(step_until(&mut t, 2000, gone), "the eggs go");
    let ev = events(&mut rx);
    let heard = |name: &str| ev.iter().filter(|e| matches!(&***e, Event::Sound { java, .. } if *java == name)).count();
    assert!(heard("entity.zombie.destroy_egg") >= 10, "{} stamps", heard("entity.zombie.destroy_egg"));
    assert_eq!(heard("entity.turtle.egg_break"), 1 + 3 - left.get());
}

#[test]
fn zombies_walk_through_villages_at_night() {
    let mut t = village("zombie-village");
    let z = t.summon_nbt("zombie", [13.5, -60.0, 13.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    for p in t.players.values_mut() {
        p.gamemode = 1;
    }
    let walking = |t: &Sim| t.mobs.list[&z].ai.goals.running::<MoveThroughVillage>();
    assert!(step_until(&mut t, 2000, walking), "it heads for the bell");
    let near = |t: &Sim| {
        let p = t.mobs.list[&z].pos;
        (p[0] - 0.5).hypot(p[2] - 0.5) < 5.0
    };
    assert!(step_until(&mut t, 400, near), "{:?}", t.mobs.list[&z].pos);
    assert!(t.mobs.list[&z].ai.nav.can_open_doors, "vanilla leaves it able to plan through doors");
}
