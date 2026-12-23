//! `SpearApproach`, `SpearAttack` and `SpearRetreat`: the charge of `SpearUseGoal`
//! (goals/spear.rs) for mobs with a brain (piglins), one behaviour a phase, which
//! SPEAR_STATUS hands from one to the next.

use super::super::goals::spear::{away, held_spear, mount_factor};
use super::super::goals::{nav, nav_of};
use super::super::scene::Ent;
use super::super::{Cx, Mob, slot};
use super::memory::{Status, Tracker};
use super::{Mem, Run, Task, Val, timed};

/// `SpearStatus`, kept as a number.
const APPROACH: i32 = 0;
const CHARGING: i32 = 1;
const RETREAT: i32 = 2;

fn target(m: &Mob, cx: &Cx) -> Option<Ent> {
    m.ai.mind.entity(Mem::AttackTarget).and_then(|t| cx.scene.get(t)).cloned()
}

/// `ableToAttack`: who it charges at, if it holds a spear.
fn able(m: &Mob, cx: &Cx) -> Option<Ent> {
    target(m, cx).filter(|_| held_spear(m).is_some())
}

fn status(m: &Mob) -> i32 {
    m.ai.mind.int(Mem::SpearStatus).unwrap_or(APPROACH)
}

fn look_at(m: &mut Mob, t: &Ent) {
    m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(t, true)));
}

/// `SpearApproach`: up to `distance` blocks from the target.
pub fn spear_approach(speed: f64, distance: f64) -> Box<dyn Task> {
    timed(SpearApproach { speed, distance })
}

#[derive(Clone)]
struct SpearApproach {
    speed: f64,
    distance: f64,
}

impl Run for SpearApproach {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::SpearStatus, Status::Absent)]
    }
    fn times_out(&self) -> bool {
        false
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        able(m, cx).is_some() && !m.is_using_item()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(true);
        m.ai.mind.set(Mem::SpearStatus, Val::Int(APPROACH));
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        able(m, cx).is_some_and(|t| m.dist_sqr(t.pos) > self.distance * self.distance)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target(m, cx) else { return };
        look_at(m, &t);
        let speed = mount_factor(m, cx).0 * self.speed;
        nav(m, |n, m| n.move_to_entity(m, cx, t.pos, speed));
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
        m.ai.mind.set(Mem::SpearStatus, Val::Int(CHARGING));
    }
}

/// `SpearAttack`: spear down, at the target and past it until the charge has worn off.
pub fn spear_attack(charging: f64, repositioning: f64, in_range: f64) -> Box<dyn Task> {
    timed(SpearAttack { charging, repositioning, in_range })
}

#[derive(Clone)]
struct SpearAttack {
    charging: f64,
    repositioning: f64,
    in_range: f64,
}

impl Run for SpearAttack {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::SpearStatus, Status::Present)]
    }
    fn times_out(&self) -> bool {
        false
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        status(m) == CHARGING && able(m, cx).is_some() && !m.is_using_item()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(true);
        let ticks = held_spear(m).map_or(0, |k| k.charge_ticks());
        m.ai.mind.set(Mem::SpearEngageTime, Val::Int(ticks));
        m.ai.mind.erase(Mem::SpearChargePosition);
        m.start_using_item(slot::MAINHAND);
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.ai.mind.int(Mem::SpearEngageTime).unwrap_or(0) > 0 && able(m, cx).is_some()
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target(m, cx) else { return };
        let d2 = m.dist_sqr(t.pos);
        let (mount, farther) = mount_factor(m, cx);
        look_at(m, &t);
        let left = m.ai.mind.int(Mem::SpearEngageTime).unwrap_or(0);
        m.ai.mind.set(Mem::SpearEngageTime, Val::Int(left - 1));
        if let Some(to) = m.ai.mind.vec3(Mem::SpearChargePosition) {
            let speed = mount * self.repositioning;
            nav(m, |n, m| n.move_to(m, cx, to, speed));
            if nav_of(m).done() {
                m.ai.mind.erase(Mem::SpearChargePosition);
            }
            return;
        }
        let speed = mount * self.charging;
        nav(m, |n, m| n.move_to_entity(m, cx, t.pos, speed));
        if d2 < self.in_range * self.in_range || nav_of(m).done() {
            let d = d2.sqrt();
            match away(m, cx, 6.0 + farther - d, 7.0 + farther - d, t.pos) {
                Some(to) => m.ai.mind.set(Mem::SpearChargePosition, Val::Vec3(to)),
                None => m.ai.mind.erase(Mem::SpearChargePosition),
            }
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
        m.stop_using_item();
        m.ai.mind.erase(Mem::SpearChargePosition);
        m.ai.mind.erase(Mem::SpearEngageTime);
        m.ai.mind.set(Mem::SpearStatus, Val::Int(RETREAT));
    }
}

/// `SpearRetreat`: nine to eleven blocks away from the target, for 5 seconds at most.
pub fn spear_retreat(speed: f64) -> Box<dyn Task> {
    timed(SpearRetreat { speed })
}

#[derive(Clone)]
struct SpearRetreat {
    speed: f64,
}

impl Run for SpearRetreat {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::SpearStatus, Status::Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 100)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = able(m, cx).filter(|_| !m.is_using_item() && status(m) == RETREAT) else { return false };
        let farther = mount_factor(m, cx).1;
        let d = m.dist_sqr(t.pos).sqrt();
        let Some(to) = away(m, cx, (9.0 + farther - d).max(0.0), (11.0 + farther - d).max(1.0), t.pos) else { return false };
        m.ai.mind.set(Mem::SpearFleeingPosition, Val::Vec3(to));
        true
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(true);
        m.ai.mind.set(Mem::SpearFleeingTime, Val::Int(0));
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.ai.mind.int(Mem::SpearFleeingTime).unwrap_or(100) < 100 && m.ai.mind.has(Mem::SpearFleeingPosition) && !nav_of(m).done() && able(m, cx).is_some()
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target(m, cx) else { return };
        look_at(m, &t);
        let fled = m.ai.mind.int(Mem::SpearFleeingTime).unwrap_or(0);
        m.ai.mind.set(Mem::SpearFleeingTime, Val::Int(fled + 1));
        if let Some(to) = m.ai.mind.vec3(Mem::SpearFleeingPosition) {
            let speed = mount_factor(m, cx).0 * self.speed;
            nav(m, |n, m| n.move_to(m, cx, to, speed));
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
        m.set_aggressive(false);
        m.stop_using_item();
        for mem in [Mem::SpearFleeingTime, Mem::SpearFleeingPosition, Mem::SpearStatus] {
            m.ai.mind.erase(mem);
        }
    }
}
