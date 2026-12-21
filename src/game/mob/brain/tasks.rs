//! The behaviours many brains share (vanilla `net.minecraft.world.entity.ai.behavior`) and
//! `BehaviorUtils`.

use super::memory::{Mem, Status, Tracker, Val, WalkTarget};
use super::sense;
use super::{Run, Task, one_shot, timed};
use crate::game::mob::goals::{self, combat::within_melee_range, pos};
use crate::game::mob::nav::look_at;
use crate::game::mob::path::Path;
use crate::game::mob::scene::Ent;
use crate::game::mob::{Action, Cx, Difficulty, Mob, slot};

use Status::{Absent, Present, Registered};

// ----- BehaviorUtils -----

/// `BehaviorUtils.lookAtEntity`.
pub fn look_at_entity(m: &mut Mob, t: &Ent) {
    m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(t, true)));
}

/// `BehaviorUtils.setWalkAndLookTargetMemories`.
pub fn set_walk_and_look(m: &mut Mob, target: Tracker, speed: f32, close_enough: i32) {
    m.ai.mind.set(Mem::LookTarget, Val::Look(target));
    m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(target, speed, close_enough)));
}

/// `BehaviorUtils.isWithinAttackRange` (mobs with projectile weapons have their own range;
/// those come with the mobs that use them).
pub fn within_attack_range(m: &Mob, t: &Ent, _projectile_margin: i32) -> bool {
    within_melee_range(m, t)
}

/// `BehaviorUtils.isOtherTargetMuchFurtherAwayThanCurrentAttackTarget`.
pub fn other_target_much_further(m: &Mob, cx: &Cx, other: &Ent, how_much: f64) -> bool {
    let Some(cur) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else { return false };
    m.dist_sqr(other.pos) > m.dist_sqr(cur.pos) + how_much * how_much
}

/// `BehaviorUtils.getTargetNearestMe`.
pub fn nearest_of(m: &Mob, a: &Ent, b: &Ent) -> i32 {
    if m.dist_sqr(a.pos) < m.dist_sqr(b.pos) { a.id } else { b.id }
}

/// `BehaviorUtils.canSee`, `entityIsVisible`.
pub fn can_see(m: &mut Mob, cx: &Cx, id: i32) -> bool {
    sense::visible(m, cx, id)
}

/// `PositionTracker.isVisibleBy`: a living entity must be alive and among the ones the mob
/// sees; anything else always is.
pub fn tracker_visible(m: &mut Mob, cx: &Cx, t: Tracker) -> bool {
    match t {
        Tracker::Block { .. } => true,
        Tracker::Entity { id, .. } => match cx.scene.get(id) {
            Some(e) if e.living() => e.alive() && sense::visible(m, cx, id),
            Some(_) => true,
            None => false,
        },
    }
}

/// `LivingEntity.canAttack`: not players in peaceful, nothing invulnerable or gone, and
/// whatever the type rules out. (Targeting adds `canAttackType`: no ghasts.)
pub fn can_attack(m: &Mob, cx: &Cx, t: &Ent) -> bool {
    !(t.player && cx.difficulty == Difficulty::Peaceful) && m.b.can_attack(m, t) && goals::seen_as_enemy(t)
}

/// `Mob.isHolding(this::canUseNonMeleeWeapon)`: a crossbow or bow in a hand of a mob that
/// shoots with it.
pub fn holds_usable_ranged_weapon(m: &Mob) -> bool {
    [slot::MAINHAND, slot::OFFHAND].iter().any(|&s| !m.equipment[s].is_empty() && m.b.can_use_non_melee_weapon(m, &m.equipment[s]))
}

// ----- the sinks: what turns LOOK_TARGET and WALK_TARGET into looking and walking -----

/// `LookAtTargetSink`: look at LOOK_TARGET while it can be seen.
pub struct LookAtTargetSink {
    min: i32,
    max: i32,
}

pub fn look_at_target_sink(min: i32, max: i32) -> Box<dyn Task> {
    timed(LookAtTargetSink { min, max })
}

