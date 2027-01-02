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
    /// Room for `Here::ellipsoid` to work in.
    heights: Vec<f64>,
}

impl Mask {
    pub fn new(min_y: i32, max_y: i32) -> Self {
        let height = max_y - min_y + 1;
        Mask { min_y, max_y, height, bits: vec![0; (256 * height as usize).div_ceil(64)], any: false, heights: Vec::new() }
    }

    #[inline]
    fn carve(&mut self, x: i32, y: i32, z: i32) {
        let i = (y - self.min_y + (z + (x << 4)) * self.height) as usize;
        self.bits[i >> 6] |= 1 << (i & 63);
        self.any = true;
    }

    /// All of a column from `low` to `high`.
    fn carve_run(&mut self, x: i32, low: i32, high: i32, z: i32) {
        let column = (z + (x << 4)) * self.height - self.min_y;
        let (first, last) = ((column + low) as usize, (column + high) as usize);
        let (from, to) = (!0 << (first & 63), !0 >> (63 - (last & 63)));
        if first >> 6 == last >> 6 {
            self.bits[first >> 6] |= from & to;
        } else {
            self.bits[first >> 6] |= from;
            self.bits[(first >> 6) + 1..last >> 6].fill(!0);
            self.bits[last >> 6] |= to;
        }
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

    /// How far down from `high`, to `low` at most, a column is carved all the way: the last of these blocks, and the one
    /// above `high` if that isn't carved.
    #[inline]
    pub fn carved_down(&self, x: i32, low: i32, high: i32, z: i32) -> i32 {
        if !self.is_carved(x, high, z) {
            return high + 1;
        }
        let low = low.max(self.min_y);
        let column = (z + (x << 4)) * self.height - self.min_y;
        let (first, mut last) = ((column + low) as usize, (column + high) as usize);
        loop {
            // The bits of the last word up to `last`, moved to its top.
            let here = (last & 63) as u32 + 1;
            let same = (self.bits[last >> 6] << (64 - here)).leading_ones();
            if same < here || last & !63 <= first {
                return (last as i32 + 1 - same as i32 - column).max(low);
            }
            last = (last & !63) - 1;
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

/// Which blocks of an ellipsoid a carver takes (`WorldCarver.CarveSkipChecker`).
enum Shape<'a> {
    Cave { floor: f64 },
    Canyon { widths: &'a [f32], min_y: i32 },
}

/// Where tunnels are dug.
trait Dig {
    /// Whether what is left of a tunnel can still come near.
    fn reaches(&self, x: f64, z: f64, step: i32, total: i32, thickness: f32) -> bool;
    fn ellipsoid(&mut self, at: [f64; 3], hr: f64, vr: f64);
}

/// The blocks of one chunk.
struct Here<'a> {
    cx: i32,
    cz: i32,
    shape: Shape<'a>,
    out: &'a mut Mask,
}

impl Dig for Here<'_> {
    fn reaches(&self, x: f64, z: f64, step: i32, total: i32, thickness: f32) -> bool {
        can_reach(self.cx, self.cz, x, z, step, total, thickness)
    }

    /// `WorldCarver.carveEllipsoid`.
    fn ellipsoid(&mut self, [x, y, z]: [f64; 3], hr: f64, vr: f64) {
        let Self { cx, cz, shape, out } = self;
        let center_x = ((*cx << 4) + 8) as f64;
        let center_z = ((*cz << 4) + 8) as f64;
        let max_delta = 16.0 + hr * 2.0;
        if (x - center_x).abs() > max_delta || (z - center_z).abs() > max_delta {
            return;
        }
        let (min_bx, min_bz) = (*cx << 4, *cz << 4);
        let min_xi = ((x - hr).floor() as i32 - min_bx - 1).max(0);
        let max_xi = ((x + hr).floor() as i32 - min_bx).min(15);
        // (The lowest block of these is never taken.)
        let min_y = ((y - vr).floor() as i32 - 1).max(out.min_y);
        let max_y = ((y + vr).floor() as i32 + 1).min(out.max_y);
        let min_zi = ((z - hr).floor() as i32 - min_bz - 1).max(0);
        let max_zi = ((z + hr).floor() as i32 - min_bz).min(15);
        if min_xi > max_xi || min_zi > max_zi || min_y >= max_y {
            return;
        }
        let yd = |wy: i32| (wy as f64 - 0.5 - y) / vr;
        let mut heights = std::mem::take(&mut out.heights);
        heights.clear();
        heights.extend((min_y + 1..=max_y).map(yd));
        for xi in min_xi..=max_xi {
            let wx = min_bx + xi;
            let xd = (wx as f64 + 0.5 - x) / hr;
            for zi in min_zi..=max_zi {
                let wz = min_bz + zi;
                let zd = (wz as f64 + 0.5 - z) / hr;
                if xd * xd + zd * zd >= 1.0 {
                    continue;
                }
                match shape {
                    // What it takes of a column is one piece, as `yd` only grows: its two ends are looked for.
                    Shape::Cave { floor } => {
                        let taken = |yd: &f64| !(yd <= floor || xd * xd + yd * yd + zd * zd >= 1.0);
                        if let Some(low) = heights.iter().position(taken) {
                            let high = heights.iter().rposition(taken).unwrap_or(low);
                            out.carve_run(xi, min_y + 1 + low as i32, min_y + 1 + high as i32, zi);
                        }
                    }
                    Shape::Canyon { widths, min_y: lowest } => {
                        for (wy, yd) in (min_y + 1..).zip(&heights) {
                            if !((xd * xd + zd * zd) * widths[(wy - *lowest - 1) as usize] as f64 + yd * yd / 6.0 >= 1.0) {
                                out.carve(xi, wy, zi);
                            }
                        }
                    }
                }
            }
        }
        out.heights = heights;
    }
}

/// The columns something is dug in at most, along X and along Z.
#[derive(Clone, Copy, Debug)]
struct Area {
    low: [i32; 2],
    high: [i32; 2],
}

impl Area {
    const NONE: Area = Area { low: [i32::MAX; 2], high: [i32::MIN; 2] };

    fn meets(&self, cx: i32, cz: i32) -> bool {
        let of = |a: usize, c: i32| self.low[a] <= (c << 4) + 15 && self.high[a] >= c << 4;
        of(0, cx) && of(1, cz)
    }
}

impl Dig for Area {
    fn reaches(&self, _: f64, _: f64, _: i32, _: i32, _: f32) -> bool {
        true
    }

    fn ellipsoid(&mut self, at: [f64; 3], hr: f64, _: f64) {
        for (a, at) in [at[0], at[2]].into_iter().enumerate() {
            let (low, high) = (at - hr.abs() - 2.0, at + hr.abs() + 2.0);
            // (What is no number could be anywhere.)
            let (low, high) = if low <= high { (low as i32, high as i32) } else { (i32::MIN, i32::MAX) };
            self.low[a] = self.low[a].min(low);
            self.high[a] = self.high[a].max(high);
        }
    }
}

/// One thing the carvers of a chunk dig: a room, a tunnel with all its branches or a canyon.
/// The chunks around it all ask for it, but few of them are met.
#[derive(Clone)]
pub struct Part {
    area: Area,
    what: What,
}

#[derive(Clone)]
enum What {
    Room { floor: f64, at: [f64; 3], hr: f64, vr: f64 },
    Tunnel { floor: f64, y_scale: f64, tunnel: Tunnel },
    Canyon { carver: Arc<Carver>, seed: i64, at: [f64; 3], hrot: f32, vrot: f32, y_scale: f64, thickness: f32, distance: i32 },
}

impl Part {
    fn new(a: &Anchors, what: What) -> Part {
        let mut part = Part { area: Area::NONE, what };
        let mut area = Area::NONE;
        part.dig(a, &mut area);
        part.area = area;
        part
    }

    pub fn meets(&self, cx: i32, cz: i32) -> bool {
        self.area.meets(cx, cz)
    }

    fn dig(&self, a: &Anchors, into: &mut impl Dig) {
        match &self.what {
            What::Room { at, hr, vr, .. } => into.ellipsoid(*at, *hr, *vr),
            What::Tunnel { tunnel, y_scale, .. } => tunnel.dig(0, *y_scale, into),
            What::Canyon { carver, seed, at, hrot, vrot, y_scale, thickness, distance } => carver.canyon(a.height, &mut Random::legacy(*seed), *at, [*hrot, *vrot], *y_scale, *thickness, *distance, into),
        }
    }

    /// `WorldCarver.carve`: marks what of it is in a chunk.
    pub fn carve(&self, a: &Anchors, cx: i32, cz: i32, out: &mut Mask) {
        let widths;
        let shape = match &self.what {
            What::Room { floor, .. } | What::Tunnel { floor, .. } => Shape::Cave { floor: *floor },
            What::Canyon { carver, seed, .. } => {
                widths = carver.widths(a.height, &mut Random::legacy(*seed));
                Shape::Canyon { widths: &widths, min_y: a.min_y }
            }
        };
        self.dig(a, &mut Here { cx, cz, shape, out });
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

    /// What this carver digs from chunk (sx, sz), whichever chunk it is in.
    pub fn parts(self: &Arc<Self>, a: &Anchors, r: &mut Random, sx: i32, sz: i32, out: &mut Vec<Part>) {
        match &**self {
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
                    let mut tunnels = 1;
                    if r.next_int_bound(4) == 0 {
                        let y_scale = room_vertical.sample(r) as f64;
                        let t = 1.0 + r.next_float() * 6.0;
                        let hr = 1.5 + (mth::sin((PI / 2.0) as f64) * t) as f64;
                        let vr = hr * y_scale;
                        out.push(Part::new(a, What::Room { floor, at: [x + 1.0, yy, z], hr, vr }));
                        tunnels += r.next_int_bound(4);
                    }
                    for _ in 0..tunnels {
                        let hrot = r.next_float() * (PI * 2.0);
                        let vrot = (r.next_float() - 0.5) / 4.0;
                        let mut t = thickness.sample(r);
                        if *weird_bias && r.next_int_bound(10) == 0 {
                            t *= r.next_float() * r.next_float() * 3.0 + 1.0;
                        }
                        let dist = max_distance - r.next_int_bound(max_distance / 4);
                        let tunnel = Tunnel { seed: r.next_long(), at: [x, yy, z], hm, vm, thickness: t, hrot, vrot, dist };
                        out.push(Part::new(a, What::Tunnel { floor, y_scale: svm, tunnel }));
                    }
                }
            }
            Carver::Canyon { y, vertical_rotation, distance_factor, thickness, y_scale, .. } => {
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
                out.push(Part::new(a, What::Canyon { carver: self.clone(), seed, at: [x, yy as f64, z], hrot, vrot, y_scale: ys, thickness: t, distance }));
            }
        }
    }

    /// `CanyonWorldCarver.initWidthFactors`.
    fn widths(&self, depth: i32, r: &mut Random) -> Vec<f32> {
        let Carver::Canyon { width_smoothness, .. } = self else { return Vec::new() };
        let mut widths = vec![0f32; depth as usize];
        let mut wf = 1.0f32;
        for yi in 0..depth {
            if yi == 0 || r.next_int_bound(*width_smoothness) == 0 {
                wf = 1.0 + r.next_float() * r.next_float();
            }
            widths[yi as usize] = wf * wf;
        }
        widths
    }

    /// `CanyonWorldCarver.doCarve`.
    #[allow(clippy::too_many_arguments)]
    fn canyon(&self, depth: i32, rr: &mut Random, [mut x, mut y, mut z]: [f64; 3], [mut hrot, mut vrot]: [f32; 2], y_scale: f64, t: f32, distance: i32, into: &mut impl Dig) {
        let Carver::Canyon { horizontal_radius_factor, vertical_default, vertical_center, .. } = self else { return };
        // (Its numbers come after those of the widths.)
        self.widths(depth, rr);
        let (mut yrota, mut xrota) = (0f32, 0f32);
        for step in 0..distance {
            let mut hr = 1.5 + (mth::sin((step as f32 * PI / distance as f32) as f64) * t) as f64;
            let mut vr = hr * y_scale;
            hr *= horizontal_radius_factor.sample(rr) as f64;
            // updateVerticalRadius
            let vm = 1.0 - (0.5 - step as f32 / distance as f32).abs() * 2.0;
            let factor = vertical_default + vertical_center * vm;
            vr = factor as f64 * vr * between(rr, 0.75, 1.0) as f64;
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
                if !into.reaches(x, z, step, distance, t) {
                    return;
                }
                into.ellipsoid([x, y, z], hr, vr);
            }
        }
    }
}

