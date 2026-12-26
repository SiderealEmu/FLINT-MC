//! Value providers (`IntProvider`, `FloatProvider`, `HeightProvider`) as vanilla samples them.

use super::df::{Anchors, Coord};
use super::rand::Random;
use serde_json::Value;

#[derive(Clone, Debug)]
pub enum IntP {
    Const(i32),
    Uniform(i32, i32),
    Biased(i32, i32),
    VeryBiased(i32, i32),
    Clamped(Box<IntP>, i32, i32),
    Weighted(Vec<(IntP, i32)>, i32),
    ClampedNormal { mean: f32, dev: f32, min: i32, max: i32 },
    Trapezoid { min: i32, max: i32, plateau: i32 },
}

#[derive(Clone, Debug)]
pub enum FloatP {
    Const(f32),
    Uniform(f32, f32),
    ClampedNormal { mean: f32, dev: f32, min: f32, max: f32 },
    Trapezoid { min: f32, max: f32, plateau: f32 },
}

#[derive(Clone, Debug)]
pub enum HeightP {
    Const(Coord),
    Uniform(Coord, Coord),
    Biased(Coord, Coord, i32),
    VeryBiased(Coord, Coord, i32),
    Trapezoid(Coord, Coord, i32),
    Weighted(Vec<(HeightP, i32)>, i32),
}

/// Whole numbers as vanilla reads them out of its files.
pub trait Whole {
    /// A number without what stands behind its point (`JsonOps`: `Number.intValue`).
    fn whole(&self) -> Option<i64>;
}

impl Whole for Value {
    fn whole(&self) -> Option<i64> {
        self.as_i64().or_else(|| self.as_f64().map(|v| v as i64))
    }
}

fn ty(v: &Value) -> &str {
    let t = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    t.strip_prefix("minecraft:").unwrap_or(t)
}

fn int(v: &Value, k: &str) -> Result<i32, String> {
    v.get(k).and_then(|x| x.whole()).map(|x| x as i32).ok_or_else(|| format!("missing {k}"))
}

fn float(v: &Value, k: &str) -> Result<f32, String> {
    v.get(k).and_then(|x| x.as_f64()).map(|x| x as f32).ok_or_else(|| format!("missing {k}"))
}

/// `Mth.randomBetweenInclusive`.
#[inline]
pub fn between_inclusive(r: &mut Random, min: i32, max: i32) -> i32 {
    r.next_int_bound(max - min + 1) + min
}

/// `Mth.nextInt(random, min, max)`.
#[inline]
pub fn next_int(r: &mut Random, min: i32, max: i32) -> i32 {
    if min >= max { min } else { r.next_int_bound(max - min + 1) + min }
}

/// `Mth.randomBetween` (floats).
#[inline]
pub fn between(r: &mut Random, min: f32, max: f32) -> f32 {
    r.next_float() * (max - min) + min
}

/// `Mth.normal`.
#[inline]
pub fn normal(r: &mut Random, mean: f32, dev: f32) -> f32 {
    mean + r.next_gaussian() as f32 * dev
}

fn pick<'a, T>(list: &'a [(T, i32)], total: i32, r: &mut Random) -> &'a T {
    let mut sel = r.next_int_bound(total);
    for (v, w) in list {
        sel -= w;
        if sel < 0 {
            return v;
        }
    }
    &list.last().unwrap().0
}

impl IntP {
    pub fn parse(v: &Value) -> Result<IntP, String> {
        if let Some(n) = v.whole() {
            return Ok(IntP::Const(n as i32));
        }
        Ok(match ty(v) {
            "constant" => IntP::Const(int(v, "value")?),
            "uniform" => IntP::Uniform(int(v, "min_inclusive")?, int(v, "max_inclusive")?),
            "biased_to_bottom" => IntP::Biased(int(v, "min_inclusive")?, int(v, "max_inclusive")?),
            "very_biased_to_bottom" => IntP::VeryBiased(int(v, "min_inclusive")?, int(v, "max_inclusive")?),
            "clamped" => IntP::Clamped(Box::new(IntP::parse(v.get("source").ok_or("missing source")?)?), int(v, "min_inclusive")?, int(v, "max_inclusive")?),
            "weighted_list" => {
                let mut list = Vec::new();
                for e in v.get("distribution").and_then(|d| d.as_array()).ok_or("missing distribution")? {
                    list.push((IntP::parse(e.get("data").ok_or("missing data")?)?, int(e, "weight")?));
                }
                let total = list.iter().map(|(_, w)| w).sum();
                IntP::Weighted(list, total)
            }
            "clamped_normal" => IntP::ClampedNormal { mean: float(v, "mean")?, dev: float(v, "deviation")?, min: int(v, "min_inclusive")?, max: int(v, "max_inclusive")? },
            "trapezoid" => IntP::Trapezoid { min: int(v, "min")?, max: int(v, "max")?, plateau: int(v, "plateau")? },
            t => return Err(format!("unknown int provider {t}")),
        })
    }

