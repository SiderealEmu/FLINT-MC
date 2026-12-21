//! Frostbites (mob/kinds/frostbite.rs) on the flat test world (players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::effect;
use crate::game::mob::kinds::zombie::{Extra, extra};
use crate::game::mob::slot;
use crate::game::mob::types_gen::id as ty;

fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    s.rules.set("spawn_mobs", 0);
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty && !m.dead && !m.removed).map(|m| m.id).collect()
}

fn ranged(t: &mut Sim, id: i32) -> bool {
    matches!(extra(t.mobs.list.get_mut(&id).unwrap()), Extra::Frostbite(s) if s.ranged)
}

const ARMED: &str = "{equipment:{mainhand:{id:\"minecraft:ice_ball\",count:1}},PersistenceRequired:1b,OnGround:1b,Motion:[0.0d,-0.08d,0.0d]}";

/// Armed and rooted to the spot, so that it neither comes close nor loses sight of a player.
fn rooted() -> crate::nbt::Compound {
    nbt(&format!("{{attributes:[{{id:\"minecraft:movement_speed\",base:0.0d}}],{}", &ARMED[1..]))
}

#[test]
fn a_frostbite_throws_ice_balls_until_it_is_close_then_hits_and_freezes() {
    let mut t = sim("frostbite-throw");
    night(&mut t);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 0;
    let f = t.summon_nbt("frostbite", [-3.5, -60.0, 0.5], &nbt(ARMED)).unwrap();
    // The ticks a new ball appeared at.
    let mut thrown: Vec<u32> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut frozen = false;
    let (mut threw_near, mut last) = (false, 14.0f64);
    for i in 0..1500 {
        run(&mut t, 1);
        for b in of_type(&t, ty::ICE_BALL) {
            if seen.insert(b) {
                thrown.push(i);
                threw_near |= last < 2.8;
            }
        }
        let at = t.mobs.list[&f].pos;
        last = (at[0] - 10.5).hypot(at[2] - 0.5);
        if ranged(&mut t, f) {
            assert!(t.mobs.list[&f].target == Some(p), "throws at the player");
        }
        let pl = t.players.get_mut(&p).unwrap();
        frozen = pl.effect(effect::FREEZING).is_some();
        if frozen {
            break;
        }
        (pl.health, pl.invulnerable) = (20.0, 0);
    }
    assert!(!thrown.is_empty(), "threw ice balls on the way");
    assert!(thrown.windows(2).all(|w| w[1] - w[0] >= 15), "no faster than on hard: {thrown:?}");
    assert!(!threw_near, "none from under 3 blocks away");
    assert!(frozen, "closed in and hit by hand, which freezes");
    assert_eq!(t.mobs.list[&f].equipment[slot::MAINHAND].info().name, "ice_ball", "keeps its own ball");
    assert!(!ranged(&mut t, f), "fighting by hand");
}

