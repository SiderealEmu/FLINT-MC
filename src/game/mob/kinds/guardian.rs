//! Guardians and elder guardians (vanilla `Guardian`, `ElderGuardian`).
//!
//! A guardian patrols the water with its spines out while it rests: whoever strikes it then
//! is pricked. It locks its beam on players, squid and axolotls more than three blocks away,
//! and after four seconds (an elder: three) of unbroken sight the beam hurts. An elder stays
//! within sixteen blocks of where it first woke and once a minute puts Mining Fatigue on
//! every player within fifty.

use super::super::blocks::PathType;
use super::super::combat;
use super::super::goal::{Goal, flag};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::target::NearestAttackableTarget;
use super::super::goals::water::MoveTowardsRestriction;
use super::super::goals::{line_of_sight, nav_of};
use super::super::nav::{MoveKind, NavKind, Op};
use super::super::scene::Ent;
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, DEG, Damage, Difficulty, Mob, OnHit, fluid, motion, rotlerp, types};
use super::{Behavior, Kind, water};
use crate::game::DamageKind;
use crate::goal_any;

/// What a guardian keeps between ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `randomStrollGoal.trigger()`: swim off at the next chance (it was hit, or its beam
    /// is done).
    restless: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Guardian(_)) {
        m.kind = Kind::Guardian(State::default());
    }
    match &mut m.kind {
        Kind::Guardian(s) => s,
        _ => unreachable!(),
    }
}

fn is_elder(m: &Mob) -> bool {
    m.ty == ty::ELDER_GUARDIAN
}

/// `isMoving`: swimming, its spines drawn in.
pub fn is_moving(m: &Mob) -> bool {
    m.data.bool(meta::GUARDIAN_ID_MOVING)
}

/// The entity its beam is on (0: none).
pub fn beam_target(m: &Mob) -> i32 {
    m.data.int(meta::GUARDIAN_ID_ATTACK_TARGET)
}

/// The stroll of a guardian, which a hit or the end of an attack starts at once.
struct Stroll(RandomStroll);

