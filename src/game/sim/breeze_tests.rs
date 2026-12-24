//! Breezes (mob/kinds/breeze.rs) and what they turn back (sim/projectile.rs) on the flat
//! test world (players stand at y = -60 on grass).

use super::brain_tests::{calm, nbt, of_type};
use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim};
use super::shulker_tests::run;
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::{Mem, Val};
use crate::game::mob::data::pose;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;

fn quiet(name: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    t.s.difficulty = 2;
    t
}

fn at(t: &Sim, id: i32) -> &mob::Mob {
    &t.mobs.list[&id]
}

fn breeze(t: &mut Sim, pos: [f64; 3], tag: &str) -> i32 {
    t.summon_nbt("breeze", pos, &nbt(tag)).unwrap()
}

/// A survival player for a breeze to fight, who can take it.
fn victim(t: &mut Sim, pos: [f64; 3]) -> (i32, tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) {
    let (p, rx) = join(t, pos);
    survival(t, p);
    (p, rx)
}

fn heard(ev: &[Arc<Event>], name: &str) -> usize {
    ev.iter().filter(|e| matches!(&***e, Event::MobSound { java, .. } | Event::SoundFrom { java, .. } if *java == name)).count()
}

#[test]
fn breezes_shoot_leap_and_land_around_a_player() {
    let mut t = quiet("breeze-fight");
    let (p, mut rx) = victim(&mut t, [0.5, -60.0, 0.5]);
    let b = breeze(&mut t, [0.5, -60.0, 9.5], "{}");
    let (mut poses, mut charges, mut far) = (std::collections::BTreeSet::new(), 0, 0.0f64);
    let mut seen = std::collections::BTreeSet::new();
    let mut ev = Vec::new();
    for _ in 0..600 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        ev.extend(drain(&mut rx));
        let m = at(&t, b);
        poses.insert(m.pose());
        far = far.max(m.pos[1] + 60.0);
        for c in of_type(&t, ty::BREEZE_WIND_CHARGE) {
            charges += seen.insert(c) as usize;
        }
    }
    assert_eq!(at(&t, b).target, Some(p));
    for want in [pose::STANDING, pose::SHOOTING, pose::INHALING, pose::LONG_JUMPING] {
        assert!(poses.contains(&want), "never in pose {want}: {poses:?}");
    }
    assert!(charges >= 3, "only {charges} wind charges");
    assert!(far > 1.5, "it leapt {far} high");
    for want in ["entity.breeze.inhale", "entity.breeze.shoot", "entity.breeze.charge", "entity.breeze.jump", "entity.breeze.land"] {
        assert!(heard(&ev, want) > 0, "no {want}");
    }
}

/// The spot behind its target may be the one it stands on. It takes off for it, lands at once and goes on.
#[test]
fn a_leap_to_where_it_stands_leads_nowhere() {
    let mut t = quiet("breeze-on-the-spot");
    let (p, _rx) = victim(&mut t, [0.5, -60.0, 0.5]);
    let b = breeze(&mut t, [0.5, -60.0, 9.5], "{}");
    assert!((0..400).any(|_| (run(&mut t, 1), at(&t, b).pose() == pose::INHALING).1), "it never draws breath");
    let m = t.mobs.list.get_mut(&b).unwrap();
    m.pos = m.pos.map(|v| v.floor() + 0.5);
    m.pos[1] = -60.0;
    let here = m.pos.map(|v| v.floor() as i32);
    m.ai.mind.set(Mem::BreezeJumpTarget, Val::Pos(here));
    let (mut leapt, mut shot) = (false, false);
    for _ in 0..200 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        let m = at(&t, b);
        assert!(m.vel.iter().chain(&m.pos).all(|v| v.is_finite()), "at {:?}, {:?} a tick", m.pos, m.vel);
        leapt |= m.pose() == pose::LONG_JUMPING;
        shot |= leapt && m.pose() == pose::SHOOTING;
    }
    assert!(leapt && shot, "leapt {leapt}, shot {shot}");
}

