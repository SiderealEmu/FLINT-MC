//! The behaviours many brains share (vanilla `net.minecraft.world.entity.ai.behavior`) and
//! `BehaviorUtils`.

use super::memory::{Mem, Status, Tracker, Val, WalkTarget};
use super::sense;
use super::{Run, Task, one_shot, timed};
use crate::data::blocks::registry;
use crate::game::mob::goals::{self, combat::within_melee_range, pos};
use crate::game::mob::kinds::animal::BlockTag;
use crate::game::mob::nav::look_at;
use crate::game::mob::path::Path;
use crate::game::mob::scene::Ent;
use crate::game::mob::{Action, Cx, Difficulty, Mob, crossbow, slot};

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

/// `BehaviorUtils.isWithinAttackRange`: a mob that shoots with what it holds is in range
/// within the weapon's reach (a crossbow 8 blocks, a bow 15) less the margin; any other
/// must be in melee reach.
pub fn within_attack_range(m: &Mob, t: &Ent, projectile_margin: i32) -> bool {
    let held = &m.equipment[slot::MAINHAND];
    if !held.is_empty() && m.b.can_use_non_melee_weapon(m, held) {
        let reach = match held.info().name {
            "crossbow" => Some(8),
            "bow" => Some(15),
            _ => None,
        };
        if let Some(reach) = reach {
            let max = (reach - projectile_margin) as f64;
            return m.dist_sqr(t.pos) < max * max;
        }
    }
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

/// `BehaviorUtils.getNearestTarget`: the nearer of the entity a memory holds and `other`.
pub fn nearest_target(m: &Mob, cx: &Cx, mem: Mem, other: i32) -> i32 {
    let cur = m.ai.mind.entity(mem).and_then(|id| cx.scene.get(id));
    match (cur, cx.scene.get(other)) {
        (Some(cur), Some(other)) => nearest_of(m, cur, other),
        _ => other,
    }
}

/// `BehaviorUtils.canSee`, `entityIsVisible`.
pub fn can_see(m: &mut Mob, cx: &Cx, id: i32) -> bool {
    sense::visible(m, cx, id)
}

/// `PositionTracker.isVisibleBy`: a living entity must be alive and among the ones the mob
/// sees; anything else always is.
pub fn tracker_visible(m: &mut Mob, cx: &Cx, t: Tracker) -> bool {
    match t {
        Tracker::Block { .. } | Tracker::Item { .. } => true,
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
#[derive(Clone)]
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
    may_start: fn(&Mob) -> bool,
    cooldown: i32,
    path: Option<Path>,
    walking: bool,
    last_target: Option<[i32; 3]>,
    speed: f32,
}

crate::clone_fields!(MoveToTargetSink {
    min, max, may_start, cooldown, path, walking, last_target, speed,
});

pub fn move_to_target_sink() -> Box<dyn Task> {
    move_to_target_sink_for(150, 250)
}

pub fn move_to_target_sink_for(min: i32, max: i32) -> Box<dyn Task> {
    timed(MoveToTargetSink::new(min, max))
}

/// A `MoveToTargetSink` that only sets off while the test holds.
pub fn move_to_target_sink_if(may_start: fn(&Mob) -> bool) -> Box<dyn Task> {
    timed(MoveToTargetSink { may_start, ..MoveToTargetSink::new(150, 250) })
}

impl MoveToTargetSink {
    /// `new MoveToTargetSink(min, max)`.
    pub fn new(min: i32, max: i32) -> MoveToTargetSink {
        MoveToTargetSink { min, max, may_start: |_| true, cooldown: 0, path: None, walking: false, last_target: None, speed: 0.0 }
    }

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
        if !(self.may_start)(m) {
            return false;
        }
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
    mut stop_when: impl FnMut(&mut Mob, &Cx, &Ent) -> bool + Send + Sync + Clone + 'static,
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

/// The same, stopped once the target could not be attacked for so many ticks
/// (`Sensor.wasEntityAttackableLastNTicks(body, ticks).negate()`).
pub fn stop_attacking_unless_attackable_lately(ticks: i32) -> Box<dyn Task> {
    let mut left = 0;
    let gone = move |m: &mut Mob, cx: &Cx, t: &Ent| {
        left = if sense::attackable(m, cx, t) { ticks } else { left - 1 };
        left < 0
    };
    stop_attacking_if_target_invalid_with(gone, |_, _, _| {}, true)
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
                cx.push(m.blow(false));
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

/// `RandomStroll.stroll(speed, maxHorizontalDistance, maxVerticalDistance)`: a stroll to a
/// spot on land within that many blocks.
pub fn random_stroll_within(speed: f32, h: i32, v: i32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        let w = pos::land_pos(m, cx, h, v).map(|p| Val::Walk(WalkTarget::point(p, speed, 0)));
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

// ----- memories -----

/// `EraseMemoryIf.create(predicate, memory)`.
pub fn erase_memory_if(test: fn(&Mob) -> bool, mem: Mem) -> Box<dyn Task> {
    one_shot(&[(mem, Present)], move |m, _cx| {
        if test(m) {
            m.ai.mind.erase(mem);
            true
        } else {
            false
        }
    })
}

/// `BecomePassiveIfMemoryPresent.create(pacifying, duration)`: while the memory is there
/// the mob is PACIFIED and drops its ATTACK_TARGET.
pub fn become_passive_if_memory_present(pacifying: Mem, duration: i64) -> Box<dyn Task> {
    one_shot(&[(Mem::AttackTarget, Registered), (Mem::Pacified, Absent), (pacifying, Present)], move |m, _cx| {
        m.ai.mind.set_for(Mem::Pacified, Val::Bool(true), duration);
        m.ai.mind.erase(Mem::AttackTarget);
        true
    })
}

// ----- keeping away, keeping close -----

/// `SetWalkTargetAwayFrom`: closer than `distance` to the spot, pick somewhere away from it
/// (unless already walking away from it at this speed).
fn walk_away_from(mem: Mem, speed: f32, distance: i32, interrupt: bool, spot: fn(&Mob, &Cx, Mem) -> Option<[f64; 3]>) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Registered), (mem, Present)], move |m, cx| {
        let cur = m.ai.mind.walk_target();
        if cur.is_some() && !interrupt {
            return false;
        }
        let Some(avoid) = spot(m, cx, mem) else { return false };
        if m.dist_sqr(avoid) >= (distance * distance) as f64 {
            return false;
        }
        if let Some(w) = cur.filter(|w| w.speed == speed) {
            let to = w.target.pos(cx);
            let dot: f64 = (0..3).map(|i| (to[i] - m.pos[i]) * (avoid[i] - m.pos[i])).sum();
            if dot < 0.0 {
                return false;
            }
        }
        for _ in 0..10 {
            if let Some(p) = pos::land_away(m, cx, 16, 7, avoid) {
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(p, speed, 0)));
                break;
            }
        }
        true
    })
}