impl Run for LookAtTargetSink {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (self.min, self.max)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.ai.mind.look_target().is_some_and(|t| tracker_visible(m, cx, t))
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::LookTarget);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = m.ai.mind.look_target() {
            look_at(m, t.pos(cx));
        }
    }
}

/// `MoveToTargetSink`: walk to WALK_TARGET. PATH holds a value while a path is being
/// walked (the path itself is the navigation's).
pub struct MoveToTargetSink {
    min: i32,
    max: i32,
    cooldown: i32,
    path: Option<Path>,
    walking: bool,
    last_target: Option<[i32; 3]>,
    speed: f32,
}

pub fn move_to_target_sink() -> Box<dyn Task> {
    move_to_target_sink_for(150, 250)
}

pub fn move_to_target_sink_for(min: i32, max: i32) -> Box<dyn Task> {
    timed(MoveToTargetSink { min, max, cooldown: 0, path: None, walking: false, last_target: None, speed: 0.0 })
}

impl MoveToTargetSink {
    fn reached(m: &Mob, cx: &Cx, w: &WalkTarget) -> bool {
        let (t, b) = (w.target.block_pos(cx), m.block_pos());
        (t[0] - b[0]).abs() + (t[1] - b[1]).abs() + (t[2] - b[2]).abs() <= w.close_enough
    }

    /// `tryComputePath`.
    fn compute(&mut self, m: &mut Mob, cx: &Cx, w: &WalkTarget) -> bool {
        let target = w.target.block_pos(cx);
        self.path = goals::nav(m, |n, m| n.create_path(m, cx, target, 0));
        self.speed = w.speed;
        if Self::reached(m, cx, w) {
            m.ai.mind.erase(Mem::CantReachWalkTargetSince);
            return false;
        }
        if self.path.as_ref().is_some_and(|p| p.reached) {
            m.ai.mind.erase(Mem::CantReachWalkTargetSince);
        } else if !m.ai.mind.has(Mem::CantReachWalkTargetSince) {
            m.ai.mind.set(Mem::CantReachWalkTargetSince, Val::Long(cx.tick as i64));
        }
        if self.path.is_some() {
            return true;
        }
        let bottom = [target[0] as f64 + 0.5, target[1] as f64, target[2] as f64 + 0.5];
        if let Some(step) = pos::default_towards(m, cx, 10, 7, bottom, std::f64::consts::FRAC_PI_2) {
            self.path = goals::nav(m, |n, m| n.create_path(m, cx, super::memory::block_of(step), 0));
            return self.path.is_some();
        }
        false
    }

    /// `start`: hand the path to the navigation.
    fn go(&mut self, m: &mut Mob, cx: &Cx) {
        m.ai.mind.set(Mem::Path, Val::Unit);
        let (path, speed) = (self.path.take(), self.speed as f64);
        goals::nav(m, |n, m| n.move_along(m, cx, path, speed));
        self.walking = true;
    }
}

impl Run for MoveToTargetSink {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::CantReachWalkTargetSince, Registered), (Mem::Path, Absent), (Mem::WalkTarget, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (self.min, self.max)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return false;
        }
        let Some(w) = m.ai.mind.walk_target() else { return false };
        let reached = Self::reached(m, cx, &w);
        if !reached && self.compute(m, cx, &w) {
            self.last_target = Some(w.target.block_pos(cx));
            return true;
        }
        m.ai.mind.erase(Mem::WalkTarget);
        if reached {
            m.ai.mind.erase(Mem::CantReachWalkTargetSince);
        }
        false
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !self.walking || self.last_target.is_none() {
            return false;
        }
        let Some(w) = m.ai.mind.walk_target() else { return false };
        let spectator = w.target.entity_id().and_then(|id| cx.scene.get(id)).is_some_and(|e| e.has(Ent::SPECTATOR));
        !goals::nav_of(m).done() && !Self::reached(m, cx, &w) && !spectator
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(w) = m.ai.mind.walk_target() {
            if !Self::reached(m, cx, &w) && goals::nav_of(m).stuck {
                self.cooldown = m.rng.int(40);
            }
        }
        goals::nav_of(m).stop();
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::Path);
        self.path = None;
        self.walking = false;
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.go(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        // The navigation may have dropped or replaced the path.
        let has_path = goals::nav_of(m).path.is_some();
        self.walking = has_path;
        if has_path {
            m.ai.mind.set(Mem::Path, Val::Unit);
        } else {
            m.ai.mind.erase(Mem::Path);
        }
        if let (true, Some(last)) = (has_path, self.last_target) {
            let Some(w) = m.ai.mind.walk_target() else { return };
            let now = w.target.block_pos(cx);
            let d = [(now[0] - last[0]) as f64, (now[1] - last[1]) as f64, (now[2] - last[2]) as f64];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 4.0 {
                if self.compute(m, cx, &w) {
                    self.last_target = Some(now);
                    self.go(m, cx);
                } else {
                    // Vanilla's own copy of the path is now the failed attempt's.
                    self.walking = self.path.take().is_some();
                }
            }
        }
    }
}

