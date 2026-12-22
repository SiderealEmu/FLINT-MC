//! How one gets from one keyframe to the next (vanilla `EasingType` and `Ease`).

use crate::nbt::Tag;
use crate::world::worldgen::mth;
use std::f32::consts::{FRAC_PI_2, PI};

/// The names of the plain ones (`EasingType.SIMPLE_REGISTRY`).
pub const NAMES: [&str; 32] = [
    "constant",
    "linear",
    "in_back",
    "in_bounce",
    "in_circ",
    "in_cubic",
    "in_elastic",
    "in_expo",
    "in_quad",
    "in_quart",
    "in_quint",
    "in_sine",
    "in_out_back",
    "in_out_bounce",
    "in_out_circ",
    "in_out_cubic",
    "in_out_elastic",
    "in_out_expo",
    "in_out_quad",
    "in_out_quart",
    "in_out_quint",
    "in_out_sine",
    "out_back",
    "out_bounce",
    "out_circ",
    "out_cubic",
    "out_elastic",
    "out_expo",
    "out_quad",
    "out_quart",
    "out_quint",
    "out_sine",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Ease {
    Plain(&'static str),
    /// `cubic_bezier`: x1, y1, x2, y2.
    Bezier([f32; 4]),
}

impl Ease {
    /// As a track has it (`env_format::timeline`); without one the way is straight.
    pub fn read(t: Option<&Tag>) -> Ease {
        let name = t.and_then(Tag::as_str).unwrap_or("linear");
        if let Some(l) = t.and_then(Tag::as_compound).and_then(|c| c.get("cubic_bezier")).and_then(Tag::as_list) {
            return Ease::Bezier(std::array::from_fn(|i| l.get(i).and_then(Tag::as_f64).unwrap_or(0.0) as f32));
        }
        Ease::Plain(NAMES.iter().find(|n| **n == name).copied().unwrap_or("linear"))
    }

    /// How far along one is after a part `x` of the time.
    pub fn at(&self, x: f32) -> f32 {
        let name = match self {
            Ease::Plain(n) => *n,
            Ease::Bezier(c) => return bezier(*c, x),
        };
        // In Java these go by doubles.
        let d = x as f64;
        let pow = f64::powf;
        match name {
            "constant" => 0.0,
            "in_back" => x * x * (2.70158 * x - 1.70158),
            "in_bounce" => 1.0 - out_bounce(1.0 - x),
            "in_circ" => -((1.0 - x * x) as f64).sqrt() as f32 + 1.0,
            "in_cubic" => cube(x),
            "in_elastic" if x == 0.0 || x == 1.0 => x,
            "in_elastic" => (-pow(2.0, 10.0 * d - 10.0) * ((d * 10.0 - 10.75) * THIRD).sin()) as f32,
            "in_expo" if x == 0.0 => 0.0,
            "in_expo" => pow(2.0, 10.0 * d - 10.0) as f32,
            "in_quad" => x * x,
            "in_quart" => square(square(x)),
            "in_quint" => square(square(x)) * x,
            "in_sine" => 1.0 - mth::cos((x * FRAC_PI_2) as f64),
            "in_out_back" if x < 0.5 => 4.0 * x * x * (7.189819 * x - 2.5949094) / 2.0,
            "in_out_back" => {
                let t = 2.0 * x - 2.0;
                (t * t * (3.5949094 * t + 2.5949094) + 2.0) / 2.0
            }
            "in_out_bounce" if x < 0.5 => (1.0 - out_bounce(1.0 - 2.0 * x)) / 2.0,
            "in_out_bounce" => (1.0 + out_bounce(2.0 * x - 1.0)) / 2.0,
            "in_out_circ" if x < 0.5 => ((1.0 - (1.0 - pow(2.0 * d, 2.0)).sqrt()) / 2.0) as f32,
            "in_out_circ" => (((1.0 - pow(-2.0 * d + 2.0, 2.0)).sqrt() + 1.0) / 2.0) as f32,
            "in_out_cubic" if x < 0.5 => 4.0 * cube(x),
            "in_out_cubic" => rest(d, 3.0),
            "in_out_elastic" if x == 0.0 || x == 1.0 => x,
            "in_out_elastic" => {
                let sin = ((20.0 * d - 11.125) * PI as f64 * 4.0 / 9.0).sin();
                if x < 0.5 { (-(pow(2.0, 20.0 * d - 10.0) * sin) / 2.0) as f32 } else { (pow(2.0, -20.0 * d + 10.0) * sin / 2.0 + 1.0) as f32 }
            }
            "in_out_expo" if x == 0.0 || x == 1.0 => x,
            "in_out_expo" if x < 0.5 => (pow(2.0, 20.0 * d - 10.0) / 2.0) as f32,
            "in_out_expo" => ((2.0 - pow(2.0, -20.0 * d + 10.0)) / 2.0) as f32,
            "in_out_quad" if x < 0.5 => 2.0 * square(x),
            "in_out_quad" => rest(d, 2.0),
            "in_out_quart" if x < 0.5 => 8.0 * square(square(x)),
            "in_out_quart" => rest(d, 4.0),
            "in_out_quint" if x < 0.5 => 16.0 * x * x * x * x * x,
            "in_out_quint" => rest(d, 5.0),
            "in_out_sine" => -(mth::cos((PI * x) as f64) - 1.0) / 2.0,
            "out_back" => 1.0 + 2.70158 * cube(x - 1.0) + 1.70158 * square(x - 1.0),
            "out_bounce" => out_bounce(x),
            "out_circ" => ((1.0 - square(x - 1.0)) as f64).sqrt() as f32,
            "out_cubic" => 1.0 - cube(1.0 - x),
            "out_elastic" if x == 0.0 || x == 1.0 => x,
            "out_elastic" => (pow(2.0, -10.0 * d) * ((d * 10.0 - 0.75) * THIRD).sin() + 1.0) as f32,
            "out_expo" if x == 1.0 => 1.0,
            "out_expo" => 1.0 - pow(2.0, -10.0 * d) as f32,
            "out_quad" => 1.0 - square(1.0 - x),
            "out_quart" => 1.0 - square(square(1.0 - x)),
            "out_quint" => 1.0 - pow(1.0 - d, 5.0) as f32,
            "out_sine" => mth::sin((x * FRAC_PI_2) as f64),
            _ => x,
        }
    }
}

/// `(float) (Math.PI * 2.0 / 3.0)`.
const THIRD: f64 = (std::f64::consts::PI * 2.0 / 3.0) as f32 as f64;

fn square(x: f32) -> f32 {
    x * x
}

fn cube(x: f32) -> f32 {
    x * x * x
}

/// The second half of the powers.
fn rest(x: f64, n: f64) -> f32 {
    (1.0 - (-2.0 * x + 2.0).powf(n) / 2.0) as f32
}

fn out_bounce(x: f32) -> f32 {
    if x < 0.36363637 {
        7.5625 * square(x)
    } else if x < 0.72727275 {
        7.5625 * square(x - 0.54545456) + 0.75
    } else if (x as f64) < 0.9090909090909091 {
        7.5625 * square(x - 0.8181818) + 0.9375
    } else {
        7.5625 * square(x - 0.95454544) + 0.984375
    }
}

/// `EasingType.CubicBezier.apply`.
pub fn bezier([x1, y1, x2, y2]: [f32; 4], x: f32) -> f32 {
    let curve = |a: f32, b: f32| (3.0 * a - 3.0 * b + 1.0, -6.0 * a + 3.0 * b, 3.0 * a);
    let (xs, ys) = (curve(x1, x2), curve(y1, y2));
    let on = |(a, b, c): (f32, f32, f32), t: f32| ((a * t + b) * t + c) * t;
    let mut t = x;
    for _ in 0..4 {
        let off = on(xs, t) - x;
        if off.abs() < 1.0e-5 {
            return on(ys, t);
        }
        let slope = (3.0 * xs.0 * t + 2.0 * xs.1) * t + xs.2;
        if slope < 1.0e-5 {
            break;
        }
        t -= (off / slope).clamp(-0.25, 0.25);
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    while lo < hi {
        let off = on(xs, t) - x;
        if off.abs() < 1.0e-5 {
            break;
        }
        if off < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let next = (hi + lo) / 2.0;
        if next == t {
            break;
        }
        t = next;
    }
    on(ys, t)
}
