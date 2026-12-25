//! Random walk targets: ports of vanilla `RandomPos`, `DefaultRandomPos`, `LandRandomPos`,
//! `AirRandomPos`, `HoverRandomPos`, `AirAndWaterRandomPos` and `GoalUtils`.

use super::super::{Cx, Mob, Rng, fluid};
use crate::data::blocks::{flag, registry};

const SQRT_OF_TWO: f64 = std::f32::consts::SQRT_2 as f64;

fn containing(x: f64, y: f64, z: f64) -> [i32; 3] {
    [x.floor() as i32, y.floor() as i32, z.floor() as i32]
}

/// `RandomPos.generateRandomDirection`.
pub fn direction(rng: &mut Rng, h: i32, v: i32) -> [i32; 3] {
    let x = rng.int(2 * h + 1) - h;
    let y = rng.int(2 * v + 1) - v;
    let z = rng.int(2 * h + 1) - h;
    [x, y, z]
}

/// `RandomPos.generateRandomDirectionWithinRadians`.
#[allow(clippy::too_many_arguments)]
pub fn direction_within(rng: &mut Rng, min_h: f64, max_h: f64, v: i32, fly: i32, xd: f64, zd: f64, max_rad: f64) -> Option<[i32; 3]> {
    let center = crate::game::mob::atan2(zd, xd) - std::f32::consts::FRAC_PI_2 as f64;
    let yr = center + (2.0 * rng.float() - 1.0) as f64 * max_rad;
    let dist = (min_h + rng.double().sqrt() * (max_h - min_h)) * SQRT_OF_TWO;
    let xt = -dist * yr.sin();
    let zt = dist * yr.cos();
    if xt.abs() > max_h || zt.abs() > max_h {
        return None;
    }
    let yt = rng.int(2 * v + 1) - v + fly;
    Some(containing(xt, yt as f64, zt))
}

/// `RandomPos.moveUpOutOfSolid`.
pub fn move_up_out_of_solid(p: [i32; 3], max_y: i32, solid: impl Fn([i32; 3]) -> bool) -> [i32; 3] {
    if !solid(p) {
        return p;
    }
    let mut q = [p[0], p[1] + 1, p[2]];
    while q[1] <= max_y && solid(q) {
        q[1] += 1;
    }
    q
}

/// `RandomPos.moveUpToAboveSolid`.
pub fn move_up_to_above_solid(p: [i32; 3], above: i32, max_y: i32, solid: impl Fn([i32; 3]) -> bool) -> [i32; 3] {
    if !solid(p) {
        return p;
    }
    let mut q = [p[0], p[1] + 1, p[2]];
    while q[1] <= max_y && solid(q) {
        q[1] += 1;
    }
    let first = q[1];
    while q[1] <= max_y && q[1] - first < above {
        q[1] += 1;
        if solid(q) {
            q[1] -= 1;
            break;
        }
    }
    q
}

/// `RandomPos.generateRandomPos` weighted by the mob's walk target value.
pub fn generate(m: &mut Mob, cx: &Cx, f: impl FnMut(&mut Mob, &Cx) -> Option<[i32; 3]>) -> Option<[f64; 3]> {
    generate_weighted(m, cx, f, |m, cx, p| m.b.walk_target_value(m, cx, p) as f64)
}

/// `RandomPos.generateRandomPos`: the best of ten candidates, at its bottom centre.
pub fn generate_weighted(
    m: &mut Mob,
    cx: &Cx,
    mut f: impl FnMut(&mut Mob, &Cx) -> Option<[i32; 3]>,
    w: impl Fn(&Mob, &Cx, [i32; 3]) -> f64,
) -> Option<[f64; 3]> {
    let mut best = f64::NEG_INFINITY;
    let mut best_pos = None;
    for _ in 0..10 {
        if let Some(p) = f(m, cx) {
            let v = w(m, cx, p);
            if v > best {
                best = v;
                best_pos = Some(p);
            }
        }
    }
    best_pos.map(|p| [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5])
}

/// `RandomPos.generateRandomPosTowardDirection`: offsets are biased towards home.
pub fn toward_direction(m: &mut Mob, xz: f64, dir: [i32; 3]) -> [i32; 3] {
    let (mut xt, mut zt) = (dir[0] as f64, dir[2] as f64);
    if let Some((c, _)) = m.home {
        if xz > 1.0 {
            let r = m.rng.double() * xz / 2.0;
            if m.pos[0] > c[0] as f64 {
                xt -= r
            } else {
                xt += r
            }
            let r = m.rng.double() * xz / 2.0;
            if m.pos[2] > c[2] as f64 { zt -= r } else { zt += r }
        }
    }
    containing(xt + m.pos[0], dir[1] as f64 + m.pos[1], zt + m.pos[2])
}

// ----- GoalUtils -----

/// `GoalUtils.mobRestricted`: the mob is near enough to home that targets must stay in it.
pub fn mob_restricted(m: &Mob, h: f64) -> bool {
    match m.home {
        None => false,
        Some((c, r)) => {
            let d = [c[0] as f64 + 0.5 - m.pos[0], c[1] as f64 + 0.5 - m.pos[1], c[2] as f64 + 0.5 - m.pos[2]];
            let lim = r as f64 + h + 1.0;
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < lim * lim
        }
    }
}

