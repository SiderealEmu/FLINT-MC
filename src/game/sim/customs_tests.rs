//! Mobs that come by rules of their own: phantoms, village and hut cats, zombie sieges
//! (sim/mobs/customs.rs), and what comes in structures (sim/mobs/spawner.rs), on the flat test
//! world (players stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::poi::Kind;
use crate::game::mob::types::Category;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::view::Region;
use crate::game::mob::{Rng, difficulty};
use crate::game::stats::{Stat, custom};
use crate::game::time::OVERWORLD;

const MIDNIGHT: i64 = 18_000;

/// A world without natural spawning, at a time of the first day, and its player.
fn world(name: &str, day_time: i64) -> (TestSim, i32) {
    world_from(name, day_time, [0.5, -60.0, 0.5])
}

fn world_from(name: &str, day_time: i64, at: [f64; 3]) -> (TestSim, i32) {
    let mut t = sim(name);
    let (p, _rx) = join(&mut t, at);
    t.set_clock(OVERWORLD, day_time);
    t.s.difficulty = 3;
    (t, p)
}

fn count(t: &Sim, kind: u16) -> usize {
    t.mobs.list.values().filter(|m| m.ty == kind && !m.removed).count()
}

fn awake_for(t: &mut Sim, p: i32, ticks: i32) {
    t.reset_stat(p, Stat::custom(custom::TIME_SINCE_REST));
    t.award_custom(p, custom::TIME_SINCE_REST, ticks);
}