/// `CaveWorldCarver.createTunnel`.
#[derive(Clone)]
struct Tunnel {
    seed: i64,
    at: [f64; 3],
    /// How much wider and higher it is than it would be.
    hm: f64,
    vm: f64,
    thickness: f32,
    hrot: f32,
    vrot: f32,
    dist: i32,
}

impl Tunnel {
    fn dig(&self, step: i32, y_scale: f64, into: &mut impl Dig) {
        let Tunnel { seed, at: [mut x, mut y, mut z], hm, vm, thickness, mut hrot, mut vrot, dist } = *self;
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
                for turn in [-PI / 2.0, PI / 2.0] {
                    let seed = r.next_long();
                    let thickness = r.next_float() * 0.5 + 0.5;
                    Tunnel { seed, at: [x, y, z], hm, vm, thickness, hrot: hrot + turn, vrot: vrot / 3.0, dist }.dig(cur, 1.0, into);
                }
                return;
            }
            if r.next_int_bound(4) != 0 {
                if !into.reaches(x, z, cur, dist, thickness) {
                    return;
                }
                into.ellipsoid([x, y, z], hr * hm, vr * vm);
            }
        }
    }
}

/// What the carvers of the chunks around dig, by the chunk they start in: every chunk asks for
/// those of 289, which are worked out once.
#[derive(Default)]
pub struct Starts(OnceLock<Box<[parking_lot::Mutex<Vec<Start>>]>>);

