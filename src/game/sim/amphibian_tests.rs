//! Axolotls, frogs and tadpoles (mob/kinds/axolotl.rs, frog.rs) on the flat test world
//! (players stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::water_mob_tests::{calm, held, hold, nbt, of_type, run, sounds, tank};
use super::*;
use crate::game::effect::{self, Effect};
use crate::game::mob::brain::Mem;
use crate::game::mob::kinds::axolotl;
use crate::game::mob::types_gen::{id as ty, meta};

/// Run until `done`, `max` ticks at most.
fn until(s: &mut Sim, max: u32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
    for _ in 0..max {
        run(s, 1);
        if done(s) {
            return true;
        }
    }
    false
}

fn gone(t: &Sim, id: i32) -> bool {
    t.mobs.list.get(&id).is_none_or(|m| m.dead || m.removed)
}

fn place(t: &mut Sim, p: i32, at: [f64; 3]) {
    let pl = t.players.get_mut(&p).unwrap();
    (pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z) = (at[0], at[1], at[2]);
}

#[test]
fn an_axolotl_hunts_once_every_two_minutes_but_always_fights_drowned() {
    let mut t = sim("axolotl-hunt");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 3);
    let a = t.summon_nbt("axolotl", [2.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let cod = t.summon_nbt("cod", [6.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert!(until(&mut t, 3000, |t| gone(t, cod)), "it caught the cod");
    run(&mut t, 5);
    assert!(t.mobs.list[&a].ai.mind.has(Mem::HasHuntingCooldown));
    let cod = t.summon_nbt("cod", [6.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 600);
    assert!(!gone(&t, cod), "it has had enough for now");
    let d = t.summon_nbt("drowned", [6.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b,Health:4.0f}")).unwrap();
    assert!(until(&mut t, 2000, |t| gone(t, d)), "drowned are always fought");
}

#[test]
fn a_hurt_axolotl_plays_dead_in_water() {
    let mut t = sim("axolotl-dead");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 2);
    let a = t.summon_nbt("axolotl", [5.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let dry = t.summon_nbt("axolotl", [5.5, -60.0, 9.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 5);
    let mut dead = false;
    for _ in 0..200 {
        for id in [a, dry] {
            let m = t.mobs.list.get_mut(&id).unwrap();
            m.health = 6.0;
            m.invulnerable = Default::default();
            t.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p));
        }
        run(&mut t, 1);
        assert!(!axolotl::playing_dead(&t.mobs.list[&dry]), "never on land");
        dead = axolotl::playing_dead(&t.mobs.list[&a]);
        if dead {
            break;
        }
    }
    assert!(dead);
    // (It learns who did it when it next looks, once a second.)
    assert!(until(&mut t, 21, |t| t.mobs.list[&a].effects.iter().any(|e| e.id == effect::REGENERATION)));
    run(&mut t, 150);
    let m = &t.mobs.list[&a];
    assert!(axolotl::playing_dead(m));
    assert!(m.health > 6.0, "it gets better: {}", m.health);
    // (It glides on with what push it had, as in vanilla, but steers nowhere.)
    assert!(!m.ai.mind.has(Mem::WalkTarget));
    assert!(m.zza < 0.05, "{}", m.zza);
    run(&mut t, 60);
    assert!(!axolotl::playing_dead(&t.mobs.list[&a]), "ten seconds");
}

#[test]
fn an_axolotl_dries_out_on_land() {
    let mut t = sim("axolotl-dry");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let a = t.summon_nbt("axolotl", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,Air:3s}")).unwrap();
    let fresh = t.summon_nbt("axolotl", [2.5, -60.0, 4.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&fresh].air, 6000);
    run(&mut t, 22);
    assert_eq!(t.mobs.list[&a].health, 14.0);
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&a].health, 12.0);
    assert_eq!(t.mobs.list[&fresh].air, 6000 - 24);
    t.set_weather(0, 6000, true, false);
    for _ in 0..40 {
        t.tick_time();
    }
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&fresh].air, 6000, "rain keeps it wet");
}

#[test]
fn axolotls_go_in_buckets_and_breed_for_buckets_of_fish() {
    let mut t = sim("axolotl-bucket");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    let a = t.summon_nbt("axolotl", [3.5, -60.0, 0.5], &nbt("{Variant:4,Age:-500,Health:3.0f}")).unwrap();
    hold(&mut t, p, stack("water_bucket", 1));
    sounds(&mut rp);
    t.interact_mob(p, a, 0);
    assert!(gone(&t, a), "caught");
    t.mobs.list.retain(|_, m| !m.removed);
    assert!(sounds(&mut rp).contains(&"item.bucket.fill_axolotl"));
    let bucket = held(&t, p);
    assert_eq!(bucket.info().name, "axolotl_bucket");
    assert_eq!(bucket.component("axolotl/variant").and_then(|t| t.as_str()), Some("blue"));
    t.use_bucket(p, 0, Some(([5, -61, 0], 1)));
    let l = of_type(&t, ty::AXOLOTL);
    let m = &t.mobs.list[&l[0]];
    assert_eq!((l.len(), m.data.int(meta::AXOLOTL_VARIANT), m.baby_age, m.health), (1, 4, -500, 3.0));
    assert!(m.data.bool(meta::AXOLOTL_FROM_BUCKET));
    assert!((m.width() - 0.375).abs() < 1e-6, "a baby's own size: {}", m.width());

    // Two cyan ones, a bucket of fish each: the water stays, and so does the colour.
    let pair: Vec<i32> = (0..2).map(|i| t.summon_nbt("axolotl", [3.5, -60.0, 4.5 + i as f64], &nbt("{Variant:3,PersistenceRequired:1b}")).unwrap()).collect();
    place(&mut t, p, [2.5, -60.0, 4.5]);
    for &id in &pair {
        hold(&mut t, p, stack("tropical_fish_bucket", 1));
        t.interact_mob(p, id, 0);
        assert_eq!(held(&t, p).info().name, "water_bucket");
        assert!(t.mobs.list[&id].in_love > 0);
    }
    assert!(until(&mut t, 590, |t| of_type(t, ty::AXOLOTL).len() == 4), "a baby");
    let baby = *of_type(&t, ty::AXOLOTL).last().unwrap();
    let m = &t.mobs.list[&baby];
    assert!(m.is_baby() && m.persistent);
    assert!(matches!(m.data.int(meta::AXOLOTL_VARIANT), 3 | 4));
}

#[test]
fn axolotls_help_whoever_kills_what_they_fight() {
    let mut t = sim("axolotl-help");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [9.5, -59.0, 0.5]);
    tank(&mut t, 3);
    let a = t.summon_nbt("axolotl", [2.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let d = t.summon_nbt("drowned", [6.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    assert!(until(&mut t, 1000, |t| t.mobs.list[&a].ai.mind.entity(Mem::AttackTarget) == Some(d)), "it goes for the drowned");
    t.add_effect(p, Effect::new(effect::MINING_FATIGUE, 6000, 2));
    t.hurt_mob(d, 100.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 3);
    let has = |id| t.players[&p].effects.iter().find(|e| e.id == id).map(|e| e.duration);
    assert!(has(effect::REGENERATION).is_some_and(|d| (90..=100).contains(&d)), "{:?}", has(effect::REGENERATION));
    assert_eq!(has(effect::MINING_FATIGUE), None);
}

#[test]
fn an_axolotl_follows_a_bucket_of_fish() {
    let mut t = sim("axolotl-tempt");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    tank(&mut t, 2);
    hold(&mut t, p, stack("tropical_fish_bucket", 1));
    let a = t.summon_nbt("axolotl", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert!(until(&mut t, 600, |t| t.mobs.list[&a].dist_sqr([10.5, -60.0, 0.5]) < 7.0), "{:?}", t.mobs.list[&a].pos);
}
