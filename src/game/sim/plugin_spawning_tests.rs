//! How many mobs turn up where a plugin has a say in it, and the ways plugins ask for (`plugin_spawning.rs`).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::mob::types::Category;
use crate::plugin::{self as pl, Dimension, Host, SpawnGroup, Spawning, deeds::Deed};

/// How many animals turned up in each of so many ticks.
fn come(s: &mut TestSim, ticks: usize) -> Vec<usize> {
    let animals = |s: &TestSim| s.mobs.list.values().filter(|m| m.t.category == Category::Creature).count();
    let mut there = animals(s);
    (0..ticks)
        .map(|_| {
            s.run_tick();
            let now = animals(s);
            now.saturating_sub(std::mem::replace(&mut there, now))
        })
        .collect()
}

/// Animals are looked for every 400 ticks: a plugin has it otherwise, until it stops.
#[test]
fn a_plugin_says_how_many_animals_come() {
    let mut s = sim("spawning");
    let (_a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    s.rules.set("spawn_mobs", 1);
    s.rules.set("spawn_monsters", 0);
    s.set_clock(crate::game::time::OVERWORLD, 6000);
    let grass = st("grass_block", &[]);
    for (x, z) in (-64..64).flat_map(|x| (-64..64).map(move |z| (x, z))) {
        s.world.set_block(x, -61, z, grass);
    }
    // (Nobody waits for the disk.)
    for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
        s.mobs.all_in_play((x, z));
        while !s.world.load_if_ready(crate::world::ChunkPos { x, z }) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let (here, animals) = (Dimension::Overworld, SpawnGroup::Animals);
    let is = |s: &mut Sim, g| {
        let Spawning { most, every } = Host::spawning(s, here, g);
        (most, every)
    };
    assert_eq!((is(&mut s, animals), is(&mut s, SpawnGroup::Monsters), is(&mut s, SpawnGroup::Fish)), ((10, 400), (70, 1), (20, 1)));
    // None at all, though they are looked for each tick.
    let none = Host::set_spawning(&mut *s, here, animals, Some(Spawning { most: 0, every: 1 })).unwrap();
    assert_eq!(come(&mut s, 60).iter().sum::<usize>(), 0);
    // Many, and in every tenth tick only.
    Host::set_spawning(&mut *s, here, animals, Some(Spawning { most: 200, every: 10 })).unwrap();
    let from = s.tick;
    let came = come(&mut s, 200);
    let ticks: Vec<u64> = came.iter().enumerate().filter(|(_, n)| **n > 0).map(|(i, _)| (from + 1 + i as u64) % 10).collect();
    assert!(came.iter().sum::<usize>() > 10 && ticks.windows(2).all(|t| t[0] == t[1]), "{came:?}");
    // Never.
    Host::set_spawning(&mut *s, here, animals, Some(Spawning { most: 10_000, every: 0 })).unwrap();
    assert_eq!(come(&mut s, 60).iter().sum::<usize>(), 0);
    assert!(Host::set_spawning(&mut *s, here, animals, Some(Spawning { most: 10_001, every: 1 })).is_err());
    // Elsewhere it is as it was, and here as well once the plugin is gone.
    assert_eq!(Host::spawning(&mut *s, Dimension::Nether, animals).most, 10);
    assert!(matches!(none, Deed::Spawning(..)));
    s.undo(none);
    assert_eq!(is(&mut s, animals), (10, 400));
}

/// The way round a wall, for a mob and for a player, who opens a door that a pig stands before.
#[test]
fn ways_are_told_and_not_gone() {
    let mut s = sim("find-way");
    let (p, _rp) = join(&mut s, [0.5, -60.0, 0.5]);
    let pig = s.summon_nbt("pig", [0.5, -60.0, 2.5], &crate::nbt::Compound::new()).unwrap();
    s.run_tick();
    let wall = st("stone", &[]);
    for z in -4..=4 {
        for y in -60..=-58 {
            s.set_block_flags([4, y, z], wall, fl::ALL);
        }
    }
    let to = pl::Vec3 { x: 8.5, y: -60.0, z: 0.5 };
    for id in [p, pig] {
        let way = Host::find_way(&mut *s, id, to).unwrap();
        assert!(way.arrives, "{id}");
        let last = way.steps.last().unwrap();
        assert_eq!((last.x, last.y, last.z), (8, -60, 0));
        assert!(way.steps.iter().any(|b| b.x == 4 && b.z.abs() == 5), "round the wall");
        assert!(way.steps.windows(2).all(|w| (w[0].x - w[1].x).abs() <= 1 && (w[0].z - w[1].z).abs() <= 1));
    }
    assert!(!Host::is_walking(&mut *s, pig) && s.mobs.list[&pig].ai.nav.done(), "it was only asked");
    // A door in the wall: players go through, pigs round.
    s.set_block_flags([4, -60, 0], st("oak_door", &[("half", "lower"), ("facing", "east")]), fl::CLIENTS | fl::KNOWN_SHAPE);
    s.set_block_flags([4, -59, 0], st("oak_door", &[("half", "upper"), ("facing", "east")]), fl::CLIENTS | fl::KNOWN_SHAPE);
    let through = |way: pl::FoundWay| way.steps.iter().any(|b| (b.x, b.z) == (4, 0));
    assert!(through(Host::find_way(&mut *s, p, to).unwrap()));
    assert!(!through(Host::find_way(&mut *s, pig, to).unwrap()));
    // Up on a pillar nobody arrives.
    for y in -60..=-56 {
        s.set_block_flags([12, y, 0], wall, fl::ALL);
    }
    assert!(!Host::find_way(&mut *s, p, pl::Vec3 { x: 12.5, y: -55.0, z: 0.5 }).unwrap().arrives);
    let item = s.summon_nbt("arrow", [0.5, -58.0, 0.5], &crate::nbt::Compound::new()).unwrap();
    assert!(Host::find_way(&mut *s, item, to).is_err());
}

/// Places far above and below the world are as good as those just outside it, and as quick.
#[test]
fn ways_to_places_far_outside_the_world_are_looked_for_as_quickly() {
    let mut s = sim("find-way-far");
    let (p, _rp) = join(&mut s, [0.5, -60.0, 0.5]);
    let empty = crate::nbt::Compound::new();
    let [pig, villager, bee] = ["pig", "villager", "bee"].map(|k| s.summon_nbt(k, [0.5, -60.0, 2.5], &empty).unwrap());
    s.run_tick();
    let began = std::time::Instant::now();
    for y in [1e30, -1e30, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, i32::MAX as f64, i32::MIN as f64] {
        let to = pl::Vec3 { x: 5.5, y, z: 0.5 };
        for id in [p, pig, villager, bee] {
            let near = pl::Vec3 { y: y.clamp(-65.0, 320.0), ..to };
            let [far, near] = [to, near].map(|to| Host::find_way(&mut *s, id, to).ok().map(|w| (w.steps.last().map(|b| (b.x, b.y, b.z)), w.arrives)));
            assert_eq!(far, near, "{id} {y}");
        }
        for id in [pig, villager, bee] {
            let _ = Host::walk_to(&mut *s, id, to, 1.0);
        }
        (0..25).for_each(|_| s.run_tick());
    }
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
}
