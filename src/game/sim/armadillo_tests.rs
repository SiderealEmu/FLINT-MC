//! Armadillos (mob/kinds/armadillo.rs) on the flat test world.

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::water_mob_tests::{calm, held, hold, nbt, run, sounds};
use super::*;
use crate::game::mob::brain::Mem;
use crate::game::mob::kinds::armadillo::state;
use crate::game::mob::types_gen::meta;

const PLAIN: &str = "{OnGround:1b,PersistenceRequired:1b,scute_time:100000}";

fn summon(t: &mut Sim, at: [f64; 3], tag: &str) -> i32 {
    t.summon_nbt("armadillo", at, &nbt(tag)).unwrap()
}

fn now(t: &Sim, id: i32) -> i32 {
    t.mobs.list[&id].data.int(meta::ARMADILLO_ARMADILLO_STATE)
}

fn scutes(t: &Sim) -> u32 {
    let count = |e: &Entity| if let Body::Item { stack, .. } = &e.body { (stack.info().name == "armadillo_scute") as u32 * stack.count as u32 } else { 0 };
    t.entities.values().map(count).sum()
}

/// Ticks until it is in this state.
fn until(t: &mut Sim, id: i32, want: i32, most: u32) -> u32 {
    (1..=most)
        .find(|_| {
            run(t, 1);
            now(t, id) == want
        })
        .unwrap_or_else(|| panic!("never {}, but {}", state::NAMES[want as usize], state::NAMES[now(t, id) as usize]))
}

fn hurt(t: &mut Sim, id: i32, d: mob::Damage, amount: f32) -> f32 {
    let before = t.mobs.list[&id].health;
    t.with_mob(id, |m, cx| {
        m.invulnerable_time = 0;
        mob::combat::hurt(m, cx, d, amount)
    });
    before - t.mobs.list[&id].health
}

#[test]
fn an_armadillo_rolls_up_from_the_undead() {
    let mut t = sim("armadillo-roll");
    calm(&mut t);
    let (_p, mut rp) = join(&mut t, [0.5, -50.0, 8.5]);
    let a = summon(&mut t, [0.5, -60.0, 0.5], PLAIN);
    run(&mut t, 20);
    assert_eq!(now(&t, a), state::IDLE);
    let at = t.mobs.list[&a].pos;
    let z = t.summon_nbt("husk", [at[0] + 4.0, -60.0, at[2]], &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
    until(&mut t, a, state::ROLLING, 40);
    let rolling = until(&mut t, a, state::SCARED, 20);
    assert!((10..=12).contains(&rolling), "{rolling}");
    let heard = sounds(&mut rp);
    assert!(heard.contains(&"entity.armadillo.roll") && heard.contains(&"entity.armadillo.land"), "{heard:?}");
    // It stays that way, looking out now and then.
    let still = t.mobs.list[&a].pos;
    let mut peeks = 0;
    for _ in 0..1000 {
        let before = t.mobs.list[&a].data.snapshot().charge;
        run(&mut t, 1);
        assert_eq!(now(&t, a), state::SCARED);
        peeks += (before == 0 && t.mobs.list[&a].data.snapshot().charge != 0) as i32;
    }
    assert!((2..=7).contains(&peeks), "every 150 to 450 ticks: {peeks}");
    assert_eq!(t.mobs.list[&a].pos, still);
    // The shell takes most of it.
    assert_eq!(hurt(&mut t, a, mob::Damage::by(DamageKind::MobAttack, z), 5.0), 2.0);
    assert!(sounds(&mut rp).contains(&"entity.armadillo.hurt_reduced"));
    // The danger gone, it comes out within its 80 ticks.
    t.mobs.list.get_mut(&z).unwrap().pos = [100.5, -60.0, 0.5];
    let gone = until(&mut t, a, state::UNROLLING, 60);
    let out = until(&mut t, a, state::IDLE, 40);
    assert!((45..=56).contains(&gone) && (28..=31).contains(&out), "{gone} {out}");
    let heard = sounds(&mut rp);
    assert!(heard.contains(&"entity.armadillo.unroll_start") && heard.contains(&"entity.armadillo.unroll_finish"), "{heard:?}");
}

#[test]
fn a_hit_rolls_an_armadillo_up_and_fire_makes_it_run() {
    let mut t = sim("armadillo-hit");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 5.5]);
    let a = summon(&mut t, [0.5, -60.0, 0.5], PLAIN);
    run(&mut t, 20);
    // Walking up to it is fine, sprinting is not.
    assert_eq!(now(&t, a), state::IDLE);
    assert_eq!(hurt(&mut t, a, mob::Damage::by(DamageKind::PlayerAttack, p), 3.0), 3.0);
    assert_eq!(now(&t, a), state::ROLLING, "at once");
    assert!(sounds(&mut rp).contains(&"entity.armadillo.hurt_reduced"), "it is in its shell when it is heard");
    assert!(t.mobs.list[&a].ai.mind.has(Mem::DangerDetectedRecently));
    until(&mut t, a, state::SCARED, 20);
    hurt(&mut t, a, mob::Damage::of(DamageKind::InFire), 3.0);
    assert_eq!(now(&t, a), state::IDLE, "out of the shell");
    // (It may roll up again until its brain notices what hurt it, within a second.)
    let panics = |t: &Sim| t.mobs.list[&a].ai.mind.has(Mem::IsPanicking);
    assert!((0..25).any(|_| {
        run(&mut t, 1);
        panics(&t)
    }));
    let from = t.mobs.list[&a].pos;
    let mut far = 0.0f64;
    for _ in 0..60 {
        run(&mut t, 1);
        assert!(panics(&t) && now(&t, a) == state::IDLE, "no time to hide");
        let m = &t.mobs.list[&a];
        far = far.max((m.pos[0] - from[0]).hypot(m.pos[2] - from[2]));
    }
    assert!(far > 1.0, "it ran: {far}");
}