/// `SetWalkTargetAwayFrom.pos`: away from the block a memory holds.
pub fn walk_away_from_pos(mem: Mem, speed: f32, distance: i32, interrupt: bool) -> Box<dyn Task> {
    walk_away_from(mem, speed, distance, interrupt, |m, _cx, mem| m.ai.mind.pos(mem).map(|p| [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5]))
}

/// `SetWalkTargetAwayFrom.entity`: away from the entity a memory holds.
pub fn walk_away_from_entity(mem: Mem, speed: f32, distance: i32, interrupt: bool) -> Box<dyn Task> {
    walk_away_from(mem, speed, distance, interrupt, |m, cx, mem| m.ai.mind.entity(mem).and_then(|id| cx.scene.get(id)).map(|e| e.pos))
}

/// `BabyFollowAdult.create(followRange, speed)`: a baby further than `range.0` from the
/// nearest adult it sees (but within `range.1 + 1`) walks up to it.
pub fn baby_follow_adult(range: (i32, i32), speed: f32) -> Box<dyn Task> {
    follow_adult(range, move |_| speed, Mem::NearestVisibleAdult, false)
}

/// `BabyFollowAdult.create(followRange, speedFunction)`.
pub fn baby_follow_adult_at(range: (i32, i32), speed: fn(&Mob) -> f32) -> Box<dyn Task> {
    follow_adult(range, speed, Mem::NearestVisibleAdult, false)
}

/// `BabyFollowAdult.create(followRange, speed, nearestVisibleType, targetEye)`: the same
/// after whom `who` remembers, up to their eyes for mobs that fly.
pub fn baby_follow(range: (i32, i32), speed: f32, who: Mem, eyes: bool) -> Box<dyn Task> {
    follow_adult(range, move |_| speed, who, eyes)
}

