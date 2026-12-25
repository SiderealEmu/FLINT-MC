//! Cave and canyon carvers. In 26.x they only mark a carving mask; the terrain step then
//! asks the aquifer what fills each carved block.

use super::df::Anchors;
use super::mth;
use super::providers::{FloatP, HeightP, IntP, Whole, between};
use super::rand::Random;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub enum Carver {
    Cave {
        probability: f32,
        y: HeightP,
        count: IntP,
        thickness: FloatP,
        weird_bias: bool,
        room_vertical: FloatP,
        horizontal: FloatP,
        vertical: FloatP,
        start_vertical: FloatP,
        floor_level: FloatP,
    },
    Canyon {
        probability: f32,
        y: HeightP,
        vertical_rotation: FloatP,
        distance_factor: FloatP,
        thickness: FloatP,
        width_smoothness: i32,
        horizontal_radius_factor: FloatP,
        vertical_default: f32,
        vertical_center: f32,
        y_scale: FloatP,
    },
}

/// `CarvingMask`: one bit per block of a chunk between min_y and max_y.
pub struct Mask {
    pub min_y: i32,
    pub max_y: i32,
    height: i32,
    bits: Vec<u64>,
    any: bool,
}

impl Mask {
    pub fn new(min_y: i32, max_y: i32) -> Self {
        let height = max_y - min_y + 1;
        Mask { min_y, max_y, height, bits: vec![0; (256 * height as usize).div_ceil(64)], any: false }
    }

    #[inline]
    fn carve(&mut self, x: i32, y: i32, z: i32) {
        let i = (y - self.min_y + (z + (x << 4)) * self.height) as usize;
        self.bits[i >> 6] |= 1 << (i & 63);
        self.any = true;
    }

    #[inline]
    pub fn is_carved(&self, x: i32, y: i32, z: i32) -> bool {
        let iy = y - self.min_y;
        if iy < 0 || iy >= self.height {
            return false;
        }
        let i = (iy + (z + (x << 4)) * self.height) as usize;
        self.bits[i >> 6] >> (i & 63) & 1 != 0
    }

    /// The highest carved block of a column from `low` to `high`.
    pub fn highest_carved(&self, x: i32, low: i32, high: i32, z: i32) -> Option<i32> {
        let (low, high) = (low.max(self.min_y), high.min(self.max_y));
        if low > high {
            return None;
        }
        let column = (z + (x << 4)) * self.height - self.min_y;
        let (first, mut last) = ((column + low) as usize, (column + high) as usize);
        loop {
            // The bits of the last word up to `last`, moved to its top.
            let word = self.bits[last >> 6] << (63 - (last & 63));
            if word != 0 {
                let at = last - word.leading_zeros() as usize;
                return (at >= first).then(|| at as i32 - column);
            }
            let start = last & !63;
            if start <= first {
                return None;
            }
            last = start - 1;
        }
    }

    /// Leaves only the carved blocks `keep` is true for (`CarvingMask.applyFilter`).
    pub fn retain(&mut self, keep: impl Fn(i32, i32, i32) -> bool) {
        self.any = false;
        for (w, word) in self.bits.iter_mut().enumerate() {
            let mut left = *word;
            while left != 0 {
                let i = w * 64 + left.trailing_zeros() as usize;
                let (column, y) = (i as i32 / self.height, i as i32 % self.height);
                if !keep(column >> 4, y + self.min_y, column & 15) {
                    *word &= !(1 << (i & 63));
                }
                left &= left - 1;
            }
            self.any |= *word != 0;
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }
}

#[cfg(test)]
mod mask_tests {
    use super::Mask;