    /// The least and the greatest number it says it may give (`IntProvider.minInclusive`, `maxInclusive`).
    pub fn ends(&self) -> (i32, i32) {
        match self {
            IntP::Const(v) => (*v, *v),
            IntP::Uniform(a, b) | IntP::Biased(a, b) | IntP::VeryBiased(a, b) => (*a, *b),
            IntP::Clamped(of, min, max) => {
                let (a, b) = of.ends();
                (a.max(*min), b.min(*max))
            }
            IntP::Weighted(list, _) => list.iter().map(|(p, _)| p.ends()).fold((i32::MAX, i32::MIN), |m, e| (m.0.min(e.0), m.1.max(e.1))),
            IntP::ClampedNormal { min, max, .. } | IntP::Trapezoid { min, max, .. } => (*min, *max),
        }
    }

    pub fn sample(&self, r: &mut Random) -> i32 {
        match self {
            IntP::Const(v) => *v,
            IntP::Uniform(a, b) => between_inclusive(r, *a, *b),
            IntP::Biased(a, b) => {
                let n = r.next_int_bound(b - a + 1) + 1;
                a + r.next_int_bound(n)
            }
            IntP::VeryBiased(a, b) => {
                let n = r.next_int_bound(b - a + 1) + 1;
                let n = r.next_int_bound(n) + 1;
                a + r.next_int_bound(n)
            }
            IntP::Clamped(s, a, b) => s.sample(r).clamp(*a, *b),
            IntP::Weighted(list, total) => pick(list, *total, r).sample(r),
            IntP::ClampedNormal { mean, dev, min, max } => normal(r, *mean, *dev).clamp(*min as f32, *max as f32) as i32,
            IntP::Trapezoid { min, max, plateau } => {
                if *plateau == 0 && *max == -*min {
                    return r.next_int_bound(max + 1) - r.next_int_bound(max + 1);
                }
                let range = max - min;
                if *plateau == range {
                    return between_inclusive(r, *min, *max);
                }
                let start = (range - plateau) / 2;
                let end = range - start;
                min + between_inclusive(r, 0, end) + between_inclusive(r, 0, start)
            }
        }
    }

    pub fn min_inclusive(&self) -> i32 {
        match self {
            IntP::Const(v) => *v,
            IntP::Uniform(a, _) | IntP::Biased(a, _) | IntP::VeryBiased(a, _) => *a,
            IntP::Clamped(s, a, _) => (*a).max(s.min_inclusive()),
            IntP::Weighted(l, _) => l.iter().map(|(p, _)| p.min_inclusive()).min().unwrap_or(0),
            IntP::ClampedNormal { min, .. } => *min,
            IntP::Trapezoid { min, .. } => *min,
        }
    }

    pub fn max_inclusive(&self) -> i32 {
        match self {
            IntP::Const(v) => *v,
            IntP::Uniform(_, b) | IntP::Biased(_, b) | IntP::VeryBiased(_, b) => *b,
            IntP::Clamped(s, _, b) => (*b).min(s.max_inclusive()),
            IntP::Weighted(l, _) => l.iter().map(|(p, _)| p.max_inclusive()).max().unwrap_or(0),
            IntP::ClampedNormal { max, .. } => *max,
            IntP::Trapezoid { max, .. } => *max,
        }
    }
}

