//! Behaviours of the brains that live in and around water: axolotls, frogs and tadpoles.

use super::memory::{Mem, Status, Tracker, Val, WalkTarget};
use super::{Task, one_shot};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::mob::goals::water::swimmable_pos;
use crate::game::mob::goals::{manhattan_find, pos};
use crate::game::mob::{Cx, Mob, fluid};

use Status::{Absent, Present, Registered};

fn cell(p: [f64; 3]) -> [i32; 3] {
    p.map(|v| v.floor() as i32)
}

fn fluid_at(cx: &Cx, p: [i32; 3]) -> crate::game::mob::fluid::Fluid {
    fluid::of(cx.view.block(p[0], p[1], p[2]))
}

/// `RandomStroll.getTargetSwimPos`: a random spot in the water close by, then further and
/// further along the same line for as long as there is water.
fn swim_pos(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    const TIERS: [[i32; 2]; 6] = [[1, 1], [3, 3], [5, 5], [6, 5], [7, 7], [10, 7]];
    let mut found: Option<[f64; 3]> = None;
    for [h, v] in TIERS {
        let next = match found {
            None => swimmable_pos(m, cx, h, v),
            Some(f) => {
                let d = [f[0] - m.pos[0], f[1] - m.pos[1], f[2] - m.pos[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                // (`Vec3.normalize`: nothing for next to nothing.)
                let u = if len < 1.0e-5_f32 as f64 { [0.0; 3] } else { d.map(|a| a / len) };
                Some([m.pos[0] + u[0] * h as f64, m.pos[1] + u[1] * v as f64, m.pos[2] + u[2] * h as f64])
            }
        };
        let restrict = pos::mob_restricted(m, h as f64);
        let Some(p) = next.filter(|p| !fluid_at(cx, cell(*p)).is_empty() && !pos::restricted(restrict, m, cell(*p))) else { return found };
        found = Some(p);
    }
    found
}

/// `RandomStroll.swim(speed)`: in water with no WALK_TARGET, pick a random spot in it.
pub fn random_swim(speed: f32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        if !m.in_water() {
            return false;
        }
        let w = swim_pos(m, cx).map(|p| Val::Walk(WalkTarget::point(p, speed, 0)));
        m.ai.mind.set_opt(Mem::WalkTarget, w);
        true
    })
}

fn is_source(cx: &Cx, p: [i32; 3]) -> bool {
    let f = fluid_at(cx, p);
    f.is_water() && f.is_source()
}

/// `TryFindLiquid.create(range, speed, tag)` for water: out of it, with nothing to attack
/// and nowhere to go, look for a source block (one with air above it if there is one) and
/// walk there.
pub fn try_find_water(range: i32, speed: f32) -> Box<dyn Task> {
    let mut next_ok = 0;
    one_shot(&[(Mem::AttackTarget, Absent), (Mem::WalkTarget, Absent), (Mem::LookTarget, Registered)], move |m, cx| {
        let o = m.block_pos();
        if is_source(cx, o) {
            return false;
        }
        // Asking too early puts the next look off (vanilla's own arithmetic).
        if cx.tick < next_ok {
            next_ok = cx.tick + 22;
            return true;
        }
        let reg = registry();
        let mut found = None;
        manhattan_find(o, range, range, range, 3 * range, |p| {
            if (p[0], p[2]) == (o[0], o[2]) || reg.block_of(cx.view.block(p[0], p[1], p[2])).name != "water" || !is_source(cx, p) {
                return false;
            }
            if reg.info(cx.view.block(p[0], p[1] + 1, p[2])).has(bflag::AIR) {
                found = Some(p);
                return true;
            }
            let d: f64 = (0..3).map(|i| (p[i] as f64 + 0.5 - m.pos[i]).powi(2)).sum();
            if found.is_none() && d >= 1.5 * 1.5 {
                found = Some(p);
            }
            false
        });
        if let Some(p) = found {
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(p), speed, 0)));
        }
        next_ok = cx.tick + 40;
        true
    })
}

/// `SetWalkTargetFromLookTarget.create(canSetWalkTargetFromLookTarget, speed, closeEnough)`
/// of the axolotl and the frog: only what is in water like the mob, or out of it like it.
pub fn walk_to_look_target_in_same_medium(speed: fn(&Mob) -> f32, close_enough: i32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent), (Mem::LookTarget, Present)], move |m, cx| {
        let Some(t) = m.ai.mind.look_target() else { return false };
        if fluid_at(cx, t.block_pos(cx)).is_water() != m.in_water() {
            return false;
        }
        let s = speed(m);
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(t, s, close_enough)));
        true
    })
}

/// `BehaviorBuilder.triggerIf(predicate)`: does nothing; holds its place while the test
/// holds.
pub fn only_if(test: fn(&Mob) -> bool) -> Box<dyn Task> {
    one_shot(&[], move |m, _cx| test(m))
}
