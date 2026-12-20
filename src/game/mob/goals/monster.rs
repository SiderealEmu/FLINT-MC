//! Goals of hostile mobs: `RangedBowAttackGoal` (skeletons), `RestrictSunGoal` and
//! `FleeSunGoal` (undead that burn in daylight).

use super::super::goal::{Goal, flag};
use super::super::kinds::animal::ItemRef;
use super::super::nav::can_see_sky;
use super::super::{Cx, Mob, slot};
use super::{line_of_sight, nav, nav_of};
use crate::goal_any;

static BOW: ItemRef = ItemRef::new("bow");

/// `Mob.isHolding(Items.BOW)`.
pub fn holding_bow(m: &Mob) -> bool {
    BOW.is(m.equipment[slot::MAINHAND].id) || BOW.is(m.equipment[slot::OFFHAND].id)
}

/// `ProjectileUtil.getWeaponHoldingHand(mob, Items.BOW)`: the main hand if it holds a bow,
/// else the off hand.
pub fn bow_hand(m: &Mob) -> usize {
    if BOW.is(m.equipment[slot::MAINHAND].id) { slot::MAINHAND } else { slot::OFFHAND }
}

/// `BowItem.getPowerForTime`.
pub fn bow_power(ticks: i32) -> f32 {
    let p = ticks as f32 / 20.0;
    ((p * p + p * 2.0) / 3.0).min(1.0)
}

/// `RangedBowAttackGoal`: walk into range of the target, strafe around it once it has been
/// seen for a second, and loose an arrow after drawing the bow for a second.
pub struct RangedBowAttack {
    speed: f64,
    /// `attackIntervalMin` (set by `reassessWeaponGoal` from the difficulty).
    pub interval: i32,
    radius_sqr: f32,
    attack_time: i32,
    see_time: i32,
    clockwise: bool,
    backwards: bool,
    strafe_time: i32,
}

impl RangedBowAttack {
    pub fn new(speed: f64, interval: i32, radius: f32) -> RangedBowAttack {
        RangedBowAttack { speed, interval, radius_sqr: radius * radius, attack_time: -1, see_time: 0, clockwise: false, backwards: false, strafe_time: -1 }
    }
}

impl Goal for RangedBowAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_some() && holding_bow(m)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        (self.can_use(m, cx) || !nav_of(m).done()) && holding_bow(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(true);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(false);
        self.see_time = 0;
        self.attack_time = -1;
        m.stop_using_item();
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let d2 = m.dist_sqr(t.pos);
        let seen = line_of_sight(m, cx, &t);
        if seen != (self.see_time > 0) {
            self.see_time = 0;
        }
        self.see_time += if seen { 1 } else { -1 };
        let r2 = self.radius_sqr as f64;
        if d2 <= r2 && self.see_time >= 20 {
            nav_of(m).stop();
            self.strafe_time += 1;
        } else {
            let (tp, s) = (t.pos, self.speed);
            nav(m, |n, m| n.move_to_entity(m, cx, tp, s));
            self.strafe_time = -1;
        }
        if self.strafe_time >= 20 {
            if m.rng.float() < 0.3 {
                self.clockwise = !self.clockwise;
            }
            if m.rng.float() < 0.3 {
                self.backwards = !self.backwards;
            }
            self.strafe_time = 0;
        }
        if self.strafe_time > -1 {
            if d2 > (self.radius_sqr * 0.75) as f64 {
                self.backwards = false;
            } else if d2 < (self.radius_sqr * 0.25) as f64 {
                self.backwards = true;
            }
            let (fwd, right) = (if self.backwards { -0.5 } else { 0.5 }, if self.clockwise { 0.5 } else { -0.5 });
            match m.controlled.as_deref_mut() {
                // getMoveControl is the mount's; the mount turns to the target too.
                Some(v) => {
                    v.ai.mover.strafe(fwd, right);
                    v.look_at_entity(&t, 30.0, 30.0);
                }
                None => m.ai.mover.strafe(fwd, right),
            }
            m.look_at_entity(&t, 30.0, 30.0);
        } else {
            m.ai.look.set_with(t.eye(), 30.0, 30.0);
        }
        if m.is_using_item() {
            if !seen && self.see_time < -60 {
                m.stop_using_item();
            } else if seen {
                let pull = m.ticks_using_item();
                if pull >= 20 {
                    m.stop_using_item();
                    let b = m.b;
                    b.perform_ranged_attack(m, cx, t.id, bow_power(pull));
                    self.attack_time = self.interval;
                }
            }
        } else {
            self.attack_time -= 1;
            if self.attack_time <= 0 && self.see_time >= -60 {
                m.start_using_item(bow_hand(m));
            }
        }
    }
    goal_any!();
}

/// `GoalUtils.hasGroundPathNavigation`.
fn ground_nav(m: &Mob) -> bool {
    matches!(m.ai.nav.kind, super::super::nav::NavKind::Ground | super::super::nav::NavKind::WallClimber)
}

/// `RestrictSunGoal`: in daylight, without a helmet, plan paths that stay out of the sun.
pub struct RestrictSun;

impl Goal for RestrictSun {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        cx.is_day() && m.equipment[slot::HEAD].is_empty() && ground_nav(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if ground_nav(m) {
            m.ai.nav.avoid_sun = true;
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if ground_nav(m) {
            m.ai.nav.avoid_sun = false;
        }
    }
    goal_any!();
}

/// `FleeSunGoal`: a burning mob under the open sky runs for a dark spot within 10 blocks.
pub struct FleeSun {
    speed: f64,
    wanted: [f64; 3],
}

impl FleeSun {
    pub fn new(speed: f64) -> FleeSun {
        FleeSun { speed, wanted: [0.0; 3] }
    }

    /// `getHidePos`: ten random tries for a spot without sky that the mob likes (a monster
    /// likes the dark).
    fn hide_pos(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
        let p = m.block_pos();
        for _ in 0..10 {
            let r = [p[0] + m.rng.int(20) - 10, p[1] + m.rng.int(6) - 3, p[2] + m.rng.int(20) - 10];
            if !can_see_sky(cx.view, r) && m.b.walk_target_value(m, cx, r) < 0.0 {
                return Some([r[0] as f64 + 0.5, r[1] as f64, r[2] as f64 + 0.5]);
            }
        }
        None
    }
}

impl Goal for FleeSun {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.target.is_some() || !cx.is_day() || !m.on_fire() || !can_see_sky(cx.view, m.block_pos()) || !m.equipment[slot::HEAD].is_empty() {
            return false;
        }
        match Self::hide_pos(m, cx) {
            Some(p) => {
                self.wanted = p;
                true
            }
            None => false,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (p, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, p, s));
    }
    goal_any!();
}