    #[test]
    fn highest_carved_is_what_a_walk_down_finds() {
        let mut m = Mask::new(-63, 312);
        let mut r = fastrand::Rng::with_seed(7);
        for _ in 0..600 {
            m.carve(r.i32(0..16), r.i32(-63..=312), r.i32(0..16));
        }
        for _ in 0..20_000 {
            let (x, z, a, b) = (r.i32(0..16), r.i32(0..16), r.i32(-70..320), r.i32(-70..320));
            let (low, high) = (a.min(b), a.max(b));
            assert_eq!(m.highest_carved(x, low, high, z), (low..=high).rev().find(|&y| m.is_carved(x, y, z)), "{x} {low} {high} {z}");
        }
    }
}

/// `WorldCarver.carveEllipsoid`.
#[allow(clippy::too_many_arguments)]
fn carve_ellipsoid(cx: i32, cz: i32, x: f64, y: f64, z: f64, hr: f64, vr: f64, out: &mut Mask, skip: &dyn Fn(f64, f64, f64, i32) -> bool) {
    let center_x = ((cx << 4) + 8) as f64;
    let center_z = ((cz << 4) + 8) as f64;
    let max_delta = 16.0 + hr * 2.0;
    if (x - center_x).abs() > max_delta || (z - center_z).abs() > max_delta {
        return;
    }
    let (min_bx, min_bz) = (cx << 4, cz << 4);
    let min_xi = ((x - hr).floor() as i32 - min_bx - 1).max(0);
    let max_xi = ((x + hr).floor() as i32 - min_bx).min(15);
    let min_y = ((y - vr).floor() as i32 - 1).max(out.min_y);
    let max_y = ((y + vr).floor() as i32 + 1).min(out.max_y);
    let min_zi = ((z - hr).floor() as i32 - min_bz - 1).max(0);
    let max_zi = ((z + hr).floor() as i32 - min_bz).min(15);
    for xi in min_xi..=max_xi {
        let wx = min_bx + xi;
        let xd = (wx as f64 + 0.5 - x) / hr;
        for zi in min_zi..=max_zi {
            let wz = min_bz + zi;
            let zd = (wz as f64 + 0.5 - z) / hr;
            if xd * xd + zd * zd >= 1.0 {
                continue;
            }
            let mut wy = max_y;
            while wy > min_y {
                let yd = (wy as f64 - 0.5 - y) / vr;
                if !skip(xd, yd, zd, wy) {
                    out.carve(xi, wy, zi);
                }
                wy -= 1;
            }
        }
    }
}

/// `WorldCarver.canReach`.
fn can_reach(cx: i32, cz: i32, x: f64, z: f64, step: i32, total: i32, thickness: f32) -> bool {
    let xd = x - ((cx << 4) + 8) as f64;
    let zd = z - ((cz << 4) + 8) as f64;
    let remaining = (total - step) as f64;
    let rr = (thickness + 2.0 + 16.0) as f64;
    xd * xd + zd * zd - remaining * remaining <= rr * rr
}

const PI: f32 = std::f32::consts::PI;

impl Carver {
    pub fn parse(v: &Value) -> Result<Carver, String> {
        let t = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let f = |k: &str| FloatP::parse(v.get(k).ok_or_else(|| format!("carver: missing {k}"))?);
        let prob = v.get("probability").and_then(|x| x.as_f64()).ok_or("carver: missing probability")? as f32;
        let y = HeightP::parse(v.get("y").ok_or("carver: missing y")?)?;
        match t.strip_prefix("minecraft:").unwrap_or(t) {
            "cave" => Ok(Carver::Cave {
                probability: prob,
                y,
                count: IntP::parse(v.get("count").ok_or("cave: missing count")?)?,
                thickness: f("thickness")?,
                weird_bias: v.get("weird_thickness_bias").and_then(|x| x.as_bool()).unwrap_or(false),
                room_vertical: f("room_vertical_radius_multiplier")?,
                horizontal: f("horizontal_radius_multiplier")?,
                vertical: f("vertical_radius_multiplier")?,
                start_vertical: match v.get("start_vertical_radius_multiplier") {
                    Some(x) => FloatP::parse(x)?,
                    None => FloatP::Const(1.0),
                },
                floor_level: f("floor_level")?,
            }),
            "canyon" => {
                let s = v.get("shape").ok_or("canyon: missing shape")?;
                let sf = |k: &str| FloatP::parse(s.get(k).ok_or_else(|| format!("canyon: missing {k}"))?);
                Ok(Carver::Canyon {
                    probability: prob,
                    y,
                    vertical_rotation: f("vertical_rotation")?,
                    distance_factor: sf("distance_factor")?,
                    thickness: sf("thickness")?,
                    width_smoothness: s.get("width_smoothness").and_then(|x| x.whole()).ok_or("canyon: missing width_smoothness")? as i32,
                    horizontal_radius_factor: sf("horizontal_radius_factor")?,
                    vertical_default: s.get("vertical_radius_default_factor").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                    vertical_center: s.get("vertical_radius_center_factor").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                    y_scale: sf("y_scale")?,
                })
            }
            other => Err(format!("unknown carver type {other}")),
        }
    }