fn follow_adult(range: (i32, i32), speed: impl Fn(&Mob) -> f32 + Send + Sync + Clone + 'static, who: Mem, eyes: bool) -> Box<dyn Task> {
    let conds = [(who, Present), (Mem::LookTarget, Registered), (Mem::WalkTarget, Absent)];
    one_shot(&conds, move |m, cx| {
        if !m.is_baby() {
            return false;
        }
        let Some(adult) = m.ai.mind.entity(who).and_then(|id| cx.scene.get(id)) else { return false };
        let d = m.dist_sqr(adult.pos);
        let (far, near) = ((range.1 + 1) as f64, range.0 as f64);
        if d < far * far && d >= near * near {
            let to = Tracker::Entity { id: adult.id, eye: eyes, target_eye: eyes, at: adult.pos };
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(adult, true)));
            let speed = speed(m);
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(to, speed, range.0 - 1)));
            true
        } else {
            false
        }
    })
}

// ----- breeding -----

/// `AnimalMakeLove`: in love and seeing a partner in love, the two walk up to each other
/// and after three to five and a half seconds, within three blocks, have a baby.
#[derive(Clone)]
pub struct MakeLove {
    partner_type: u16,
    speed: f32,
    close_enough: i32,
    spawn_child_at: i64,
}

pub fn animal_make_love(partner_type: u16, speed: f32, close_enough: i32) -> Box<dyn Task> {
    timed(MakeLove::new(partner_type, speed, close_enough))
}

impl MakeLove {
    pub fn new(partner_type: u16, speed: f32, close_enough: i32) -> MakeLove {
        MakeLove { partner_type, speed, close_enough, spawn_child_at: 0 }
    }

    /// `findValidBreedPartner`.
    fn find_partner(&self, m: &mut Mob, cx: &Cx) -> Option<i32> {
        let ty = self.partner_type;
        sense::find_closest(m, cx, |m, e| e.ty == ty && m.b.can_mate(m, e) && !e.has(Ent::PANICKING))
    }

    fn walk_to_each_other(&self, m: &mut Mob, cx: &mut Cx, partner: &Ent) {
        lock_gaze_and_walk_to_each_other(m, cx, partner, self.speed, self.close_enough);
    }
}

/// `BehaviorUtils.lockGazeAndWalkToEachOther`: this mob's memories now, the partner's
/// when the tick's actions are applied.
pub fn lock_gaze_and_walk_to_each_other(m: &mut Mob, cx: &mut Cx, partner: &Ent, speed: f32, close_enough: i32) {
    set_walk_and_look(m, Tracker::entity(partner, true), speed, close_enough);
    let me = Tracker::Entity { id: m.id, eye: true, target_eye: false, at: m.pos };
    cx.push(Action::Remember { id: partner.id, mem: Mem::LookTarget, val: Some(Val::Look(me)), ttl: None });
    let walk = WalkTarget::new(me, speed, close_enough);
    cx.push(Action::Remember { id: partner.id, mem: Mem::WalkTarget, val: Some(Val::Walk(walk)), ttl: None });
}

/// `BehaviorUtils.throwItem`: an item leaves the hand (0.3 below the eyes) towards a spot.
pub fn throw_item(m: &Mob, cx: &mut Cx, stack: crate::game::ItemStack, target: [f64; 3]) {
    let speed = 0.3_f32 as f64;
    throw_item_with(m, cx, stack, target, [speed; 3], speed);
}

/// The same with `velocity` along each axis, from `below_eyes` under the eyes.
pub fn throw_item_with(m: &Mob, cx: &mut Cx, stack: crate::game::ItemStack, target: [f64; 3], velocity: [f64; 3], below_eyes: f64) {
    if stack.is_empty() {
        return;
    }
    let d = [target[0] - m.pos[0], target[1] - m.pos[1], target[2] - m.pos[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let vel = if len < 1.0e-5_f32 as f64 { [0.0; 3] } else { [0, 1, 2].map(|i| d[i] / len * velocity[i]) };
    cx.push(Action::TossItem { pos: [m.pos[0], m.eye()[1] - below_eyes, m.pos[2]], stack, vel, delay: 10, by: m.uuid });
}

impl Run for MakeLove {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::NearestVisibleLivingEntities, Present),
            (Mem::BreedTarget, Absent),
            (Mem::WalkTarget, Registered),
            (Mem::LookTarget, Registered),
            (Mem::IsPanicking, Absent),
        ]
    }
    fn duration(&self) -> (i32, i32) {
        (110, 110)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.in_love > 0 && self.find_partner(m, cx).is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(partner) = self.find_partner(m, cx).and_then(|id| cx.scene.get(id)) else { return };
        m.ai.mind.set(Mem::BreedTarget, Val::Entity(partner.id));
        cx.push(Action::Remember { id: partner.id, mem: Mem::BreedTarget, val: Some(Val::Entity(m.id)), ttl: None });
        self.walk_to_each_other(m, cx, partner);
        self.spawn_child_at = cx.tick as i64 + 60 + m.rng.int(50) as i64;
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(partner) = m.ai.mind.entity(Mem::BreedTarget).and_then(|id| cx.scene.get(id)).filter(|e| e.ty == self.partner_type) else {
            return false;
        };
        partner.alive() && m.b.can_mate(m, partner) && can_see(m, cx, partner.id) && cx.tick as i64 <= self.spawn_child_at && !partner.has(Ent::PANICKING)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(partner) = m.ai.mind.entity(Mem::BreedTarget).and_then(|id| cx.scene.get(id)) else { return };
        self.walk_to_each_other(m, cx, partner);
        if m.dist_sqr(partner.pos) < 9.0 && cx.tick as i64 >= self.spawn_child_at {
            cx.push(Action::Breed { id: m.id, partner: partner.id });
            m.ai.mind.erase(Mem::BreedTarget);
            cx.push(Action::Remember { id: partner.id, mem: Mem::BreedTarget, val: None, ttl: None });
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::BreedTarget);
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::LookTarget);
        self.spawn_child_at = 0;
    }
}

