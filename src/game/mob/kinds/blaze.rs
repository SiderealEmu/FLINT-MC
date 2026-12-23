//! Blazes (vanilla `Blaze`).
//!
//! A blaze walks like any monster but falls slowly and lifts itself when its target's eyes
//! are higher than its own (by an allowance it rerolls every five seconds). In sight of its
//! target it charges for three seconds (burning, the "charged" data flag), looses three
//! small fireballs six ticks apart, then waits five seconds; up close it hits instead.
//! Water, rain, snowballs and water bottles hurt it.

use super::super::blocks::PathType;
use super::super::goal::{Goal, flag};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, follow_distance};
use super::super::goals::water::MoveTowardsRestriction;
use super::super::goals::{can_attack, line_of_sight};
use super::super::scene::Ent;
use super::super::types_gen::meta;
use super::super::{Action, Cx, Mob, Spawned, projectile as pj};
use super::{Behavior, Kind};
use crate::goal_any;

pub struct Blaze;

pub static BLAZE: Blaze = Blaze;

/// What a blaze keeps between ticks.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// `allowedHeightOffset`: how far above its eyes a target's eyes may be before it rises.
    pub height_offset: f32,
    /// `nextHeightOffsetChangeTick`.
    pub next_change: i32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Blaze(_)) {
        m.kind = Kind::Blaze(State { height_offset: 0.5, next_change: 0 });
    }
    match &mut m.kind {
        Kind::Blaze(s) => s,
        _ => unreachable!(),
    }
}

/// `isCharged`: burning, about to shoot.
pub fn is_charged(m: &Mob) -> bool {
    m.data.get(meta::BLAZE_FLAGS).as_byte() & 1 != 0
}

fn set_charged(m: &mut Mob, on: bool) {
    let flags = m.data.get(meta::BLAZE_FLAGS).as_byte();
    m.data.set_byte(meta::BLAZE_FLAGS, if on { flags | 1 } else { flags & !1 });
}

fn target_ent(m: &Mob, cx: &Cx) -> Option<Ent> {
    m.target.and_then(|t| cx.scene.get(t)).cloned()
}

/// `BlazeAttackGoal`.
#[derive(Clone)]
struct BlazeAttack {
    step: i32,
    time: i32,
    last_seen: i32,
}

impl Goal for BlazeAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        target_ent(m, cx).is_some_and(|t| t.alive() && can_attack(m, cx, &t))
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.step = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_charged(m, false);
        self.last_seen = 0;
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.time -= 1;
        let Some(t) = target_ent(m, cx) else { return };
        let sees = line_of_sight(m, cx, &t);
        if sees {
            self.last_seen = 0;
        } else {
            self.last_seen += 1;
        }
        let distance = m.dist_sqr(t.pos);
        let follow = follow_distance(m);
        if distance < 4.0 {
            if !sees {
                return;
            }
            if self.time <= 0 {
                self.time = 20;
                let b = m.b;
                b.do_hurt_target(m, cx, t.id);
            }
            m.ai.mover.set_wanted(t.pos, 1.0);
        } else if distance < follow * follow && sees {
            let half = |min: f64, max: f64| min + (max - min) * 0.5;
            let own = m.bb();
            let xd = t.pos[0] - m.pos[0];
            let yd = half(t.bb.min[1], t.bb.max[1]) - half(own.min[1], own.max[1]);
            let zd = t.pos[2] - m.pos[2];
            if self.time <= 0 {
                self.step += 1;
                if self.step == 1 {
                    self.time = 60;
                    set_charged(m, true);
                } else if self.step <= 4 {
                    self.time = 6;
                } else {
                    self.time = 100;
                    self.step = 0;
                    set_charged(m, false);
                }
                if self.step > 1 {
                    let sqd = distance.sqrt().sqrt() * 0.5;
                    if !m.silent {
                        // The shot: level event 1018 on Java, `SoundBlazeFireball` on Bedrock.
                        cx.push(Action::LevelEvent { pos: m.block_pos(), java: 1018, bedrock: 1009, data: 0 });
                    }
                    let dir = [m.rng.triangle(xd, 2.297 * sqd), yd, m.rng.triangle(zd, 2.297 * sqd)];
                    let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                    let dir = if l < 1.0e-5_f32 as f64 { [0.0; 3] } else { [dir[0] / l, dir[1] / l, dir[2] / l] };
                    let mut ball = pj::small_fireball(&pj::Shooter::of_mob(m), dir);
                    ball.pos[1] = half(own.min[1], own.max[1]) + 0.5;
                    cx.push(Action::Spawn(Spawned(Box::new(ball))));
                }
            }
            m.ai.look.set_with(t.eye(), 10.0, 10.0);
        } else if self.last_seen < 5 {
            m.ai.mover.set_wanted(t.pos, 1.0);
        }
    }
    goal_any!();
}

impl Behavior for Blaze {
    fn create(&self, m: &mut Mob) {
        m.ai.set_malus(PathType::Water, -1.0);
        m.ai.set_malus(PathType::Lava, 8.0);
        m.ai.set_malus(PathType::FireInNeighbor, 0.0);
        m.ai.set_malus(PathType::Fire, 0.0);
        m.xp_reward = 10;
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(4, BlazeAttack { step: 0, time: 0, last_seen: 0 });
        // (5: `MoveTowardsRestrictionGoal`, for mobs with a home; nothing gives a blaze one.)
        m.ai.goals.add(5, MoveTowardsRestriction::new(1.0));
        m.ai.goals.add(7, RandomStroll::avoiding_water_with(1.0, 0.0));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new().alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
    }
    /// `isSensitiveToWater`.
    fn sensitive_to_water(&self, _m: &Mob) -> bool {
        true
    }
    /// The part of `aiStep` before `super.aiStep()`: it falls slowly.
    fn pre_ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        if !m.on_ground && m.vel[1] < 0.0 {
            m.vel[1] *= 0.6;
        }
    }
    /// `customServerAiStep`: it rises to a target whose eyes are above its own.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        st(m).next_change -= 1;
        if st(m).next_change <= 0 {
            st(m).next_change = 100;
            st(m).height_offset = m.rng.triangle(0.5, 6.891) as f32;
        }
        let Some(t) = target_ent(m, cx) else { return };
        if t.eye()[1] > m.eye()[1] + st(m).height_offset as f64 && can_attack(m, cx, &t) {
            m.vel[1] += (0.3_f32 as f64 - m.vel[1]) * 0.3_f32 as f64;
            m.tracker.force = true;
        }
    }
}