// ----- fighting -----

/// `StartAttacking.create(condition, targetFinder)`: with no ATTACK_TARGET, take the one
/// the finder gives if the mob may attack it.
pub fn start_attacking_if(can: fn(&Mob, &Cx) -> bool, find: fn(&mut Mob, &Cx) -> Option<i32>) -> Box<dyn Task> {
    one_shot(&[(Mem::AttackTarget, Absent), (Mem::CantReachWalkTargetSince, Registered)], move |m, cx| {
        if !can(m, cx) {
            return false;
        }
        let Some(t) = find(m, cx).and_then(|id| cx.scene.get(id)) else { return false };
        if !can_attack(m, cx, t) {
            return false;
        }
        m.ai.mind.set(Mem::AttackTarget, Val::Entity(t.id));
        m.ai.mind.erase(Mem::CantReachWalkTargetSince);
        true
    })
}

/// `StartAttacking.create(targetFinder)`.
pub fn start_attacking(find: fn(&mut Mob, &Cx) -> Option<i32>) -> Box<dyn Task> {
    start_attacking_if(|_, _| true, find)
}

/// `StopAttackingIfTargetInvalid.create(stopWhen, onErased, canGrowTired)`: drop the
/// ATTACK_TARGET when it died, left, may no longer be attacked, could not be reached for
/// 200 ticks (if `tires`) or `stop_when` says so.
pub fn stop_attacking_if_target_invalid_with(
    stop_when: fn(&Mob, &Cx, &Ent) -> bool,
    on_erased: fn(&mut Mob, &mut Cx, Option<&Ent>),
    tires: bool,
) -> Box<dyn Task> {
    one_shot(&[(Mem::AttackTarget, Present), (Mem::CantReachWalkTargetSince, Registered)], move |m, cx| {
        let t = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id));
        let tired = tires && m.ai.mind.long(Mem::CantReachWalkTargetSince).is_some_and(|since| cx.tick as i64 - since > 200);
        if let Some(t) = t {
            if can_attack(m, cx, t) && !tired && t.alive() && !stop_when(m, cx, t) {
                return true;
            }
        }
        on_erased(m, cx, t);
        m.ai.mind.erase(Mem::AttackTarget);
        true
    })
}

/// `StopAttackingIfTargetInvalid.create()`.
pub fn stop_attacking_if_target_invalid() -> Box<dyn Task> {
    stop_attacking_if_target_invalid_with(|_, _, _| false, |_, _, _| {}, true)
}

/// `MeleeAttack.create(canAttack, cooldown)`: hit the ATTACK_TARGET when it is in reach
/// and in sight, then cool down.
pub fn melee_attack_if(can: fn(&Mob) -> bool, cooldown: i32) -> Box<dyn Task> {
    one_shot(
        &[(Mem::LookTarget, Registered), (Mem::AttackTarget, Present), (Mem::AttackCoolingDown, Absent), (Mem::NearestVisibleLivingEntities, Present)],
        move |m, cx| {
            let Some(t) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else { return false };
            let b = m.b;
            if can(m) && !holds_usable_ranged_weapon(m) && within_melee_range(m, t) && sense::visible(m, cx, t.id) {
                look_at_entity(m, t);
                cx.push(Action::Swing { id: m.id, offhand: false });
                b.do_hurt_target(m, cx, t.id);
                m.ai.mind.set_for(Mem::AttackCoolingDown, Val::Bool(true), cooldown as i64);
                true
            } else {
                false
            }
        },
    )
}