// ----- looking at, and walking up to, others -----

/// `SetEntityLookTarget.create(predicate, maxDist)`: with no LOOK_TARGET, look at the
/// nearest entity in sight within `max_dist` that passes the test (never its own rider).
pub fn look_at_entity_if(test: fn(&Ent) -> bool, max_dist: f32) -> Box<dyn Task> {
    let max_sqr = (max_dist * max_dist) as f64;
    one_shot(&[(Mem::LookTarget, Absent), (Mem::NearestVisibleLivingEntities, Present)], move |m, cx| {
        let me = m.id;
        let found = sense::find_closest(m, cx, |m, e| test(e) && m.dist_sqr(e.pos) <= max_sqr && e.vehicle != Some(me));
        let Some(t) = found.and_then(|id| cx.scene.get(id)) else { return false };
        look_at_entity(m, t);
        true
    })
}

/// `InteractWith.of(type, range, memory, speed, stopDistance)`: with no WALK_TARGET and
/// one of them in sight, the nearest within `range` becomes the memory's entity, and the
/// mob looks at it and walks up to it.
pub fn interact_with(test: fn(&Ent) -> bool, range: i32, mem: Mem, speed: f32, stop_distance: i32) -> Box<dyn Task> {
    interact_with_if(move |_, e| test(e), |_| true, range, mem, speed, stop_distance)
}

/// `InteractWith.of(type, range, selfFilter, targetFilter, memory, speed, stopDistance)`:
/// as `interact_with`, only when the mob passes `self_test`, and only with others that
/// pass `test` (which may look the other up in the scene).
pub fn interact_with_if(
    test: impl Fn(&Cx, &Ent) -> bool + Send + Sync + Clone + 'static,
    self_test: impl Fn(&Mob) -> bool + Send + Sync + Clone + 'static,
    range: i32,
    mem: Mem,
    speed: f32,
    stop_distance: i32,
) -> Box<dyn Task> {
    let range_sqr = (range * range) as f64;
    one_shot(&[(mem, Registered), (Mem::LookTarget, Registered), (Mem::WalkTarget, Absent), (Mem::NearestVisibleLivingEntities, Present)], move |m, cx| {
        // `entities.contains(isTargetValid)`: one in sight, however far.
        if !self_test(m) || sense::find_closest(m, cx, |_, e| test(cx, e)).is_none() {
            return false;
        }
        let found = sense::find_closest(m, cx, |m, e| m.dist_sqr(e.pos) <= range_sqr && test(cx, e));
        if let Some(t) = found.and_then(|id| cx.scene.get(id)) {
            m.ai.mind.set(mem, Val::Entity(t.id));
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(t, true)));
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(t, false), speed, stop_distance)));
        }
        true
    })
}

/// `SetLookAndInteract.create(type, range)`: with no INTERACTION_TARGET, the nearest of
/// them in sight within `range` becomes it, and the mob looks at it.
pub fn set_look_and_interact(test: fn(&Ent) -> bool, range: i32) -> Box<dyn Task> {
    let range_sqr = (range * range) as f64;
    one_shot(&[(Mem::LookTarget, Registered), (Mem::InteractionTarget, Absent), (Mem::NearestVisibleLivingEntities, Present)], move |m, cx| {
        let found = sense::find_closest(m, cx, |m, e| m.dist_sqr(e.pos) <= range_sqr && test(e));
        let Some(t) = found.and_then(|id| cx.scene.get(id)) else { return false };
        m.ai.mind.set(Mem::InteractionTarget, Val::Entity(t.id));
        look_at_entity(m, t);
        true
    })
}

