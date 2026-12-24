//! `f64::floor` and its like for x86-64 processors.
//!
//! Rust builds for the oldest x86-64 processors, which have no instruction that rounds down, so
//! every `floor` becomes a call of a function of that name. The one that comes with Rust takes the
//! number apart bit by bit, some 45 instructions. A game asks for the block a thing is in all the
//! time: that was 7% of all the instructions of a quiet tick. These here go by way of an integer
//! instead, a dozen instructions, with the same result for every number there is. As they have the
//! names the compiler calls, nothing else has to know of them.

use std::arch::x86_64::{_mm_cvttsd_si64, _mm_cvttss_si32, _mm_set_sd, _mm_set_ss};

/// From here on doubles have no fraction; nor do floats from `WHOLE_F32` on.
const WHOLE: f64 = (1u64 << 52) as f64;
const WHOLE_F32: f32 = (1u32 << 23) as f32;

/// The number without its fraction. Only for numbers smaller than `WHOLE`.
#[inline(always)]
fn cut(x: f64) -> f64 {
    // SAFETY: every x86-64 processor has SSE2.
    unsafe { _mm_cvttsd_si64(_mm_set_sd(x)) as f64 }
}

#[inline(always)]
fn cut_f32(x: f32) -> f32 {
    // SAFETY: as above.
    unsafe { _mm_cvttss_si32(_mm_set_ss(x)) as f32 }
}

/// 1 or 0, without a jump that would be guessed wrong half of the time.
#[inline(always)]
fn one_if(yes: bool) -> f64 {
    f64::from_bits(1f64.to_bits() & (yes as u64).wrapping_neg())
}

#[inline(always)]
fn one_if_f32(yes: bool) -> f32 {
    f32::from_bits(1f32.to_bits() & (yes as u32).wrapping_neg())
}

#[unsafe(no_mangle)]
extern "C" fn floor(x: f64) -> f64 {
    // (Also true for what is no number.)
    if !(x.abs() < WHOLE) {
        return x;
    }
    let whole = cut(x);
    // (What rounds to 0 keeps its sign.)
    (whole - one_if(whole > x)).copysign(x)
}

#[unsafe(no_mangle)]
extern "C" fn ceil(x: f64) -> f64 {
    if !(x.abs() < WHOLE) {
        return x;
    }
    let whole = cut(x);
    (whole + one_if(whole < x)).copysign(x)
}

#[unsafe(no_mangle)]
extern "C" fn trunc(x: f64) -> f64 {
    if !(x.abs() < WHOLE) {
        return x;
    }
    cut(x).copysign(x)
}

#[unsafe(no_mangle)]
extern "C" fn floorf(x: f32) -> f32 {
    if !(x.abs() < WHOLE_F32) {
        return x;
    }
    let whole = cut_f32(x);
    (whole - one_if_f32(whole > x)).copysign(x)
}

#[unsafe(no_mangle)]
extern "C" fn ceilf(x: f32) -> f32 {
    if !(x.abs() < WHOLE_F32) {
        return x;
    }
    let whole = cut_f32(x);
    (whole + one_if_f32(whole < x)).copysign(x)
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;

    /// The number's whole part and whether there was more, by its bits.
    fn parts(x: f64) -> (f64, bool) {
        let e = (x.to_bits() >> 52 & 0x7ff) as i32 - 1023;
        if e >= 52 {
            return (x, false);
        }
        let fraction = if e < 0 { u64::MAX >> 1 } else { (1 << (52 - e)) - 1 };
        (f64::from_bits(x.to_bits() & !fraction), x.to_bits() & fraction != 0)
    }

    fn all_right(x: f64) {
        let (whole, more) = parts(x);
        let same = |got: f64, want: f64, what: &str| assert!(got.to_bits() == want.to_bits() || got.is_nan() && want.is_nan(), "{what}({x:?}): {got:?}, not {want:?}");
        // (-0.3 rounded up is -0.)
        let (down, up) = (if more && x < 0.0 { whole - 1.0 } else { whole }, if more && x > 0.0 { whole + 1.0 } else { whole });
        same(black_box(x).floor(), down, "floor");
        same(black_box(x).ceil(), up, "ceil");
        same(black_box(x).trunc(), whole, "trunc");
        let f = x as f32;
        let (whole, more) = parts(f as f64);
        same(black_box(f).floor() as f64, if more && f < 0.0 { whole - 1.0 } else { whole }, "floorf");
        same(black_box(f).ceil() as f64, if more && f > 0.0 { whole + 1.0 } else { whole }, "ceilf");
    }

    #[test]
    fn every_number_is_rounded_as_it_should() {
        for x in [0.0, 0.5, 1.0, 1.5, f64::MIN_POSITIVE, 5e-324, 1.0 - f64::EPSILON / 2.0, 2147483647.5, 2147483648.5, 4503599627370495.5, 4503599627370496.0, 9007199254740993.0, 9.3e18, 1e300, f64::MAX, f64::INFINITY, f64::NAN] {
            for x in [x, -x] {
                all_right(x);
                all_right(f64::from_bits(x.to_bits().wrapping_add(1)));
                all_right(f64::from_bits(x.to_bits().wrapping_sub(1)));
            }
        }
        for n in 0..200_000 {
            all_right(f64::from_bits(fastrand::u64(..)));
            all_right((fastrand::f64() - 0.5) * (1u64 << (n % 60)) as f64);
        }
    }
}
