//! Attack and flee goals: `MeleeAttackGoal`, `LeapAtTargetGoal`, `AvoidEntityGoal`.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::path::Path;
use super::super::scene::Ent;
use super::super::{Action, Cx, Mob};
use super::{Targeting, line_of_sight, nav, nav_of, pos};
use crate::goal_any;

/// `Mob.DEFAULT_ATTACK_REACH`.
pub const DEFAULT_ATTACK_REACH: f64 = 0.8282842712474619; // sqrt(2.04f) - 0.6f

/// `Mob.isWithinMeleeAttackRange`: close enough, and with a spear not too close.
pub fn within_melee_range(m: &Mob, t: &Ent) -> bool {
    let b = m.attack_box();
    if let Some(range) = m.equipment[super::super::slot::MAINHAND].attack_range() {
        let (near, far) = range.of_mob();
        return b.inflate(far, 0.0, far).intersects(&t.bb) && !b.inflate(near, 0.0, near).intersects(&t.bb);
    }
    let attack = super::super::super::physics::Aabb { min: [b.min[0] - DEFAULT_ATTACK_REACH, b.min[1], b.min[2] - DEFAULT_ATTACK_REACH], max: [b.max[0] + DEFAULT_ATTACK_REACH, b.max[1], b.max[2] + DEFAULT_ATTACK_REACH] };
    attack.intersects(&t.bb)
}

/// `MeleeAttackGoal`: chase the target and hit it when close enough.
pub struct MeleeAttack {
    pub speed: f64,
    /// `followingTargetEvenIfNotSeen`.
    pub follow_unseen: bool,
    pub interval: i32,
    path: Option<Path>,
    pathed: [f64; 3],
    recalc: i32,
    next_attack: i32,
    last_can_use: u64,
    /// `ZombieAttackGoal.raiseArmTicks` (zombies raise their arms just before a hit).
    raise_arms: Option<i32>,
    /// `SpiderAttackGoal`: not while carrying a rider, and bright light may end the chase.
    spider: bool,
    /// An extra test for using and keeping the goal (`DrownedAttackGoal.okTarget`).
    only_if: Option<fn(&Mob, &Cx) -> bool>,
    /// Asked before anything else in `canUse`, and only there (`FoxMeleeAttackGoal`).
    start_if: Option<fn(&Mob) -> bool>,
    /// A subclass's `checkAndPerformAttack`.
    perform: Option<fn(&mut MeleeAttack, &mut Mob, &mut Cx, &Ent)>,
    /// What a subclass adds to `start` and `stop`.
    on_start: Option<fn(&mut Mob)>,
    on_stop: Option<fn(&mut Mob)>,
}

crate::clone_fields!(MeleeAttack {
    speed, follow_unseen, interval, path, pathed, recalc, next_attack, last_can_use, raise_arms, spider, only_if, start_if, perform, on_start,
    on_stop,
});

impl MeleeAttack {
    pub fn new(speed: f64, follow_unseen: bool) -> MeleeAttack {
        MeleeAttack {
            speed,
            follow_unseen,
            interval: 20,
            path: None,
            pathed: [0.0; 3],
            recalc: 0,
            next_attack: 0,
            last_can_use: 0,
            raise_arms: None,
            spider: false,
            only_if: None,
            start_if: None,
            perform: None,
            on_start: None,
            on_stop: None,
        }
    }
    pub fn start_if(mut self, f: fn(&Mob) -> bool) -> MeleeAttack {
        self.start_if = Some(f);
        self
    }
    pub fn perform(mut self, f: fn(&mut MeleeAttack, &mut Mob, &mut Cx, &Ent)) -> MeleeAttack {
        self.perform = Some(f);
        self
    }
    pub fn on_start(mut self, f: fn(&mut Mob)) -> MeleeAttack {
        self.on_start = Some(f);
        self
    }
    pub fn on_stop(mut self, f: fn(&mut Mob)) -> MeleeAttack {
        self.on_stop = Some(f);
        self
    }

