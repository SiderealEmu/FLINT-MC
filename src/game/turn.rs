//! Turning things in space: rotations as quaternions, the 24 ways a block can stand on the
//! grid, and what a block's state becomes when the block is turned one of those ways.
//!
//! Vanilla turns blocks round the vertical axis only (`BlockState.rotate`); those turns are
//! taken from vanilla's own table. A moving structure (`mob::decor::moving`) can also be
//! tipped over, a drawbridge or a windmill, so the other turns are worked out from the
//! properties that name a direction. What cannot stand the new way keeps the way it stood.

use crate::data::blocks::registry;
use crate::game::kind::set_str;
use crate::world::worldgen::structure::piece::{Rotation, rotate_state};

/// A rotation as a unit quaternion: x, y, z, w.
pub type Quat = [f64; 4];

pub const NO_TURN: Quat = [0.0, 0.0, 0.0, 1.0];

/// `degrees` round `axis`, anticlockwise for who looks from the axis' end to its start (as a
/// screw goes). `None` for an axis with no direction, or for numbers that are none.
pub fn about(axis: [f64; 3], degrees: f64) -> Option<Quat> {
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if !len.is_finite() || !degrees.is_finite() || len < 1e-9 {
        return None;
    }
    let (sin, cos) = (degrees.to_radians() / 2.0).sin_cos();
    Some([axis[0] / len * sin, axis[1] / len * sin, axis[2] / len * sin, cos])
}

/// First `b`, then `a`, both round the world's axes.
pub fn then(b: Quat, a: Quat) -> Quat {
    normal([
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ])
}

/// The rotation at length one (no rotation for one that has none).
pub fn normal(q: Quat) -> Quat {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if !len.is_finite() || len < 1e-9 {
        return NO_TURN;
    }
    [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
}

/// The rotation as a matrix, `[row][column]`.
fn matrix(q: Quat) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Where the rotation takes a point.
pub fn turned(q: Quat, p: [f64; 3]) -> [f64; 3] {
    let m = matrix(q);
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2])
}

/// The rotation that undoes this one.
pub fn undone(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Where a line from `from` along `d` goes into a box (low corner, high corner) and out of it
/// again, in lengths of `d`; None when it misses it. (Below 0 is before its start.)
pub fn through(b: [f64; 6], from: [f64; 3], d: [f64; 3]) -> Option<(f64, f64)> {
    let (mut enter, mut leave) = (f64::NEG_INFINITY, f64::INFINITY);
    for i in 0..3 {
        if d[i] == 0.0 {
            if from[i] < b[i] || from[i] > b[i + 3] {
                return None;
            }
            continue;
        }
        let (x, y) = ((b[i] - from[i]) / d[i], (b[i + 3] - from[i]) / d[i]);
        (enter, leave) = (enter.max(x.min(y)), leave.min(x.max(y)));
    }
    (enter <= leave).then_some((enter, leave))
}

/// The side a line goes into a box through (`through`): down, up, north, south, west, east.
pub fn side_met(b: [f64; 6], from: [f64; 3], d: [f64; 3]) -> u8 {
    let into = |i: usize| if d[i] == 0.0 { f64::NEG_INFINITY } else { (if d[i] > 0.0 { b[i] } else { b[i + 3] } - from[i]) / d[i] };
    let i = (0..3).max_by(|&x, &y| into(x).total_cmp(&into(y))).unwrap_or(1);
    [4, 0, 2][i] + (d[i] < 0.0) as u8
}

/// The rotation a part `t` (0 to 1) of the way from `a` to `b`, the short way round.
pub fn between(a: Quat, b: Quat, t: f64) -> Quat {
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    dot *= sign;
    let (ka, kb) = if dot > 0.999_999 {
        (1.0 - t, t)
    } else {
        let angle = dot.min(1.0).acos();
        (((1.0 - t) * angle).sin() / angle.sin(), (t * angle).sin() / angle.sin())
    };
    normal([0, 1, 2, 3].map(|i| a[i] * ka + b[i] * kb * sign))
}

/// The angle between two rotations, in degrees.
pub fn apart(a: Quat, b: Quat) -> f64 {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]).abs().min(1.0);
    2.0 * dot.acos().to_degrees()
}

