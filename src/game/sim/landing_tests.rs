//! Players and mobs coming down after a fall (landing.rs, mob/motion.rs) on the flat test world
//! (grass top at y = -60).

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::interact_tests::{Rx, drain, survival};
use super::raid_tests::step;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::mob::track::MobUpdate;

/// The block fallen onto; its neighbour to the east stays air above the grass.
const AT: [i32; 3] = [8, -60, 8];

struct Fall {
    t: TestSim,
    /// Who falls, and somebody who stands by.
    p: i32,
    rx: Rx,
    other: Rx,
}

fn world(name: &str) -> Fall {
    let mut t = sim(name);
    t.rules.set("spawn_mobs", 0);
    let (p, rx) = join(&mut t, [2.5, -60.0, 2.5]);
    let (o, other) = join(&mut t, [4.5, -60.0, 8.5]);
    survival(&mut t, p);
    survival(&mut t, o);
    Fall { t, p, rx, other }
}

/// What a landing did: the harm, the dust (how many crumbs, seen by both), what Java and what
/// Bedrock players around hear.
#[derive(Clone, Debug, PartialEq)]
struct Landed {
    harm: f32,
    dust: i32,
    java: Vec<String>,
    bedrock: Vec<String>,
}

fn dust(evs: &[Arc<Event>]) -> i32 {
    evs.iter()
        .filter_map(|e| if let Event::Cmd(c) = &**e { Some(c) } else { None })
        .filter_map(|c| if let CmdEvent::Particle { count, .. } = &**c { Some(*count) } else { None })
        .sum()
}

fn heard(evs: &[Arc<Event>]) -> (Vec<String>, Vec<String>) {
    let (mut java, mut bedrock) = (Vec::new(), Vec::new());
    for e in evs {
        match &**e {
            Event::MobSound { java: j, .. } if !j.is_empty() && !j.contains("hurt") && !j.ends_with(".step") => java.push(j.to_string()),
            Event::PlayerBlockSound { name, block, .. } if *block == 0 => bedrock.push(name.to_string()),
            Event::PlayerBlockSound { name, block, .. } => bedrock.push(format!("{name} {}", registry().block_of(*block).name)),
            _ => {}
        }
    }
    (java, bedrock)
}

impl Fall {
    /// The player falls `far` blocks and lands at `x`, on something `top` blocks high.
    fn fall(&mut self, x: f64, top: f64, far: f64) -> Landed {
        let y = -60.0 + top;
        let p = self.t.players.get_mut(&self.p).unwrap();
        (p.health, p.absorption, p.invulnerable, p.fall_distance) = (20.0, 0.0, 0, 0.0);
        p.snap.pos = Pos { x, y: y + far, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false };
        drain(&mut self.rx);
        drain(&mut self.other);
        // Nobody comes further than ten blocks in a tick.
        let steps = (far / 8.0).ceil();
        for i in 1..=steps as i32 {
            self.t.tick += 1;
            let y = if i as f64 == steps { y } else { y + far - far / steps * i as f64 };
            self.t.moved(self.p, Pos { x, y, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: i as f64 == steps });
        }
        let (own, others) = (drain(&mut self.rx), drain(&mut self.other));
        assert_eq!(heard(&own), (vec![], vec![]), "the faller's client makes its own sounds");
        assert_eq!(dust(&own), dust(&others), "the faller sees the dust as well");
        let (java, bedrock) = heard(&others);
        Landed { harm: 20.0 - self.t.players[&self.p].health, dust: dust(&others), java, bedrock }
    }

