//! `net.minecraft.util.Mth` helpers whose exact results world generation depends on.

use std::sync::OnceLock;

fn sin_table() -> &'static [f32] {
    static SIN: OnceLock<Vec<f32>> = OnceLock::new();
    SIN.get_or_init(|| {
        let mut v: Vec<f32> = (0..65536).map(|i| (i as f64 / 10430.378350470453).sin() as f32).collect();
        v[0] = 0.0;
        v[16384] = 1.0;
        v[32768] = 0.0;
        v[49152] = -1.0;
        v
    })
}

/// `Mth.sin` (table based).
pub fn sin(i: f64) -> f32 {
    let t = sin_table();
    if i >= 0.0 { t[(((i * 10430.378350470453 + 0.5) as i64) & 65535) as usize] } else { -t[(((-i * 10430.378350470453 + 0.5) as i64) & 65535) as usize] }
}

/// `Mth.cos` (table based).
pub fn cos(i: f64) -> f32 {
    let t = sin_table();
    let k = if i >= 0.0 { i * 10430.378350470453 + 16384.0 + 0.5 } else { -i * 10430.378350470453 + 16384.0 + 0.5 };
    t[((k as i64) & 65535) as usize]
}

/// `BlockPos.asLong`.
#[inline]
pub fn pack_pos(x: i32, y: i32, z: i32) -> i64 {
    ((x as i64 & 0x3FF_FFFF) << 38) | (y as i64 & 0xFFF) | ((z as i64 & 0x3FF_FFFF) << 12)
}

/// `Mth.lerp` (doubles).
#[inline]
pub fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

/// `Mth.inverseLerp` (doubles).
#[inline]
pub fn inverse_lerp(v: f64, a: f64, b: f64) -> f64 {
    (v - a) / (b - a)
}

/// `Mth.clampedLerp` (doubles).
#[inline]
pub fn clamped_lerp(t: f64, a: f64, b: f64) -> f64 {
    if t < 0.0 {
        a
    } else if t > 1.0 {
        b
    } else {
        lerp(t, a, b)
    }
}

/// `Mth.clampedMap` (doubles).
#[inline]
pub fn clamped_map(v: f64, from_a: f64, from_b: f64, to_a: f64, to_b: f64) -> f64 {
    clamped_lerp(inverse_lerp(v, from_a, from_b), to_a, to_b)
}

/// `Mth.floor` (doubles).
#[inline]
pub fn floor(v: f64) -> i32 {
    // Same result as `v.floor() as i32` for every input (the cast saturates and maps NaN to
    // 0 either way), without the software `floor` call the baseline x86-64 target makes.
    let i = v as i32;
    if v < i as f64 { i.saturating_sub(1) } else { i }
}

#[cfg(test)]
mod tests {
    /// The integer `floor` agrees with `f64::floor` everywhere, edge cases included.
    #[test]
    fn floor_matches_f64_floor() {
        let mut cases = vec![0.0, -0.0, 0.5, -0.5, 1.0, -1.0, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MIN_POSITIVE, -f64::MIN_POSITIVE];
        for b in [i32::MAX as f64, i32::MIN as f64, 16777216.0, -16777216.0, 4294967296.0, -4294967296.0] {
            for d in [-1.5, -1.0, -0.5, -1e-9, 0.0, 1e-9, 0.5, 1.0, 1.5] {
                cases.push(b + d);
            }
        }
        let mut s = 0x9E3779B97F4A7C15u64;
        for _ in 0..200_000 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            cases.push(((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 1e7);
            cases.push(f64::from_bits(s));
        }
        for v in cases {
            assert_eq!(super::floor(v), v.floor() as i32, "{v}");
            assert_eq!(super::super::noise::floor(v), v.floor() as i32, "{v}");
        }
    }
}

/// `Mth.atan2`: vanilla's arc tangent goes by a table and is a hair off the true one.
pub fn atan2(mut y: f64, mut x: f64) -> f64 {
    struct Tab {
        asin: [f64; 257],
        cos: [f64; 257],
    }
    static T: std::sync::OnceLock<Tab> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = Tab { asin: [0.0; 257], cos: [0.0; 257] };
        for i in 0..257 {
            let a = (i as f64 / 256.0).asin();
            t.cos[i] = a.cos();
            t.asin[i] = a;
        }
        t
    });
    let d2 = x * x + y * y;
    if d2.is_nan() {
        return f64::NAN;
    }
    let neg_y = y < 0.0;
    if neg_y {
        y = -y;
    }
    let neg_x = x < 0.0;
    if neg_x {
        x = -x;
    }
    let steep = y > x;
    if steep {
        std::mem::swap(&mut x, &mut y);
    }
    // fastInvSqrt
    let rinv = {
        let half = 0.5 * d2;
        let i = 6910469410427058090i64.wrapping_sub((d2.to_bits() as i64) >> 1);
        let r = f64::from_bits(i as u64);
        r * (1.5 - half * r * r)
    };
    x *= rinv;
    y *= rinv;
    let frac_bias = f64::from_bits(4805340802404319232);
    let yp = frac_bias + y;
    let index = yp.to_bits() as u32 as i32 as usize;
    let (phi, c_phi) = (t.asin[index.min(256)], t.cos[index.min(256)]);
    let s_phi = yp - frac_bias;
    let sd = y * c_phi - x * s_phi;
    let d = (6.0 + sd * sd) * sd * 0.16666666666666666;
    let mut theta = phi + d;
    if steep {
        theta = std::f64::consts::FRAC_PI_2 - theta;
    }
    if neg_x {
        theta = std::f64::consts::PI - theta;
    }
    if neg_y {
        theta = -theta;
    }
    theta
}