#[test]
fn sprinting_players_scare_armadillos() {
    let mut t = sim("armadillo-sprint");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 5.5]);
    let a = summon(&mut t, [0.5, -60.0, 0.5], PLAIN);
    run(&mut t, 40);
    assert_eq!(now(&t, a), state::IDLE);
    t.players.get_mut(&p).unwrap().sprinting = true;
    until(&mut t, a, state::ROLLING, 40);
    // Rolled up it takes no spider eye.
    hold(&mut t, p, stack("spider_eye", 2));
    t.interact_mob(p, a, 0);
    assert_eq!((held(&t, p).count, t.mobs.list[&a].in_love), (2, 0));
    // Saved in its shell, it is loaded in it.
    let c = mob::save::save(&t.mobs.list[&a]);
    assert!(matches!(c.get("state"), Some(crate::nbt::Tag::String(s)) if s == "rolling" || s == "scared"), "{c:?}");
    t.mobs.list.remove(&a);
    let b = t.summon_nbt("armadillo", [0.5, -60.0, 0.5], &c).unwrap();
    assert_ne!(now(&t, b), state::IDLE);
}

#[test]
fn armadillos_shed_scutes_and_give_them_to_brushes() {
    let mut t = sim("armadillo-scute");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 3.5]);
    t.players.get_mut(&p).unwrap().gamemode = 0;
    let a = summon(&mut t, [0.5, -60.0, 0.5], "{OnGround:1b,PersistenceRequired:1b,NoAI:1b}");
    hold(&mut t, p, stack("brush", 1));
    t.interact_mob(p, a, 0);
    assert_eq!((scutes(&t), held(&t, p).damage()), (1, 16));
    assert!(sounds(&mut rp).contains(&"entity.armadillo.brush"));
    let brush = stack("brush", 1);
    assert!(t.dispenser_brushes([0, -60, 0], &brush) && !t.dispenser_brushes([5, -60, 0], &brush));
    assert_eq!(scutes(&t), 2);
    let baby = summon(&mut t, [10.5, -60.0, 0.5], "{Age:-20000,OnGround:1b,NoAI:1b}");
    assert!(!t.dispenser_brushes([10, -60, 0], &brush), "babies give nothing");
    let (w, h) = (t.mobs.list[&baby].width(), t.mobs.list[&baby].height());
    assert!((w - 0.42).abs() < 1.0e-3 && (h - 0.39).abs() < 1.0e-3, "{w} {h}");
    // Every five to ten minutes one drops by itself.
    let c = summon(&mut t, [-6.5, -60.0, 0.5], "{OnGround:1b,PersistenceRequired:1b,scute_time:5}");
    run(&mut t, 6);
    assert_eq!(scutes(&t), 3);
    assert!(sounds(&mut rp).contains(&"entity.armadillo.scute_drop"));
    let next = mob::save::save(&t.mobs.list[&c]);
    assert!(matches!(next.get("scute_time"), Some(crate::nbt::Tag::Int(5990..=12000))), "{next:?}");
}
