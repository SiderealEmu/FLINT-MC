//! How carts move in a world with the `minecart_improvements` experiment (vanilla
//! `NewMinecartBehavior`): faster carts (the `max_minecart_speed` game rule), a cart that
//! rides a rail a tenth of a block above it, takes curves and slopes smoothly, and may
//! follow several rails in one tick.
//!
//! This file holds what a cart works out from itself and the blocks around it. The steps
//! that move it (and so may push or pick up what it touches) are run by the simulation
//! (`sim/cart_track.rs`), which calls these between the moves, in vanilla's order.

use super::super::kinds::Kind;
use super::super::view::BlockView;
use super::super::{Mob, wrap_degrees};
use super::minecart::{Cart, EXITS, Intent, Rail, RailKind, cart_max_speed, natural_slowdown, rail, shape};
use crate::data::blocks::{flag as bflag, registry};

pub type V = [f64; 3];

#[inline]
pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
pub fn scale(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
#[inline]
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
pub fn len2(a: V) -> f64 {
    a[0] * a[0] + a[1] * a[1] + a[2] * a[2]
}
#[inline]
pub fn len(a: V) -> f64 {
    len2(a).sqrt()
}
#[inline]
pub fn hlen2(a: V) -> f64 {
    a[0] * a[0] + a[2] * a[2]
}
#[inline]
pub fn hlen(a: V) -> f64 {
    hlen2(a).sqrt()
}
#[inline]
pub fn horizontal(a: V) -> V {
    [a[0], 0.0, a[2]]
}
/// `Vec3.normalize`: the zero vector when shorter than 1.0E-5F.
#[inline]
pub fn normalize(a: V) -> V {
    let d = len(a);
    if d < 1.0e-5_f32 as f64 { [0.0; 3] } else { [a[0] / d, a[1] / d, a[2] / d] }
}
/// `a.distanceTo(b)`.
#[inline]
pub fn dist(a: V, b: V) -> f64 {
    len(sub(b, a))
}
/// `Vec3.atBottomCenterOf`.
#[inline]
fn bottom_center(p: [i32; 3]) -> V {
    [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5]
}
#[inline]
fn vec(p: [i32; 3]) -> V {
    [p[0] as f64, p[1] as f64, p[2] as f64]
}

/// 1.0E-5F, the length below which vanilla counts a move as none.
pub const TINY: f64 = 1.0e-5_f32 as f64;

/// `getCurrentBlockPosOrRailBelow` with the experiment: the cart's block, or the rail just
/// under it (a cart rides 0.1 above its rail).
pub fn rail_pos(m: &Mob, v: &dyn BlockView) -> [i32; 3] {
    let (x, mut y, z) = (m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32);
    let below = (m.pos[1] - 0.1 - TINY).floor() as i32;
    if rail(v.block(x, below, z)).is_some() {
        y = below;
    }
    [x, y, z]
}

/// `MinecartCollisionContext`: the blocks a cart on rails does not collide with, the one
/// under its rail and, on a slope, the block the slope climbs into.
pub fn collision_skips(m: &Mob, v: &dyn BlockView) -> [Option<[i32; 3]>; 2] {
    let p = rail_pos(m, v);
    let Some(r) = rail(v.block(p[0], p[1], p[2])) else { return [None, None] };
    let up = match r.shape {
        shape::ASCENDING_EAST => Some([p[0] + 1, p[1], p[2]]),
        shape::ASCENDING_WEST => Some([p[0] - 1, p[1], p[2]]),
        shape::ASCENDING_NORTH => Some([p[0], p[1], p[2] - 1]),
        shape::ASCENDING_SOUTH => Some([p[0], p[1], p[2] + 1]),
        _ => None,
    };
    [Some([p[0], p[1] - 1, p[2]]), up]
}

/// `isDecending`: whether a move goes down a slope of this shape.
pub fn is_descending(mv: V, s: usize) -> bool {
    match s {
        shape::ASCENDING_EAST => mv[0] < 0.0,
        shape::ASCENDING_WEST => mv[0] > 0.0,
        shape::ASCENDING_NORTH => mv[2] > 0.0,
        shape::ASCENDING_SOUTH => mv[2] < 0.0,
        _ => false,
    }
}

/// `180 - atan2(z, x)` in degrees, as vanilla turns a direction into a cart's yaw.
fn yaw_of(z: f64, x: f64) -> f32 {
    180.0f32 - (z.atan2(x) * 180.0 / std::f64::consts::PI) as f32
}

/// `NewMinecartBehavior.setRotation`: a turn of about half a circle flips the cart instead.
pub fn set_rotation(m: &mut Mob, c: &mut Cart, mut yaw: f32, mut pitch: f32) {
    let diff = (yaw - m.yaw).abs() as f64;
    if (175.0..=185.0).contains(&diff) {
        c.flipped = !c.flipped;
        yaw -= 180.0;
        pitch *= -1.0;
    }
    pitch = pitch.clamp(-45.0, 45.0);
    m.pitch = pitch % 360.0;
    m.yaw = yaw % 360.0;
}

/// Add a stretch of the way for the viewers.
fn step(m: &Mob, c: &mut Cart, weight: f32) {
    // A cart nobody is told about keeps a bounded list (vanilla's lives until the next
    // update, at most three ticks).
    if c.steps.len() >= 256 {
        c.steps.drain(..128);
    }
    c.steps.push(super::minecart::CartStep { pos: m.pos, vel: m.vel, yaw: m.yaw, pitch: m.pitch, weight });
}

/// `adjustToRails`: put the cart on the rail at `p` (if it is one), a tenth above it, facing
/// along it. `instant`: on its first tick or when made, the viewers jump there.
pub fn adjust_to_rails(m: &mut Mob, c: &mut Cart, p: [i32; 3], state: u16, instant: bool) {
    let Some(r) = rail(state) else { return };
    let (e0, e1) = EXITS[r.shape];
    let exit0 = scale(vec(e0), 0.5);
    let exit1 = scale(vec(e1), 0.5);
    let mut out = horizontal(exit0);
    let mut inn = horizontal(exit1);
    let mv = m.vel;
    if (len(mv) > TINY && dot(mv, out) < dot(mv, inn)) || is_descending(inn, r.shape) {
        std::mem::swap(&mut out, &mut inn);
    }
    let flip = if c.flipped { 180.0 } else { 0.0 };
    let mut yaw = yaw_of(out[2], out[0]) + flip;
    let prev = m.pos;
    let corner = exit0[0] != exit1[0] && exit0[2] != exit1[2];
    let target = if corner {
        let from0to1 = sub(exit1, exit0);
        let from0to_pos = sub(sub(prev, bottom_center(p)), exit0);
        let travel = scale(from0to1, dot(from0to1, from0to_pos) / dot(from0to1, from0to1));
        yaw = yaw_of(travel[2], travel[0]) + flip;
        add(add(bottom_center(p), exit0), travel)
    } else {
        let d = sub(exit0, exit1);
        let (z_snap, x_snap) = (d[0] != 0.0, d[2] != 0.0);
        [if x_snap { p[0] as f64 + 0.5 } else { prev[0] }, p[1] as f64, if z_snap { p[2] as f64 + 0.5 } else { prev[2] }]
    };
    m.pos = add(prev, sub(target, prev));
    let mut pitch = 0.0;
    if exit0[1] != exit1[1] {
        let in_pos = add(bottom_center(p), inn);
        let d = dist(in_pos, m.pos);
        m.pos = add(m.pos, [0.0, d + 0.1, 0.0]);
        pitch = if c.flipped { 45.0 } else { -45.0 };
    } else {
        m.pos = add(m.pos, [0.0, 0.1, 0.0]);
    }
    set_rotation(m, c, yaw, pitch);
    let moved = dist(prev, m.pos);
    if moved > 0.0 {
        step(m, c, if instant { 0.0 } else { moved as f32 });
    }
}

/// `NewMinecartBehavior.TrackIteration`: one tick's walk along the rails.
#[derive(Debug)]
pub struct Iteration {
    pub left: f64,
    pub first: bool,
    pub sloped: bool,
    pub halted: bool,
    pub boosted: bool,
}

impl Iteration {
    pub fn new() -> Iteration {
        Iteration { left: 0.0, first: true, sloped: false, halted: false, boosted: false }
    }

    /// `shouldIterate`.
    pub fn more(&self) -> bool {
        self.first || self.left > TINY
    }
}

/// The behaviour's `getMaxSpeed`: the game rule in blocks a second, half in water.
pub fn max_speed(m: &Mob, rule: i32) -> f64 {
    rule as f64 * if m.in_water() { 0.5 } else { 1.0 } / 20.0
}

/// `calculateTrackSpeed`: what the rail under the cart does to its speed (`v`, flat).
#[allow(clippy::too_many_arguments)]
pub fn track_speed(m: &Mob, c: &mut Cart, view: &dyn BlockView, v: V, it: &mut Iteration, p: [i32; 3], r: Rail, intent: Intent, rule: i32) -> V {
    let mut nv = v;
    if !it.sloped {
        let s = slope_speed(m, v, r.shape);
        if hlen2(s) != hlen2(v) {
            it.sloped = true;
            nv = s;
        }
    }
    if it.first {
        let i = input_speed(nv, intent);
        if hlen2(i) != hlen2(nv) {
            it.halted = true;
            nv = i;
        }
    }
    if !it.halted {
        let h = halt_speed(nv, r);
        if hlen2(h) != hlen2(nv) {
            it.halted = true;
            nv = h;
        }
    }
    if it.first {
        nv = natural_slowdown(m, c, nv, 0.975);
        if len2(nv) > 0.0 {
            let speed = len(nv).min(cart_max_speed(m, max_speed(m, rule)));
            nv = scale(normalize(nv), speed);
        }
    }
    if !it.boosted {
        let b = boost_speed(view, nv, p, r);
        if hlen2(b) != hlen2(nv) {
            it.boosted = true;
            nv = b;
        }
    }
    nv
}

/// `calculateSlopeSpeed`.
fn slope_speed(m: &Mob, v: V, s: usize) -> V {
    let mut slide = (hlen(v) * 0.02).max(0.0078125);
    if m.in_water() {
        slide *= 0.2;
    }
    match s {
        shape::ASCENDING_EAST => add(v, [-slide, 0.0, 0.0]),
        shape::ASCENDING_WEST => add(v, [slide, 0.0, 0.0]),
        shape::ASCENDING_NORTH => add(v, [0.0, 0.0, slide]),
        shape::ASCENDING_SOUTH => add(v, [0.0, 0.0, -slide]),
        _ => v,
    }
}

/// `calculatePlayerInputSpeed`: a player riding a slow cart nudges it the way it walks.
fn input_speed(v: V, intent: Intent) -> V {
    let Some(i) = intent else { return v };
    let intent = [i[0], 0.0, i[1]];
    if len2(intent) > 0.0 {
        let rider = normalize(intent);
        if len2(rider) > 0.0 && hlen2(v) < 0.01 {
            return add(v, scale(normalize([rider[0], 0.0, rider[2]]), 0.001));
        }
    }
    v
}

/// `calculateHaltTrackSpeed`: an unpowered powered rail brakes.
fn halt_speed(v: V, r: Rail) -> V {
    if r.kind == RailKind::Powered && !r.powered { if len(v) < 0.03 { [0.0; 3] } else { scale(v, 0.5) } } else { v }
}

/// `calculateBoostTrackSpeed`: a powered rail speeds the cart up, or starts it away from
/// a solid block at the rail's end.
fn boost_speed(view: &dyn BlockView, v: V, p: [i32; 3], r: Rail) -> V {
    if !(r.kind == RailKind::Powered && r.powered) {
        return v;
    }
    if len(v) > 0.01 {
        return scale(normalize(v), len(v) + 0.06);
    }
    let conductor = |dx: i32, dz: i32| registry().info(view.block(p[0] + dx, p[1], p[2] + dz)).has(bflag::CONDUCTOR);
    // getRedstoneDirection
    let dir = match r.shape {
        shape::EAST_WEST if conductor(-1, 0) => [1.0, 0.0, 0.0],
        shape::EAST_WEST if conductor(1, 0) => [-1.0, 0.0, 0.0],
        shape::NORTH_SOUTH if conductor(0, -1) => [0.0, 0.0, 1.0],
        shape::NORTH_SOUTH if conductor(0, 1) => [0.0, 0.0, -1.0],
        _ => [0.0; 3],
    };
    if len2(dir) <= 0.0 { v } else { scale(dir, len(v) + 0.2) }
}

/// The start of `stepAlongTrack`: where the cart heads on the rail at `p` and how far it
/// gets. None: it goes nowhere (the speed left is 0); otherwise (the move, the point it
/// aims for, the speed left after it, the way it rolls).
pub fn plan_step(m: &mut Mob, p: [i32; 3], s: usize, left: f64) -> Option<(V, V, f64, V)> {
    if left < TINY {
        return None;
    }
    let old = m.pos;
    let (e0, e1) = EXITS[s];
    let mut mv = horizontal(m.vel);
    if len(mv) < TINY {
        m.vel = [0.0; 3];
        return None;
    }
    let hill = e0[1] != e1[1];
    let inn = horizontal(scale(vec(e1), 0.5));
    let mut out = horizontal(scale(vec(e0), 0.5));
    if dot(mv, out) < dot(mv, inn) {
        out = inn;
    }
    let mut out_pos = add(add(add(bottom_center(p), out), [0.0, 0.1, 0.0]), scale(normalize(out), TINY));
    if hill && !is_descending(mv, s) {
        out_pos = add(out_pos, [0.0, 1.0, 0.0]);
    }
    let towards = normalize(sub(out_pos, m.pos));
    mv = scale(towards, len(mv) / hlen(towards));
    let reach = left * if hill { std::f32::consts::SQRT_2 as f64 } else { 1.0 };
    let mut new_pos = add(old, scale(normalize(mv), reach));
    let mut rest = 0.0;
    let d2 = |a: V, b: V| len2(sub(b, a));
    if d2(old, out_pos) <= d2(old, new_pos) {
        rest = hlen(sub(new_pos, out_pos));
        new_pos = out_pos;
    }
    Some((sub(new_pos, old), out_pos, rest, mv))
}

/// The end of `stepAlongTrack`, after the move: settling at the bottom of a V, keeping on
/// a slope's surface, and the speed it keeps. Returns the speed left to go on with.
#[allow(clippy::too_many_arguments)]
pub fn finish_step(m: &mut Mob, view: &dyn BlockView, s: usize, old: V, new_pos: V, out_pos: V, rest: f64, mv: V) -> f64 {
    let (e0, e1) = EXITS[s];
    if e0[1] != e1[1] {
        let np = [new_pos[0].floor() as i32, new_pos[1].floor() as i32, new_pos[2].floor() as i32];
        if let Some(nr) = rail(view.block(np[0], np[1], np[2]))
            && rest_at_v_shape(m, s, nr.shape)
        {
            return 0.0;
        }
        let from_out = hlen(sub(horizontal(m.pos), horizontal(out_pos)));
        let project = out_pos[1] + if is_descending(mv, s) { from_out } else { -from_out };
        if m.pos[1] < project {
            m.pos[1] = project;
        }
    }
    if dist(m.pos, old) < TINY && dist(new_pos, old) > TINY {
        m.vel = [0.0; 3];
        return 0.0;
    }
    m.vel = mv;
    rest
}

/// `restAtVShape`: a slow cart rolling down into the dip of two facing slopes stops there.
fn rest_at_v_shape(m: &mut Mob, cur: usize, next: usize) -> bool {
    if len2(m.vel) < 0.005 && shape::is_slope(next) && is_descending(m.vel, cur) && !is_descending(m.vel, next) {
        m.vel = [0.0; 3];
        return true;
    }
    false
}

/// The facing after a stretch of the way (`moveAlongTrack` after each step), and the
/// stretch for the viewers. `start`: where the step began (`oldPosition`), `initial` the
/// speed it began with, `max` the behaviour's top speed.
pub fn after_step(m: &mut Mob, c: &mut Cart, start: V, initial: V, max: f64) -> f64 {
    let d = sub(m.pos, start);
    let length = len(d);
    if length > TINY {
        if !(hlen2(d) > TINY) {
            if !c.on_rails {
                m.pitch = if m.on_ground { 0.0 } else { m.pitch + 0.2 * wrap_degrees(0.0 - m.pitch) };
            }
        } else {
            let mut yaw = yaw_of(d[2], d[0]);
            let mut pitch = if m.on_ground && !c.on_rails { 0.0 } else { 90.0f32 - (hlen(d).atan2(d[1]) * 180.0 / std::f64::consts::PI) as f32 };
            yaw += if c.flipped { 180.0 } else { 0.0 };
            pitch *= if c.flipped { -1.0 } else { 1.0 };
            set_rotation(m, c, yaw, pitch);
        }
        step(m, c, length.min(max) as f32);
    } else if hlen2(initial) > 0.0 {
        step(m, c, 1.0);
    }
    length
}

/// `adjustToRails` for a cart just made from an item (`AbstractMinecart.createMinecart`).
pub fn place_on_rails(m: &mut Mob, view: &dyn BlockView) {
    let p = rail_pos(m, view);
    let state = view.block(p[0], p[1], p[2]);
    let Kind::Minecart(mut c) = std::mem::take(&mut m.kind) else { return };
    adjust_to_rails(m, &mut c, p, state, true);
    m.kind = Kind::Minecart(c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_yaw_like_vanilla() {
        assert_eq!(normalize([0.0, 0.0, 1.0e-6]), [0.0; 3]);
        assert_eq!(normalize([3.0, 0.0, 4.0]), [0.6, 0.0, 0.8]);
        // Heading east (+x) is yaw 180 - 0 = 180, north (-z) 180 - (-90) = 270.
        assert_eq!(yaw_of(0.0, 1.0), 180.0);
        assert_eq!(yaw_of(-1.0, 0.0), 270.0);
        assert!(is_descending([-1.0, 0.0, 0.0], shape::ASCENDING_EAST));
        assert!(!is_descending([1.0, 0.0, 0.0], shape::ASCENDING_EAST));
    }
}