pub fn outside_limits(cx: &Cx, p: [i32; 3]) -> bool {
    p[1] < cx.dim.min_y || p[1] >= cx.dim.min_y + cx.dim.height
}

pub fn restricted(restrict: bool, m: &Mob, p: [i32; 3]) -> bool {
    restrict && !m.within_home(p)
}

pub fn not_stable(m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    // `Mob.getNavigation`: a rider steering a mob asks the mount's navigation.
    let n = m.controlled.as_deref().unwrap_or(m);
    // `StriderPathNavigation.isStableDestination`: lava itself is a place to stand, however deep.
    if n.b.stands_on_lava(n) && registry().block_of(cx.view.block(p[0], p[1], p[2])).name == "lava" {
        return false;
    }
    !n.ai.nav.stable_destination(cx.ways().view(), p)
}

/// `GoalUtils.hasMalus` with `Mob.getPathfindingMalus`: the mob's own path costs, or its
/// mount's when the mount says so (striders).
pub fn has_malus(m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    let t = cx.ways().view().walk_type(p[0], p[1], p[2], cx.dim.min_y);
    let of = m.controlled.as_deref().filter(|v| v.b.passengers_inherit_malus(v)).unwrap_or(m);
    of.ai.malus(t) != 0.0
}

/// `BlockState.isSolid` (the legacy "solid" flag).
pub fn is_solid(cx: &Cx, p: [i32; 3]) -> bool {
    registry().info(cx.ways().view().block(p[0], p[1], p[2])).has(flag::SOLID)
}

pub fn is_water(cx: &Cx, p: [i32; 3]) -> bool {
    fluid::of(cx.ways().view().block(p[0], p[1], p[2])).is_water()
}

fn max_y(cx: &Cx) -> i32 {
    cx.dim.min_y + cx.dim.height - 1
}

// ----- DefaultRandomPos -----

fn default_toward(m: &mut Mob, cx: &Cx, h: f64, restrict: bool, dir: [i32; 3]) -> Option<[i32; 3]> {
    let p = toward_direction(m, h, dir);
    (!outside_limits(cx, p) && !restricted(restrict, m, p) && !not_stable(m, cx, p) && !has_malus(m, cx, p)).then_some(p)
}

/// `DefaultRandomPos.getPos`.
pub fn default_pos(m: &mut Mob, cx: &Cx, h: i32, v: i32) -> Option<[f64; 3]> {
    let restrict = mob_restricted(m, h as f64);
    generate(m, cx, |m, cx| {
        let d = direction(&mut m.rng, h, v);
        default_toward(m, cx, h as f64, restrict, d)
    })
}

/// `DefaultRandomPos.getPosTowards`.
pub fn default_towards(m: &mut Mob, cx: &Cx, h: i32, v: i32, to: [f64; 3], max_rad: f64) -> Option<[f64; 3]> {
    let dir = [to[0] - m.pos[0], to[2] - m.pos[2]];
    let restrict = mob_restricted(m, h as f64);
    generate(m, cx, |m, cx| {
        let d = direction_within(&mut m.rng, 0.0, h as f64, v, 0, dir[0], dir[1], max_rad)?;
        default_toward(m, cx, h as f64, restrict, d)
    })
}

/// `DefaultRandomPos.getPosAway`.
pub fn default_away(m: &mut Mob, cx: &Cx, h: i32, v: i32, from: [f64; 3]) -> Option<[f64; 3]> {
    let dir = [m.pos[0] - from[0], m.pos[2] - from[2]];
    let restrict = mob_restricted(m, h as f64);
    generate(m, cx, |m, cx| {
        let d = direction_within(&mut m.rng, 0.0, h as f64, v, 0, dir[0], dir[1], std::f32::consts::FRAC_PI_2 as f64)?;
        default_toward(m, cx, h as f64, restrict, d)
    })
}

// ----- LandRandomPos -----

/// `LandRandomPos.movePosUpOutOfSolid`.
pub fn up_out_of_solid(m: &Mob, cx: &Cx, p: [i32; 3]) -> Option<[i32; 3]> {
    let p = move_up_out_of_solid(p, max_y(cx), |q| is_solid(cx, q));
    (!is_water(cx, p) && !has_malus(m, cx, p)).then_some(p)
}

/// `LandRandomPos.generateRandomPosTowardDirection`.
pub fn land_toward(m: &mut Mob, cx: &Cx, h: f64, restrict: bool, dir: [i32; 3]) -> Option<[i32; 3]> {
    let p = toward_direction(m, h, dir);
    (!outside_limits(cx, p) && !restricted(restrict, m, p) && !not_stable(m, cx, p)).then_some(p)
}

/// `LandRandomPos.getPos`.
pub fn land_pos(m: &mut Mob, cx: &Cx, h: i32, v: i32) -> Option<[f64; 3]> {
    land_pos_weighted(m, cx, h, v, |m, cx, p| m.b.walk_target_value(m, cx, p) as f64)
}