#[test]
fn a_frostbite_that_cannot_get_there_keeps_throwing() {
    let mut t = sim("frostbite-ditch");
    night(&mut t);
    // The player stands on a pillar 2 high, 4 blocks away: too near to start throwing, but
    // the way there does not lead all the way.
    let stone = st("stone", &[]);
    for y in -60..=-59 {
        t.set_block(4, y, 0, stone, false);
    }
    let (p, _rp) = join(&mut t, [4.5, -58.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 0;
    let f = t.summon_nbt("frostbite", [0.5, -60.0, 0.5], &rooted()).unwrap();
    let mut thrown = std::collections::BTreeSet::new();
    for _ in 0..1000 {
        run(&mut t, 1);
        thrown.extend(of_type(&t, ty::ICE_BALL));
        t.players.get_mut(&p).unwrap().health = 20.0;
        if thrown.len() > 2 {
            break;
        }
    }
    assert!(thrown.len() > 2, "threw {}", thrown.len());
    assert!(ranged(&mut t, f));
}

#[test]
fn frostbites_wade_through_powder_snow_and_drown_into_zombies() {
    let mut t = sim("frostbite-snow");
    night(&mut t);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    let snow = st("powder_snow", &[]);
    for x in 0..=4 {
        for z in 0..=4 {
            t.set_block(x, -60, z, snow, false);
            t.set_block(x, -59, z, snow, false);
        }
    }
    // Pushed the same way, a zombie sticks in the snow and a frostbite does not.
    let still = "{NoAI:1b,PersistenceRequired:1b}";
    let f = t.summon_nbt("frostbite", [2.5, -60.0, 1.5], &nbt(still)).unwrap();
    let z = t.summon_nbt("zombie", [2.5, -60.0, 3.5], &nbt(still)).unwrap();
    run(&mut t, 200);
    assert_eq!(t.mobs.list[&f].stuck, [0.0; 3], "not slowed");
    assert_ne!(t.mobs.list[&z].stuck, [0.0; 3], "a zombie is");
    assert_eq!(of_type(&t, ty::FROSTBITE), [f], "and it stays what it is");
    let saved = t.mob_nbt(f).unwrap();
    assert!(saved.get("InWaterTime").is_some() && saved.get("FreezingTime").is_none(), "it can drown but never freezes");
    t.mobs.list.remove(&z);
    t.mobs.list.remove(&f);
    // Under water it turns into a zombie: 30 seconds, then 15 of shaking.
    let water = st("water", &[("level", "0")]);
    for y in -60..=-57 {
        for x in 0..=4 {
            for z in 0..=4 {
                let edge = x == 0 || x == 4 || z == 0 || z == 4;
                t.set_block(x, y, z, if edge { st("stone", &[]) } else { water }, false);
            }
        }
    }
    let f = t.summon_nbt("frostbite", [2.5, -60.0, 2.5], &nbt("{InWaterTime:590,PersistenceRequired:1b}")).unwrap();
    run(&mut t, 200);
    assert!(t.mobs.list.contains_key(&f), "still turning");
    run(&mut t, 200);
    assert!(!t.mobs.list.contains_key(&f));
    assert_eq!(of_type(&t, ty::ZOMBIE).len(), 1, "a zombie now");
}

#[test]
fn one_frostbite_in_four_spawns_with_an_ice_ball() {
    let mut t = sim("frostbite-gear");
    night(&mut t);
    let (_p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let mut balls = 0;
    for _ in 0..400 {
        let f = t.summon("frostbite", [0.5, -60.0, 0.5]).unwrap();
        let m = &t.mobs.list[&f];
        assert!(m.equipment[slot::CHEST].is_empty() && m.equipment[slot::FEET].is_empty(), "no armour");
        match m.equipment[slot::MAINHAND].info().name {
            "ice_ball" => balls += 1,
            other => assert_eq!(other, "air"),
        }
        assert_eq!(m.max_health(), 24.0f32.max(m.max_health()), "24 health or a leader's");
        t.mobs.list.retain(|_, m| m.ty != ty::FROSTBITE && m.ty != ty::CHICKEN);
    }
    // 100 expected; six standard deviations are 52.
    assert!((48..=152).contains(&balls), "{balls} of 400");
}

/// `getRangedAttackIntervalMin` and `Max` go by the difficulty.
#[test]
fn easy_frostbites_throw_every_three_seconds() {
    let mut t = sim("frostbite-easy");
    night(&mut t);
    t.s.difficulty = 1;
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 0;
    t.summon_nbt("frostbite", [0.5, -60.0, 0.5], &rooted()).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut at = Vec::new();
    for i in 0..1500 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        for b in of_type(&t, ty::ICE_BALL) {
            if seen.insert(b) {
                at.push(i);
            }
        }
        if at.len() > 3 {
            break;
        }
    }
    assert!(at.len() > 3, "{at:?}");
    assert!(at.windows(2).all(|w| w[1] - w[0] >= 60), "{at:?}");
}
