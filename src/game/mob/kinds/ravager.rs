//! Ravagers (vanilla `Ravager`): big raid beasts. A bite holds it still for half a second;
//! a bite a shield takes stuns it for two seconds (half the time; else the defender is
//! flung), after which it roars: everything living within four blocks (illagers spared the
//! damage) is hurt for 6 and thrown back. It speeds up while it has a target and tramples
//! leaves it walks into (when mobs may change the world), jumping over anything else.

use crate::game::mob::scene::Kinds;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomStroll};
use super::super::goals::combat::MeleeAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{TYPES, attr, base, id as ty};
use super::super::{Action, Cx, Damage, Mob, OnHit, motion, combat};
use super::pillager::raider_type;
use super::raider;
use super::{Behavior, Kind};
use crate::game::damage::DamageKind;
use crate::game::gameevent::GameEvent;
use crate::nbt::{Compound, Tag};

pub struct Ravager;

pub static RAVAGER: Ravager = Ravager;

/// `ATTACK_DURATION`, `STUN_DURATION`.
const ATTACK_TICKS: i32 = 10;
const STUN_TICKS: i32 = 40;

/// "AttackTick", "StunTick", "RoarTick".
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub attack: i32,
    pub stun: i32,
    pub roar: i32,
}

pub fn state(m: &Mob) -> State {
    match m.kind {
        Kind::Ravager(s) => s,
        _ => State::default(),
    }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Ravager(_)) {
        m.kind = Kind::Ravager(State::default());
    }
    match &mut m.kind {
        Kind::Ravager(s) => s,
        _ => unreachable!(),
    }
}

fn villager(_: &Mob, _: &Cx, e: &Ent) -> bool {
    TYPES[e.ty as usize].is_a(base::ABSTRACTVILLAGER)
}

fn grown(_: &Mob, _: &Cx, e: &Ent) -> bool {
    !e.has(Ent::BABY)
}