    /// Only while this holds too (checked after the goal's own tests, as subclasses do).
    pub fn only_if(mut self, f: fn(&Mob, &Cx) -> bool) -> MeleeAttack {
        self.only_if = Some(f);
        self
    }

    /// `SpiderAttackGoal`: a spider with a rider leaves the fighting to it, and in bright
    /// light gives up the chase one tick in a hundred.
    pub fn spider(mut self) -> MeleeAttack {
        self.spider = true;
        self
    }

    /// `ZombieAttackGoal`: the mob is aggressive (arms raised) only from 5 ticks after the
    /// goal started, while the next hit is less than half an interval away.
    pub fn zombie_arms(mut self) -> MeleeAttack {
        self.raise_arms = Some(0);
        self
    }

    /// `MeleeAttackGoal.canContinueToUse`.
    fn can_continue_base(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.spider && m.light_value(cx) >= 0.5 && m.rng.int(100) == 0 {
            m.set_target(None);
            return false;
        }
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)) else { return false };
        if !t.alive() {
            return false;
        }
        if !self.follow_unseen {
            return !nav_of(m).done();
        }
        let bp = [t.pos[0].floor() as i32, t.pos[1].floor() as i32, t.pos[2].floor() as i32];
        m.within_home(bp) && !(t.player && (t.has(Ent::SPECTATOR) || t.has(Ent::CREATIVE)))
    }

    /// `resetAttackCooldown`.
    pub fn reset_cooldown(&mut self) {
        self.next_attack = adjusted(self, self.interval);
    }
    /// `getTicksUntilNextAttack`.
    pub fn ticks_until_next(&self) -> i32 {
        self.next_attack
    }
    /// `canPerformAttack`.
    pub fn can_perform(&self, m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
        self.next_attack <= 0 && within_melee_range(m, t) && line_of_sight(m, cx, t)
    }

    /// `checkAndPerformAttack`.
    fn attack(&mut self, m: &mut Mob, cx: &mut Cx, t: &Ent) {
        if let Some(f) = self.perform {
            return f(self, m, cx, t);
        }
        if self.can_perform(m, cx, t) {
            self.reset_cooldown();
            cx.push(Action::Swing { id: m.id, offhand: false });
            let b = m.b;
            b.do_hurt_target(m, cx, t.id);
        }
    }
}

impl Goal for MeleeAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.start_if.is_some_and(|f| !f(m)) {
            return false;
        }
        // Vanilla subtracts as longs; game time can be below the last check after /time.
        if cx.tick.wrapping_sub(self.last_can_use) < 20 && cx.tick >= self.last_can_use {
            return false;
        }
        self.last_can_use = cx.tick;
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return false };
        if !t.alive() {
            return false;
        }
        let tp = t.pos;
        self.path = nav(m, |n, m| n.create_path_to_entity(m, cx, tp, 0));
        (self.path.is_some() || within_melee_range(m, &t)) && !(self.spider && !m.passengers.is_empty()) && self.only_if.is_none_or(|f| f(m, cx))
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_continue_base(m, cx) && self.only_if.is_none_or(|f| f(m, cx))
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (p, s) = (self.path.take(), self.speed);
        nav(m, |n, m| n.move_along(m, cx, p, s));
        m.set_aggressive(true);
        self.recalc = 0;
        self.next_attack = 0;
        if self.raise_arms.is_some() {
            self.raise_arms = Some(0);
        }
        if let Some(f) = self.on_start {
            f(m);
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        let t = m.target.and_then(|id| cx.scene.get(id));
        // EntitySelector.NO_CREATIVE_OR_SPECTATOR fails for null too.
        if t.is_none_or(|t| t.has(Ent::SPECTATOR) || t.has(Ent::CREATIVE)) {
            m.set_target(None);
        }
        m.set_aggressive(false);
        nav_of(m).stop();
        if let Some(f) = self.on_stop {
            f(m);
        }
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        m.ai.look.set_with(t.eye(), 30.0, 30.0);
        self.recalc = (self.recalc - 1).max(0);
        if (self.follow_unseen || line_of_sight(m, cx, &t))
            && self.recalc <= 0
            && (self.pathed == [0.0; 3] || t.dist_sqr(self.pathed) >= 1.0 || m.rng.float() < 0.05)
        {
            self.pathed = t.pos;
            self.recalc = 4 + m.rng.int(7);
            let d = m.dist_sqr(t.pos);
            if d > 1024.0 {
                self.recalc += 10;
            } else if d > 256.0 {
                self.recalc += 5;
            }
            let (tp, s) = (t.pos, self.speed);
            let ok = nav(m, |n, m| {
                // (`moveTo(target, 0, speed)`: without a new path, as in the air, the old one stays.)
                let p = n.create_path_to_entity(m, cx, tp, 0);
                p.is_some() && n.move_along(m, cx, p, s)
            });
            if !ok {
                self.recalc += 15;
            }
            self.recalc = adjusted(self, self.recalc);
        }
        self.next_attack = (self.next_attack - 1).max(0);
        self.attack(m, cx, &t);
        if let Some(r) = &mut self.raise_arms {
            *r += 1;
            let up = *r >= 5 && self.next_attack < adjusted(self, self.interval) / 2;
            m.set_aggressive(up);
        }
    }
    goal_any!();
}

