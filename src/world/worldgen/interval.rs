//! `net.minecraft.util.Interval`: float ranges of density functions. The density function
//! compiler uses them to drop clamps and min/max branches, so they are ported exactly.

/// Java's `Math.max(float, float)` (NaN wins, +0 beats -0).
#[inline]
pub fn jmax(a: f32, b: f32) -> f32 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && a.to_bits() == 0x8000_0000 {
        return b;
    }
    if a >= b { a } else { b }
}

/// Java's `Math.min(float, float)`.
#[inline]
pub fn jmin(a: f32, b: f32) -> f32 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && b.to_bits() == 0x8000_0000 {
        return b;
    }
    if a <= b { a } else { b }
}

/// Java's `Math.clamp(float, float, float)`.
#[inline]
pub fn jclamp(v: f32, min: f32, max: f32) -> f32 {
    jmin(max, jmax(v, min))
}

/// Java's `Math.signum(float)`.
#[inline]
pub fn jsignum(v: f32) -> f32 {
    if v == 0.0 || v.is_nan() { v } else { 1f32.copysign(v) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub min: f32,
    pub max: f32,
    nai: bool,
}

pub const NAI: Interval = Interval { min: f32::NAN, max: f32::NAN, nai: true };
pub const INFINITE: Interval = Interval { min: f32::NEG_INFINITY, max: f32::INFINITY, nai: false };

#[inline]
fn mul_bound(l: f32, r: f32) -> f32 {
    if l != 0.0 && r != 0.0 { l * r } else { 0.0 }
}

impl Interval {
    pub fn of(min: f32, max: f32) -> Interval {
        debug_assert!(!(max < min) && !min.is_nan() && !max.is_nan(), "bad interval {min} {max}");
        Interval { min, max, nai: false }
    }
    pub fn symmetric(r: f32) -> Interval {
        Self::of(-r, r)
    }
    pub fn exact(v: f32) -> Interval {
        Self::of(v, v)
    }
    pub fn is_nai(&self) -> bool {
        self.nai
    }
    pub fn contains(&self, v: f32) -> bool {
        v >= self.min && v <= self.max
    }

    pub fn encapsulating(list: impl IntoIterator<Item = Interval>) -> Interval {
        let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in list {
            if !i.nai {
                min = jmin(i.min, min);
                max = jmax(i.max, max);
            }
        }
        if max < min { NAI } else { Self::of(min, max) }
    }

    pub fn encapsulating2(a: f32, b: f32) -> Interval {
        match (a.is_nan(), b.is_nan()) {
            (true, true) => NAI,
            (true, false) => Self::exact(b),
            (false, true) => Self::exact(a),
            _ => Self::of(jmin(a, b), jmax(a, b)),
        }
    }

    fn encapsulating_v(first: Interval, second: f32) -> Interval {
        if second.is_nan() {
            first
        } else if first.nai {
            Self::exact(second)
        } else {
            Self::of(jmin(first.min, second), jmax(first.max, second))
        }
    }

    fn checked(min: f32, max: f32) -> Interval {
        if min.is_nan() || max.is_nan() { NAI } else { Self::of(min, max) }
    }

    pub fn add(l: Interval, r: Interval) -> Interval {
        Self::checked(l.min + r.min, l.max + r.max)
    }
    pub fn sub(l: Interval, r: Interval) -> Interval {
        Self::checked(l.min - r.max, l.max - r.min)
    }
    pub fn mul(l: Interval, r: Interval) -> Interval {
        if l.nai || r.nai {
            return NAI;
        }
        let a = mul_bound(l.min, r.min);
        let b = mul_bound(l.min, r.max);
        let c = mul_bound(l.max, r.min);
        let d = mul_bound(l.max, r.max);
        Self::of(jmin(jmin(a, b), jmin(c, d)), jmax(jmax(a, b), jmax(c, d)))
    }
    pub fn reciprocal(i: Interval) -> Interval {
        if i.nai || (i.min == 0.0 && i.max == 0.0) {
            NAI
        } else if !i.contains(0.0) {
            Self::of(1.0 / i.max, 1.0 / i.min)
        } else if i.max == 0.0 {
            Self::of(f32::NEG_INFINITY, 1.0 / i.min)
        } else if i.min == 0.0 {
            Self::of(1.0 / i.max, f32::INFINITY)
        } else {
            INFINITE
        }
    }
    pub fn div(l: Interval, r: Interval) -> Interval {
        Self::mul(l, Self::reciprocal(r))
    }
    pub fn min(l: Interval, r: Interval) -> Interval {
        if l.nai || r.nai { NAI } else { Self::of(jmin(l.min, r.min), jmin(l.max, r.max)) }
    }
    pub fn max(l: Interval, r: Interval) -> Interval {
        if l.nai || r.nai { NAI } else { Self::of(jmax(l.min, r.min), jmax(l.max, r.max)) }
    }
    pub fn clamp(i: Interval, min: f32, max: f32) -> Interval {
        if i.nai {
            NAI
        } else if i.min >= max {
            Self::of(max, max)
        } else if i.max <= min {
            Self::of(min, min)
        } else {
            Self::of(jmax(i.min, min), jmin(i.max, max))
        }
    }
    pub fn abs(i: Interval) -> Interval {
        if i.nai {
            return NAI;
        }
        let max = jmax(i.min.abs(), i.max.abs());
        if i.contains(0.0) { Self::of(0.0, max) } else { Self::of(jmin(i.min.abs(), i.max.abs()), max) }
    }
    pub fn square(i: Interval) -> Interval {
        if i.nai {
            return NAI;
        }
        let max = jmax(i.min * i.min, i.max * i.max);
        if i.contains(0.0) { Self::of(0.0, max) } else { Self::of(jmin(i.min * i.min, i.max * i.max), max) }
    }
    pub fn map_monotonic(i: Interval, f: impl Fn(f32) -> f32) -> Interval {
        if i.nai {
            return NAI;
        }
        let (a, b) = (f(i.min), f(i.max));
        Self::of(jmin(a, b), jmax(a, b))
    }
    pub fn log(i: Interval) -> Interval {
        if i.max < 0.0 {
            return NAI;
        }
        Self::map_monotonic(Self::max(i, Self::exact(0.0)), |x| (x as f64).ln() as f32)
    }
    pub fn sign(i: Interval) -> Interval {
        if i.nai {
            NAI
        } else if i.min == i.max {
            Self::exact(jsignum(i.min))
        } else if i.contains(0.0) {
            if i.min == 0.0 {
                Self::of(0.0, 1.0)
            } else if i.max == 0.0 {
                Self::of(-1.0, 0.0)
            } else {
                Self::of(-1.0, 1.0)
            }
        } else {
            Self::exact(if i.min > 0.0 { 1.0 } else { -1.0 })
        }
    }

    pub fn pow(base: Interval, exp: Interval) -> Interval {
        if base.nai || exp.nai {
            return NAI;
        }
        if base.min == base.max {
            return pow_base(base.min, exp);
        }
        let mut r = Self::encapsulating([pow_base(base.min, exp), pow_base(base.max, exp)]);
        if base.contains(0.0) {
            if base.max > 0.0 {
                r = Self::encapsulating([r, pow_base(0.0, exp)]);
            }
            if base.min < 0.0 {
                r = Self::encapsulating([r, pow_base(-0.0, exp)]);
            }
        }
        r
    }

    pub fn lerp(alpha: Interval, first: Interval, second: Interval) -> Interval {
        if alpha.nai || first.nai || second.nai {
            return NAI;
        }
        Self::encapsulating([
            Self::lerp_v(alpha, first.min, second.min),
            Self::lerp_v(alpha, first.max, second.min),
            Self::lerp_v(alpha, first.min, second.max),
            Self::lerp_v(alpha, first.max, second.max),
        ])
    }

    fn lerp_v(alpha: Interval, first: f32, second: f32) -> Interval {
        if alpha.nai || first.is_nan() || second.is_nan() {
            return NAI;
        }
        if first.is_finite() && second.is_finite() {
            let b = |a: f32| first + mul_bound(a, second - first);
            return Self::encapsulating2(b(alpha.min), b(alpha.max));
        }
        if first == second {
            return Self::exact(first);
        }
        let inf = |a: f32| -> f32 {
            let fp = mul_bound(1.0 - a, first);
            let sp = mul_bound(a, second);
            if !fp.is_infinite() || !sp.is_infinite() {
                fp + sp
            } else if a <= 0.0 {
                if second > first { f32::NEG_INFINITY } else { f32::INFINITY }
            } else if a >= 1.0 {
                if second > first { f32::INFINITY } else { f32::NEG_INFINITY }
            } else {
                f32::NAN
            }
        };
        let (a, b) = (inf(alpha.min), inf(alpha.max));
        if a.is_nan() || b.is_nan() { NAI } else { Self::encapsulating2(a, b) }
    }
}

fn pow_base(base: f32, exp: Interval) -> Interval {
    if base.is_nan() || exp.nai {
        return NAI;
    }
    let p = |b: f32, e: f32| (b as f64).powf(e as f64) as f32;
    if exp.min == exp.max {
        let v = p(base, exp.min);
        return if v.is_nan() { NAI } else { Interval::exact(v) };
    }
    if base == 0.0 {
        let z = if exp.contains(0.0) {
            if exp.max == 0.0 {
                Interval::of(1.0, f32::INFINITY)
            } else if exp.min == 0.0 {
                Interval::of(0.0, 1.0)
            } else {
                Interval::of(0.0, f32::INFINITY)
            }
        } else if exp.max < 0.0 {
            Interval::exact(f32::INFINITY)
        } else {
            Interval::exact(0.0)
        };
        return Interval::mul(z, Interval::exact(1f32.copysign(base)));
    }
    if base == 1.0 {
        return Interval::exact(1.0);
    }
    if base > 0.0 {
        if exp.min.is_finite() && exp.max.is_finite() {
            return Interval::encapsulating2(p(base, exp.min), p(base, exp.max));
        }
        if exp.min.is_infinite() && exp.max.is_infinite() {
            return Interval::of(0.0, f32::INFINITY);
        }
        if exp.min.is_infinite() {
            return if base < 1.0 { Interval::of(p(base, exp.max), f32::INFINITY) } else { Interval::of(0.0, p(base, exp.max)) };
        }
        return if base < 1.0 { Interval::of(0.0, p(base, exp.min)) } else { Interval::of(p(base, exp.min), f32::INFINITY) };
    }
    let lo = (exp.min as f64).ceil() as f32;
    let hi = (exp.max as f64).floor() as f32;
    if hi < lo {
        return NAI;
    }
    let bl = p(base, lo);
    let bh = p(base, hi);
    let mut r = Interval::encapsulating2(bl, bh);
    if lo.is_infinite() {
        r = Interval::encapsulating_v(r, -bl);
    } else if lo + 1.0 < hi {
        r = Interval::encapsulating_v(r, p(base, lo + 1.0));
    }
    if hi.is_infinite() {
        r = Interval::encapsulating_v(r, -bh);
    } else if hi - 1.0 > lo {
        r = Interval::encapsulating_v(r, p(base, hi - 1.0));
    }
    r
}
