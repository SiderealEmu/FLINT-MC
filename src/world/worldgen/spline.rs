//! `CubicSpline`: piecewise cubic curves over density-function coordinates (terrain shape).

use super::interval::{Interval, jmax, jmin};
use super::noise::lerp;
use super::sampler::{Ctx, Sampler};
use super::volume::Volume;

#[derive(Clone, Debug, PartialEq)]
pub enum Spline<C> {
    Const(f32),
    Multi(Box<Multi<C>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Multi<C> {
    pub coord: C,
    pub locs: Vec<f32>,
    pub values: Vec<Spline<C>>,
    pub ders: Vec<f32>,
}

#[inline]
fn linear_extend(input: f32, locs: &[f32], value: f32, ders: &[f32], i: usize) -> f32 {
    let d = ders[i];
    if d == 0.0 { value } else { value + d * (input - locs[i]) }
}

impl<C> Spline<C> {
    pub fn map<D>(&self, f: &mut impl FnMut(&C) -> D) -> Spline<D> {
        match self {
            Spline::Const(v) => Spline::Const(*v),
            Spline::Multi(m) => {
                let coord = f(&m.coord);
                Spline::Multi(Box::new(Multi {
                    coord,
                    locs: m.locs.clone(),
                    values: m.values.iter().map(|v| v.map(f)).collect(),
                    ders: m.ders.clone(),
                }))
            }
        }
    }

    pub fn for_each_coord(&self, f: &mut impl FnMut(&C)) {
        if let Spline::Multi(m) = self {
            f(&m.coord);
            for v in &m.values {
                v.for_each_coord(f);
            }
        }
    }

    /// `CubicSpline.range`, given each coordinate's range.
    pub fn range(&self, coord_range: &impl Fn(&C) -> Interval) -> Interval {
        let m = match self {
            Spline::Const(v) => return Interval::exact(*v),
            Spline::Multi(m) => m,
        };
        let last = m.locs.len() - 1;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        let input = coord_range(&m.coord);
        if input.is_nai() {
            return input;
        }
        if input.min < m.locs[0] {
            let r = m.values[0].range(coord_range);
            let e1 = linear_extend(input.min, &m.locs, r.min, &m.ders, 0);
            let e2 = linear_extend(input.min, &m.locs, r.max, &m.ders, 0);
            lo = jmin(lo, jmin(e1, e2));
            hi = jmax(hi, jmax(e1, e2));
        }
        if input.max > m.locs[last] {
            let r = m.values[last].range(coord_range);
            let e1 = linear_extend(input.max, &m.locs, r.min, &m.ders, last);
            let e2 = linear_extend(input.max, &m.locs, r.max, &m.ders, last);
            lo = jmin(lo, jmin(e1, e2));
            hi = jmax(hi, jmax(e1, e2));
        }
        let ranges: Vec<Interval> = m.values.iter().map(|v| v.range(coord_range)).collect();
        for r in &ranges {
            lo = jmin(lo, r.min);
            hi = jmax(hi, r.max);
        }
        for i in 0..last {
            let dx = m.locs[i + 1] - m.locs[i];
            let (r1, r2) = (ranges[i], ranges[i + 1]);
            let (d1, d2) = (m.ders[i], m.ders[i + 1]);
            if d1 != 0.0 || d2 != 0.0 {
                let p1 = d1 * dx;
                let p2 = d2 * dx;
                let min_lerp1 = jmin(r1.min, r2.min);
                let max_lerp1 = jmax(r1.max, r2.max);
                let min_a = p1 - r2.max + r1.min;
                let max_a = p1 - r2.min + r1.max;
                let min_b = -p2 + r2.min - r1.max;
                let max_b = -p2 + r2.max - r1.min;
                lo = jmin(lo, min_lerp1 + 0.25 * jmin(min_a, min_b));
                hi = jmax(hi, max_lerp1 + 0.25 * jmax(max_a, max_b));
            }
        }
        Interval::of(lo, hi)
    }
}

/// `CubicSpline.Multipoint.sample` with a coordinate evaluator.
pub fn sample<C>(s: &Spline<C>, input: &mut impl FnMut(&C) -> f32) -> f32 {
    let m = match s {
        Spline::Const(v) => return *v,
        Spline::Multi(m) => m,
    };
    let x = input(&m.coord);
    if x.is_nan() {
        return f32::NAN;
    }
    let last = m.locs.len() - 1;
    if x <= m.locs[0] {
        let v = sample(&m.values[0], input);
        return linear_extend(x, &m.locs, v, &m.ders, 0);
    }
    if x >= m.locs[last] {
        let v = sample(&m.values[last], input);
        return linear_extend(x, &m.locs, v, &m.ders, last);
    }
    let mut i2 = 1;
    while i2 < m.locs.len() - 1 && !(x < m.locs[i2]) {
        i2 += 1;
    }
    let i1 = i2 - 1;
    let (x1, x2) = (m.locs[i1], m.locs[i2]);
    let y1 = sample(&m.values[i1], input);
    let y2 = sample(&m.values[i2], input);
    let dx = x2 - x1;
    let dy = y2 - y1;
    let t = (x - x1) / dx;
    let a = m.ders[i1] * dx - dy;
    let b = -m.ders[i2] * dx + dy;
    lerp(t, y1, y2) + t * (1.0 - t) * lerp(t, a, b)
}

/// A compiled spline: coordinates replaced by indexes into `coords`.
pub struct SampSpline {
    pub spline: Spline<usize>,
    pub coords: Vec<Sampler>,
}

pub fn sample_spline(s: &SampSpline, ctx: &mut Ctx, x: i32, y: i32, z: i32) -> f32 {
    let mut cache = vec![f32::NAN; s.coords.len()];
    sample(&s.spline, &mut |&k: &usize| {
        if !cache[k].is_nan() {
            return cache[k];
        }
        let v = s.coords[k].sample_value(ctx, x, y, z);
        cache[k] = v;
        v
    })
}

/// `SplineFunction.Sampler.sampleVolume`: coordinates are sampled over the whole volume the
/// first time they are needed; the first one reuses the output buffer, like vanilla.
pub fn sample_volume(s: &SampSpline, ctx: &mut Ctx, out: &mut [f32], vol: &Volume) {
    let n = s.coords.len();
    let mut bufs: Vec<Option<Vec<f32>>> = (0..n).map(|_| None).collect();
    let mut in_out: Option<usize> = None;
    for i in 0..out.len() {
        let v = sample(&s.spline, &mut |&k: &usize| {
            if in_out == Some(k) {
                return out[i];
            }
            if let Some(b) = &bufs[k] {
                return b[i];
            }
            if in_out.is_none() {
                s.coords[k].sample_volume(ctx, out, vol);
                in_out = Some(k);
                return out[i];
            }
            let mut b = ctx.acquire(vol.size());
            s.coords[k].sample_volume(ctx, &mut b, vol);
            let r = b[i];
            bufs[k] = Some(b);
            r
        });
        out[i] = v;
    }
    for b in bufs.into_iter().flatten() {
        ctx.release(b);
    }
}
