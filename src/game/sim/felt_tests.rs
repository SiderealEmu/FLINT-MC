//! What Java clients are not told of how mobs move (`mob/felt.rs`) is nothing their game would
//! have used: beside a game told everything, one told what they are told has the same motion
//! whenever it looks at it.

use super::decor_tests::{nbt, step};
use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::view::Region;
use crate::game::mob::{Mob, motion};

/// A mob as a game has it: `LivingEntity.aiStep` and `Entity.baseTick` of one it does not move.
struct Shown {
    body: Mob,
    way: Option<([f64; 3], i32)>,
    /// Told everything, and what Flint tells.
    all: [f64; 3],
    ours: [f64; 3],
}

impl Shown {
    fn take(&mut self, u: &MobUpdate) {
        match u {
            MobUpdate::Move { to, pos: true, .. } | MobUpdate::Move { to, sync: true, .. } => self.way = Some((*to, 3)),
            MobUpdate::Exact { at, .. } => self.way = Some((at.pos, 3)),
            MobUpdate::Motion { vel, .. } => (self.all, self.ours) = (*vel, *vel),
            MobUpdate::Unfelt { vel, .. } => self.all = *vel,
            _ => {}
        }
    }

    /// Whether it came into water.
    fn tick(&mut self, v: &Region) -> bool {
        let mut splash = false;
        motion::fluid_contact(&mut self.body, v, false, false, &mut |_| splash = true);
        match &mut self.way {
            Some((to, left)) => {
                for k in 0..3 {
                    self.body.pos[k] += (to[k] - self.body.pos[k]) / *left as f64;
                }
                *left -= 1;
                if *left == 0 {
                    self.way = None;
                }
            }
            None => [&mut self.all, &mut self.ours].into_iter().flatten().for_each(|c| *c *= 0.98),
        }
        splash
    }
}

/// `FLINT_FELT=SEED,TICKS` for other and longer courses.
#[test]
fn a_game_that_is_told_less_of_motions_does_the_same_with_them() {
    const KINDS: [&str; 14] = ["cow", "zombie", "goat", "chicken", "slime", "skeleton", "cat", "cod", "axolotl", "frog", "drowned", "horse", "dolphin", "squid"];
    let mut t = sim("felt");
    let of = std::env::var("FLINT_FELT").unwrap_or("4,800".into());
    let (seed, ticks) = of.split_once(',').map(|(s, t)| (s.parse().unwrap(), t.parse().unwrap())).unwrap();
    let mut r = fastrand::Rng::with_seed(seed);
    // Pools of all depths, banks, and springs that run down pillars.
    for (x, z) in (0..8).flat_map(|x| (0..8).map(move |z| (x * 4, z * 4))) {
        let (what, deep) = (r.u8(..8), r.i32(1..4));
        for (x, z) in (0..4).flat_map(|a| (0..4).map(move |b| (x + a, z + b))) {
            for y in 0..deep {
                match what {
                    0..4 => _ = t.set_block(x, -61 - y, z, st("water", &[]), false),
                    4 => _ = t.set_block(x, -60 + y, z, st("stone", &[]), false),
                    _ => {}
                }
            }
        }
        if what == 5 {
            t.set_block(x + 1, -58, z + 1, st("stone", &[]), false);
            t.set_block(x + 1, -57, z + 1, st("water", &[]), false);
        }
    }
    let (_, mut rx) = join(&mut t, [16.5, -50.0, 16.5]);
    let mobs: Vec<i32> = (0..56)
        .map(|i| {
            let at = [r.f64() * 28.0 + 2.0, -57.0, r.f64() * 28.0 + 2.0];
            t.summon_nbt(KINDS[i % KINDS.len()], at, &nbt("{Invulnerable:1b,PersistenceRequired:1b}")).unwrap()
        })
        .collect();
    let mut shown: HashMap<i32, Shown> = HashMap::default();
    let (mut looks, mut drowned, mut told, mut kept) = (0, 0, 0, 0);
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() <= 0.012 + a[k].abs() * 0.12);
    for tick in 0..ticks {
        for id in &mobs {
            // (Some are held under water now and then.)
            let Some(m) = t.mobs.list.get_mut(id) else { continue };
            if r.u8(..50) == 0 {
                m.vel = [r.f64() - 0.5, r.f64() * 0.8, r.f64() - 0.5];
                m.tracker.force = r.bool();
            }
            if m.in_water() && r.u8(..60) == 0 {
                m.air = m.air.min(-10);
            }
            for k in [0, 2] {
                m.pos[k] = m.pos[k].clamp(1.0, 31.0);
            }
        }
        step(&mut t, 1);
        let world = t.world.clone();
        let region = Region::new(&world);
        while let Ok(e) = rx.try_recv() {
            let Event::MobUpdates(l) = &*e else { continue };
            for u in l.iter() {
                let Some(m) = t.mobs.list.get(&u.id()).filter(|_| mobs.contains(&u.id())) else { continue };
                let g = shown.entry(u.id()).or_insert_with(|| Shown { body: *m.clone(), way: None, all: m.tracker.vel, ours: m.tracker.vel });
                g.take(u);
                match u {
                    MobUpdate::Motion { .. } => told += 1,
                    MobUpdate::Unfelt { .. } => kept += 1,
                    MobUpdate::Event { event: 67, .. } => {
                        drowned += 1;
                        assert!(near(g.all, g.ours), "tick {tick}, {} drowns: {:?} {:?}", g.body.t.name, g.all, g.ours);
                    }
                    _ => {}
                }
            }
        }
        for g in shown.values_mut() {
            let (all, ours) = (g.all, g.ours);
            if g.tick(&region) {
                looks += 1;
                assert!(near(all, ours), "tick {tick}, {} comes into water: {all:?} {ours:?}", g.body.t.name);
            }
            if matches!(g.body.t.name, "dolphin" | "squid") {
                assert_eq!(g.all, g.ours, "tick {tick}: {}", g.body.t.name);
            }
        }
    }
    eprintln!("{looks} came into water, {drowned} drowned, {told} motions told, {kept} kept back");
    assert!(looks > 200 && drowned > 3 && kept > told / 5, "{looks} {drowned} {told} {kept}");
}