#[test]
fn a_leap_draws_breath_for_ten_ticks_and_ends_in_a_shot() {
    let mut t = quiet("breeze-leap");
    let (_p, mut rx) = victim(&mut t, [0.5, -60.0, 0.5]);
    let b = breeze(&mut t, [0.5, -60.0, 9.5], "{}");
    let mut wait = |t: &mut TestSim, want: i32, max: u32| (1..=max).find(|_| (run(t, 1), at(t, b).pose() == want).1);
    // A breath now and then comes to nothing: no arc leads there any more.
    let (to, n) = (0..10)
        .find_map(|_| {
            assert!(wait(&mut t, pose::INHALING, 400).is_some());
            let to = at(&t, b).ai.mind.pos(Mem::BreezeJumpTarget).expect("a spot to leap to");
            Some((to, wait(&mut t, pose::LONG_JUMPING, 13)?))
        })
        .expect("it leaps");
    assert!((10..=12).contains(&n), "a breath of {n} ticks");
    drain(&mut rx);
    assert!(wait(&mut t, pose::STANDING, 100).is_some(), "it lands");
    let m = at(&t, b);
    assert!((m.pos[0] - to[0] as f64 - 0.5).abs() < 2.5 && (m.pos[2] - to[2] as f64 - 0.5).abs() < 2.5, "at {:?}, not {to:?}", m.pos);
    assert!(m.ai.mind.has(Mem::BreezeShoot) && m.ai.mind.has(Mem::BreezeJumpCooldown));
    assert!(heard(&drain(&mut rx), "entity.breeze.land") >= 1);
    assert!(wait(&mut t, pose::SHOOTING, 5).is_some(), "it shoots next");
    // Heard, not seen: close to its target the charge bursts at once.
    drain(&mut rx);
    let n = (1..=30).find(|_| (run(&mut t, 1), heard(&drain(&mut rx), "entity.breeze.shoot") == 1).1);
    assert!(n.is_some_and(|n| (15..=17).contains(&n)), "after a breath of 15 ticks, not {n:?}");
}