/// One of the 24 ways a cube stands on the grid: a rotation matrix of ones and zeros,
/// `[row][column]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quarter([[i32; 3]; 3]);

impl Quarter {
    pub const NONE: Quarter = Quarter([[1, 0, 0], [0, 1, 0], [0, 0, 1]]);

    /// The way that is nearest to a rotation.
    pub fn nearest(q: Quat) -> Quarter {
        let m = matrix(q);
        let mut best = (f64::MIN, Quarter::NONE);
        for perm in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            for signs in 0..8 {
                let mut c = [[0i32; 3]; 3];
                for row in 0..3 {
                    c[row][perm[row]] = if signs >> row & 1 == 0 { 1 } else { -1 };
                }
                let det = c[0][0] * (c[1][1] * c[2][2] - c[1][2] * c[2][1]) - c[0][1] * (c[1][0] * c[2][2] - c[1][2] * c[2][0])
                    + c[0][2] * (c[1][0] * c[2][1] - c[1][1] * c[2][0]);
                if det != 1 {
                    continue; // a mirror image
                }
                let fit: f64 = (0..9).map(|i| m[i / 3][i % 3] * c[i / 3][i % 3] as f64).sum();
                // (A clear step, so that a rotation halfway between two always gives the
                // same one.)
                if fit > best.0 + 1e-6 {
                    best = (fit, Quarter(c));
                }
            }
        }
        best.1
    }

    pub fn apply(&self, p: [i32; 3]) -> [i32; 3] {
        let m = &self.0;
        [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2])
    }

    /// The turn round the vertical axis this is, if it is one.
    fn upright(&self) -> Option<Rotation> {
        if self.0[1][1] != 1 {
            return None;
        }
        Some(match self.apply([0, 0, -1]) {
            [1, 0, 0] => Rotation::Cw90,
            [0, 0, 1] => Rotation::Cw180,
            [-1, 0, 0] => Rotation::Ccw90,
            _ => Rotation::None,
        })
    }
}

const SIDES: [(&str, [i32; 3]); 6] =
    [("down", [0, -1, 0]), ("up", [0, 1, 0]), ("north", [0, 0, -1]), ("south", [0, 0, 1]), ("west", [-1, 0, 0]), ("east", [1, 0, 0])];

fn side(name: &str) -> Option<[i32; 3]> {
    SIDES.iter().find(|s| s.0 == name).map(|s| s.1)
}

fn side_name(d: [i32; 3]) -> &'static str {
    SIDES.iter().find(|s| s.1 == d).map_or("north", |s| s.0)
}

fn back(d: [i32; 3]) -> [i32; 3] {
    d.map(|v| -v)
}

/// `top` and `bottom` as directions, and back.
fn end(name: &str) -> [i32; 3] {
    [0, if name == "top" { 1 } else { -1 }, 0]
}

fn end_name(d: [i32; 3]) -> &'static str {
    if d[1] > 0 { "top" } else { "bottom" }
}

