//! Target goals (vanilla `net.minecraft.world.entity.ai.goal.target`): who a mob decides to
//! attack. They only set `Mob.target`; attack goals (melee, ranged) act on it.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, flag, reduced};
use super::super::scene::Ent;
use super::super::types_gen::attr;
use super::super::{Action, Cx, Mob};
use super::{Targeting, line_of_sight, nav};
use crate::game::physics::Aabb;
use crate::goal_any;

/// `TargetGoal`: the shared keep-going test and the reach check.
#[derive(Clone, Copy, Debug)]
pub struct TargetBase {
    pub must_see: bool,
    pub must_reach: bool,
    reach_cache: u8,
    reach_cache_time: i32,
    unseen_ticks: i32,
    pub unseen_memory: i32,
    /// `targetMob`: kept while the mob's own target is cleared.
    target_mob: Option<i32>,
    /// `getFollowDistance` as a part of the mob's follow range (llamas see wolves from a
    /// quarter of it, polar bears guarding a cub from half).
    pub range_scale: f64,
}

impl TargetBase {
    pub fn new(must_see: bool, must_reach: bool) -> TargetBase {
        TargetBase { must_see, must_reach, reach_cache: 0, reach_cache_time: 0, unseen_ticks: 0, unseen_memory: 60, target_mob: None, range_scale: 1.0 }
    }

    /// `TargetGoal.canContinueToUse`.
    pub fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(id) = m.target.or(self.target_mob) else { return false };
        let Some(t) = cx.scene.get(id).cloned() else { return false };
        if !super::can_attack(m, cx, &t) {
            return false;
        }
        if t.team.is_some() && cx.scene.team_of(m) == t.team {
            return false;
        }
        let within = follow_distance(m) * self.range_scale;
        if m.dist_sqr(t.pos) > within * within {
            return false;
        }
        if self.must_see {
            if line_of_sight(m, cx, &t) {
                self.unseen_ticks = 0;
            } else {
                self.unseen_ticks += 1;
                if self.unseen_ticks > reduced(self.unseen_memory) {
                    return false;
                }
            }
        }
        m.set_target(Some(id));
        true
    }

    pub fn start(&mut self) {
        self.reach_cache = 0;
        self.reach_cache_time = 0;
        self.unseen_ticks = 0;
    }

    pub fn stop(&mut self, m: &mut Mob) {
        m.set_target(None);
        self.target_mob = None;
    }

    /// `TargetGoal.canAttack`.
    pub fn can_attack(&mut self, m: &mut Mob, cx: &mut Cx, t: &Ent, cond: Targeting) -> bool {
        if !cond.test(m, cx, t) {
            return false;
        }
        if !m.within_home(block_of(t.pos)) {
            return false;
        }
        if self.must_reach {
            self.reach_cache_time -= 1;
            if self.reach_cache_time <= 0 {
                self.reach_cache = 0;
            }
            if self.reach_cache == 0 {
                self.reach_cache = if self.can_reach(m, cx, t) { 1 } else { 2 };
            }
            if self.reach_cache == 2 {
                return false;
            }
        }
        true
    }

    fn can_reach(&mut self, m: &mut Mob, cx: &mut Cx, t: &Ent) -> bool {
        self.reach_cache_time = reduced(10 + m.rng.int(5));
        let tp = t.pos;
        let Some(path) = nav(m, |n, m| n.create_path_to_entity(m, cx, tp, 0)) else { return false };
        let Some(last) = path.end() else { return false };
        let (xx, zz) = (last.x - tp[0].floor() as i32, last.z - tp[2].floor() as i32);
        ((xx * xx + zz * zz) as f64) <= 2.25
    }
}