    fn onto(&mut self, state: u16) {
        self.t.set_block_flags(AT, state, 2);
    }
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn landings_raise_dust_and_are_heard() {
    let mut f = world("landing-heard");
    f.onto(st("stone", &[]));
    let soft = Landed { harm: 0.0, dust: 0, java: vec![], bedrock: words(&["land stone"]) };
    assert_eq!(f.fall(8.5, 1.0, 3.0), soft, "three blocks do nothing");
    // A tenth of a block is heard, also as it measures between a client's rounded positions.
    assert_eq!((f.fall(8.5, 1.0, 0.1), f.fall(8.5, 1.0, 59.0 - 58.9_f32 as f64)), (soft.clone(), soft.clone()));
    assert_eq!(f.fall(8.5, 1.0, 0.05).bedrock, words(&[]));
    // 150 x (0.2 + 1/15).
    let small = Landed { harm: 1.0, dust: 40, java: words(&["entity.player.small_fall", "block.stone.fall"]), bedrock: words(&["fall.small", "fall stone"]) };
    assert_eq!(f.fall(8.5, 1.0, 4.0), small);
    let big = Landed { harm: 5.0, dust: 80, java: words(&["entity.player.big_fall", "block.stone.fall"]), bedrock: words(&["fall.big", "fall stone"]) };
    assert_eq!(f.fall(8.5, 1.0, 8.0), big);
    // The rule only spares the harm.
    f.t.s.fall_damage = false;
    assert_eq!(f.fall(8.5, 1.0, 8.0), Landed { harm: 0.0, ..big });
    f.t.s.fall_damage = true;
    f.t.players.get_mut(&f.p).unwrap().gamemode = 1;
    assert_eq!(f.fall(8.5, 1.0, 8.0), Landed { harm: 0.0, dust: 80, java: vec![], bedrock: words(&["fall stone"]) }, "in creative");
}

#[test]
fn what_one_lands_on_matters() {
    let mut f = world("landing-blocks");
    let mut harm = |state: u16, x: f64, top: f64, far: f64| {
        f.onto(state);
        f.fall(x, top, far).harm
    };
    let hay = st("hay_block", &[("axis", "y")]);
    assert_eq!(harm(hay, 8.5, 1.0, 13.0), 2.0, "a fifth of ten");
    assert_eq!(harm(hay, 9.2, 1.0, 13.0), 2.0, "also with only a heel on it");
    assert_eq!(harm(st("slime_block", &[]), 8.5, 1.0, 13.0), 0.0);
    assert_eq!(harm(st("honey_block", &[]), 8.5, 0.9375, 13.0), 2.0);
    let bed = st("red_bed", &[("part", "foot"), ("facing", "north"), ("occupied", "false")]);
    assert_eq!(harm(bed, 8.5, 0.5625, 13.0), 3.0, "half the way");
    // Points: two and a half blocks more, twice the harm.
    for spike in ["pointed_dripstone", "icicle"] {
        let tip = |dir: &str| st(spike, &[("vertical_direction", dir), ("thickness", "tip")]);
        assert_eq!(harm(tip("up"), 8.5, 0.6875, 2.0), 3.0, "{spike}");
        assert_eq!(harm(tip("down"), 8.5, 0.6875, 2.0), 0.0, "{spike}");
    }
    // Sneaking on slime does not bounce, and does not hurt either.
    f.onto(st("slime_block", &[]));
    f.t.players.get_mut(&f.p).unwrap().env.sneaking = true;
    assert_eq!(f.fall(8.5, 1.0, 13.0).harm, 0.0);
}

#[test]
fn snow_and_honey_sound_their_own_way() {
    let mut f = world("landing-soft");
    f.onto(st("powder_snow", &[]));
    let l = f.fall(8.5, 0.9, 5.0);
    assert_eq!((l.harm, &l.java, &l.bedrock), (0.0, &words(&["entity.player.small_fall"]), &words(&["land powder_snow"])));
    assert_eq!(f.fall(8.5, 0.9, 9.0).java, ["entity.player.big_fall"]);
    f.onto(st("honey_block", &[]));
    let l = f.fall(8.5, 0.9375, 2.0);
    assert_eq!((l.harm, &l.java), (0.0, &words(&["block.honey_block.slide"])));
    let l = f.fall(8.5, 0.9375, 8.5);
    assert_eq!((l.harm, &l.java), (1.0, &words(&["block.honey_block.slide", "entity.player.small_fall", "block.honey_block.fall", "block.honey_block.fall"])));
}

#[test]
fn going_up_ends_a_fall() {
    let mut f = world("landing-up");
    f.onto(st("stone", &[]));
    let at = |y: f64, on_ground: bool| Pos { x: 8.5, y, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground };
    let p = f.t.players.get_mut(&f.p).unwrap();
    (p.health, p.snap.pos) = (20.0, at(-40.0, false));
    // Ten blocks down, a push up, and three down.
    for (y, ground) in [(-49.0, false), (-56.0, false), (-55.9, false), (-59.0, true)] {
        f.t.tick += 1;
        f.t.moved(f.p, at(y, ground));
    }
    assert_eq!(f.t.players[&f.p].health, 20.0);
}

#[test]
fn mobs_and_stands_raise_dust_too() {
    let mut f = world("landing-mobs");
    for (mob, far, raises) in [("cow", 3.0, 0), ("cow", 5.0, 1), ("armor_stand", 5.0, 1), ("chicken", 5.0, 1), ("bat", 5.0, 0)] {
        drain(&mut f.other);
        let id = f.t.summon_nbt(mob, [8.5, -60.0 + far, 8.5], &nbt("{PersistenceRequired:1b}")).unwrap();
        let (mut seen, mut crumbs) = (0, 0);
        for _ in 0..90 {
            step(&mut f.t, 1);
            let evs = drain(&mut f.other);
            crumbs += dust(&evs);
            let landed = |e: &Arc<Event>| matches!(&**e, Event::MobUpdates(u) if u.iter().any(|u| matches!(u, MobUpdate::LandingDust { id: i } if *i == id)));
            seen += evs.iter().filter(|e| landed(e)).count();
        }
        assert_eq!((seen, crumbs > 0), (raises, raises > 0), "{mob} from {far}");
        f.t.mobs.list.get_mut(&id).unwrap().removed = true;
        step(&mut f.t, 1);
    }
}

/// `playBlockFallSound` looks right under the feet, where a fence has nothing.
#[test]
fn the_thud_is_that_of_the_block_right_below() {
    let mut f = world("landing-thud");
    let mut thud = |state: u16, top: f64| {
        f.onto(state);
        drain(&mut f.other);
        let id = f.t.summon_nbt("cow", [8.5, -60.0 + top + 5.0, 8.5], &nbt("{PersistenceRequired:1b}")).unwrap();
        let mut heard = vec![];
        for _ in 0..30 {
            step(&mut f.t, 1);
            heard.extend(drain(&mut f.other).iter().filter_map(|e| match &**e {
                Event::MobSound { java, bedrock, .. } if java.ends_with(".fall") || *bedrock == "fall" => Some((*java, *bedrock)),
                _ => None,
            }));
        }
        f.t.mobs.list.get_mut(&id).unwrap().removed = true;
        step(&mut f.t, 1);
        heard
    };
    assert_eq!(thud(st("stone", &[]), 1.0), [("block.stone.fall", "fall")]);
    assert_eq!(thud(st("oak_fence", &[]), 1.5), [("", "fall")]);
}

/// A data pack can give a block any sound: its volume goes by what plays it, not by its name.
#[test]
fn a_block_sounds_as_a_block_whatever_the_sound_is_called() {
    let mut f = world("block-sounds");
    let mut told = |java: &'static str, volume: f32, far: f64| {
        drain(&mut f.other);
        f.t.block_sound(None, [4.5 + far, -60.0, 8.5], java, volume, 1.0);
        drain(&mut f.other).iter().find_map(|e| match **e {
            Event::Sound { java, .. } => Some(crate::java::conn::sound_source(java)),
            Event::MobSound { source, .. } => Some(source as i32),
            _ => None,
        })
    };
    assert_eq!((told("block.stone.place", 1.0, 3.0), told("entity.blaze.death", 1.0, 3.0)), (Some(4), Some(4)));
    // Louder ones carry further, and one that says how far no further than that.
    assert_eq!((told("block.stone.place", 1.0, 20.0), told("block.stone.place", 1.5, 20.0)), (None, Some(4)));
    crate::game::enchant_fx::note_range("test:near_by", Some(4.0));
    assert_eq!((told("test:near_by", 2.0, 3.0), told("test:near_by", 2.0, 6.0)), (Some(4), None));
}
