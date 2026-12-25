//! AI goals shared by many mobs (vanilla `net.minecraft.world.entity.ai.goal`) and the
//! helpers they use: random walk targets, targeting conditions and line of sight.

pub mod animal;
pub mod basic;
pub mod block;
pub mod combat;
pub mod door;
pub mod monster;
pub mod pos;
pub mod spear;
pub mod tame;
pub mod target;
pub mod water;
pub mod zombie;

use super::nav::Navigation;
use super::scene::{Ent, Scene};
use super::{Cx, Difficulty, Mob, view};
use crate::game::collide::Who;
use uuid::Uuid;

/// Run something with the mob's navigation taken out, so it can read the mob.
/// A rider steering a mob uses the mount's navigation, planned for the mount (vanilla
/// `Mob.getNavigation` returns the controlled vehicle's).
pub fn nav<R>(m: &mut Mob, f: impl FnOnce(&mut Navigation, &Mob) -> R) -> R {
    if let Some(v) = m.rare_mut().and_then(|r| r.controlled.as_deref_mut()) {
        let mut n = std::mem::take(&mut v.ai.nav);
        let r = f(&mut n, v);
        v.ai.nav = n;
        return r;
    }
    let mut n = std::mem::take(&mut m.ai.nav);
    let r = f(&mut n, m);
    m.ai.nav = n;
    r
}

/// `Mob.getNavigation`: the mount's when steering one, else the mob's own.
pub fn nav_of(m: &mut Mob) -> &mut Navigation {
    if m.controlled.is_none() {
        return &mut m.ai.nav;
    }
    let v = m.controlled.as_deref_mut().expect("the mount");
    &mut v.ai.nav
}

/// `Sensing.hasLineOfSight`, cached for the tick.
pub fn line_of_sight(m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
    if !m.b.can_see(m) {
        return false;
    }
    if m.ai.seen.contains(&t.id) {
        return true;
    }
    if m.ai.unseen.contains(&t.id) {
        return false;
    }
    let ok = has_line_of_sight(m, cx, t.eye());
    if ok {
        m.ai.seen.push(t.id)
    } else {
        m.ai.unseen.push(t.id)
    }
    ok
}

/// `LivingEntity.hasLineOfSight`: nothing that collides between the eyes and a point.
pub fn has_line_of_sight(m: &Mob, cx: &Cx, to: [f64; 3]) -> bool {
    let from = m.eye();
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 128.0 * 128.0 {
        return false;
    }
    view::clip_for(cx.view, &Who::mob(m), from, to, false).is_none()
}

/// Vanilla `TargetingConditions`.
#[derive(Clone, Copy, Debug)]
pub struct Targeting {
    pub combat: bool,
    /// Negative: any distance.
    pub range: f64,
    pub line_of_sight: bool,
    pub test_invisible: bool,
}

impl Targeting {
    pub fn combat() -> Targeting {
        Targeting { combat: true, range: -1.0, line_of_sight: true, test_invisible: true }
    }
    pub fn non_combat() -> Targeting {
        Targeting { combat: false, range: -1.0, line_of_sight: true, test_invisible: true }
    }
    pub fn range(mut self, r: f64) -> Targeting {
        self.range = r;
        self
    }
    pub fn ignore_line_of_sight(mut self) -> Targeting {
        self.line_of_sight = false;
        self
    }
    pub fn ignore_invisibility(mut self) -> Targeting {
        self.test_invisible = false;
        self
    }

    /// `TargetingConditions.test` with this mob as the targeter.
    pub fn test(&self, m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
        if t.id == m.id || !seen_by_anyone(t) {
            return false;
        }
        if self.combat && (!can_attack(m, cx, t) || allied(m, cx.scene, t)) {
            return false;
        }
        if self.range > 0.0 {
            let f = if self.test_invisible { visibility(t, m.ty) } else { 1.0 };
            let r = (self.range * f).max(2.0);
            if m.dist_sqr(t.pos) > r * r {
                return false;
            }
        }
        if self.line_of_sight && !line_of_sight(m, cx, t) {
            return false;
        }
        true
    }

    /// `TargetingConditions.test` with no targeter (only combat checks apply).
    pub fn test_alone(&self, cx: &Cx, t: &Ent) -> bool {
        if !seen_by_anyone(t) {
            return false;
        }
        !(self.combat && (!seen_as_enemy(t) || cx.difficulty == Difficulty::Peaceful))
    }
}

