//! What most mobs never have is not kept with each of them (`mob::Rare`).

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::{rare_made, types};

/// One of each kind lives alone for some seconds: hardly any has something rare then. Who writes
/// a field of `Rare` for all, tick by tick, would give each mob another 600 bytes, twice.
#[test]
fn most_mobs_have_nothing_rare() {
    let mut t = sim("rare-none");
    calm(&mut t);
    for x in -12..=12 {
        for z in -12..=12 {
            t.set_block_flags([x, -61, z], st("bedrock", &[]), 2);
        }
    }
    drop(join(&mut t, [40.5, -60.0, 0.5]));
    let (mut rare, mut none) = (Vec::new(), 0);
    let kinds = (0..types::get_count()).map(types::get).filter(|k| k.has(types::MobType::LIVING) && k.name != "player");
    for (kind, how) in kinds.flat_map(|k| [(k, "{Age:0,IsBaby:0b}"), (k, "{Age:-24000,IsBaby:1b}")]) {
        let Some(id) = t.summon_nbt(kind.name, [0.5, -60.0, 0.5], &nbt(how)) else { continue };
        for _ in 0..130 {
            let g = t.world.game_time() + 1;
            t.world.set_game_time(g);
            t.tick += 1;
            t.tick_level_entities();
        }
        if let Some(m) = t.mobs.list.get(&id) {
            // (At 128 ticks it was given back if there was nothing in it.)
            if m.has_rare() && m.rare_names().is_empty() {
                rare.push(format!("{} {how} ({})", kind.name, rare_made::last(m.ty)));
            }
            none += !m.has_rare() as usize;
        }
        t.mobs.list.retain(|_, _| false);
    }
    assert!(rare.is_empty(), "written without need: {rare:#?}");
    assert!(none > 100, "only {none} kinds have nothing rare");
}

/// Villagers share the tasks of what they are not at, and nobody else notices when one starts with
/// them.
#[test]
fn villagers_share_what_they_do_not_use() {
    let mut t = sim("rare-tasks");
    calm(&mut t);
    for x in -12..=12 {
        for z in -12..=12 {
            t.set_block_flags([x, -61, z], st("bedrock", &[]), 2);
        }
    }
    drop(join(&mut t, [40.5, -60.0, 0.5]));
    let two = [-5.5, 5.5].map(|x| t.summon_nbt("villager", [x, -60.0, 0.5], &nbt("{}")).unwrap());
    let step = |t: &mut TestSim, ticks: i32| {
        for _ in 0..ticks {
            let g = t.world.game_time() + 1;
            t.world.set_game_time(g);
            t.tick += 1;
            t.tick_level_entities();
        }
    };
    step(&mut t, 40);
    let of = |t: &TestSim, id: i32| t.mobs.list[&id].ai.brain.as_ref().unwrap().shared();
    for id in two {
        let (shared, own) = of(&t, id);
        assert!(shared > own, "{shared} shared, {own} of its own");
    }
    // One is struck and panics: the other goes on as it did.
    t.hurt_mob(two[0], 1.0, DamageKind::PlayerAttack, None);
    // (It feels that once a second.)
    let panics = |t: &TestSim, id: i32| t.mobs.list[&id].ai.mind.activities().contains(&"panic".to_string());
    assert!((0..40).any(|_| {
        step(&mut t, 1);
        panics(&t, two[0])
    }));
    step(&mut t, 5);
    assert!(!panics(&t, two[1]));
    let (shared, own) = of(&t, two[1]);
    assert!(shared > own, "{shared} shared, {own} of its own");
}

/// (From 2 KiB on memory comes in steps of 1 KiB, and each mob is kept twice.)
const _: () = assert!(size_of::<mob::Mob>() < 2048);