/// Whenever a mob or a player came into the world, clients hear of its moves in the ticks all others
/// speak up in. Java players are told of a mob's air each time it changes and Bedrock players every
/// sixth tick, by what is true then.
#[test]
fn everybody_speaks_up_in_the_same_ticks() {
    const AIR: usize = crate::game::mob::types_gen::meta::ENTITY_AIR_SUPPLY as usize;
    let mut t = sim("in-step");
    // (Out of the mobs' way: who is pushed says so at once.)
    let (_, mut rx) = join(&mut t, [8.5, -60.0, 20.5]);
    let (other, _bedrock) = join(&mut t, [6.5, -60.0, 20.5]);
    t.players.get_mut(&other).unwrap().snap.edition = Edition::Bedrock;
    let mut mobs = Vec::new();
    let (mut moves, mut far, mut dues, mut airs) = (0, 0, 0, 0);
    for tick in 0..400 {
        if tick % 7 == 0 && mobs.len() < 24 {
            let k = mobs.len();
            let at = [2.5 + (k % 6) as f64 * 2.0, -60.0, 2.5 + (k / 6) as f64 * 3.0];
            mobs.push(t.summon_nbt("cow", at, &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap());
        }
        for (k, id) in mobs.iter().enumerate() {
            let m = t.mobs.list.get_mut(id).unwrap();
            m.pos[0] += if tick / 20 % 2 == 0 { 0.05 } else { -0.05 };
            // (One breathes in and out, as a dolphin does.)
            if k == 0 {
                m.air = 200 + tick % 90;
            }
        }
        let fresh: Vec<i32> = mobs.iter().copied().filter(|id| t.mobs.list[id].tracker.ticks == 0).collect();
        step(&mut t, 1);
        let now = t.tick;
        while let Ok(e) = rx.try_recv() {
            let Event::MobUpdates(l) = &*e else { continue };
            for u in l.iter().filter(|u| mobs.contains(&u.id()) && !fresh.contains(&u.id())) {
                match u {
                    // (What changes of a mob takes its moves along, as in vanilla.)
                    MobUpdate::Move { sync: false, id, .. } if *id != mobs[0] => {
                        moves += 1;
                        assert_eq!(now % 3, 0, "tick {now}: {u:?}");
                    }
                    MobUpdate::Far { .. } => {
                        far += 1;
                        assert_eq!(now % 6, 0, "tick {now}: {u:?}");
                    }
                    MobUpdate::Air { id, data, due } => {
                        assert_eq!(data.vals[AIR], t.mobs.list[id].data.snapshot().vals[AIR]);
                        *if *due { &mut dues } else { &mut airs } += 1;
                        assert!(!due || now % 6 == 0, "tick {now}");
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(moves > 1500 && far > 700, "{moves} {far}");
    assert!(airs > 300 && (60..=67).contains(&dues), "{airs} {dues}");
}