pub fn land_pos_weighted(m: &mut Mob, cx: &Cx, h: i32, v: i32, w: impl Fn(&Mob, &Cx, [i32; 3]) -> f64) -> Option<[f64; 3]> {
    let restrict = mob_restricted(m, h as f64);
    generate_weighted(
        m,
        cx,
        |m, cx| {
            let d = direction(&mut m.rng, h, v);
            let p = land_toward(m, cx, h as f64, restrict, d)?;
            up_out_of_solid(m, cx, p)
        },
        w,
    )
}

fn land_in_direction(m: &mut Mob, cx: &Cx, min_h: f64, max_h: f64, v: i32, dir: [f64; 2], restrict: bool) -> Option<[f64; 3]> {
    generate(m, cx, |m, cx| {
        let d = direction_within(&mut m.rng, min_h, max_h, v, 0, dir[0], dir[1], std::f32::consts::FRAC_PI_2 as f64)?;
        let p = land_toward(m, cx, max_h, restrict, d)?;
        up_out_of_solid(m, cx, p)
    })
}

/// `LandRandomPos.getPosTowards`.
pub fn land_towards(m: &mut Mob, cx: &Cx, h: i32, v: i32, to: [f64; 3]) -> Option<[f64; 3]> {
    let dir = [to[0] - m.pos[0], to[2] - m.pos[2]];
    let restrict = mob_restricted(m, h as f64);
    land_in_direction(m, cx, 0.0, h as f64, v, dir, restrict)
}

/// `LandRandomPos.getPosAway`.
pub fn land_away(m: &mut Mob, cx: &Cx, h: i32, v: i32, from: [f64; 3]) -> Option<[f64; 3]> {
    land_away_range(m, cx, 0.0, h as f64, v, from)
}

pub fn land_away_range(m: &mut Mob, cx: &Cx, min_h: f64, max_h: f64, v: i32, from: [f64; 3]) -> Option<[f64; 3]> {
    let mut dir = [m.pos[0] - from[0], m.pos[1] - from[1], m.pos[2] - from[2]];
    if dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2] == 0.0 {
        dir = [m.rng.double() - 0.5, 0.0, m.rng.double() - 0.5];
    }
    let restrict = mob_restricted(m, max_h);
    land_in_direction(m, cx, min_h, max_h, v, [dir[0], dir[2]], restrict)
}

// ----- flying mobs -----

/// `AirRandomPos.getPosTowards`.
pub fn air_towards(m: &mut Mob, cx: &Cx, h: i32, v: i32, fly: i32, to: [f64; 3], max_rad: f64) -> Option<[f64; 3]> {
    let dir = [to[0] - m.pos[0], to[2] - m.pos[2]];
    let restrict = mob_restricted(m, h as f64);
    generate(m, cx, |m, cx| air_and_water_one(m, cx, h, v, fly, dir[0], dir[1], max_rad, restrict).filter(|&p| !is_water(cx, p)))
}

/// `AirAndWaterRandomPos.getPos`.
#[allow(clippy::too_many_arguments)]
pub fn air_and_water(m: &mut Mob, cx: &Cx, h: i32, v: i32, fly: i32, xd: f64, zd: f64, max_rad: f64) -> Option<[f64; 3]> {
    let restrict = mob_restricted(m, h as f64);
    generate(m, cx, |m, cx| air_and_water_one(m, cx, h, v, fly, xd, zd, max_rad, restrict))
}

/// `AirAndWaterRandomPos.generateRandomPos`.
#[allow(clippy::too_many_arguments)]
pub fn air_and_water_one(m: &mut Mob, cx: &Cx, h: i32, v: i32, fly: i32, xd: f64, zd: f64, max_rad: f64, restrict: bool) -> Option<[i32; 3]> {
    let d = direction_within(&mut m.rng, 0.0, h as f64, v, fly, xd, zd, max_rad)?;
    let p = toward_direction(m, h as f64, d);
    if outside_limits(cx, p) || restricted(restrict, m, p) {
        return None;
    }
    let p = move_up_out_of_solid(p, max_y(cx), |q| is_solid(cx, q));
    (!has_malus(m, cx, p)).then_some(p)
}

/// `HoverRandomPos.getPos`: a spot `above` blocks over solid ground (bees, allays).
#[allow(clippy::too_many_arguments)]
pub fn hover(m: &mut Mob, cx: &Cx, h: i32, v: i32, xd: f64, zd: f64, max_rad: f32, above: i32, min_above: i32) -> Option<[f64; 3]> {
    let restrict = mob_restricted(m, h as f64);
    generate(m, cx, |m, cx| {
        let d = direction_within(&mut m.rng, 0.0, h as f64, v, 0, xd, zd, max_rad as f64)?;
        let p = land_toward(m, cx, h as f64, restrict, d)?;
        let p = move_up_to_above_solid(p, m.rng.int(above - min_above + 1) + min_above, max_y(cx), |q| is_solid(cx, q));
        (!is_water(cx, p) && !has_malus(m, cx, p)).then_some(p)
    })
}