/// `LeapAtTargetGoal`: jump at a target 2 to 4 blocks away.
#[derive(Clone)]
pub struct LeapAtTarget {
    pub yd: f32,
    target: [f64; 3],
}

impl LeapAtTarget {
    pub fn new(yd: f32) -> LeapAtTarget {
        LeapAtTarget { yd, target: [0.0; 3] }
    }
}

impl Goal for LeapAtTarget {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.has_controlling_passenger() {
            return false;
        }
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)) else { return false };
        self.target = t.pos;
        let d = m.dist_sqr(t.pos);
        if !(4.0..=16.0).contains(&d) {
            return false;
        }
        m.on_ground && m.rng.int(reduced(5)) == 0
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.on_ground
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        let v = m.vel;
        let mut d = [self.target[0] - m.pos[0], 0.0, self.target[2] - m.pos[2]];
        let l = d[0] * d[0] + d[2] * d[2];
        if l > 1.0e-7 {
            let n = l.sqrt();
            d = [d[0] / n * 0.4 + v[0] * 0.2, 0.0, d[2] / n * 0.4 + v[2] * 0.2];
        }
        m.vel = [d[0], self.yd as f64, d[2]];
    }
    goal_any!();
}

/// `AvoidEntityGoal`: run from the nearest entity a test picks.
pub struct AvoidEntity {
    pub kind: fn(&Mob, &Cx, &Ent) -> bool,
    pub max_dist: f32,
    pub walk: f64,
    pub sprint: f64,
    /// Drop the mob's target while fleeing (`WolfAvoidEntityGoal`).
    pub clear_target: bool,
    /// Only while this holds: untamed (`CatAvoidEntityGoal`), not trusting
    /// (`OcelotAvoidEntityGoal`).
    pub only_if: Option<fn(&Mob) -> bool>,
    /// Asked only when the goal would start (`PandaAvoidGoal`, `RabbitAvoidEntityGoal`).
    pub start_if: Option<fn(&Mob) -> bool>,
    kinds: Kinds,
    avoid: Option<i32>,
    path: Option<Path>,
}

crate::clone_fields!(AvoidEntity {
    kind, max_dist, walk, sprint, clear_target, only_if, start_if, kinds, avoid, path,
});