impl FloatP {
    pub fn parse(v: &Value) -> Result<FloatP, String> {
        if let Some(n) = v.as_f64() {
            return Ok(FloatP::Const(n as f32));
        }
        Ok(match ty(v) {
            "constant" => FloatP::Const(float(v, "value")?),
            "uniform" => FloatP::Uniform(float(v, "min_inclusive")?, float(v, "max_exclusive")?),
            "clamped_normal" => FloatP::ClampedNormal { mean: float(v, "mean")?, dev: float(v, "deviation")?, min: float(v, "min")?, max: float(v, "max")? },
            "trapezoid" => FloatP::Trapezoid { min: float(v, "min")?, max: float(v, "max")?, plateau: float(v, "plateau")? },
            t => return Err(format!("unknown float provider {t}")),
        })
    }

    pub fn sample(&self, r: &mut Random) -> f32 {
        match self {
            FloatP::Const(v) => *v,
            FloatP::Uniform(a, b) => between(r, *a, *b),
            FloatP::ClampedNormal { mean, dev, min, max } => normal(r, *mean, *dev).clamp(*min, *max),
            FloatP::Trapezoid { min, max, plateau } => {
                let range = max - min;
                let start = (range - plateau) / 2.0;
                let end = range - start;
                min + r.next_float() * end + r.next_float() * start
            }
        }
    }
}

fn coord(v: Option<&Value>) -> Result<Coord, String> {
    Coord::parse_anchor(v.ok_or("missing anchor")?).ok_or_else(|| "bad anchor".to_string())
}

impl HeightP {
    pub fn parse(v: &Value) -> Result<HeightP, String> {
        if let Some(c) = Coord::parse_anchor(v) {
            if v.get("type").is_none() {
                return Ok(HeightP::Const(c));
            }
        }
        Ok(match ty(v) {
            "constant" => HeightP::Const(coord(v.get("value"))?),
            "uniform" => HeightP::Uniform(coord(v.get("min_inclusive"))?, coord(v.get("max_inclusive"))?),
            "biased_to_bottom" => HeightP::Biased(coord(v.get("min_inclusive"))?, coord(v.get("max_inclusive"))?, v.get("inner").and_then(|x| x.whole()).unwrap_or(1) as i32),
            "very_biased_to_bottom" => {
                HeightP::VeryBiased(coord(v.get("min_inclusive"))?, coord(v.get("max_inclusive"))?, v.get("inner").and_then(|x| x.whole()).unwrap_or(1) as i32)
            }
            "trapezoid" => HeightP::Trapezoid(coord(v.get("min_inclusive"))?, coord(v.get("max_inclusive"))?, v.get("plateau").and_then(|x| x.whole()).unwrap_or(0) as i32),
            "weighted_list" => {
                let mut list = Vec::new();
                for e in v.get("distribution").and_then(|d| d.as_array()).ok_or("missing distribution")? {
                    list.push((HeightP::parse(e.get("data").ok_or("missing data")?)?, int(e, "weight")?));
                }
                let total = list.iter().map(|(_, w)| w).sum();
                HeightP::Weighted(list, total)
            }
            t => return Err(format!("unknown height provider {t}")),
        })
    }

    pub fn sample(&self, r: &mut Random, a: &Anchors) -> i32 {
        match self {
            HeightP::Const(c) => c.resolve(a),
            HeightP::Uniform(lo, hi) => {
                let (min, max) = (lo.resolve(a), hi.resolve(a));
                if min > max { min } else { between_inclusive(r, min, max) }
            }
            HeightP::Biased(lo, hi, inner) => {
                let (min, max) = (lo.resolve(a), hi.resolve(a));
                if max - min - inner + 1 <= 0 {
                    return min;
                }
                let limit = r.next_int_bound(max - min - inner + 1);
                r.next_int_bound(limit + inner) + min
            }
            HeightP::VeryBiased(lo, hi, inner) => {
                let (min, max) = (lo.resolve(a), hi.resolve(a));
                if max - min - inner + 1 <= 0 {
                    return min;
                }
                let upper = next_int(r, min + inner, max);
                let biased = next_int(r, min, upper - 1);
                next_int(r, min, biased - 1 + inner)
            }
            HeightP::Trapezoid(lo, hi, plateau) => {
                let (min, max) = (lo.resolve(a), hi.resolve(a));
                if min > max {
                    return min;
                }
                let range = max - min;
                if *plateau >= range {
                    return between_inclusive(r, min, max);
                }
                let start = (range - plateau) / 2;
                let end = range - start;
                min + between_inclusive(r, 0, end) + between_inclusive(r, 0, start)
            }
            HeightP::Weighted(list, total) => pick(list, *total, r).sample(r, a),
        }
    }
}