impl Goal for Stroll {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.force |= std::mem::take(&mut st(m).restless);
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `GuardianAttackGoal`: the beam.
struct Beam {
    /// `attackTime`: from 10 ticks before the beam to when it hurts.
    time: i32,
}

fn target(m: &Mob, cx: &Cx) -> Option<Ent> {
    m.target.and_then(|t| cx.scene.get(t)).cloned()
}

impl Goal for Beam {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        target(m, cx).is_some_and(|t| t.alive())
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        target(m, cx).is_some_and(|t| t.alive() && (is_elder(m) || m.dist_sqr(t.pos) > 9.0))
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.time = -10;
        nav_of(m).stop();
        if let Some(t) = target(m, cx) {
            m.ai.look.set_with(t.eye(), 90.0, 90.0);
        }
        m.mark_moved();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.data.set_int(meta::GUARDIAN_ID_ATTACK_TARGET, 0);
        m.target = None;
        st(m).restless = true;
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target(m, cx) else { return };
        nav_of(m).stop();
        m.ai.look.set_with(t.eye(), 90.0, 90.0);
        if !line_of_sight(m, cx, &t) {
            m.target = None;
            return;
        }
        self.time += 1;
        let elder = is_elder(m);
        if self.time == 0 {
            m.data.set_int(meta::GUARDIAN_ID_ATTACK_TARGET, t.id);
            if !m.silent {
                cx.push(Action::EntityEvent { id: m.id, event: 21 });
                // Java clients start the beam's hum from the event.
                combat::mob_sound(m, cx, "", "mob.warning", 1.0, 1.0);
            }
        } else if self.time >= if elder { 60 } else { 80 } {
            let hard = if cx.difficulty == Difficulty::Hard { 2.0 } else { 0.0 };
            cx.push(Action::Hurt {
                target: t.id,
                amount: 1.0 + hard + if elder { 2.0 } else { 0.0 },
                damage: Damage { kind: DamageKind::IndirectMagic, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
                knockback: None,
                event_only: false,
                on_hit: OnHit::default(),
            });
            let b = m.b;
            b.do_hurt_target(m, cx, t.id);
            m.target = None;
        }
    }
    goal_any!();
}

/// `GuardianAttackSelector`.
fn prey(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    (e.player || types::get(e.ty).is_a(base::SQUID) || e.ty == ty::AXOLOTL) && m.dist_sqr(e.pos) > 9.0
}

/// `#avoids_guardian_thorns`, and thorns themselves.
fn avoids_spines(k: DamageKind) -> bool {
    use DamageKind::*;
    matches!(k, Magic | Thorns | Explosion | PlayerExplosion | Fireworks | BadRespawnPoint)
}

/// `Guardian` and `ElderGuardian`.
pub struct Guardian;

pub static GUARDIAN: Guardian = Guardian;
pub static ELDER_GUARDIAN: Guardian = Guardian;

impl Behavior for Guardian {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 10;
        m.ai.set_malus(PathType::Water, 0.0);
        m.ai.mover.kind = MoveKind::Custom;
        m.persistent |= is_elder(m);
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(4, Beam { time: 0 });
        m.ai.goals.add(5, MoveTowardsRestriction::new(1.0).flags(flag::MOVE | flag::LOOK));
        let every = if is_elder(m) { 400 } else { 80 };
        m.ai.goals.add(7, Stroll(RandomStroll::new(1.0).interval(every)));
        m.ai.goals.add(8, LookAtPlayer::players(8.0));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Base(base::GUARDIAN), 12.0).probability(0.01));
        m.ai.goals.add(9, RandomLookAround::new());
        m.ai.targets.add(1, NearestAttackableTarget::living(|_, _, e| e.living(), true).interval(10).selector(prey));
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Water
    }
    fn max_head_x_rot(&self, _m: &Mob) -> i32 {
        180
    }
    fn walk_target_value(&self, _m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        let light = cx.light_cost(p);
        if fluid::of(cx.view.block(p[0], p[1], p[2])).is_water() { 10.0 + light } else { -light }
    }
    /// `GuardianMoveControl.tick`: it wobbles along, looking ahead.
    fn move_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if m.ai.mover.op != Op::MoveTo || m.ai.nav.done() {
            m.set_speed(0.0);
            m.data.set_bool(meta::GUARDIAN_ID_MOVING, false);
            return;
        }
        let w = m.ai.mover.wanted;
        let d = [w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]];
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let n = d.map(|a| a / length);
        let yaw = (d[2].atan2(d[0]) * 180.0_f32 as f64 / std::f32::consts::PI as f64) as f32 - 90.0;
        m.yaw = rotlerp(m.yaw, yaw, 90.0);
        m.body_yaw = m.yaw;
        let wanted = (m.ai.mover.speed * m.attr(attr::MOVEMENT_SPEED)) as f32;
        let speed = m.speed + 0.125 * (wanted - m.speed);
        m.set_speed(speed);
        let t = (m.age as i32).wrapping_add(m.id) as f64;
        let push = (t * 0.5).sin() * 0.05;
        let (sin, cos) = ((m.yaw * DEG) as f64).sin_cos();
        let lift = (t * 0.75).sin() * 0.05;
        m.vel[0] += push * cos;
        m.vel[1] += lift * (sin + cos) * 0.25 + speed as f64 * n[1] * 0.1;
        m.vel[2] += push * sin;
        let ahead = [m.pos[0] + n[0] * 2.0, m.eye()[1] + n[1] / length, m.pos[2] + n[2] * 2.0];
        let old = if m.ai.look.looking() { m.ai.look.wanted } else { ahead };
        m.ai.look.set_with([0, 1, 2].map(|i: usize| old[i] + 0.125 * (ahead[i] - old[i])), 10.0, 40.0);
        m.data.set_bool(meta::GUARDIAN_ID_MOVING, true);
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let sink = !is_moving(m) && m.target.is_none();
        water::swim(m, cx, input, 0.1, sink)
    }
    /// `Guardian.aiStep`: it needs no air in water, flops on land, and turns with its beam.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.alive() {
            return;
        }
        if m.in_water() {
            motion::set_air(m, 300);
        } else if m.on_ground {
            water::flop(m, 0.4, 0.5);
            m.yaw = m.rng.float() * 360.0;
            // Java clients make this sound themselves.
            combat::mob_sound(m, cx, "", "flop", 1.0, 1.0);
        }
        if beam_target(m) != 0 {
            m.yaw = m.head_yaw;
        }
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        if !is_elder(m) {
            return;
        }
        if (m.age as i32).wrapping_add(m.id) % 1200 == 0 {
            cx.push(Action::ElderCurse { pos: m.pos, silent: m.silent });
        }
        if m.home.is_none() {
            m.home = Some((m.block_pos(), 16));
        }
    }
    /// `hurtServer`: its spines prick whoever strikes it while it rests, and it swims off.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        if !is_moving(m) && !avoids_spines(d.kind) {
            if let Some(by) = d.direct.and_then(|id| cx.scene.get(id)).filter(|e| e.living()) {
                cx.push(Action::Hurt {
                    target: by.id,
                    amount: 2.0,
                    damage: Damage { kind: DamageKind::Thorns, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
                    knockback: None,
                    event_only: false,
                    on_hit: OnHit::default(),
                });
            }
        }
        st(m).restless = true;
        None
    }
    fn ambient_sound_interval(&self, _m: &Mob) -> i32 {
        160
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        match (m.in_water(), is_elder(m)) {
            (true, false) => ("entity.guardian.ambient", "ambient.in.water"),
            (true, true) => ("entity.elder_guardian.ambient", "ambient.in.water"),
            (false, false) => ("entity.guardian.ambient_land", "ambient"),
            (false, true) => ("entity.elder_guardian.ambient_land", "ambient"),
        }
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        match (m.in_water(), is_elder(m)) {
            (true, false) => ("entity.guardian.hurt", "hurt.in.water"),
            (true, true) => ("entity.elder_guardian.hurt", "hurt.in.water"),
            (false, false) => ("entity.guardian.hurt_land", "hurt"),
            (false, true) => ("entity.elder_guardian.hurt_land", "hurt"),
        }
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        match (m.in_water(), is_elder(m)) {
            (true, false) => ("entity.guardian.death", "death.in.water"),
            (true, true) => ("entity.elder_guardian.death", "death.in.water"),
            (false, false) => ("entity.guardian.death_land", "death"),
            (false, true) => ("entity.elder_guardian.death_land", "death"),
        }
    }
}