#[derive(Clone, Default)]
struct Start {
    /// The chunk and what its carvers hang on; 0: none.
    key: u64,
    parts: Box<[Part]>,
}

impl Starts {
    /// Places along each axis.
    const SIDE: usize = 64;

    /// Adds to `out` what of the chunks (sx, sz + i) meets chunk (cx, cz). Their `keys` are never
    /// 0 and tell them apart, `make` works out what is not known.
    pub fn find(&self, [cx, cz]: [i32; 2], [sx, sz]: [i32; 2], keys: &[u64], mut make: impl FnMut(usize) -> Vec<Part>, out: &mut Vec<Part>) {
        let rows = self.0.get_or_init(|| (0..Self::SIDE).map(|_| Default::default()).collect());
        let row = &rows[sx as usize % Self::SIDE];
        let place = |i: usize| (sz + i as i32) as usize % Self::SIDE;
        let mut unknown = Vec::new();
        {
            let mut row = row.lock();
            row.resize_with(Self::SIDE, Default::default);
            for (i, key) in keys.iter().enumerate() {
                let start = &row[place(i)];
                if start.key == *key {
                    out.extend(start.parts.iter().filter(|p| p.meets(cx, cz)).cloned());
                } else {
                    unknown.push(i);
                }
            }
        }
        for i in unknown {
            let parts: Box<[Part]> = make(i).into();
            out.extend(parts.iter().filter(|p| p.meets(cx, cz)).cloned());
            row.lock()[place(i)] = Start { key: keys[i], parts };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn carved_down_is_where_a_walk_down_ends() {
        let mut m = Mask::new(-63, 312);
        let mut r = fastrand::Rng::with_seed(8);
        for _ in 0..1_500 {
            let low = r.i32(-63..=312);
            m.carve_run(r.i32(0..16), low, (low + r.i32(0..150)).min(312), r.i32(0..16));
        }
        let mut far = 0;
        for _ in 0..40_000 {
            let (x, z, a, b) = (r.i32(0..16), r.i32(0..16), r.i32(-70..320), r.i32(-70..320));
            let (low, high) = (a.min(b), a.max(b));
            let down = (low..=high).rev().take_while(|&y| m.is_carved(x, y, z)).last().unwrap_or(high + 1);
            far += (high - down > 128) as u32;
            assert_eq!(m.carved_down(x, low, high, z), down, "{x} {low} {high} {z}");
        }
        assert!(far > 50, "{far}");
    }

    /// `WorldCarver.carveEllipsoid` of a cave as vanilla has it, block by block.
    #[allow(clippy::too_many_arguments)]
    fn one_by_one([x, y, z]: [f64; 3], hr: f64, vr: f64, floor: f64, out: &mut Mask) {
        if (x - 8.0).abs() > 16.0 + hr * 2.0 || (z - 8.0).abs() > 16.0 + hr * 2.0 {
            return;
        }
        for xi in ((x - hr).floor() as i32 - 1).max(0)..=((x + hr).floor() as i32).min(15) {
            let xd = (xi as f64 + 0.5 - x) / hr;
            for zi in ((z - hr).floor() as i32 - 1).max(0)..=((z + hr).floor() as i32).min(15) {
                let zd = (zi as f64 + 0.5 - z) / hr;
                if xd * xd + zd * zd >= 1.0 {
                    continue;
                }
                let mut wy = ((y + vr).floor() as i32 + 1).min(out.max_y);
                while wy > ((y - vr).floor() as i32 - 1).max(out.min_y) {
                    let yd = (wy as f64 - 0.5 - y) / vr;
                    if !(yd <= floor || xd * xd + yd * yd + zd * zd >= 1.0) {
                        out.carve(xi, wy, zi);
                    }
                    wy -= 1;
                }
            }
        }
    }

    #[test]
    fn an_ellipsoid_is_dug_by_columns_as_by_blocks() {
        let mut r = fastrand::Rng::with_seed(3);
        let mut dug = 0;
        for i in 0..4000 {
            let (mut a, mut b) = (Mask::new(-63, 120), Mask::new(-63, 120));
            let at = [r.f64() * 40.0 - 12.0, r.f64() * 220.0 - 80.0, r.f64() * 40.0 - 12.0];
            let hr = [r.f64() * 12.0, 0.3, r.f64() * 2.0, -r.f64()][i % 4];
            let (vr, floor) = (r.f64() * if i % 5 == 0 { 60.0 } else { 6.0 }, r.f64() * 1.6 - 1.2);
            one_by_one(at, hr, vr, floor, &mut a);
            Here { cx: 0, cz: 0, shape: Shape::Cave { floor }, out: &mut b }.ellipsoid(at, hr, vr);
            assert!(a.bits == b.bits && a.any == b.any, "{at:?} {hr} {vr} {floor}");
            dug += a.any as u32;
        }
        assert!(dug > 400, "{dug}");
    }

    /// What does not meet a chunk digs nothing in it.
    #[test]
    fn only_what_meets_a_chunk_is_dug_in_it() {
        let a = Anchors { min_y: -64, height: 384, sea_level: 63 };
        let carvers = ["cave", "cave_extra_underground", "canyon", "nether_cave"].map(|c| Carver::get(c).expect(c));
        let (mut met, mut dug) = (0, 0);
        for i in 0..60 {
            let mut parts = Vec::new();
            for (k, c) in carvers.iter().enumerate() {
                c.parts(&a, &mut Random::legacy(i * 4 + k as i64), 3, -2, &mut parts);
            }
            for (cx, cz) in (-6..=12).flat_map(|x| (-11..=7).map(move |z| (x, z))) {
                for p in &parts {
                    let mut m = Mask::new(-63, 312);
                    p.carve(&a, cx, cz, &mut m);
                    assert!(p.meets(cx, cz) || m.is_empty(), "{i} {cx} {cz}");
                    met += p.meets(cx, cz) as u32;
                    dug += !m.is_empty() as u32;
                }
            }
        }
        // (An area is square, a tunnel winds through it.)
        assert!(dug > 500 && met < dug * 3, "{dug} dug of {met}");
    }

    /// The chunks of a row are found again, whoever took their place in between.
    #[test]
    fn starts_are_worked_out_once() {
        let a = Anchors { min_y: -64, height: 384, sea_level: 63 };
        let cave = Carver::get("cave").unwrap();
        let starts = Starts::default();
        let (mut made, mut asked) = (0, 0);
        for round in 0..3 {
            for z in [-70, -3, 61] {
                let keys: Vec<u64> = (0..17).map(|i| (1000 + z + i) as u64).collect();
                let of = |i: usize| {
                    let mut parts = Vec::new();
                    cave.parts(&a, &mut Random::legacy(keys[i] as i64), 5, z + i as i32, &mut parts);
                    parts
                };
                let mut out = Vec::new();
                let make = |i| {
                    made += 1;
                    of(i)
                };
                starts.find([6, z + 8], [5, z], &keys, make, &mut out);
                asked += keys.len();
                let want: Vec<[i32; 4]> = (0..17).flat_map(of).filter(|p| p.meets(6, z + 8)).map(|p| [p.area.low[0], p.area.low[1], p.area.high[0], p.area.high[1]]).collect();
                let mut got: Vec<[i32; 4]> = out.iter().map(|p| [p.area.low[0], p.area.low[1], p.area.high[0], p.area.high[1]]).collect();
                let mut want = want;
                want.sort();
                got.sort();
                assert_eq!(got, want, "round {round}, {z}");
            }
        }
        assert!(made < asked, "{made} of {asked}");
    }
}