/// Beds at these places in the grass that somebody has claimed.
fn claimed_beds(t: &mut Sim, at: impl IntoIterator<Item = [i32; 2]>) {
    for [x, z] in at {
        let p = [x, -60, z];
        for _ in 0..400 {
            if t.mobs.poi.add(p, Kind::Home) {
                break;
            }
            t.tick_mobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(t.mobs.poi.acquire(p), "a bed at {p:?}");
    }
}

#[test]
fn phantoms_come_to_those_who_do_not_sleep() {
    let (mut t, p) = world("phantoms", MIDNIGHT);
    let mut rng = Rng::new();
    let env = t.mob_env();
    awake_for(&mut t, p, i32::MAX);
    let high = [0, 100, 0];
    let mut most = 0;
    let mut times = 0;
    for _ in 0..200 {
        let ids = t.phantoms_over(p, high, &env, &mut rng);
        most = most.max(ids.len());
        times += !ids.is_empty() as i32;
        for id in ids {
            let m = t.mobs.list.remove(&id).unwrap();
            assert_eq!(m.ty, ty::PHANTOM);
            assert!((120.0..=134.0).contains(&m.pos[1]) && m.pos[0].abs() <= 11.0 && m.pos[2].abs() <= 11.0, "{:?}", m.pos);
        }
    }
    // Hard on the first night: a local difficulty of 2.25 and the moon's share, against up to 3.
    assert!((110..=200).contains(&times), "{times} times in 200");
    assert_eq!(most, 4, "up to four on hard");
    // Three days awake is not long enough, a little more hardly ever is.
    awake_for(&mut t, p, 72_000);
    assert!((0..200).all(|_| t.phantoms_over(p, high, &env, &mut rng).is_empty()), "three days");
    // No sky above, or a peaceful world.
    awake_for(&mut t, p, i32::MAX);
    t.set_block(0, 101, 0, st("stone", &[]), false);
    assert!((0..50).all(|_| t.phantoms_over(p, high, &env, &mut rng).is_empty()), "under a roof");
    t.set_block(0, 101, 0, 0, false);
    t.s.difficulty = 0;
    let env = t.mob_env();
    assert!((0..50).all(|_| t.phantoms_over(p, high, &env, &mut rng).is_empty()), "peaceful");
}

#[test]
fn phantoms_look_every_one_to_two_minutes_at_night() {
    let (mut t, p) = world("phantom-times", 6000);
    awake_for(&mut t, p, i32::MAX);
    t.players.get_mut(&p).unwrap().snap.pos.y = 100.0;
    let run = |t: &mut Sim, ticks: i32| {
        let env = t.mob_env();
        let mut when = Vec::new();
        for tick in 0..ticks {
            t.tick_phantom_spawner(&env);
            if count(t, ty::PHANTOM) > 0 {
                t.mobs.list.clear();
                when.push(tick);
            }
        }
        when
    };
    assert!(run(&mut t, 24_000).is_empty(), "by day");
    t.set_clock(OVERWORLD, MIDNIGHT);
    // They look 55 times or so in this time, and more than every other look finds a place.
    let when = run(&mut t, 100_000);
    assert!(when.len() >= 12, "{when:?}");
    assert!(when.windows(2).all(|w| w[1] - w[0] >= 1200), "{when:?}");
    t.rules.set("spawn_phantoms", 0);
    assert!(run(&mut t, 24_000).is_empty(), "the rule");
}

#[test]
fn cats_come_to_villages_with_enough_beds() {
    let (mut t, _) = world("village-cats", 6000);
    claimed_beds(&mut t, (0..4).map(|x| [x, 0]));
    let env = t.mob_env();
    assert_eq!(t.cat_at([10, -60, 10], &env), None, "four beds are not enough");
    claimed_beds(&mut t, [[4, 0]]);
    let mut ids = Vec::new();
    for i in 0..8 {
        ids.extend(t.cat_at([10 + i, -60, 10], &env));
    }
    assert_eq!(ids.len(), 5, "no more than five");
    let m = &t.mobs.list[&ids[1]];
    assert_eq!((m.pos, m.yaw, m.persistent), ([11.5, -60.0, 10.5], 0.0, false));
    // Not inside a wall, and not where nothing is known of a village.
    t.mobs.list.clear();
    t.set_block(10, -60, 10, st("stone", &[]), false);
    assert_eq!(t.cat_at([10, -60, 10], &env), None);
    assert_eq!(t.cat_at([-40, -60, -90], &env), None, "too far off");
}

#[test]
fn one_cat_lives_in_a_swamp_hut() {
    let (mut t, _) = world("hut-cat", 6000);
    t.world.put_structure("minecraft:swamp_hut", &[[8, -61, 8, 14, -55, 16]]);
    let env = t.mob_env();
    assert_eq!(t.cat_at([7, -60, 10], &env), None, "outside");
    let id = t.cat_at([10, -60, 16], &env).expect("in the hut");
    assert!(t.mobs.list[&id].persistent, "it stays");
    assert_eq!(t.cat_at([10, -60, 12], &env), None, "one is enough");
}

#[test]
fn a_cat_born_in_a_hut_is_black() {
    let (mut t, _) = world("black-cats", 6000);
    t.world.put_structure("minecraft:swamp_hut", &[[8, -61, 8, 14, -55, 16]]);
    let black = crate::game::mob::kinds::animal::variant_names("cat_variant").iter().position(|n| n.ends_with("all_black")).unwrap() as i32;
    let kinds = |t: &mut Sim, x: f64| -> Vec<i32> {
        (0..20)
            .map(|_| {
                let id = t.summon("cat", [x, -60.0, 10.5]).unwrap();
                t.mobs.list[&id].data.int(meta::CAT_VARIANT)
            })
            .collect()
    };
    assert!(kinds(&mut t, 10.5).iter().all(|&v| v == black), "in the hut");
    assert!(kinds(&mut t, 20.5).iter().any(|&v| v != black), "beside it");
}

#[test]
fn a_siege_brings_twenty_zombies_into_a_dark_village() {
    // (The middle of a chunk: a siege 32 blocks to any side then has its chunks loaded. At the
    // chunk's edge half of its places could lie outside of them, and too few zombies came.)
    let (mut t, _) = world_from("siege", MIDNIGHT - 1, [8.5, -60.0, 8.5]);
    // (Zombies only come where the village is.)
    claimed_beds(&mut t, (0..25).map(|i| [i % 5 * 16 - 32, i / 5 * 16 - 32]));
    // One night in ten, decided at midnight.
    let mut nights = 0;
    for _ in 0..300 {
        t.set_clock(OVERWORLD, 6000);
        let env = t.mob_env();
        t.tick_village_siege(&env);
        assert!(!t.mobs.customs.siege.tonight);
        t.set_clock(OVERWORLD, MIDNIGHT - 1);
        let env = t.mob_env();
        t.tick_village_siege(&env);
        assert!(!t.mobs.customs.siege.tonight, "not before midnight");
        t.set_clock(OVERWORLD, MIDNIGHT);
        let env = t.mob_env();
        t.tick_village_siege(&env);
        nights += t.mobs.customs.siege.tonight as i32;
    }
    assert!((10..=55).contains(&nights), "{nights} of 300");
    t.mobs.list.clear();
    // The night of a siege: a zombie every third tick.
    t.set_clock(OVERWORLD, 6000);
    let env = t.mob_env();
    t.tick_village_siege(&env);
    t.set_clock(OVERWORLD, MIDNIGHT + 5);
    let env = t.mob_env();
    t.mobs.customs.siege.tonight = true;
    // (Every place is tried for its light, with dice: one zombie in 25 finds none in ten tries.)
    let mut counts = Vec::new();
    for tick in 0..70 {
        t.tick_village_siege(&env);
        counts.push(count(&t, ty::ZOMBIE));
        assert!(counts[tick] <= (tick / 3 + 1).min(20), "{counts:?}");
        assert!(tick % 3 == 0 || counts[tick] == counts[tick - 1], "{counts:?}");
    }
    assert!(counts[56] < 20 && counts[69] >= 12, "{counts:?}");
    assert!(!t.mobs.customs.siege.tonight && t.mobs.customs.siege.zombies == 0, "and it is over");
    for m in t.mobs.list.values().filter(|m| m.ty == ty::ZOMBIE) {
        let (x, z) = (m.pos[0] - 8.0, m.pos[2] - 8.0);
        assert!(m.pos[1] == -60.0 && (20.0..=44.0).contains(&x.hypot(z)), "around 32 blocks off: {:?}", m.pos);
    }
}

#[test]
fn structures_have_mobs_of_their_own() {
    let (t, _) = world("structure-mobs", 6000);
    // Two pieces with a gap, and the box around them.
    let pieces = [[0, -61, 0, 4, -50, 4], [10, -61, 0, 14, -50, 4]];
    t.world.put_structure("minecraft:fortress", &pieces);
    t.world.put_structure("minecraft:pillager_outpost", &pieces.map(|b| [b[0] + 64, b[1], b[2], b[3] + 64, b[4], b[5]]));
    t.world.put_structure("minecraft:swamp_hut", &[[0, -61, 64, 4, -50, 68]]);
    t.world.put_structure("minecraft:ancient_city", &[[64, -61, 64, 68, -50, 68]]);
    t.world.put_structure("minecraft:monument", &[[-64, -61, -64, -60, -50, -60]]);
    let world = t.world.clone();
    let at = |c: Category, p: [i32; 3]| {
        let region = Region::new(&world);
        super::mobs::spawner::mobs_in_structure(&t.world, &region, c, p).map(|l| l.entries.iter().map(|e| (e.ty, e.weight)).collect::<Vec<_>>())
    };
    let fortress = Some(vec![(ty::BLAZE, 10), (ty::ZOMBIFIED_PIGLIN, 5), (ty::WITHER_SKELETON, 8), (ty::SKELETON, 2), (ty::MAGMA_CUBE, 3)]);
    assert_eq!(at(Category::Monster, [2, -60, 2]), fortress);
    assert_eq!(at(Category::Monster, [7, -60, 2]), None, "between its pieces");
    assert_eq!(at(Category::Creature, [2, -60, 2]), None);
    t.world.set_block(7, -61, 2, st("nether_bricks", &[]));
    assert_eq!(at(Category::Monster, [7, -60, 2]), fortress, "but on nether bricks");
    assert_eq!(at(Category::Creature, [7, -60, 2]), None);
    // The whole box, and 12 blocks more, as the ground is made to fit an outpost.
    let pillagers = Some(vec![(ty::PILLAGER, 1)]);
    assert_eq!(at(Category::Monster, [71, -60, 2]), pillagers);
    assert_eq!((at(Category::Monster, [90, -60, 2]), at(Category::Monster, [91, -60, 2])), (pillagers, None));
    assert_eq!(at(Category::Monster, [2, -60, 66]), Some(vec![(ty::WITCH, 1)]));
    assert_eq!(at(Category::Creature, [2, -60, 66]), Some(vec![(ty::CAT, 1)]));
    // Places that want no mobs of any kind.
    assert!(Category::SPAWNING.iter().all(|&c| at(c, [66, -60, 66]) == Some(Vec::new())));
    assert_eq!(at(Category::Monster, [-62, -60, -62]), Some(vec![(ty::GUARDIAN, 1)]));
    assert_eq!((at(Category::Axolotls, [-62, -60, -62]), at(Category::WaterCreature, [-62, -60, -62])), (Some(Vec::new()), None));
}

/// Where people live monsters get stronger, and the chunk knows for how long they have been there.
#[test]
fn chunks_count_how_long_somebody_was_near() {
    let (mut t, p) = world("inhabited", 6000);
    let (here, far) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 12, z: 0 });
    let w = t.world.clone();
    let count = |t: &mut TestSim| {
        (4000..4200).for_each(|tick| t.count_inhabited(tick));
        // (Asking for a block has the chunk loaded.)
        let _ = (w.get_block(0, -60, 0), w.get_block(200, -60, 0));
        (w.inhabited(here), w.inhabited(far))
    };
    count(&mut t);
    let before = count(&mut t);
    assert_eq!(count(&mut t), (before.0 + 200, 0));
    // Nobody lives where only spectators are.
    t.players.get_mut(&p).unwrap().gamemode = 3;
    assert_eq!(count(&mut t), (before.0 + 200, 0));
    // 50 hours count as much as they ever do.
    w.inhabit(here, 3_600_000);
    let env = t.mob_env();
    let region = Region::new(&w);
    let scene = t.scene_now();
    let mut out = Vec::new();
    let cx = env.cx(&region, &scene, &mut out);
    let at = |x| difficulty::at(&cx, [x, -60, 0]).effective;
    assert!(at(0) > at(200) + 2.9, "{} and {}", at(0), at(200));
}

#[test]
fn how_long_is_saved_with_the_chunk() {
    let dir = std::env::temp_dir().join(format!("flint-inhabited-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let w = crate::world::World::open(&dir, 1, 256).unwrap();
    let here = ChunkPos { x: 0, z: 0 };
    w.set_block(0, -60, 0, st("stone", &[]));
    w.inhabit(here, 1234);
    w.save_all();
    w.unload_idle(0);
    assert_eq!(w.inhabited(here), 0, "not loaded");
    w.get_block(0, -60, 0);
    assert_eq!(w.inhabited(here), 1234);
    let _ = std::fs::remove_dir_all(&dir);
}