impl AvoidEntity {
    pub fn new(kind: fn(&Mob, &Cx, &Ent) -> bool, max_dist: f32, walk: f64, sprint: f64) -> AvoidEntity {
        AvoidEntity { kind, max_dist, walk, sprint, clear_target: false, only_if: None, start_if: None, kinds: Kinds::Any, avoid: None, path: None }
    }
    /// Whom `kind` can mean at all, by type: others are not even looked at.
    pub fn only(mut self, kinds: Kinds) -> Self {
        self.kinds = kinds;
        self
    }
    pub fn clearing_target(mut self) -> Self {
        self.clear_target = true;
        self
    }
    pub fn untamed_only(self) -> Self {
        self.only_if(|m| !m.tame())
    }
    pub fn only_if(mut self, f: fn(&Mob) -> bool) -> Self {
        self.only_if = Some(f);
        self
    }
    pub fn start_if(mut self, f: fn(&Mob) -> bool) -> Self {
        self.start_if = Some(f);
        self
    }
    fn allowed(&self, m: &Mob) -> bool {
        self.only_if.is_none_or(|f| f(m))
    }
    pub fn avoiding(&self) -> Option<i32> {
        self.avoid
    }
}

impl Goal for AvoidEntity {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !self.allowed(m) || self.start_if.is_some_and(|f| !f(m)) {
            return false;
        }
        let d = self.max_dist as f64;
        let area = m.bb().inflate(d, 3.0, d);
        let cond = Targeting::combat().range(d);
        #[cfg(test)]
        cx.scene.check_kinds(&area, self.kinds, |e| (self.kind)(m, cx, e));
        let mut cands: Vec<(f64, Ent)> = cx
            .scene
            .search(&area, self.kinds)
            .filter(|e| e.id != m.id && !e.has(Ent::CREATIVE) && !e.has(Ent::SPECTATOR) && (self.kind)(m, cx, e))
            .map(|e| (e.dist_sqr(m.pos), e.clone()))
            .collect();
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.avoid = None;
        let mut found = None;
        for (_, e) in cands {
            if cond.test(m, cx, &e) {
                found = Some(e);
                break;
            }
        }
        let Some(t) = found else { return false };
        self.avoid = Some(t.id);
        let Some(p) = pos::default_away(m, cx, 16, 7, t.pos) else { return false };
        if t.dist_sqr(p) < t.dist_sqr(m.pos) {
            return false;
        }
        let bp = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        self.path = nav(m, |n, m| n.create_path(m, cx, bp, 0));
        self.path.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        self.allowed(m) && !nav_of(m).done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if self.clear_target {
            m.set_target(None);
        }
        let (p, s) = (self.path.take(), self.walk);
        nav(m, |n, m| n.move_along(m, cx, p, s));
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.avoid = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if self.clear_target {
            m.set_target(None);
        }
        let close = self.avoid.and_then(|id| cx.scene.get(id)).is_some_and(|t| m.dist_sqr(t.pos) < 49.0);
        nav_of(m).speed = if close { self.sprint } else { self.walk };
    }
    goal_any!();
}


/// `OcelotAttackGoal`: cats and ocelots stalk their target, sprint in close and bite.
#[derive(Clone)]
pub struct OcelotAttack {
    target: Option<i32>,
    attack_time: i32,
}

impl OcelotAttack {
    pub fn new() -> OcelotAttack {
        OcelotAttack { target: None, attack_time: 0 }
    }
}

impl Goal for OcelotAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        if m.target.is_none() {
            return false;
        }
        self.target = m.target;
        true
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = self.target.and_then(|id| cx.scene.get(id)) else { return false };
        if !t.alive() {
            return false;
        }
        if m.dist_sqr(t.pos) > 225.0 {
            return false;
        }
        !nav_of(m).done() || self.can_use(m, cx)
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.target = None;
        nav_of(m).stop();
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = self.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        m.ai.look.set_with(t.eye(), 30.0, 30.0);
        let w = m.width() * 2.0;
        let melee = w * w;
        let d = m.dist_sqr(t.pos);
        let speed = if d > melee && d < 16.0 {
            1.33
        } else if d < 225.0 {
            0.6
        } else {
            0.8
        };
        nav(m, |n, m| n.move_to_entity(m, cx, t.pos, speed));
        self.attack_time = (self.attack_time - 1).max(0);
        if d <= melee && self.attack_time <= 0 {
            self.attack_time = 20;
            let b = m.b;
            b.do_hurt_target(m, cx, t.id);
        }
    }
    goal_any!();
}