    /// A carver from the data pack, by id, loaded once.
    pub fn get(id: &str) -> Option<Arc<Carver>> {
        static C: OnceLock<Mutex<HashMap<String, Option<Arc<Carver>>>>> = OnceLock::new();
        let m = C.get_or_init(|| Mutex::new(HashMap::new()));
        let mut m = m.lock().unwrap();
        m.entry(id.to_string())
            .or_insert_with(|| {
                let path = id.strip_prefix("minecraft:").unwrap_or(id);
                // One a biome spells out in place of naming it (`biome::data`).
                let j = if id.starts_with('{') { serde_json::from_str(id).ok()? } else { crate::data::items::datapack_json(&format!("worldgen/carver/{path}"))? };
                match Carver::parse(&j) {
                    Ok(c) => Some(Arc::new(c)),
                    Err(e) => {
                        log::warn!("carver {id}: {e}");
                        None
                    }
                }
            })
            .clone()
    }

    pub fn is_start_chunk(&self, r: &mut Random) -> bool {
        let p = match self {
            Carver::Cave { probability, .. } | Carver::Canyon { probability, .. } => *probability,
        };
        r.next_float() <= p
    }

    /// `carve`: marks this carver's tunnels starting in chunk (sx, sz) that cross chunk (cx, cz).
    pub fn carve(&self, a: &Anchors, r: &mut Random, cx: i32, cz: i32, sx: i32, sz: i32, out: &mut Mask) {
        match self {
            Carver::Cave { y, count, thickness, weird_bias, room_vertical, horizontal, vertical, start_vertical, floor_level, .. } => {
                let max_distance = (4 * 2 - 1) << 4;
                let caves = count.sample(r);
                for _ in 0..caves {
                    let x = ((sx << 4) + r.next_int_bound(16)) as f64;
                    let yy = y.sample(r, a) as f64;
                    let z = ((sz << 4) + r.next_int_bound(16)) as f64;
                    let hm = horizontal.sample(r) as f64;
                    let vm = vertical.sample(r) as f64;
                    let svm = start_vertical.sample(r) as f64;
                    let floor = floor_level.sample(r) as f64;
                    let skip = move |xd: f64, yd: f64, zd: f64, _y: i32| if yd <= floor { true } else { xd * xd + yd * yd + zd * zd >= 1.0 };
                    let mut tunnels = 1;
                    if r.next_int_bound(4) == 0 {
                        let y_scale = room_vertical.sample(r) as f64;
                        let t = 1.0 + r.next_float() * 6.0;
                        let hr = 1.5 + (mth::sin((PI / 2.0) as f64) * t) as f64;
                        let vr = hr * y_scale;
                        carve_ellipsoid(cx, cz, x + 1.0, yy, z, hr, vr, out, &skip);
                        tunnels += r.next_int_bound(4);
                    }
                    for _ in 0..tunnels {
                        let hrot = r.next_float() * (PI * 2.0);
                        let vrot = (r.next_float() - 0.5) / 4.0;
                        let mut t = thickness.sample(r);
                        if *weird_bias && r.next_int_bound(10) == 0 {
                            t *= r.next_float() * r.next_float() * 3.0 + 1.0;
                        }
                        let distance = max_distance - r.next_int_bound(max_distance / 4);
                        let seed = r.next_long();
                        tunnel(cx, cz, seed, x, yy, z, hm, vm, t, hrot, vrot, 0, distance, svm, out, &skip);
                    }
                }
            }
            Carver::Canyon { y, vertical_rotation, distance_factor, thickness, width_smoothness, horizontal_radius_factor, vertical_default, vertical_center, y_scale, .. } => {
                let max_distance = (4 * 2 - 1) * 16;
                let x = ((sx << 4) + r.next_int_bound(16)) as f64;
                let yy = y.sample(r, a);
                let z = ((sz << 4) + r.next_int_bound(16)) as f64;
                let hrot = r.next_float() * (PI * 2.0);
                let vrot = vertical_rotation.sample(r);
                let ys = y_scale.sample(r) as f64;
                let t = thickness.sample(r);
                let distance = (max_distance as f32 * distance_factor.sample(r)) as i32;
                let seed = r.next_long();
                let mut rr = Random::legacy(seed);
                // initWidthFactors
                let depth = a.height;
                let mut widths = vec![0f32; depth as usize];
                let mut wf = 1.0f32;
                for yi in 0..depth {
                    if yi == 0 || rr.next_int_bound(*width_smoothness) == 0 {
                        wf = 1.0 + rr.next_float() * rr.next_float();
                    }
                    widths[yi as usize] = wf * wf;
                }
                let min_y = a.min_y;
                let skip = |xd: f64, yd: f64, zd: f64, y: i32| (xd * xd + zd * zd) * widths[(y - min_y - 1) as usize] as f64 + yd * yd / 6.0 >= 1.0;
                let (mut x, mut y, mut z) = (x, yy as f64, z);
                let (mut hrot, mut vrot) = (hrot, vrot);
                let (mut yrota, mut xrota) = (0f32, 0f32);
                for step in 0..distance {
                    let mut hr = 1.5 + (mth::sin((step as f32 * PI / distance as f32) as f64) * t) as f64;
                    let mut vr = hr * ys;
                    hr *= horizontal_radius_factor.sample(&mut rr) as f64;
                    // updateVerticalRadius
                    let vm = 1.0 - (0.5 - step as f32 / distance as f32).abs() * 2.0;
                    let factor = vertical_default + vertical_center * vm;
                    vr = factor as f64 * vr * between(&mut rr, 0.75, 1.0) as f64;
                    let xc = mth::cos(vrot as f64);
                    let xs = mth::sin(vrot as f64);
                    x += (mth::cos(hrot as f64) * xc) as f64;
                    y += xs as f64;
                    z += (mth::sin(hrot as f64) * xc) as f64;
                    vrot *= 0.7;
                    vrot += xrota * 0.05;
                    hrot += yrota * 0.05;
                    xrota *= 0.8;
                    yrota *= 0.5;
                    xrota += (rr.next_float() - rr.next_float()) * rr.next_float() * 2.0;
                    yrota += (rr.next_float() - rr.next_float()) * rr.next_float() * 4.0;
                    if rr.next_int_bound(4) != 0 {
                        if !can_reach(cx, cz, x, z, step, distance, t) {
                            return;
                        }
                        carve_ellipsoid(cx, cz, x, y, z, hr, vr, out, &skip);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tunnel(
    cx: i32,
    cz: i32,
    seed: i64,
    mut x: f64,
    mut y: f64,
    mut z: f64,
    hm: f64,
    vm: f64,
    thickness: f32,
    mut hrot: f32,
    mut vrot: f32,
    step: i32,
    dist: i32,
    y_scale: f64,
    out: &mut Mask,
    skip: &dyn Fn(f64, f64, f64, i32) -> bool,
) {
    let mut r = Random::legacy(seed);
    let split = r.next_int_bound(dist / 2) + dist / 4;
    let steep = r.next_int_bound(6) == 0;
    let (mut yrota, mut xrota) = (0f32, 0f32);
    for cur in step..dist {
        let hr = 1.5 + (mth::sin((PI * cur as f32 / dist as f32) as f64) * thickness) as f64;
        let vr = hr * y_scale;
        let cos_x = mth::cos(vrot as f64);
        x += (mth::cos(hrot as f64) * cos_x) as f64;
        y += mth::sin(vrot as f64) as f64;
        z += (mth::sin(hrot as f64) * cos_x) as f64;
        vrot *= if steep { 0.92 } else { 0.7 };
        vrot += xrota * 0.1;
        hrot += yrota * 0.1;
        xrota *= 0.9;
        yrota *= 0.75;
        xrota += (r.next_float() - r.next_float()) * r.next_float() * 2.0;
        yrota += (r.next_float() - r.next_float()) * r.next_float() * 4.0;
        if cur == split && thickness > 1.0 {
            let s1 = r.next_long();
            let t1 = r.next_float() * 0.5 + 0.5;
            tunnel(cx, cz, s1, x, y, z, hm, vm, t1, hrot - PI / 2.0, vrot / 3.0, cur, dist, 1.0, out, skip);
            let s2 = r.next_long();
            let t2 = r.next_float() * 0.5 + 0.5;
            tunnel(cx, cz, s2, x, y, z, hm, vm, t2, hrot + PI / 2.0, vrot / 3.0, cur, dist, 1.0, out, skip);
            return;
        }
        if r.next_int_bound(4) != 0 {
            if !can_reach(cx, cz, x, z, cur, dist, thickness) {
                return;
            }
            carve_ellipsoid(cx, cz, x, y, z, hr * hm, vr * vm, out, skip);
        }
    }
}