/// What a block's state is once the block is turned.
pub fn turn_state(state: u16, q: Quarter) -> u16 {
    if q == Quarter::NONE {
        return state;
    }
    if let Some(r) = q.upright() {
        let s = rotate_state(state, r);
        if s != state {
            return s;
        }
        // (The same: it looks alike from every side, or vanilla's table does not know it.)
    }
    let r = registry();
    let get = |k: &str| r.prop(state, k);
    let level = |d: [i32; 3]| d[1] == 0;
    // Sets a property, where the block has that value.
    let put = |s: u16, k: &str, v: &str| {
        let fits = r.block_of(s).props.iter().any(|p| p.name == k && p.values.contains(&v));
        if fits { set_str(s, k, v) } else { s }
    };
    let mut s = state;
    if let Some(a) = get("axis") {
        let d = q.apply(match a {
            "x" => [1, 0, 0],
            "y" => [0, 1, 0],
            _ => [0, 0, 1],
        });
        s = put(
            s,
            "axis",
            if d[0] != 0 {
                "x"
            } else if d[1] != 0 {
                "y"
            } else {
                "z"
            },
        );
    }
    // Glow lichen, mushroom blocks, chorus plants: a side each.
    if SIDES.iter().all(|(n, _)| get(n).is_some()) {
        for (n, d) in SIDES {
            s = put(s, side_name(q.apply(d)), get(n).unwrap_or("false"));
        }
    }
    if let Some(v) = get("vertical_direction") {
        let d = q.apply(side(v).unwrap_or([0, 1, 0]));
        s = put(s, "vertical_direction", side_name(d));
    }
    // A jigsaw's or crafter's front and top.
    if let Some((front, top)) = get("orientation").and_then(|o| o.split_once('_')) {
        let (f, t) = (q.apply(side(front).unwrap_or([0, 0, -1])), q.apply(side(top).unwrap_or([0, 1, 0])));
        let t = if level(f) { [0, 1, 0] } else { t };
        s = put(s, "orientation", &format!("{}_{}", side_name(f), side_name(t)));
    }
    if let Some(t) = get("type").filter(|t| matches!(*t, "top" | "bottom")) {
        let d = q.apply(end(t));
        if !level(d) {
            s = put(s, "type", end_name(d));
        }
    }
    let Some(facing) = get("facing").and_then(side) else { return s };
    let f = q.apply(facing);
    let half = get("half").filter(|h| matches!(*h, "top" | "bottom"));
    match (half, get("open"), get("face")) {
        // A trapdoor lies against its half, or open against the side behind it.
        (Some(h), Some(open), _) => {
            let lies = if open == "true" { back(facing) } else { end(h) };
            let lies = q.apply(lies);
            if level(lies) {
                s = put(put(s, "open", "true"), "facing", side_name(back(lies)));
            } else {
                s = put(put(s, "open", "false"), "half", end_name(lies));
                if level(f) {
                    s = put(s, "facing", side_name(f));
                }
            }
        }
        // Stairs are full at their half and at their back: which is which does not show.
        (Some(h), None, _) => {
            let e = q.apply(end(h));
            if !level(e) {
                s = put(put(s, "facing", side_name(f)), "half", end_name(e));
            } else if !level(f) {
                s = put(put(s, "facing", side_name(e)), "half", end_name(f));
            } else {
                s = put(s, "facing", side_name(f));
            }
        }
        // A lever, button or grindstone hangs on a floor, a wall or a ceiling.
        (None, _, Some(face)) => {
            let on = match face {
                "floor" => [0, -1, 0],
                "ceiling" => [0, 1, 0],
                _ => back(facing),
            };
            let on = q.apply(on);
            if level(on) {
                s = put(put(s, "face", "wall"), "facing", side_name(back(on)));
            } else {
                s = put(s, "face", if on[1] < 0 { "floor" } else { "ceiling" });
                let along = if level(f) { f } else { q.apply([0, 1, 0]) };
                if level(along) {
                    s = put(s, "facing", side_name(along));
                }
            }
        }
        _ => s = put(s, "facing", side_name(f)),
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const Y: [f64; 3] = [0.0, 1.0, 0.0];
    const Z: [f64; 3] = [0.0, 0.0, 1.0];

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    fn st(s: &str) -> u16 {
        let (name, props) = s.split_once('[').unwrap_or((s, "]"));
        let mut v = registry().block(name).unwrap().default;
        for p in props.trim_end_matches(']').split(',').filter(|p| !p.is_empty()) {
            let (k, x) = p.split_once('=').unwrap();
            v = set_str(v, k, x);
        }
        v
    }

    fn quarter(axis: [f64; 3], degrees: f64) -> Quarter {
        Quarter::nearest(about(axis, degrees).unwrap())
    }

    #[test]
    fn rotations_add_up_and_come_back() {
        // Round the upright axis, seen from above, anticlockwise: north goes to west.
        assert!(near(turned(about(Y, 90.0).unwrap(), [0.0, 0.0, -1.0]), [-1.0, 0.0, 0.0]));
        assert!(near(turned(about(X, 90.0).unwrap(), [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]));
        let (a, b) = (about(X, 90.0).unwrap(), about([0.0, 5.0, 0.0], 90.0).unwrap());
        let p = [1.0, 2.0, 3.0];
        assert!(near(turned(then(a, b), p), turned(b, turned(a, p))), "a, then b");
        let mut q = NO_TURN;
        for _ in 0..360 {
            q = then(q, about([1.0, 2.0, 3.0], 1.0).unwrap());
        }
        assert!(apart(q, NO_TURN) < 1e-4, "a full circle in small steps");
        assert!(near(turned(between(NO_TURN, about(Z, 80.0).unwrap(), 0.25), X), turned(about(Z, 20.0).unwrap(), X)));
        assert!((apart(NO_TURN, about(Z, -80.0).unwrap()) - 80.0).abs() < 1e-6);
        assert!(about([0.0; 3], 5.0).is_none() && about(X, f64::NAN).is_none());
        assert_eq!(normal([0.0; 4]), NO_TURN);
    }

    #[test]
    fn turns_are_undone_and_lines_meet_boxes() {
        let q = then(about([1.0, 2.0, 0.5], 70.0).unwrap(), about([0.0, 1.0, 0.0], -20.0).unwrap());
        assert!(near(turned(undone(q), turned(q, [1.0, -2.0, 3.0])), [1.0, -2.0, 3.0]));
        let unit = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        // In at the west, out at the east; the same from inside; and past it.
        let (into, out) = through(unit, [-1.0, 0.5, 0.5], [2.0, 0.0, 0.0]).unwrap();
        assert!((into - 0.5).abs() < 1e-9 && (out - 1.0).abs() < 1e-9);
        assert!(through(unit, [0.5; 3], [0.0, 0.0, 1.0]).is_some_and(|(into, out)| into <= 0.0 && (out - 0.5).abs() < 1e-9));
        assert!(through(unit, [-1.0, 1.5, 0.5], [2.0, 0.0, 0.0]).is_none());
        for (face, d) in [[0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]].into_iter().enumerate() {
            let from = d.map(|d: f64| 0.5 - 2.0 * d);
            assert_eq!(side_met(unit, from, d.map(|d| d * 4.0)), face as u8, "going {d:?}");
        }
    }

    #[test]
    fn there_are_24_ways_to_stand_and_the_nearest_is_found() {
        let mut ways = Vec::new();
        for a in 0..4 {
            for (axis, n) in [(X, 4), (Z, 4)] {
                for b in 0..n {
                    let q = then(about(axis, 90.0 * b as f64).unwrap(), about(Y, 90.0 * a as f64).unwrap());
                    let w = Quarter::nearest(q);
                    // It does with whole numbers what the rotation does.
                    let p = turned(q, [1.0, 2.0, 3.0]);
                    assert!(near(p, w.apply([1, 2, 3]).map(|v| v as f64)));
                    if !ways.contains(&w) {
                        ways.push(w);
                    }
                }
            }
        }
        assert_eq!(ways.len(), 24);
        assert_eq!(quarter(Y, 44.0), Quarter::NONE);
        assert_eq!(quarter(Y, 46.0), quarter(Y, 90.0));
        assert_eq!(quarter(Y, 45.0), quarter(Y, 45.0));
    }

    #[test]
    fn blocks_turn_round_the_upright_axis_as_vanillas_do() {
        let left = quarter(Y, 90.0);
        assert_eq!(turn_state(st("oak_stairs[facing=north,shape=inner_left]"), left), st("oak_stairs[facing=west,shape=inner_left]"));
        assert_eq!(turn_state(st("rail[shape=ascending_north]"), left), st("rail[shape=ascending_west]"));
        assert_eq!(turn_state(st("oak_fence[north=true]"), left), st("oak_fence[west=true]"));
        assert_eq!(turn_state(st("oak_sign[rotation=0]"), left), st("oak_sign[rotation=12]"));
        assert_eq!(turn_state(st("stone"), left), st("stone"));
    }

    #[test]
    fn blocks_tip_over() {
        // Forward: what was up looks north, what looked north looks down.
        let over = quarter(X, -90.0);
        assert_eq!(over.apply([0, 1, 0]), [0, 0, -1]);
        assert_eq!(over.apply([0, 0, -1]), [0, -1, 0]);
        for (from, to) in [
            ("oak_log[axis=y]", "oak_log[axis=z]"),
            ("oak_log[axis=x]", "oak_log[axis=x]"),
            ("piston[facing=up]", "piston[facing=north]"),
            ("piston[facing=north]", "piston[facing=down]"),
            ("piston[facing=east]", "piston[facing=east]"),
            // A chest cannot look down: it stays.
            ("chest[facing=north]", "chest[facing=north]"),
            // Full below and at the north becomes full at the south and below.
            ("oak_stairs[facing=north,half=bottom]", "oak_stairs[facing=south,half=bottom]"),
            ("oak_stairs[facing=south,half=bottom]", "oak_stairs[facing=south,half=top]"),
            ("oak_slab[type=top]", "oak_slab[type=top]"),
            // Lying below, it now stands at the south, open to the north.
            ("oak_trapdoor[facing=north,half=bottom,open=false]", "oak_trapdoor[facing=north,half=bottom,open=true]"),
            ("oak_trapdoor[facing=south,half=bottom,open=true]", "oak_trapdoor[facing=south,half=bottom,open=false]"),
            ("lever[face=floor,facing=north]", "lever[face=wall,facing=north]"),
            ("lever[face=wall,facing=south]", "lever[face=floor,facing=north]"),
            ("crafter[orientation=north_up]", "crafter[orientation=down_north]"),
            ("crafter[orientation=up_north]", "crafter[orientation=north_up]"),
            ("glow_lichen[down=true]", "glow_lichen[south=true]"),
            ("pointed_dripstone[vertical_direction=up]", "pointed_dripstone[vertical_direction=up]"),
        ] {
            assert_eq!(turn_state(st(from), over), st(to), "{from}");
        }
        let upside_down = quarter(Z, 180.0);
        for (from, to) in [
            ("oak_slab[type=top]", "oak_slab[type=bottom]"),
            ("oak_stairs[facing=north,half=bottom]", "oak_stairs[facing=north,half=top]"),
            ("oak_stairs[facing=east,half=bottom]", "oak_stairs[facing=west,half=top]"),
            ("pointed_dripstone[vertical_direction=up]", "pointed_dripstone[vertical_direction=down]"),
            ("lever[face=floor,facing=north]", "lever[face=ceiling,facing=north]"),
        ] {
            assert_eq!(turn_state(st(from), upside_down), st(to), "{from}");
        }
    }

    #[test]
    fn a_plugins_blocks_turn_too() {
        let shaft = registry().block(crate::data::blocks::TEST_SHAFT).unwrap().default;
        let up = if registry().prop(shaft, "axis").is_some() { set_str(shaft, "axis", "y") } else { shaft };
        let over = turn_state(up, quarter(X, 90.0));
        assert_ne!(over, up);
        assert_eq!(turn_state(over, quarter(X, 90.0)), up);
    }
}