/// `MeleeAttack.create(cooldown)`.
pub fn melee_attack(cooldown: i32) -> Box<dyn Task> {
    melee_attack_if(|_| true, cooldown)
}

/// `SetWalkTargetFromAttackTargetIfTargetOutOfReach.create(speed)`: walk (and look) at the
/// ATTACK_TARGET unless it is seen and in reach.
pub fn walk_to_attack_target_if_out_of_reach(speed: fn(&Mob) -> f32) -> Box<dyn Task> {
    one_shot(
        &[(Mem::WalkTarget, Registered), (Mem::LookTarget, Registered), (Mem::AttackTarget, Present), (Mem::NearestVisibleLivingEntities, Registered)],
        move |m, cx| {
            let Some(t) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else {
                // Gone from the world: nothing to walk to (StopAttackingIfTargetInvalid drops it).
                return true;
            };
            if sense::visible(m, cx, t.id) && within_attack_range(m, t, 1) {
                m.ai.mind.erase(Mem::WalkTarget);
            } else {
                look_at_entity(m, t);
                let s = speed(m);
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(t, false), s, 0)));
            }
            true
        },
    )
}

// ----- idling -----

/// `RandomStroll.stroll(speed, mayStrollFromWater)`: with no WALK_TARGET, pick a random
/// spot on land (10 blocks around, 7 up or down).
pub fn random_stroll_from(speed: f32, from_water: bool) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        if !from_water && m.in_water() {
            return false;
        }
        let w = pos::land_pos(m, cx, 10, 7).map(|p| Val::Walk(WalkTarget::point(p, speed, 0)));
        m.ai.mind.set_opt(Mem::WalkTarget, w);
        true
    })
}

/// `RandomStroll.stroll(speed)`.
pub fn random_stroll(speed: f32) -> Box<dyn Task> {
    random_stroll_from(speed, true)
}

/// `SetEntityLookTargetSometimes.create(maxDist, interval)`: now and then (every
/// `interval.0..=interval.1` tries) look at the nearest visible entity within `max_dist`
/// that passes the test.
pub fn look_at_entity_sometimes_if(max_dist: f32, interval: (i32, i32), test: fn(&Ent) -> bool) -> Box<dyn Task> {
    let max_sqr = (max_dist * max_dist) as f64;
    let mut until = 0;
    one_shot(&[(Mem::LookTarget, Absent), (Mem::NearestVisibleLivingEntities, Present)], move |m, cx| {
        let Some(t) = sense::find_closest(m, cx, |m, e| test(e) && m.dist_sqr(e.pos) <= max_sqr).and_then(|id| cx.scene.get(id)) else { return false };
        // `Ticker.tickDownAndCheck`
        if until == 0 {
            until = m.rng.range(interval.0, interval.1) - 1;
            return false;
        }
        until -= 1;
        if until != 0 {
            return false;
        }
        look_at_entity(m, t);
        true
    })
}

/// `SetEntityLookTargetSometimes.create(maxDist, interval)`.
pub fn look_at_entity_sometimes(max_dist: f32, interval: (i32, i32)) -> Box<dyn Task> {
    look_at_entity_sometimes_if(max_dist, interval, |_| true)
}

/// `SetWalkTargetFromLookTarget.create(canSet, speed, closeEnough)`: walk to what the mob
/// looks at.
pub fn walk_to_look_target_if(can: fn(&Mob) -> bool, speed: fn(&Mob) -> f32, close_enough: i32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent), (Mem::LookTarget, Present)], move |m, _cx| {
        if !can(m) {
            return false;
        }
        let Some(t) = m.ai.mind.look_target() else { return false };
        let s = speed(m);
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(t, s, close_enough)));
        true
    })
}