// ----- anger -----

/// `BehaviorUtils.getLivingEntityFromUUIDMemory`: the living entity whose UUID a memory
/// holds, if it is in this world.
pub fn living_by_uuid_memory<'a>(m: &Mob, cx: &'a Cx, mem: Mem) -> Option<&'a Ent> {
    m.ai.mind.uuid(mem).and_then(|u| cx.scene.by_uuid(u)).filter(|e| e.living())
}

/// `StopBeingAngryIfTargetDead.create()`: forget ANGRY_AT once the one it names is dead (a
/// player only with the forgive_dead_players rule).
pub fn stop_being_angry_if_target_dead() -> Box<dyn Task> {
    one_shot(&[(Mem::AngryAt, Present)], |m, cx| {
        if living_by_uuid_memory(m, cx, Mem::AngryAt).is_some_and(|t| !t.alive() && (!t.player || cx.forgive_dead_players)) {
            m.ai.mind.erase(Mem::AngryAt);
        }
        true
    })
}

// ----- home -----

/// `BlockPos.closerToCenterThan(pos, distance)`.
pub fn closer_to_center(block: [i32; 3], p: [f64; 3], distance: f64) -> bool {
    let d: f64 = (0..3).map(|i| (block[i] as f64 + 0.5 - p[i]).powi(2)).sum();
    d < distance * distance
}

/// The block a `GlobalPos` memory holds, if it is in this dimension and within
/// `max_dist` of the mob.
fn poi_in_reach(m: &Mob, cx: &Cx, mem: Mem, max_dist: i32) -> Option<[i32; 3]> {
    let (dim, p) = m.ai.mind.global(mem)?;
    (dim == cx.dim.name && closer_to_center(p, m.pos, max_dist as f64)).then_some(p)
}

/// `StrollAroundPoi.create(memory, speed, maxDistanceFromPoi)`: within `max_dist` of the
/// place, pick a random spot on land (8 around, 6 up or down) every nine seconds.
pub fn stroll_around_poi(mem: Mem, speed: f32, max_dist: i32) -> Box<dyn Task> {
    let mut next_ok = 0i64;
    one_shot(&[(Mem::WalkTarget, Registered), (mem, Present)], move |m, cx| {
        if poi_in_reach(m, cx, mem, max_dist).is_none() {
            return false;
        }
        let now = cx.tick as i64;
        if now > next_ok {
            let w = pos::land_pos(m, cx, 8, 6).map(|p| Val::Walk(WalkTarget::point(p, speed, 1)));
            m.ai.mind.set_opt(Mem::WalkTarget, w);
            next_ok = now + 180;
        }
        true
    })
}

/// `StrollToPoi.create(memory, speed, closeEnough, maxDistanceFromPoi)`: within `max_dist`
/// of the place, walk back to it every four seconds.
pub fn stroll_to_poi(mem: Mem, speed: f32, close_enough: i32, max_dist: i32) -> Box<dyn Task> {
    let mut next_ok = 0i64;
    one_shot(&[(Mem::WalkTarget, Registered), (mem, Present)], move |m, cx| {
        let Some(p) = poi_in_reach(m, cx, mem, max_dist) else { return false };
        let now = cx.tick as i64;
        if now > next_ok {
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(p), speed, close_enough)));
            next_ok = now + 80;
        }
        true
    })
}

// ----- doors -----

static MOB_DOORS: BlockTag = BlockTag::new("mob_interactable_doors");

/// A door mobs can open (`state.is(MOB_INTERACTABLE_DOORS, block instanceof DoorBlock)`),
/// and whether it stands open.
pub(crate) fn mob_door_at(cx: &Cx, p: [i32; 3]) -> Option<bool> {
    let reg = registry();
    let state = cx.view.block(p[0], p[1], p[2]);
    let block = reg.block_index(state);
    (MOB_DOORS.has(block) && crate::data::items::block_extra(block).class == "DoorBlock").then(|| reg.prop(state, "open") == Some("true"))
}

/// The node a walking mob comes from and the one it heads for (`Path.getPreviousNode`,
/// `getNextNode`), once its path is under way.
fn path_step(path: Option<&Path>) -> Option<([i32; 3], [i32; 3])> {
    let p = path.filter(|p| p.next > 0 && !p.done())?;
    let (from, to) = (&p.nodes[p.next - 1], &p.nodes[p.next]);
    Some(([from.x, from.y, from.z], [to.x, to.y, to.z]))
}

