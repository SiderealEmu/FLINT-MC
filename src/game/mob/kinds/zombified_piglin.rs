//! Zombified piglins (vanilla `ZombifiedPiglin`): the neutral zombies of the Nether. Hurting
//! one makes it and the zombified piglins around it angry at you for 20 to 39 seconds; angry
//! ones walk faster, grunt soon after they pick a target and call the others near it every 4 to
//! 6 seconds while they can see it. They spawn with golden swords (rarely spears), never call
//! reinforcements, and neither drown nor freeze into anything (see `zombie.rs`).

use super::super::goals::basic::RandomStroll;
use super::super::goals::combat::MeleeAttack;
use super::super::goals::spear::SpearUse;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, ResetUniversalAnger};
use super::super::scene::Ent;
use super::super::types_gen::{attr, id as ty};
use super::super::{Action, Cx, Mob, combat, goals};
use super::tame;
use super::zombie::{Extra, extra};
use crate::game::physics::Aabb;

const ATTACKING: &str = "minecraft:attacking";

/// What a zombified piglin keeps besides the zombie state.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `playFirstAngerSoundIn`.
    first_anger_sound: i32,
    /// `ticksUntilNextAlert`.
    next_alert: i32,
    /// The target last seen, to run `setTarget`'s side effects when a first one is picked.
    last_target: Option<i32>,
    /// `isAngry` as of the last AI step (for the ambient sound).
    angry: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(extra(m), Extra::Piglin(_)) {
        *extra(m) = Extra::Piglin(State::default());
    }
    match extra(m) {
        Extra::Piglin(s) => s,
        _ => unreachable!(),
    }
}

/// Angry (its ambient sound is the angry grunt).
pub fn angry(m: &Mob) -> bool {
    matches!(&m.kind, super::Kind::Zombie { x: Extra::Piglin(s), .. } if s.angry)
}

fn angry_at(m: &Mob, cx: &Cx, e: &Ent) -> bool {
    tame::is_angry_at(m, cx, e)
}

/// `addBehaviourGoals`.
pub fn goals(m: &mut Mob) {
    m.ai.goals.add(1, SpearUse::new(1.0, 1.0));
    m.ai.goals.add(2, MeleeAttack::new(1.0, false).zombie_arms());
    m.ai.goals.add(7, RandomStroll::avoiding_water(1.0));
    m.ai.targets.add(1, HurtByTarget::new().alert_others());
    m.ai.targets.add(2, NearestAttackableTarget::players(true).selector(angry_at));
    m.ai.targets.add(3, ResetUniversalAnger::new(true));
}

/// `customServerAiStep`: the speed bonus while angry, the first grunt, persistent anger and
/// calling the others.
pub fn custom_ai(m: &mut Mob, cx: &mut Cx) {
    // setTarget: picking a first target starts the grunt and alert countdowns
    // (FIRST_ANGER_SOUND_DELAY 0-1 s, ALERT_INTERVAL 4-6 s).
    let target = m.target;
    let fresh = st(m).last_target.is_none() && target.is_some();
    st(m).last_target = target;
    if fresh {
        let sound = m.rng.range(0, 20);
        let alert = m.rng.range(80, 120);
        let s = st(m);
        s.first_anger_sound = sound;
        s.next_alert = alert;
    }
    if tame::is_angry(m, cx) {
        if !m.is_baby() && m.attrs.modifier(attr::MOVEMENT_SPEED, ATTACKING).is_none() {
            m.attrs.set_transient(attr::MOVEMENT_SPEED, ATTACKING, 0.05, 0);
        }
        let s = st(m);
        if s.first_anger_sound > 0 {
            s.first_anger_sound -= 1;
            if s.first_anger_sound == 0 {
                play_anger_sound(m, cx);
            }
        }
    } else if m.attrs.modifier(attr::MOVEMENT_SPEED, ATTACKING).is_some() {
        m.attrs.remove_modifier(attr::MOVEMENT_SPEED, ATTACKING);
    }
    tame::update_anger(m, cx, true);
    if m.target.is_some() {
        maybe_alert_others(m, cx);
    }
    let angry = tame::is_angry(m, cx);
    st(m).angry = angry;
}

/// `playAngerSound`: twice as loud and much higher than its other sounds.
fn play_anger_sound(m: &mut Mob, cx: &mut Cx) {
    let (v, p) = (m.b.sound_volume(m) * 2.0, combat::voice_pitch(m) * 1.8);
    combat::mob_sound(m, cx, "entity.zombified_piglin.angry", "mad", v, p);
}

/// `maybeAlertOthers`: every 4 to 6 seconds, if it can see its target, set it as the target of
/// the zombified piglins without one within the follow range (10 blocks up and down).
fn maybe_alert_others(m: &mut Mob, cx: &mut Cx) {
    if st(m).next_alert > 0 {
        st(m).next_alert -= 1;
        return;
    }
    if let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() {
        if goals::line_of_sight(m, cx, &t) {
            let within = m.attr(attr::FOLLOW_RANGE);
            let p = m.pos;
            let area = Aabb { min: p, max: [p[0] + 1.0, p[1] + 1.0, p[2] + 1.0] }.inflate(within, 10.0, within);
            let allied = |o: &Ent| matches!((&o.team, &t.team), (Some(a), Some(b)) if a == b);
            let others: Vec<i32> = cx
                .scene
                .near(&area)
                .filter(|o| o.ty == ty::ZOMBIFIED_PIGLIN && o.id != m.id && o.bb.intersects(&area) && !o.has(Ent::SPECTATOR))
                .filter(|o| o.target.is_none() && !allied(o))
                .map(|o| o.id)
                .collect();
            for id in others {
                cx.push(Action::SetTarget { id, target: Some(t.id) });
            }
        }
    }
    let next = m.rng.range(80, 120);
    st(m).next_alert = next;
}