pub fn follow_distance(m: &Mob) -> f64 {
    m.attr(attr::FOLLOW_RANGE)
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

/// Which entities a `NearestAttackableTargetGoal` looks for, and the extra selector test.
pub type Selector = fn(&Mob, &Cx, &Ent) -> bool;

/// `NearestAttackableTargetGoal` (players, or entities of some types).
#[derive(Clone)]
pub struct NearestAttackableTarget {
    pub base: TargetBase,
    pub players: bool,
    /// The entity class (`targetType`) for non-player targets.
    pub kind: Selector,
    pub selector: Option<Selector>,
    pub interval: i32,
    target: Option<i32>,
    /// `NonTameRandomTargetGoal`: only while untamed, and kept on the selector alone.
    pub non_tame: bool,
    /// `SpiderTargetGoal`: only looks for targets in the dark.
    pub dark_only: bool,
    /// `targetType` `LivingEntity`: players count too, found among the entities around.
    pub living: bool,
    kinds: Kinds,
}

impl NearestAttackableTarget {
    pub fn players(must_see: bool) -> NearestAttackableTarget {
        NearestAttackableTarget::new(true, |_, _, e| e.player, must_see)
    }
    pub fn of(kind: Selector, must_see: bool) -> NearestAttackableTarget {
        NearestAttackableTarget::new(false, kind, must_see)
    }
    /// Any living entity `kind` accepts, players included (`LivingEntity.class`).
    pub fn living(kind: Selector, must_see: bool) -> NearestAttackableTarget {
        NearestAttackableTarget { living: true, ..NearestAttackableTarget::new(false, kind, must_see) }
    }
    fn new(players: bool, kind: Selector, must_see: bool) -> NearestAttackableTarget {
        NearestAttackableTarget {
            base: TargetBase::new(must_see, false),
            players,
            kind,
            selector: None,
            interval: reduced(10),
            target: None,
            non_tame: false,
            dark_only: false,
            living: false,
            kinds: Kinds::Any,
        }
    }
    /// Whom `kind` can mean at all, by type: others are not even looked at.
    pub fn only(mut self, kinds: Kinds) -> Self {
        self.kinds = kinds;
        self
    }
    pub fn interval(mut self, ticks: i32) -> Self {
        self.interval = reduced(ticks);
        self
    }
    pub fn range_scale(mut self, k: f64) -> Self {
        self.base.range_scale = k;
        self
    }
    pub fn must_reach(mut self) -> Self {
        self.base.must_reach = true;
        self
    }
    pub fn selector(mut self, s: Selector) -> Self {
        self.selector = Some(s);
        self
    }
    /// `NonTameRandomTargetGoal`.
    pub fn non_tame(mut self) -> Self {
        self.non_tame = true;
        self
    }
    /// `SpiderTargetGoal`: no new targets where the light at the mob's eyes is 0.5 or more.
    pub fn dark_only(mut self) -> Self {
        self.dark_only = true;
        self
    }

    fn conditions(&self, m: &Mob) -> Targeting {
        Targeting::combat().range(follow_distance(m) * self.base.range_scale)
    }
    fn matches(&self, m: &Mob, cx: &Cx, e: &Ent) -> bool {
        if (self.players != e.player && !self.living) || !(self.kind)(m, cx, e) {
            return false;
        }
        self.selector.is_none_or(|s| s(m, cx, e))
    }

    /// `findTarget`: the nearest match (to the mob's eyes) that passes the conditions.
    fn find(&mut self, m: &mut Mob, cx: &mut Cx) {
        let d = follow_distance(m) * self.base.range_scale;
        let cond = self.conditions(m);
        let from = [m.pos[0], m.eye()[1], m.pos[2]];
        let scene = cx.scene;
        let mut cands: Vec<(f64, &Ent)> = if self.players {
            scene.players().filter(|e| self.matches(m, cx, e)).map(|e| (e.dist_sqr(from), e)).collect()
        } else {
            let area = m.bb().inflate(d, d, d);
            #[cfg(test)]
            scene.check_kinds(&area, self.kinds, |e| self.matches(m, cx, e));
            scene.search(&area, self.kinds).filter(|e| e.id != m.id && self.matches(m, cx, e)).map(|e| (e.dist_sqr(from), e)).collect()
        };
        // getNearestEntity keeps the first of equal distances, in list order.
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.target = None;
        for (_, e) in cands {
            if cond.test(m, cx, e) {
                self.target = Some(e.id);
                return;
            }
        }
    }
}

impl Goal for NearestAttackableTarget {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.non_tame && m.tame() {
            return false;
        }
        if self.dark_only && m.light_value(cx) >= 0.5 {
            return false;
        }
        if self.interval > 0 && m.rng.int(self.interval) != 0 {
            return false;
        }
        self.find(m, cx);
        self.target.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.non_tame {
            // NonTameRandomTargetGoal keeps the target while the conditions hold.
            let cond = self.conditions(m);
            return self.target.and_then(|id| cx.scene.get(id).cloned()).is_some_and(|t| cond.test(m, cx, &t));
        }
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_target(self.target);
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
    }
    goal_any!();
}