/// `InteractWithDoor.isMobComingThroughDoor`: the mob walks a path whose last or next node
/// is the door.
pub fn coming_through_door(o: &Mob, door: [i32; 3]) -> bool {
    o.ai.mind.has(Mem::Path) && path_step(o.ai.nav.path.as_ref()).is_some_and(|(from, to)| from == door || to == door)
}

/// `InteractWithDoor.closeDoorsThatIHaveOpenedOrPassedThrough`: every remembered door the
/// mob is not walking through is forgotten, and shut if it is within three blocks, still
/// open and no other mob of its type is on its way through (the sim checks that when it
/// applies the action).
pub fn close_doors_passed(m: &Mob, cx: &mut Cx, from: Option<[i32; 3]>, to: Option<[i32; 3]>, doors: &mut Vec<[i32; 3]>) {
    doors.retain(|&door| {
        if from == Some(door) || to == Some(door) {
            return true;
        }
        if closer_to_center(door, m.pos, 3.0) && mob_door_at(cx, door) == Some(true) {
            cx.push(Action::Door { id: m.id, pos: door, open: false, unless_used: true });
        }
        false
    });
}

/// `InteractWithDoor.create()`: a mob on a path opens the door it comes from or heads
/// for, remembers it, and shuts the doors it has left behind. It looks again at once
/// while it stays on the same node, and only after a second when the node changed.
pub fn interact_with_door() -> Box<dyn Task> {
    let mut last_checked: Option<[i32; 3]> = None;
    let mut cooldown = 0;
    one_shot(&[(Mem::Path, Present), (Mem::DoorsToClose, Registered), (Mem::NearestLivingEntities, Registered)], move |m, cx| {
        let Some((from, to)) = path_step(goals::nav_of(m).path.as_ref()) else { return false };
        if last_checked == Some(to) {
            cooldown = 20;
        } else {
            cooldown -= 1;
            if cooldown > 0 {
                return false;
            }
        }
        last_checked = Some(to);
        let mut doors = match m.ai.mind.take(Mem::DoorsToClose) {
            Some((Val::Blocks(list), _)) => Some(list),
            _ => None,
        };
        let mut remember = |door: [i32; 3]| {
            let list = doors.get_or_insert_with(Vec::new);
            if !list.contains(&door) {
                list.push(door);
            }
        };
        if let Some(open) = mob_door_at(cx, from) {
            if !open {
                cx.push(Action::Door { id: m.id, pos: from, open: true, unless_used: false });
            }
            remember(from);
        }
        if mob_door_at(cx, to) == Some(false) {
            cx.push(Action::Door { id: m.id, pos: to, open: true, unless_used: false });
            remember(to);
        }
        if let Some(mut list) = doors {
            close_doors_passed(m, cx, Some(from), Some(to), &mut list);
            m.ai.mind.set(Mem::DoorsToClose, Val::Blocks(list));
        }
        true
    })
}

// ----- dropped items -----

/// `GoToWantedItem.create(predicate, speed, interruptOngoingWalk, maxDist)`: walk up to (and
/// look at) the NEAREST_VISIBLE_WANTED_ITEM while it is within `max_dist` and the mob picks
/// things up.
pub fn go_to_wanted_item(can: fn(&Mob) -> bool, speed: f32, interrupt: bool, max_dist: i32) -> Box<dyn Task> {
    let walk = if interrupt { Registered } else { Absent };
    let max_sqr = (max_dist * max_dist) as f64;
    one_shot(&[(Mem::LookTarget, Registered), (Mem::WalkTarget, walk), (Mem::NearestVisibleWantedItem, Present), (Mem::ItemPickupCooldownTicks, Registered)], move |m, cx| {
        let Some(item) = m.ai.mind.entity(Mem::NearestVisibleWantedItem).and_then(|id| cx.scene.item(id)) else { return false };
        if m.ai.mind.has(Mem::ItemPickupCooldownTicks) || !can(m) || m.dist_sqr(item.pos) >= max_sqr || !cx.view.border().contains(item.pos[0].floor(), item.pos[2].floor()) || !m.b.can_pick_up_loot(m) {
            return false;
        }
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::item(item, true)));
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::item(item, false), speed, 0)));
        true
    })
}

// ----- memories -----