#[test]
fn breezes_fight_players_and_iron_golems_only() {
    let mut t = quiet("breeze-targets");
    let (p, _rx) = join(&mut t, [30.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let b = breeze(&mut t, [0.5, -60.0, 0.5], "{}");
    t.summon_nbt("cow", [4.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    t.summon_nbt("villager", [0.5, -60.0, 4.5], &nbt("{NoAI:1b}")).unwrap();
    run(&mut t, 60);
    assert_eq!(at(&t, b).target, None);
    let g = t.summon_nbt("iron_golem", [-5.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    // (Not at one fixed tick: strolling, it now and then takes longer to turn to the golem.)
    let first = (0..1200).find_map(|_| {
        run(&mut t, 1);
        at(&t, b).target
    });
    assert_eq!(first, Some(g), "the breeze is at {:?}", at(&t, b).pos);
}

#[test]
fn breezes_turn_back_arrows_but_not_wind_charges() {
    let mut t = quiet("breeze-deflect");
    let (p, mut rx) = join(&mut t, [0.5, -60.0, 6.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let b = breeze(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b}");
    let mut a = pj::new(ty::ARROW, [0.5, -59.0, 4.5]);
    pj::shoot(&mut a, [0.0, 0.0, -1.0], 2.0, 0.0);
    let id = a.id;
    t.add_mob(a);
    let id = of_type(&t, ty::ARROW).first().copied().unwrap_or(id);
    drain(&mut rx);
    let before = at(&t, b).health;
    let mut back = None;
    for _ in 0..6 {
        run(&mut t, 1);
        let v = at(&t, id).vel;
        if v[2] > 0.0 {
            back = Some(v[2]);
            break;
        }
    }
    let v = back.expect("the arrow turns back");
    assert!((0.9..=1.0).contains(&v), "at half its speed: {v}");
    assert_eq!(at(&t, b).health, before);
    assert_eq!(heard(&drain(&mut rx), "entity.breeze.deflect"), 1);
    // A wind charge gets through, for a point of damage.
    let mut c = pj::new(ty::WIND_CHARGE, [0.5, -59.0, 4.5]);
    pj::shoot(&mut c, [0.0, 0.0, -1.0], 1.5, 0.0);
    t.add_mob(c);
    run(&mut t, 8);
    assert!(of_type(&t, ty::WIND_CHARGE).is_empty(), "it burst");
    assert_eq!(at(&t, b).health, before - 1.0);
}

#[test]
fn breezes_do_not_hurt_each_other_or_mind_falls_much() {
    let mut t = quiet("breeze-hurt");
    let (p, mut rx) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let (a, b) = (breeze(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b}"), breeze(&mut t, [3.5, -60.0, 0.5], "{NoAI:1b}"));
    assert!(!t.hurt_mob(a, 3.0, DamageKind::MobAttack, Some(b)));
    assert!(t.hurt_mob(a, 3.0, DamageKind::PlayerAttack, Some(p)));
    assert_eq!(at(&t, a).health, 27.0);
    // It lands with a sound of its own.
    let c = breeze(&mut t, [0.5, -50.0, 5.5], "{}");
    drain(&mut rx);
    run(&mut t, 40);
    assert!(at(&t, c).on_ground);
    assert_eq!(heard(&drain(&mut rx), "entity.breeze.land"), 1);
}

#[test]
fn a_breeze_that_floats_or_rides_shoots_from_where_it_is() {
    for rides in [false, true] {
        let mut t = quiet(&format!("breeze-stuck-{rides}"));
        let (_p, _rx) = victim(&mut t, [0.5, -60.0, 0.5]);
        let b = if rides {
            let pig = t.summon_nbt("pig", [0.5, -60.0, 9.5], &nbt("{NoAI:1b,Passengers:[{id:\"breeze\"}]}")).unwrap();
            t.mobs.list[&pig].passengers[0]
        } else {
            breeze(&mut t, [0.5, -58.0, 9.5], "{active_effects:[{id:\"levitation\",duration:400}]}")
        };
        let shot = (0..200).any(|_| {
            run(&mut t, 1);
            assert!(at(&t, b).pose() != pose::LONG_JUMPING, "off the ground it can't leap");
            !of_type(&t, ty::BREEZE_WIND_CHARGE).is_empty()
        });
        assert!(shot, "riding {rides}");
    }
}

#[test]
fn breezes_keep_their_leap_in_mind_when_saved() {
    let mut t = quiet("breeze-save");
    let tag = "{Brain:{memories:{\"minecraft:breeze_jump_target\":{value:[I;5,-60,7]},\"minecraft:breeze_jump_cooldown\":{value:{},ttl:400L}}}}";
    let b = breeze(&mut t, [0.5, -60.0, 0.5], tag);
    let mind = &at(&t, b).ai.mind;
    assert_eq!(mind.get(Mem::BreezeJumpTarget), Some(&Val::Pos([5, -60, 7])));
    assert!(mind.has(Mem::BreezeJumpCooldown));
    let saved = mind.save();
    let mems = saved.get("memories").and_then(|m| m.as_compound()).unwrap();
    let target = mems.get("minecraft:breeze_jump_target").and_then(|m| m.as_compound()).unwrap();
    assert!(matches!(target.get("value"), Some(crate::nbt::Tag::IntArray(p)) if p[..] == [5, -60, 7]));
    let cooldown = mems.get("minecraft:breeze_jump_cooldown").and_then(|m| m.as_compound()).unwrap();
    assert!(matches!(cooldown.get("ttl"), Some(crate::nbt::Tag::Long(400))));
}