/// Types a `HurtByTargetGoal` ignores damage from, or does not alert.
pub type TypeFilter = fn(u16) -> bool;

/// `HurtByTargetGoal`: hit back whoever hurt the mob, maybe calling others of its type.
#[derive(Clone)]
pub struct HurtByTarget {
    pub base: TargetBase,
    pub ignore_damage: Option<TypeFilter>,
    pub alert_others: bool,
    pub ignore_alert: Option<TypeFilter>,
    /// `alertOther` overrides: only these are told (polar bears: grown ones).
    pub alert_only: Option<fn(&Ent) -> bool>,
    timestamp: u32,
}

impl HurtByTarget {
    pub fn new() -> HurtByTarget {
        HurtByTarget { base: TargetBase::new(true, false), ignore_damage: None, alert_others: false, ignore_alert: None, alert_only: None, timestamp: 0 }
    }
    pub fn ignoring(mut self, f: TypeFilter) -> Self {
        self.ignore_damage = Some(f);
        self
    }
    pub fn alert_others(mut self) -> Self {
        self.alert_others = true;
        self
    }
    pub fn alert_others_except(mut self, f: TypeFilter) -> Self {
        self.alert_others = true;
        self.ignore_alert = Some(f);
        self
    }

    pub fn alert_only(mut self, f: fn(&Ent) -> bool) -> Self {
        self.alert_only = Some(f);
        self
    }

    /// `alertOthers`.
    pub fn alert(&self, m: &Mob, cx: &mut Cx) {
        let Some(by) = m.last_hurt_by_mob else { return };
        let by_ent = cx.scene.get(by).cloned();
        let within = follow_distance(m);
        let p = m.pos;
        let area = Aabb { min: p, max: [p[0] + 1.0, p[1] + 1.0, p[2] + 1.0] }.inflate(within, 10.0, within);
        let mut alerted = Vec::new();
        for o in cx.scene.search(&area, Kinds::One(m.ty)) {
            if o.id == m.id || o.ty != m.ty || !o.bb.intersects(&area) || o.has(Ent::SPECTATOR) || o.target.is_some() {
                continue;
            }
            if m.t.is_a(super::super::types_gen::base::TAMABLEANIMAL) && o.owner != m.owner {
                continue;
            }
            if by_ent.as_ref().is_some_and(|b| super::ents_allied(o, b)) {
                continue;
            }
            if self.ignore_alert.is_some_and(|f| f(o.ty)) {
                continue;
            }
            if self.alert_only.is_some_and(|f| !f(o)) {
                continue;
            }
            alerted.push(o.id);
        }
        for id in alerted {
            cx.push(Action::Alert { id, target: by });
        }
    }
}

impl Default for HurtByTarget {
    fn default() -> Self {
        HurtByTarget::new()
    }
}

impl Goal for HurtByTarget {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(by) = m.last_hurt_by_mob else { return false };
        if m.last_hurt_by_mob_time == self.timestamp {
            return false;
        }
        let Some(t) = cx.scene.get(by).cloned() else { return false };
        if t.player && cx.universal_anger {
            return false;
        }
        if self.ignore_damage.is_some_and(|f| f(t.ty)) {
            return false;
        }
        self.base.can_attack(m, cx, &t, Targeting::combat().ignore_line_of_sight().ignore_invisibility())
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.set_target(m.last_hurt_by_mob);
        self.base.target_mob = m.target;
        self.timestamp = m.last_hurt_by_mob_time;
        self.base.unseen_memory = 300;
        if self.alert_others {
            self.alert(m, cx);
        }
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
    }
    goal_any!();
}