/// `CopyMemoryWithExpiry.create(predicate, source, target, duration)`: while the target
/// memory is empty and the test holds, it takes the source's value for a random while
/// (`duration` ticks, both ends included).
pub fn copy_memory_with_expiry(mut test: impl FnMut(&mut Mob, &Cx) -> bool + Send + Sync + Clone + 'static, from: Mem, to: Mem, duration: (i32, i32)) -> Box<dyn Task> {
    one_shot(&[(from, Present), (to, Absent)], move |m, cx| {
        if !test(m, cx) {
            return false;
        }
        let Some(v) = m.ai.mind.get(from).cloned() else { return false };
        let ttl = m.rng.range(duration.0, duration.1) as i64;
        m.ai.mind.set_for(to, v, ttl);
        true
    })
}

/// `SetEntityLookTargetSometimes.Ticker`: true once, then again every `interval` ticks
/// (a random count, both ends included) that it is asked.
#[derive(Clone)]
pub struct Ticker {
    interval: (i32, i32),
    left: i32,
}

impl Ticker {
    pub fn new(interval: (i32, i32)) -> Ticker {
        Ticker { interval, left: 0 }
    }
    /// The first call only starts the count; then true once every `interval` calls.
    pub fn tick_down_and_check(&mut self, m: &mut Mob) -> bool {
        if self.left == 0 {
            self.left = m.rng.range(self.interval.0, self.interval.1) - 1;
            false
        } else {
            self.left -= 1;
            self.left == 0
        }
    }
}

// ----- places -----

/// `GoToTargetLocation.create(memory, closeEnough, speed)`: with nothing to attack and
/// nowhere to go, walk to a block next to the one a memory holds unless already that close.
pub fn go_to_target_location(mem: Mem, close_enough: i32, speed: f32) -> Box<dyn Task> {
    one_shot(&[(mem, Present), (Mem::AttackTarget, Absent), (Mem::WalkTarget, Absent), (Mem::LookTarget, Registered)], move |m, _cx| {
        let Some(at) = m.ai.mind.pos(mem) else { return false };
        let me = m.block_pos();
        let d2: i64 = (0..3).map(|i| ((at[i] - me[i]) as i64).pow(2)).sum();
        if d2 >= (close_enough * close_enough) as i64 {
            let near = [at[0] + m.rng.int(3) - 1, at[1], at[2] + m.rng.int(3) - 1];
            set_walk_and_look(m, Tracker::block(near), speed, close_enough);
        }
        true
    })
}

// ----- ranged fighting -----

/// `BackUpIfTooClose.create(tooClose, strafeSpeed)`: standing still with the ATTACK_TARGET
/// in sight closer than `too_close`, step back from it while looking at it.
pub fn back_up_if_too_close(too_close: i32, strafe_speed: f32) -> Box<dyn Task> {
    let close_sqr = (too_close * too_close) as f64;
    one_shot(&[(Mem::WalkTarget, Absent), (Mem::LookTarget, Registered), (Mem::AttackTarget, Present), (Mem::NearestVisibleLivingEntities, Present)], move |m, cx| {
        let Some(t) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else { return false };
        if m.dist_sqr(t.pos) < close_sqr && sense::visible(m, cx, t.id) {
            look_at_entity(m, t);
            m.ai.mover.strafe(-strafe_speed, 0.0);
            // `Mth.rotateIfNecessary(yRot, yHeadRot, 0)`: the body turns where the head looks.
            m.yaw = m.head_yaw;
            true
        } else {
            false
        }
    })
}

/// Where a `CrossbowAttack` is in its loop.
#[derive(Clone, Copy, PartialEq)]
enum Crossbow {
    Uncharged,
    Charging,
    Charged,
    ReadyToAttack,
}

/// Vanilla `CrossbowAttack`: with the ATTACK_TARGET in sight and in range, load the
/// crossbow (a second and a quarter), wait one to two seconds, shoot, and again.
#[derive(Clone)]
pub struct CrossbowAttack {
    delay: i32,
    state: Crossbow,
    start_sound: bool,
    mid_sound: bool,
}

pub fn crossbow_attack() -> Box<dyn Task> {
    timed(CrossbowAttack { delay: 0, state: Crossbow::Uncharged, start_sound: false, mid_sound: false })
}