/// `canBeSeenByAnyone`: alive and not a spectator.
pub fn seen_by_anyone(t: &Ent) -> bool {
    t.alive() && !t.has(Ent::SPECTATOR)
}

/// `canBeSeenAsEnemy`: also not invulnerable (creative players).
pub fn seen_as_enemy(t: &Ent) -> bool {
    seen_by_anyone(t) && !t.has(Ent::CREATIVE) && !t.has(Ent::NOT_TARGETABLE)
}

/// `Mob.canAttack`.
pub fn can_attack(m: &Mob, cx: &Cx, t: &Ent) -> bool {
    may_attack(m, cx.difficulty, t)
}

pub fn may_attack(m: &Mob, difficulty: Difficulty, t: &Ent) -> bool {
    if t.ty == super::types_gen::id::GHAST {
        return false;
    }
    if t.player && difficulty == Difficulty::Peaceful {
        return false;
    }
    m.b.can_attack(m, t) && seen_as_enemy(t)
}

/// `Mob.getTarget` (`asValidTarget`), looked at before the mob thinks: a target that may not be
/// attacked counts as none until it may be again.
pub fn check_target(m: &mut Mob, cx: &Cx) {
    let Some(id) = m.target.or(m.unfit_target) else { return };
    let (target, unfit) = match cx.scene.get(id) {
        Some(t) if can_attack(m, cx, t) => (Some(id), None),
        Some(_) => (None, Some(id)),
        None => (None, None),
    };
    m.set_target(target);
    if unfit.is_some() {
        m.unfit_target = unfit;
    }
}

/// `isAlliedTo`: on one team (a tamed animal is on its owner's), a tamed animal and its
/// owner, illagers and their friends.
pub fn allied(m: &Mob, scene: &Scene, t: &Ent) -> bool {
    if t.team.is_some() && scene.team_of(m) == t.team {
        return true;
    }
    let owns = |owner: Option<Uuid>, by: Uuid| owner == Some(by);
    let tamed = m.t.is_a(super::types_gen::base::TAMABLEANIMAL) && owns(m.owner, t.uuid);
    tamed || (t.has(Ent::TAME) && owns(t.owner, m.uuid)) || super::kinds::raider::illager_allies(m, t)
}

/// `isAlliedTo` between two other entities.
pub fn ents_allied(a: &Ent, b: &Ent) -> bool {
    let tamed = |pet: &Ent, by: &Ent| pet.has(Ent::TAME) && pet.owner == Some(by.uuid);
    super::kinds::raider::ents_allied(a, b) || tamed(a, b) || tamed(b, a)
}

/// `getVisibilityPercent` for a mob of type `by`: sneaking, invisibility, and what it wears
/// (a zombie head hides from zombies).
pub fn visibility(t: &Ent, by: u16) -> f64 {
    let mut v = 1.0;
    if t.has(Ent::CROUCHING) {
        v *= 0.8;
    }
    if t.has(Ent::INVISIBLE) {
        let worn = t.armor.iter().filter(|&&a| a != 0).count() as f32 / 4.0;
        v *= 0.7 * worn.max(0.1) as f64;
    }
    for h in t.hides.iter().flat_map(|h| h.iter()).filter(|h| h.by.contains(&by)) {
        v *= h.visibility as f64;
    }
    v.clamp(0.0, 10.0)
}

/// `BlockPos.withinBoxByManhattanDistance` (and friends): positions by Manhattan
/// distance from `o`, in vanilla's order; returns the first `f` accepts.
pub fn manhattan_find(o: [i32; 3], rx: i32, ry: i32, rz: i32, max_depth: i32, mut f: impl FnMut([i32; 3]) -> bool) -> Option<[i32; 3]> {
    for d in 0..=max_depth {
        let mx = rx.min(d);
        for x in -mx..=mx {
            let my = ry.min(d - x.abs());
            for y in -my..=my {
                let z = d - x.abs() - y.abs();
                if z <= rz {
                    let p = [o[0] + x, o[1] + y, o[2] + z];
                    if f(p) {
                        return Some(p);
                    }
                    if z != 0 {
                        let q = [o[0] + x, o[1] + y, o[2] - z];
                        if f(q) {
                            return Some(q);
                        }
                    }
                }
            }
        }
    }
    None
}