/// `OwnerHurtByTargetGoal` (`by` true) and `OwnerHurtTargetGoal` (`by` false): a tamed
/// animal goes for whatever hurt its owner, or whatever its owner hurt.
#[derive(Clone)]
pub struct OwnerTarget {
    pub base: TargetBase,
    pub by: bool,
    picked: Option<i32>,
    timestamp: u64,
}

impl OwnerTarget {
    pub fn hurt_by() -> OwnerTarget {
        OwnerTarget { base: TargetBase::new(false, false), by: true, picked: None, timestamp: 0 }
    }
    pub fn hurt() -> OwnerTarget {
        OwnerTarget { by: false, ..OwnerTarget::hurt_by() }
    }
}

impl Goal for OwnerTarget {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.tame() || m.sitting {
            return false;
        }
        let Some(owner) = m.owner.and_then(|u| cx.scene.by_uuid(u)).cloned() else { return false };
        let memory = if self.by {
            // getLastDamageSource(100), unless that damage is no_wolf_retaliation.
            if !owner.has(Ent::RETALIATES) {
                return false;
            }
            owner.hurt_by
        } else {
            owner.hurt_mob
        };
        let Some((id, ts)) = memory else { return false };
        self.picked = Some(id);
        if ts == self.timestamp {
            return false;
        }
        let Some(t) = cx.scene.get(id).cloned() else { return false };
        if !self.base.can_attack(m, cx, &t, Targeting::combat()) {
            return false;
        }
        // `Wolf.wantsToAttack`: not a player its owner may not harm (`canHarmPlayer`).
        let teams = cx.scene.teams();
        if t.player && owner.player && m.ty == super::super::types_gen::id::WOLF && !(teams.pvp && teams.may_harm(&owner.team, &t.team)) {
            return false;
        }
        let b = m.b;
        b.wants_to_attack(m, &t, &owner)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.set_target(self.picked);
        if let Some(owner) = m.owner.and_then(|u| cx.scene.by_uuid(u)) {
            let memory = if self.by { owner.hurt_by } else { owner.hurt_mob };
            self.timestamp = memory.map_or(0, |(_, t)| t);
        }
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
    }
    goal_any!();
}

/// `ResetUniversalAngerTargetGoal`: with the universal_anger rule, a hit from a player
/// makes the mob (and others of its type) angry at every player instead of that one.
#[derive(Clone)]
pub struct ResetUniversalAnger {
    pub alert_others: bool,
    last: u32,
}

impl ResetUniversalAnger {
    pub fn new(alert_others: bool) -> ResetUniversalAnger {
        ResetUniversalAnger { alert_others, last: 0 }
    }
}

impl Goal for ResetUniversalAnger {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        cx.universal_anger
            && m.last_hurt_by_mob.and_then(|id| cx.scene.get(id)).is_some_and(|e| e.player)
            && m.last_hurt_by_mob_time as i32 > self.last as i32
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.last = m.last_hurt_by_mob_time;
        super::super::kinds::tame::forget_target_and_refresh_anger(m, cx);
        if self.alert_others {
            let within = follow_distance(m);
            let p = m.pos;
            let area = Aabb { min: p, max: [p[0] + 1.0, p[1] + 1.0, p[2] + 1.0] }.inflate(within, 10.0, within);
            let others: Vec<i32> =
                cx.scene.search(&area, Kinds::One(m.ty)).filter(|o| o.id != m.id && o.ty == m.ty && o.bb.intersects(&area) && !o.has(Ent::SPECTATOR)).map(|o| o.id).collect();
            for id in others {
                cx.push(Action::RefreshUniversalAnger { id });
            }
        }
    }
    goal_any!();
}