impl Run for CrossbowAttack {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Registered), (Mem::AttackTarget, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (1200, 1200)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else { return false };
        crossbow::hand(m).is_some() && can_see(m, cx, t.id) && within_attack_range(m, t, 0)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::AttackTarget) && self.can_start(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else { return };
        look_at_entity(m, t);
        let b = m.b;
        match self.state {
            Crossbow::Uncharged => {
                if let Some(s) = crossbow::hand(m) {
                    m.start_using_item(s);
                }
                self.state = Crossbow::Charging;
                b.set_charging_crossbow(m, true);
            }
            Crossbow::Charging => {
                if !m.is_using_item() {
                    self.state = Crossbow::Uncharged;
                }
                let pulled = m.ticks_using_item();
                let Some(s) = m.using.map(|u| u.slot) else { return };
                let cb = m.equipment[s].clone();
                let full = crossbow::charge_ticks(&cb, &mut || m.rng.float());
                crossbow::loading_sounds(m, cx, &cb, pulled, full, &mut self.start_sound, &mut self.mid_sound);
                if pulled >= full {
                    // `releaseUsingItem`.
                    crossbow::load(m, cx, s);
                    m.stop_using_item();
                    self.state = Crossbow::Charged;
                    self.delay = 20 + m.rng.int(20);
                    b.set_charging_crossbow(m, false);
                }
            }
            Crossbow::Charged => {
                self.delay -= 1;
                if self.delay == 0 {
                    self.state = Crossbow::ReadyToAttack;
                }
            }
            Crossbow::ReadyToAttack => {
                b.perform_ranged_attack(m, cx, t.id, 1.0);
                self.state = Crossbow::Uncharged;
            }
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if m.is_using_item() {
            m.stop_using_item();
        }
        if crossbow::hand(m).is_some() {
            // (Vanilla also means to unload the crossbow here, but empties the item in use,
            // which is none by now: a loaded crossbow stays loaded.)
            let b = m.b;
            b.set_charging_crossbow(m, false);
        }
    }
}

// ----- riding -----

/// `Mount.create(speed)`: walk up to the RIDE_TARGET and get on once within a block.
pub fn mount(speed: f32) -> Box<dyn Task> {
    one_shot(&[(Mem::LookTarget, Registered), (Mem::WalkTarget, Absent), (Mem::RideTarget, Present)], move |m, cx| {
        if m.vehicle.is_some() {
            return false;
        }
        let Some(t) = m.ai.mind.entity(Mem::RideTarget).and_then(|id| cx.scene.get(id)) else { return false };
        if m.dist_sqr(t.pos) < 1.0 {
            cx.push(Action::Mount { passenger: m.id, vehicle: t.id, force: false });
        } else {
            look_at_entity(m, t);
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(t, false), speed, 1)));
        }
        true
    })
}

/// `DismountOrSkipMounting.create(maxDist, dontRideIf)`: get off (and forget the
/// RIDE_TARGET) when the vehicle is dead, further than `max_dist`, or `dont_ride_if` says so.
pub fn dismount_or_skip_mounting(max_dist: i32, dont_ride_if: fn(&Mob, &Cx, &Ent) -> bool) -> Box<dyn Task> {
    let max_sqr = (max_dist * max_dist) as f64;
    one_shot(&[(Mem::RideTarget, Registered)], move |m, cx| {
        let target = m.ai.mind.entity(Mem::RideTarget);
        if m.vehicle.is_none() && target.is_none() {
            return false;
        }
        let vehicle = m.vehicle.or(target).and_then(|id| cx.scene.get(id));
        if vehicle.is_some_and(|v| v.alive() && m.dist_sqr(v.pos) < max_sqr && !dont_ride_if(m, cx, v)) {
            return false;
        }
        if m.vehicle.is_some() {
            cx.push(Action::Dismount { id: m.id });
        }
        m.ai.mind.erase(Mem::RideTarget);
        true
    })
}

// ----- celebrating -----

/// `StartCelebratingIfTargetDead.create(duration, dancePredicate)`: when the ATTACK_TARGET
/// lies dead, remember where for `duration` ticks (CELEBRATE_LOCATION), dance if the
/// predicate says so, and let go of the target (a player only with forgive_dead_players).
pub fn start_celebrating_if_target_dead(duration: i64, dance: fn(&Mob, &Cx, &Ent) -> bool) -> Box<dyn Task> {
    one_shot(&[(Mem::AttackTarget, Present), (Mem::AngryAt, Registered), (Mem::CelebrateLocation, Absent), (Mem::Dancing, Registered)], move |m, cx| {
        let Some(t) = m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id)) else { return false };
        if t.alive() {
            return false;
        }
        if dance(m, cx, t) {
            m.ai.mind.set_for(Mem::Dancing, Val::Bool(true), duration);
        }
        m.ai.mind.set_for(Mem::CelebrateLocation, Val::Pos(super::memory::block_of(t.pos)), duration);
        if !t.player || cx.forgive_dead_players {
            m.ai.mind.erase(Mem::AttackTarget);
            m.ai.mind.erase(Mem::AngryAt);
        }
        true
    })
}