fn iron_golem(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

/// `strongKnockback`: away from the ravager, harder the closer it stands.
fn strong_knockback(m: &Mob, at: [f64; 3]) -> [f64; 3] {
    let (xd, zd) = (at[0] - m.pos[0], at[2] - m.pos[2]);
    let dd = (xd * xd + zd * zd).max(0.001);
    [xd / dd * 4.0, 0.2, zd / dd * 4.0]
}

/// `roar`: hurt (illagers excepted) and throw back (players excepted) every living thing
/// within four blocks of its box but other ravagers (armor stands too only when mobs may
/// change the world).
fn roar(m: &mut Mob, cx: &mut Cx) {
    if !m.alive() {
        return;
    }
    let area = m.bb().inflate(4.0, 4.0, 4.0);
    let griefing = cx.mob_griefing;
    let mut hit: Vec<Ent> = cx
        .scene
        .near(&area)
        .filter(|e| e.id != m.id && e.living() && e.bb.intersects(&area) && e.ty != ty::RAVAGER && e.alive() && (griefing || e.ty != ty::ARMOR_STAND))
        .cloned()
        .collect();
    hit.sort_by_key(|e| e.id);
    for e in hit {
        if !TYPES[e.ty as usize].is_a(base::ABSTRACTILLAGER) {
            let damage = Damage { kind: DamageKind::MobAttack, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 };
            cx.push(Action::Hurt { target: e.id, amount: 6.0, damage, knockback: None, event_only: false, on_hit: OnHit::default() });
        }
        let vel = strong_knockback(m, e.pos);
        cx.push(if e.player { Action::PushBedrock { player: e.id, vel } } else { Action::Push { target: e.id, vel } });
    }
    cx.push(Action::GameEvent { event: GameEvent::EntityAction, pos: m.pos, by: Some(m.id), state: None });
    cx.push(Action::EntityEvent { id: m.id, event: 69 });
    // The cloud of its breath, which Java clients draw from the event (BDS 1.26.71, script `stirred`).
    cx.push(Action::BedrockEvent { pos: [m.pos[0], m.pos[1] + m.height() / 2.0, m.pos[2]], id: 2022, data: 0 });
}

/// What a shield block does to the ravager that bit it (`blockedByItem`), unless it is
/// roaring: half the time it is stunned and the defender is nudged (the push vector for
/// the defender), else the defender is flung (the same).
pub fn blocked_by_shield(m: &mut Mob, defender: [f64; 3], cx: &mut Cx) -> Option<[f64; 3]> {
    if state(m).roar != 0 {
        return None;
    }
    if m.rng.double() < 0.5 {
        st(m).stun = STUN_TICKS;
        combat::mob_sound(m, cx, "entity.ravager.stunned", "stun", 1.0, 1.0);
        cx.push(Action::EntityEvent { id: m.id, event: 39 });
        // `defender.push(ravager)`: the collision nudge, away from it.
        let (xa, za) = (m.pos[0] - defender[0], m.pos[2] - defender[2]);
        let dd = xa.abs().max(za.abs());
        if dd < 0.01_f32 as f64 {
            return Some([0.0; 3]);
        }
        let dd = dd.sqrt();
        let pow = (1.0 / dd).min(1.0);
        let k = 0.05_f32 as f64;
        Some([-(xa / dd * pow * k), 0.0, -(za / dd * pow * k)])
    } else {
        Some(strong_knockback(m, defender))
    }
}

impl Behavior for Ravager {
    fn create(&self, m: &mut Mob) {
        st(m);
        m.xp_reward = 20;
        m.ai.set_malus(super::super::blocks::PathType::Leaves, 0.0);
    }
    fn goals(&self, m: &mut Mob) {
        raider::patrol_goals(m);
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(4, MeleeAttack::new(1.0, true));
        m.ai.goals.add(5, RandomStroll::avoiding_water(0.4));
        m.ai.goals.add(6, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 8.0));
        m.ai.targets.add(2, HurtByTarget::new().ignoring(raider_type).alert_others());
        m.ai.targets.add(3, NearestAttackableTarget::players(true));
        m.ai.targets.add(4, NearestAttackableTarget::of(villager, true).only(Kinds::Is(base::ABSTRACTVILLAGER)).selector(grown));
        m.ai.targets.add(4, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        raider::finalize(m, m.spawn_reason);
        finalize_base(m, cx, group);
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        45
    }
    /// `isImmobile`: still while it bites, is stunned or roars.
    fn immobile(&self, m: &Mob) -> bool {
        let s = state(m);
        m.health <= 0.0 || s.attack > 0 || s.stun > 0 || s.roar > 0
    }
    /// `hasLineOfSight`: blind while stunned or roaring.
    fn can_see(&self, m: &Mob) -> bool {
        let s = state(m);
        s.stun <= 0 && s.roar <= 0
    }
    /// `Raider.aiStep`: joining a raid nearby.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        raider::pre_ai_step(m, cx);
    }
    /// `aiStep` after the living step.
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        raider::sync_bedrock(m);
        if !m.alive() {
            return;
        }
        let base = m.attrs.base(attr::MOVEMENT_SPEED);
        if self.immobile(m) {
            m.attrs.set_base(attr::MOVEMENT_SPEED, 0.0);
        } else {
            let calm = m.told_attr(attr::MOVEMENT_SPEED, 0.3);
            let max = if m.target.is_some() { calm + 0.05 } else { calm };
            m.attrs.set_base(attr::MOVEMENT_SPEED, base + 0.1 * (max - base));
        }
        if m.h_collision && cx.mob_griefing {
            let bb = m.bb().inflate(0.2, 0.2, 0.2);
            let reg = crate::data::blocks::registry();
            let mut destroyed = false;
            for z in bb.min[2].floor() as i32..=bb.max[2].floor() as i32 {
                for y in bb.min[1].floor() as i32..=bb.max[1].floor() as i32 {
                    for x in bb.min[0].floor() as i32..=bb.max[0].floor() as i32 {
                        if reg.block_of(cx.view.block(x, y, z)).name.ends_with("leaves") {
                            cx.push(Action::DestroyBlock { pos: [x, y, z], drop: true, by: m.id });
                            destroyed = true;
                        }
                    }
                }
            }
            if !destroyed && m.on_ground {
                motion::jump_from_ground(m, cx);
            }
        }
        let s = st(m);
        if s.roar > 0 {
            s.roar -= 1;
            if s.roar == 10 {
                roar(m, cx);
            }
        }
        let s = st(m);
        if s.attack > 0 {
            s.attack -= 1;
        }
        if s.stun > 0 {
            s.stun -= 1;
            if s.stun == 0 {
                s.roar = 20;
                combat::mob_sound(m, cx, "entity.ravager.roar", "roar", 1.0, 1.0);
            }
        }
    }
    /// `doHurtTarget`: the bite holds it still for half a second.
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        st(m).attack = ATTACK_TICKS;
        cx.push(Action::EntityEvent { id: m.id, event: 4 });
        combat::mob_sound(m, cx, "entity.ravager.attack", "attack.strong", 1.0, 1.0);
        super::super::combat::do_hurt_target(m, cx, target);
    }
    fn update_no_action_time(&self, m: &mut Mob, _cx: &Cx) {
        m.no_action_time += 2;
    }
    fn remove_when_far_away(&self, m: &Mob, dist_sqr: f64) -> bool {
        raider::remove_when_far_away(m, dist_sqr)
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        raider::requires_persistence(m)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let s = state(m);
        c.insert("AttackTick", Tag::Int(s.attack));
        c.insert("StunTick", Tag::Int(s.stun));
        c.insert("RoarTick", Tag::Int(s.roar));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let get = |k: &str| c.int(k).unwrap_or(0) as i32;
        *st(m) = State { attack: get("AttackTick"), stun: get("StunTick"), roar: get("RoarTick") };
    }
}
