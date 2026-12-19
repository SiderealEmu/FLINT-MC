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
