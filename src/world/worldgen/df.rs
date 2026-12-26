//! Density functions as data (`worldgen/density_function` JSON), their value ranges and
//! domain axes, vanilla's optimizer (inline references, share caches, slice away unused
//! axes) and the compiler that turns them into [`Sampler`]s.

use super::interval::Interval;
use super::noise::{self, NoiseStack, NormalNoise, Simplex};
use super::providers::Whole;
use super::rand::{Positional, Random};
use super::sampler::{Axis, Metric, RoundTy, Sampler, round_to_int};
use super::spline::{Multi, SampSpline, Spline};
use super::upscale::{self, Mode};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub type DfRef = Arc<Df>;

/// A registry noise referenced by key.
#[derive(Debug)]
pub struct NoiseRef {
    pub key: String,
    pub params: Arc<NormalNoise>,
}

impl PartialEq for NoiseRef {
    fn eq(&self, o: &Self) -> bool {
        self.key == o.key
    }
}

/// A named registry density function (`HolderHolder`).
#[derive(Debug)]
pub struct Named {
    pub name: String,
    pub value: OnceLock<DfRef>,
    range: OnceLock<Interval>,
    axes: OnceLock<u8>,
}

impl PartialEq for Named {
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name
    }
}

impl Named {
    fn get(&self) -> &DfRef {
        self.value.get().expect("density function reference not loaded")
    }
}

/// A deduplicated, compiled cache (`DensityFunctionCompiler.PreparedCache`).
pub struct Prepared {
    pub id: usize,
    range: Interval,
    axes: u8,
    input: Arc<Sampler>,
    /// Whether a `domain_warp` is in it.
    warps: bool,
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Prepared({})", self.id)
    }
}

impl PartialEq for Prepared {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Un {
    Abs,
    Square,
    Cube,
    Sqrt,
    HalfNegative,
    QuarterNegative,
    Reciprocal,
    Negate,
    Squeeze,
    Log,
    Sign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tiling {
    Clamp,
    Repeat,
    Mirrored,
}

/// A gradient coordinate: a plain number or a vertical anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coord {
    Abs(i32),
    AboveBottom(i32),
    BelowTop(i32),
    SeaLevel(i32),
}

impl Coord {
    pub fn resolve(self, a: &Anchors) -> i32 {
        match self {
            Coord::Abs(v) => v,
            Coord::AboveBottom(v) => a.min_y + v,
            Coord::BelowTop(v) => a.min_y + a.height - 1 - v,
            Coord::SeaLevel(v) => a.sea_level + v,
        }
    }

    /// `VerticalAnchor` JSON: {"absolute": n} / {"above_bottom": n} / ...
    pub fn parse_anchor(v: &Value) -> Option<Coord> {
        let o = v.as_object()?;
        let (k, n) = o.iter().next()?;
        let n = n.whole()? as i32;
        Some(match k.as_str() {
            "absolute" => Coord::Abs(n),
            "above_bottom" => Coord::AboveBottom(n),
            "below_top" => Coord::BelowTop(n),
            "relative_to_sea_level" => Coord::SeaLevel(n),
            _ => return None,
        })
    }
}

/// `VerticalAnchor.Context`.
#[derive(Clone, Copy, Debug)]
pub struct Anchors {
    pub min_y: i32,
    pub height: i32,
    pub sea_level: i32,
}

/// What a density function asks of land that a plugin made (`own::Around`), in place of the noise the
/// game's own land comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfLand {
    /// How deep below the open it is, on the scale of `overworld/sloped_cheese`.
    Depth,
    /// How high the ground is there.
    Surface,
}

#[derive(Debug, PartialEq)]
pub enum Df {
    Const(f32),
    Holder(Arc<Named>),
    Noise { noise: Arc<NoiseRef>, xz: f64, y: f64, sx: DfRef, sy: DfRef, sz: DfRef },
    ShiftA(Arc<NoiseRef>),
    ShiftB(Arc<NoiseRef>),
    Shift(Arc<NoiseRef>),
    Unary(Un, DfRef),
    Binary(Bin, DfRef, DfRef),
    Clamp(DfRef, f32, f32),
    Lerp(DfRef, DfRef, DfRef),
    RangeChoice(DfRef, f32, f32, DfRef, DfRef),
    IntervalSelect(DfRef, Vec<f32>, Vec<DfRef>),
    Cache(DfRef),
    Prepared(Arc<Prepared>),
    BlendDensity(DfRef),
    BlendAlpha,
    BlendOffset,
    Beardifier,
    Land(OfLand),
    Upscale(DfRef, [(Mode, i32); 3]),
    Slice(Axis, i32, DfRef),
    /// `DomainWarpFunction`: the first one, at a place moved by what the other three say (x, y, z).
    Warp(DfRef, [DfRef; 3]),
    FindTopSurface(DfRef, DfRef, i32, i32),
    Spline(Spline<DfRef>),
    Gradient(Axis, Tiling, Coord, Coord, f32, f32),
    Distance([i32; 3], Metric),
    EndIslands,
    OldBlended { xz_scale: f64, y_scale: f64, xz_factor: f64, y_factor: f64, smear: f64 },
    Round(RoundTy, DfRef, DfRef),
    Pow(DfRef, DfRef),
}

fn zero() -> DfRef {
    static Z: OnceLock<DfRef> = OnceLock::new();
    Z.get_or_init(|| Arc::new(Df::Const(0.0))).clone()
}

fn is_zero(d: &Df) -> bool {
    matches!(d, Df::Const(v) if *v == 0.0)
}

fn konst(d: &Df) -> Option<f32> {
    if let Df::Const(v) = d { Some(*v) } else { None }
}

// ---------------------------------------------------------------- loading

/// Loads density functions and noises from data-pack JSON, sharing named references.
#[derive(Default)]
pub struct Loader {
    named: HashMap<String, Arc<Named>>,
    noises: HashMap<String, Arc<NoiseRef>>,
}

fn norm(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn data_path(kind: &str, id: &str) -> String {
    let id = norm(id);
    let (ns, path) = id.split_once(':').unwrap();
    format!("worldgen/{kind}/{}", crate::data::start_files::key(ns, path))
}

impl Loader {
    pub fn noise(&mut self, id: &str) -> Result<Arc<NoiseRef>, String> {
        let key = norm(id);
        if let Some(n) = self.noises.get(&key) {
            return Ok(n.clone());
        }
        let json = crate::data::items::datapack_json(&data_path("noise", &key)).ok_or_else(|| format!("unknown noise {key}"))?;
        let params = NormalNoise::from_json(&json).ok_or_else(|| format!("bad noise {key}"))?;
        let n = Arc::new(NoiseRef { key: key.clone(), params: Arc::new(params) });
        self.noises.insert(key, n.clone());
        Ok(n)
    }

    /// From now on `id` is this and not what the data packs say.
    pub fn stand_in(&mut self, id: &str, what: Df) {
        let key = norm(id);
        let n = Named { name: key.clone(), value: OnceLock::new(), range: OnceLock::new(), axes: OnceLock::new() };
        let _ = n.value.set(Arc::new(what));
        self.named.insert(key, Arc::new(n));
    }

    /// Whether anything that was loaded refers to this one.
    pub fn refers_to(&self, id: &str) -> bool {
        self.named.get(&norm(id)).is_some_and(|n| Arc::strong_count(n) > 1)
    }

    pub fn named(&mut self, id: &str) -> Result<Arc<Named>, String> {
        let key = norm(id);
        if let Some(n) = self.named.get(&key) {
            return Ok(n.clone());
        }
        let n = Arc::new(Named { name: key.clone(), value: OnceLock::new(), range: OnceLock::new(), axes: OnceLock::new() });
        self.named.insert(key.clone(), n.clone());
        let json = crate::data::items::datapack_json(&data_path("density_function", &key)).ok_or_else(|| format!("unknown density function {key}"))?;
        let v = self.parse(&json)?;
        let _ = n.value.set(v);
        Ok(n)
    }

    fn noise_field(&mut self, v: &Value, field: &str) -> Result<Arc<NoiseRef>, String> {
        match v.get(field) {
            Some(Value::String(s)) => self.noise(s),
            _ => Err(format!("{field}: only registry noises are supported")),
        }
    }

    fn opt(&mut self, v: &Value, field: &str) -> Result<DfRef, String> {
        match v.get(field) {
            Some(x) => self.parse(x),
            None => Ok(zero()),
        }
    }

    pub fn parse(&mut self, v: &Value) -> Result<DfRef, String> {
        let f = |v: &Value, k: &str| -> Result<f64, String> { v.get(k).and_then(|x| x.as_f64()).ok_or_else(|| format!("missing {k}")) };
        let i = |v: &Value, k: &str| -> Result<i32, String> { v.get(k).and_then(|x| x.whole()).map(|x| x as i32).ok_or_else(|| format!("missing {k}")) };
        Ok(Arc::new(match v {
            Value::Number(n) => Df::Const(n.as_f64().unwrap_or(0.0) as f32),
            Value::String(s) => Df::Holder(self.named(s)?),
            Value::Object(_) => {
                let ty = v.get("type").and_then(|t| t.as_str()).ok_or("density function without type")?;
                let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
                let child = |l: &mut Self, k: &str| -> Result<DfRef, String> { l.parse(v.get(k).ok_or_else(|| format!("{ty}: missing {k}"))?) };
                match ty {
                    "constant" => Df::Const(f(v, "value")? as f32),
                    "blend_alpha" => Df::BlendAlpha,
                    "blend_offset" => Df::BlendOffset,
                    "beardifier" => Df::Beardifier,
                    "noise" => Df::Noise {
                        noise: self.noise_field(v, "noise")?,
                        xz: f(v, "xz_scale")?,
                        y: f(v, "y_scale")?,
                        sx: self.opt(v, "shift_x")?,
                        sy: self.opt(v, "shift_y")?,
                        sz: self.opt(v, "shift_z")?,
                    },
                    "end_outer_islands" => Df::EndIslands,
                    "distance_to_point" => {
                        let p: Vec<i32> = v.get("point").and_then(|p| p.as_array()).map(|a| a.iter().filter_map(|x| x.whole()).map(|x| x as i32).collect()).unwrap_or_default();
                        if p.len() != 3 {
                            return Err("distance_to_point: bad point".into());
                        }
                        let metric = match v.get("metric").and_then(|m| m.as_str()) {
                            Some("euclidean") => Metric::Euclidean,
                            Some("euclidean_squared") => Metric::EuclideanSquared,
                            Some("manhattan") => Metric::Manhattan,
                            Some("chebyshev") => Metric::Chebyshev,
                            _ => return Err("distance_to_point: bad metric".into()),
                        };
                        Df::Distance([p[0], p[1], p[2]], metric)
                    }
                    "gradient" => {
                        let axis = parse_axis(v.get("axis"))?;
                        let tiling = match v.get("tiling").and_then(|t| t.as_str()).unwrap_or("clamp_to_edge") {
                            "clamp_to_edge" => Tiling::Clamp,
                            "repeat" => Tiling::Repeat,
                            "mirrored_repeat" => Tiling::Mirrored,
                            t => return Err(format!("gradient: bad tiling {t}")),
                        };
                        let coord = |k: &str| -> Result<Coord, String> {
                            let c = v.get(k).ok_or_else(|| format!("gradient: missing {k}"))?;
                            c.whole().map(|n| Coord::Abs(n as i32)).or_else(|| Coord::parse_anchor(c)).ok_or_else(|| format!("gradient: bad {k}"))
                        };
                        Df::Gradient(axis, tiling, coord("from_coordinate")?, coord("to_coordinate")?, f(v, "from_value")? as f32, f(v, "to_value")? as f32)
                    }
                    "shift_a" => Df::ShiftA(self.noise_field(v, "noise")?),
                    "shift_b" => Df::ShiftB(self.noise_field(v, "noise")?),
                    "shift" => Df::Shift(self.noise_field(v, "noise")?),
                    "abs" | "square" | "cube" | "sqrt" | "half_negative" | "quarter_negative" | "reciprocal" | "negate" | "squeeze" | "log" | "sign" => {
                        let op = match ty {
                            "abs" => Un::Abs,
                            "square" => Un::Square,
                            "cube" => Un::Cube,
                            "sqrt" => Un::Sqrt,
                            "half_negative" => Un::HalfNegative,
                            "quarter_negative" => Un::QuarterNegative,
                            "reciprocal" => Un::Reciprocal,
                            "negate" => Un::Negate,
                            "squeeze" => Un::Squeeze,
                            "log" => Un::Log,
                            _ => Un::Sign,
                        };
                        Df::Unary(op, child(self, "input")?)
                    }
                    "floor" | "round" | "ceil" | "truncate" => {
                        let t = match ty {
                            "floor" => RoundTy::Floor,
                            "round" => RoundTy::Round,
                            "ceil" => RoundTy::Ceil,
                            _ => RoundTy::Truncate,
                        };
                        let m = match v.get("multiple") {
                            Some(m) => self.parse(m)?,
                            None => Arc::new(Df::Const(1.0)),
                        };
                        Df::Round(t, child(self, "input")?, m)
                    }
                    "add" | "sub" | "mul" | "div" | "min" | "max" => {
                        let op = match ty {
                            "add" => Bin::Add,
                            "sub" => Bin::Sub,
                            "mul" => Bin::Mul,
                            "div" => Bin::Div,
                            "min" => Bin::Min,
                            _ => Bin::Max,
                        };
                        Df::Binary(op, child(self, "left")?, child(self, "right")?)
                    }
                    "pow" => Df::Pow(child(self, "base")?, child(self, "exponent")?),
                    "spline" => Df::Spline(self.spline(v.get("spline").ok_or("spline: missing spline")?)?),
                    "lerp" => Df::Lerp(child(self, "alpha")?, child(self, "first")?, child(self, "second")?),
                    "clamp" => Df::Clamp(child(self, "input")?, f(v, "min")? as f32, f(v, "max")? as f32),
                    "range_choice" => Df::RangeChoice(
                        child(self, "input")?,
                        f(v, "min_inclusive")? as f32,
                        f(v, "max_exclusive")? as f32,
                        child(self, "when_in_range")?,
                        child(self, "when_out_of_range")?,
                    ),
                    "interval_select" => {
                        let th: Vec<f32> = v.get("thresholds").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default();
                        let fns = v.get("functions").and_then(|t| t.as_array()).ok_or("interval_select: missing functions")?;
                        let fns = fns.iter().map(|x| self.parse(x)).collect::<Result<Vec<_>, _>>()?;
                        if th.len() + 1 != fns.len() {
                            return Err("interval_select: thresholds do not match functions".into());
                        }
                        Df::IntervalSelect(child(self, "input")?, th, fns)
                    }
                    "cache" => Df::Cache(child(self, "input")?),
                    "blend_density" => Df::BlendDensity(child(self, "input")?),
                    "upscale" => {
                        let ax = |k: &str| -> Result<(Mode, i32), String> {
                            let a = v.get(k).ok_or_else(|| format!("upscale: missing {k}"))?;
                            let m = a.get("mode").and_then(|m| m.as_str()).and_then(Mode::parse).ok_or("upscale: bad mode")?;
                            let c = a.get("cell_size").and_then(|c| c.whole()).ok_or("upscale: bad cell_size")? as i32;
                            Ok((m, c))
                        };
                        Df::Upscale(child(self, "input")?, [ax("x")?, ax("y")?, ax("z")?])
                    }
                    "slice" => Df::Slice(parse_axis(v.get("axis"))?, i(v, "coordinate")?, child(self, "input")?),
                    "domain_warp" => {
                        let by = [self.opt(v, "offset_x")?, self.opt(v, "offset_y")?, self.opt(v, "offset_z")?];
                        if by.iter().all(|o| is_zero(o)) {
                            return Err("At least one of offset_x, offset_y, or offset_z must be specified".into());
                        }
                        Df::Warp(child(self, "input")?, by)
                    }
                    "find_top_surface" => Df::FindTopSurface(child(self, "density")?, child(self, "upper_bound")?, i(v, "lower_bound")?, i(v, "cell_height")?),
                    "old_blended_noise" => Df::OldBlended {
                        xz_scale: f(v, "xz_scale")?,
                        y_scale: f(v, "y_scale")?,
                        xz_factor: f(v, "xz_factor")?,
                        y_factor: f(v, "y_factor")?,
                        smear: f(v, "smear_scale_multiplier")?,
                    },
                    other => return Err(format!("unsupported density function type {other}")),
                }
            }
            _ => return Err("bad density function".into()),
        }))
    }

    fn spline(&mut self, v: &Value) -> Result<Spline<DfRef>, String> {
        if let Some(n) = v.as_f64() {
            return Ok(Spline::Const(n as f32));
        }
        let coord = self.parse(v.get("coordinate").ok_or("spline: missing coordinate")?)?;
        let pts = v.get("points").and_then(|p| p.as_array()).ok_or("spline: missing points")?;
        let mut m = Multi { coord, locs: Vec::new(), values: Vec::new(), ders: Vec::new() };
        for p in pts {
            m.locs.push(p.get("location").and_then(|x| x.as_f64()).ok_or("spline: bad location")? as f32);
            m.values.push(self.spline(p.get("value").ok_or("spline: missing value")?)?);
            m.ders.push(p.get("derivative").and_then(|x| x.as_f64()).ok_or("spline: bad derivative")? as f32);
        }
        if m.locs.is_empty() {
            return Err("spline: no points".into());
        }
        Ok(Spline::Multi(Box::new(m)))
    }
}

fn parse_axis(v: Option<&Value>) -> Result<Axis, String> {
    match v.and_then(|a| a.as_str()) {
        Some("x") => Ok(Axis::X),
        Some("y") => Ok(Axis::Y),
        Some("z") => Ok(Axis::Z),
        _ => Err("bad axis".into()),
    }
}

// ---------------------------------------------------------------- ranges and axes

fn squeeze_v(v: f32) -> f32 {
    let c = super::interval::jclamp(v, -1.0, 1.0);
    c / 2.0 - c * c * c / 24.0
}

impl Df {
    pub fn range(&self) -> Interval {
        use Df::*;
        match self {
            Const(v) => Interval::exact(*v),
            Holder(n) => *n.range.get_or_init(|| n.get().range()),
            Noise { noise, .. } => noise.params.range(),
            ShiftA(n) | ShiftB(n) | Shift(n) => Interval::mul(n.params.range(), Interval::exact(4.0)),
            Unary(op, i) => {
                let r = i.range();
                match op {
                    Un::Abs => Interval::abs(r),
                    Un::Square => Interval::square(r),
                    Un::Cube => Interval::map_monotonic(r, |v| v * v * v),
                    Un::Sqrt => Interval::pow(r, Interval::exact(0.5)),
                    Un::HalfNegative => Interval::map_monotonic(r, |v| if v > 0.0 { v } else { v * 0.5 }),
                    Un::QuarterNegative => Interval::map_monotonic(r, |v| if v > 0.0 { v } else { v * 0.25 }),
                    Un::Reciprocal => Interval::reciprocal(r),
                    Un::Negate => Interval::sub(Interval::exact(0.0), r),
                    Un::Squeeze => Interval::map_monotonic(r, squeeze_v),
                    Un::Log => Interval::log(r),
                    Un::Sign => Interval::sign(r),
                }
            }
            Binary(op, l, r) => {
                let (a, b) = (l.range(), r.range());
                match op {
                    Bin::Add => Interval::add(a, b),
                    Bin::Sub => Interval::sub(a, b),
                    Bin::Mul => Interval::mul(a, b),
                    Bin::Div => Interval::div(a, b),
                    Bin::Min => Interval::min(a, b),
                    Bin::Max => Interval::max(a, b),
                }
            }
            Clamp(i, lo, hi) => Interval::clamp(i.range(), *lo, *hi),
            Lerp(a, f, s) => Interval::lerp(a.range(), f.range(), s.range()),
            RangeChoice(_, _, _, a, b) => Interval::encapsulating([a.range(), b.range()]),
            IntervalSelect(_, _, fs) => Interval::encapsulating(fs.iter().map(|f| f.range())),
            Cache(i) | BlendDensity(i) => i.range(),
            Prepared(p) => p.range,
            BlendAlpha => Interval::of(0.0, 1.0),
            BlendOffset => super::interval::INFINITE,
            Beardifier => beardifier_range(),
            Land(OfLand::Depth) => Interval::of(0.0, 64.0),
            Land(OfLand::Surface) => Interval::of(-4096.0, 4096.0),
            Upscale(i, ax) => {
                let mut r = i.range();
                r = upscale::modify_range(r, ax[2].1, ax[2].0);
                r = upscale::modify_range(r, ax[0].1, ax[0].0);
                upscale::modify_range(r, ax[1].1, ax[1].0)
            }
            Slice(_, _, i) | Warp(i, _) => i.range(),
            FindTopSurface(_, upper, lower, _) => Interval::of(*lower as f32, super::interval::jmax(*lower as f32, upper.range().max)),
            Spline(s) => s.range(&|c: &DfRef| c.range()),
            Gradient(_, _, _, _, a, b) => Interval::encapsulating2(*a, *b),
            Distance(..) => Interval::of(0.0, f32::INFINITY),
            EndIslands => Interval::of(-0.84375, 0.5625),
            OldBlended { y_scale, smear, .. } => noise::blended_fbm_range(-15, 684.412 * y_scale * smear, 0.99998474f32 as f64),
            Round(t, i, m) => {
                let mr = m.range();
                Interval::mul(Interval::map_monotonic(Interval::div(i.range(), mr), |v| round_to_int(v, *t)), mr)
            }
            Pow(b, e) => Interval::pow(b.range(), e.range()),
        }
    }

    /// Bit set of the axes the value depends on (x 1, y 2, z 4).
    pub fn axes(&self) -> u8 {
        use Df::*;
        match self {
            Const(_) => 0,
            Holder(n) => *n.axes.get_or_init(|| n.get().axes()),
            Noise { xz, y, sx, sy, sz, .. } => {
                let mut a = 7u8;
                if *y == 0.0 {
                    a &= !2;
                }
                if *xz == 0.0 {
                    a &= !5;
                }
                a | sx.axes() | sy.axes() | sz.axes()
            }
            Shift(_) | OldBlended { .. } | Beardifier | Land(OfLand::Depth) | Distance(..) => 7,
            ShiftA(_) | ShiftB(_) | BlendAlpha | BlendOffset | EndIslands | Land(OfLand::Surface) => 5,
            Unary(_, i) | Clamp(i, ..) | Cache(i) | BlendDensity(i) | Upscale(i, _) => i.axes(),
            Binary(_, l, r) | Round(_, l, r) | Pow(l, r) => l.axes() | r.axes(),
            Lerp(a, b, c) => a.axes() | b.axes() | c.axes(),
            RangeChoice(i, _, _, a, b) => i.axes() | a.axes() | b.axes(),
            IntervalSelect(i, _, fs) => fs.iter().fold(i.axes(), |a, f| a | f.axes()),
            Prepared(p) => p.axes,
            Slice(ax, _, i) => i.axes() & !ax.bit(),
            Warp(i, by) => by.iter().fold(i.axes(), |a, o| a | o.axes()),
            FindTopSurface(d, u, _, _) => (d.axes() | u.axes()) & !2,
            Spline(s) => {
                let mut a = 0;
                s.for_each_coord(&mut |c: &DfRef| a |= c.axes());
                a
            }
            Gradient(ax, ..) => ax.bit(),
        }
    }

    /// `rewriteChildren`: the same node if no child changed.
    fn rewrite_children(self: &DfRef, r: &mut dyn FnMut(&DfRef) -> DfRef) -> DfRef {
        use Df::*;
        let same = |a: &DfRef, b: &DfRef| Arc::ptr_eq(a, b);
        let node = match &**self {
            Const(_) | Prepared(_) | BlendAlpha | BlendOffset | Beardifier | Land(_) | Gradient(..) | Distance(..) | EndIslands | OldBlended { .. } => return self.clone(),
            Holder(n) => {
                let v = r(n.get());
                return if same(&v, n.get()) { self.clone() } else { v };
            }
            ShiftA(n) => ShiftA(n.clone()),
            ShiftB(n) => ShiftB(n.clone()),
            Shift(n) => Shift(n.clone()),
            Noise { noise, xz, y, sx, sy, sz } => {
                let (a, b, c) = (r(sx), r(sy), r(sz));
                if same(&a, sx) && same(&b, sy) && same(&c, sz) {
                    return self.clone();
                }
                Noise { noise: noise.clone(), xz: *xz, y: *y, sx: a, sy: b, sz: c }
            }
            Unary(op, i) => {
                let a = r(i);
                if same(&a, i) {
                    return self.clone();
                }
                Unary(*op, a)
            }
            Binary(op, l, rr) => {
                let (a, b) = (r(l), r(rr));
                if same(&a, l) && same(&b, rr) {
                    return self.clone();
                }
                Binary(*op, a, b)
            }
            Round(t, l, rr) => {
                let (a, b) = (r(l), r(rr));
                if same(&a, l) && same(&b, rr) {
                    return self.clone();
                }
                Round(*t, a, b)
            }
            Pow(l, rr) => {
                let (a, b) = (r(l), r(rr));
                if same(&a, l) && same(&b, rr) {
                    return self.clone();
                }
                Pow(a, b)
            }
            Clamp(i, lo, hi) => {
                let a = r(i);
                if same(&a, i) {
                    return self.clone();
                }
                Clamp(a, *lo, *hi)
            }
            Lerp(x, y, z) => {
                let (a, b, c) = (r(x), r(y), r(z));
                if same(&a, x) && same(&b, y) && same(&c, z) {
                    return self.clone();
                }
                Lerp(a, b, c)
            }
            RangeChoice(i, lo, hi, x, y) => {
                let (a, b, c) = (r(i), r(x), r(y));
                if same(&a, i) && same(&b, x) && same(&c, y) {
                    return self.clone();
                }
                RangeChoice(a, *lo, *hi, b, c)
            }
            IntervalSelect(i, th, fs) => {
                let a = r(i);
                let nf: Vec<DfRef> = fs.iter().map(|f| r(f)).collect();
                if same(&a, i) && nf.iter().zip(fs).all(|(x, y)| same(x, y)) {
                    return self.clone();
                }
                IntervalSelect(a, th.clone(), nf)
            }
            Cache(i) => {
                let a = r(i);
                if same(&a, i) {
                    return self.clone();
                }
                Cache(a)
            }
            BlendDensity(i) => {
                let a = r(i);
                if same(&a, i) {
                    return self.clone();
                }
                BlendDensity(a)
            }
            Upscale(i, ax) => {
                let a = r(i);
                if same(&a, i) {
                    return self.clone();
                }
                Upscale(a, *ax)
            }
            Slice(ax, c, i) => {
                let a = r(i);
                if same(&a, i) {
                    return self.clone();
                }
                Slice(*ax, *c, a)
            }
            Warp(i, by) => {
                let a = r(i);
                let nb = [r(&by[0]), r(&by[1]), r(&by[2])];
                if same(&a, i) && nb.iter().zip(by).all(|(x, y)| same(x, y)) {
                    return self.clone();
                }
                Warp(a, nb)
            }
            FindTopSurface(d, u, lo, cell) => {
                let (a, b) = (r(d), r(u));
                if same(&a, d) && same(&b, u) {
                    return self.clone();
                }
                FindTopSurface(a, b, *lo, *cell)
            }
            Spline(s) => {
                let mut changed = false;
                let ns = s.map(&mut |c: &DfRef| {
                    let n = r(c);
                    if !same(&n, c) {
                        changed = true;
                    }
                    n
                });
                if !changed {
                    return self.clone();
                }
                Spline(ns)
            }
        };
        Arc::new(node)
    }
}

/// `Beardifier.RANGE`.
fn beardifier_range() -> Interval {
    Interval::of(-1.0, 1.0)
}

// ---------------------------------------------------------------- compiling

/// What a density function needs to compile: the world seed and its random streams
/// (`DensityFunction.CompileContext` as `RandomState` implements it).
pub struct CompileCtx {
    pub seed: i64,
    pub legacy: bool,
    pub random: Positional,
    pub anchors: Anchors,
    noises: HashMap<String, Arc<NoiseStack>>,
}

impl CompileCtx {
    pub fn new(seed: i64, legacy: bool, anchors: Anchors) -> Self {
        let random = Random::new(legacy, seed).fork_positional();
        Self { seed, legacy, random, anchors, noises: HashMap::new() }
    }

    /// `RandomState.getOrCreateNoise` (and the legacy nether climate noises).
    pub fn noise(&mut self, n: &NoiseRef) -> Arc<NoiseStack> {
        match n.key.as_str() {
            "minecraft:nether/temperature" => return Arc::new(n.params.create_legacy_nether(&mut Random::legacy(self.seed))),
            "minecraft:nether/vegetation" => return Arc::new(n.params.create_legacy_nether(&mut Random::legacy(self.seed.wrapping_add(1)))),
            _ => {}
        }
        let random = self.random;
        self.noises.entry(n.key.clone()).or_insert_with(|| Arc::new(noise::instantiate(&n.params, &random, &n.key))).clone()
    }

    /// `createRandom`.
    pub fn random_for(&self, id: &str) -> Random {
        if self.legacy && id == "minecraft:terrain" { Random::legacy(self.seed) } else { self.random.from_hash(id) }
    }
}

/// `DensityFunctionCompiler`: optimizes and compiles functions, sharing caches between them.
pub struct Compiler {
    pub ctx: CompileCtx,
    prepared: Vec<(DfRef, DfRef)>,
    compiled: Vec<(DfRef, Arc<Sampler>)>,
    next_id: usize,
    /// Whether what was compiled since this was last put to false has a `domain_warp` in it.
    warps: bool,
}

impl Compiler {
    pub fn new(ctx: CompileCtx) -> Self {
        Self { ctx, prepared: Vec::new(), compiled: Vec::new(), next_id: 0, warps: false }
    }

    /// `getSampler`: compile once per distinct function.
    pub fn sampler(&mut self, f: &DfRef) -> Arc<Sampler> {
        if let Some((_, s)) = self.compiled.iter().find(|(k, _)| Arc::ptr_eq(k, f) || **k == **f) {
            return s.clone();
        }
        let opt = self.optimize(f);
        self.warps = false;
        let mut s = self.compile(&opt);
        if self.warps {
            s = Sampler::Undivided(Box::new(s));
        }
        let s = Arc::new(s);
        self.compiled.push((f.clone(), s.clone()));
        s
    }

    fn optimize(&mut self, f: &DfRef) -> DfRef {
        let a = self.inline_and_cache(f);
        slice_uniform(&a, 7)
    }

    fn inline_and_cache(&mut self, f: &DfRef) -> DfRef {
        let f = match &**f {
            Df::Holder(n) => n.get().clone(),
            _ => f.clone(),
        };
        if let Df::Cache(input) = &*f {
            return self.reuse_or_prepare(input);
        }
        f.rewrite_children(&mut |c| self.inline_and_cache(c))
    }

    fn reuse_or_prepare(&mut self, input: &DfRef) -> DfRef {
        if let Some((_, p)) = self.prepared.iter().find(|(k, _)| Arc::ptr_eq(k, input) || **k == **input) {
            return p.clone();
        }
        let id = self.next_id;
        self.next_id += 1;
        let opt = self.optimize(input);
        self.warps = false;
        let sampler = Arc::new(self.compile(&opt));
        let p: DfRef = Arc::new(Df::Prepared(Arc::new(Prepared { id, range: opt.range(), axes: opt.axes(), input: sampler, warps: self.warps })));
        self.prepared.push((input.clone(), p.clone()));
        p
    }

    fn compile(&mut self, f: &DfRef) -> Sampler {
        use Df::*;
        let b = |s: Sampler| Box::new(s);
        match &**f {
            Const(v) => Sampler::Const(*v),
            Holder(n) => {
                let v = n.get().clone();
                self.compile(&v)
            }
            Noise { noise, xz, y, sx, sy, sz } => {
                let n = self.ctx.noise(noise);
                if is_zero(sx) && is_zero(sy) && is_zero(sz) {
                    return Sampler::Noise { n, xz: *xz, y: *y };
                }
                let cx = b(self.compile(sx));
                let cz = b(self.compile(sz));
                if is_zero(sy) {
                    return Sampler::NoiseXz { sx: cx, sz: cz, n, xz: *xz, y: *y };
                }
                let cy = b(self.compile(sy));
                Sampler::NoiseXyz { sx: cx, sy: cy, sz: cz, n, xz: *xz, y: *y }
            }
            Shift(n) => Sampler::ConstMul(b(Sampler::Noise { n: self.ctx.noise(n), xz: 0.25, y: 0.25 }), 4.0),
            ShiftA(n) => Sampler::ConstMul(b(Sampler::Noise { n: self.ctx.noise(n), xz: 0.25, y: 0.0 }), 4.0),
            ShiftB(n) => Sampler::ShiftB(self.ctx.noise(n)),
            Unary(op, i) => {
                let s = b(self.compile(i));
                match op {
                    Un::Abs => Sampler::Abs(s),
                    Un::Square => Sampler::Square(s),
                    Un::Cube => Sampler::Cube(s),
                    Un::Sqrt => Sampler::Sqrt(s),
                    Un::HalfNegative => Sampler::LeakyRelu(s, 0.5),
                    Un::QuarterNegative => Sampler::LeakyRelu(s, 0.25),
                    Un::Reciprocal => Sampler::Reciprocal(s),
                    Un::Negate => Sampler::Negate(s),
                    Un::Squeeze => Sampler::Squeeze(s),
                    Un::Log => Sampler::Log(s),
                    Un::Sign => Sampler::Sign(s),
                }
            }
            Binary(op, l, r) => {
                let ls = self.compile(l);
                let rs = self.compile(r);
                let (lc, rc) = (konst(l), konst(r));
                match op {
                    Bin::Add => match (lc, rc) {
                        (Some(c), _) => Sampler::ConstAdd(b(rs), c),
                        (_, Some(c)) => Sampler::ConstAdd(b(ls), c),
                        _ => Sampler::Add(b(ls), b(rs)),
                    },
                    Bin::Sub => match (lc, rc) {
                        (Some(c), _) => Sampler::ConstSub(c, b(rs)),
                        (_, Some(c)) => Sampler::ConstAdd(b(ls), -c),
                        _ => Sampler::Sub(b(ls), b(rs)),
                    },
                    Bin::Mul => match (lc, rc) {
                        (Some(c), _) => Sampler::ConstMul(b(rs), c),
                        (_, Some(c)) => Sampler::ConstMul(b(ls), c),
                        _ => Sampler::Mul(b(ls), b(rs)),
                    },
                    Bin::Div => match (lc, rc) {
                        (Some(c), _) => Sampler::ConstDiv(c, b(rs)),
                        (_, Some(c)) => Sampler::ConstMul(b(ls), 1.0 / c),
                        _ => Sampler::Div(b(ls), b(rs)),
                    },
                    Bin::Min => {
                        let (lr, rr) = (l.range(), r.range());
                        if lr.max < rr.min {
                            ls
                        } else if rr.max < lr.min {
                            rs
                        } else {
                            match (lc, rc) {
                                (Some(c), _) => Sampler::ConstMin(b(rs), c),
                                (_, Some(c)) => Sampler::ConstMin(b(ls), c),
                                _ => Sampler::Min(b(ls), b(rs), rr.min),
                            }
                        }
                    }
                    Bin::Max => {
                        let (lr, rr) = (l.range(), r.range());
                        if lr.min > rr.max {
                            ls
                        } else if rr.min > lr.max {
                            rs
                        } else {
                            match (lc, rc) {
                                (Some(c), _) => Sampler::ConstMax(b(rs), c),
                                (_, Some(c)) => Sampler::ConstMax(b(ls), c),
                                _ => Sampler::Max(b(ls), b(rs), rr.max),
                            }
                        }
                    }
                }
            }
            Clamp(i, lo, hi) => {
                let r = i.range();
                let s = self.compile(i);
                if *lo <= r.min && *hi >= r.max {
                    s
                } else if *hi >= r.max {
                    Sampler::ConstMax(b(s), *lo)
                } else if *lo <= r.min {
                    Sampler::ConstMin(b(s), *hi)
                } else {
                    Sampler::Clamp(b(s), *lo, *hi)
                }
            }
            Lerp(a, x, y) => {
                let sa = b(self.compile(a));
                let sx = self.compile(x);
                let sy = self.compile(y);
                match (konst(x), konst(y)) {
                    (Some(c), _) => Sampler::LerpConstFirst(sa, c, b(sy)),
                    (_, Some(c)) => Sampler::LerpConstSecond(sa, b(sx), c),
                    _ => Sampler::Lerp(sa, b(sx), b(sy)),
                }
            }
            RangeChoice(i, lo, hi, a, c) => {
                let input = b(self.compile(i));
                match (konst(a), konst(c)) {
                    (Some(x), Some(y)) => Sampler::RangeChoiceConst { input, min: *lo, max: *hi, inside: x, outside: y },
                    _ => {
                        let inside = b(self.compile(a));
                        let outside = b(self.compile(c));
                        Sampler::RangeChoice { input, min: *lo, max: *hi, inside, outside }
                    }
                }
            }
            IntervalSelect(i, th, fs) => {
                let input = b(self.compile(i));
                if th.len() == 1 {
                    let below = b(self.compile(&fs[0]));
                    let above = b(self.compile(fs.last().unwrap()));
                    Sampler::Select1 { input, threshold: th[0], below, above }
                } else {
                    let samplers = fs.iter().map(|f| self.compile(f)).collect();
                    Sampler::Select { input, thresholds: th.clone(), samplers }
                }
            }
            Cache(_) => panic!("cache compiled before deduplication"),
            Prepared(p) => {
                self.warps |= p.warps;
                Sampler::Cache(p.id, p.input.clone())
            }
            Warp(i, by) => {
                self.warps = true;
                let input = b(self.compile(i));
                if let [Some(x), Some(y), Some(z)] = [konst(&by[0]), konst(&by[1]), konst(&by[2])] {
                    return Sampler::Moved(input, [x as i32, y as i32, z as i32]);
                }
                let (x, z) = (b(self.compile(&by[0])), b(self.compile(&by[2])));
                let y = (i.axes() & 2 != 0).then(|| b(self.compile(&by[1])));
                Sampler::Warp { input, x, y, z }
            }
            BlendDensity(i) => Sampler::Blend(b(self.compile(i))),
            BlendAlpha => Sampler::BlendAlpha,
            BlendOffset => Sampler::BlendOffset,
            Beardifier => Sampler::Beardifier,
            Land(what) => Sampler::Land(*what),
            Upscale(i, ax) => {
                let input = b(self.compile(i));
                let mode = [ax[0].0, ax[1].0, ax[2].0];
                let cell = [ax[0].1, ax[1].1, ax[2].1];
                if mode.iter().all(|m| *m == Mode::Nearest) {
                    Sampler::UpscaleNearest { input, cell }
                } else {
                    Sampler::Upscale { input, up: upscale::get(mode, cell), mode, cell }
                }
            }
            Slice(ax, c, i) => {
                if let Slice(iax, ic, inner) = &**i
                    && ((*ax == Axis::X && *iax == Axis::Z) || (*ax == Axis::Z && *iax == Axis::X))
                {
                    let (x, z) = if *ax == Axis::X { (*c, *ic) } else { (*ic, *c) };
                    return Sampler::SliceXz(b(self.compile(inner)), x, z);
                }
                let s = b(self.compile(i));
                match ax {
                    Axis::X => Sampler::SliceX(s, *c),
                    Axis::Y => Sampler::SliceY(s, *c),
                    Axis::Z => Sampler::SliceZ(s, *c),
                }
            }
            FindTopSurface(d, u, lo, cell) => {
                let density = b(self.compile(d));
                let upper = b(self.compile(u));
                Sampler::SliceY(b(Sampler::FindTopSurface { density, upper, lower: *lo, cell: *cell }), 0)
            }
            Spline(s) => match s {
                super::spline::Spline::Const(v) => Sampler::Const(*v),
                _ => {
                    let mut keys: Vec<DfRef> = Vec::new();
                    let mut coords: Vec<Sampler> = Vec::new();
                    let mapped = s.map(&mut |c: &DfRef| {
                        if let Some(i) = keys.iter().position(|k| Arc::ptr_eq(k, c) || **k == **c) {
                            return i;
                        }
                        keys.push(c.clone());
                        coords.push(self.compile(c));
                        keys.len() - 1
                    });
                    Sampler::Spline(Box::new(SampSpline { spline: mapped, coords }))
                }
            },
            Gradient(ax, tiling, from, to, fv, tv) => {
                let from_c = from.resolve(&self.ctx.anchors);
                let mut to_c = to.resolve(&self.ctx.anchors);
                if from_c == to_c {
                    to_c = from_c.wrapping_add(1);
                }
                let range = to_c.wrapping_sub(from_c);
                let factor = (tv - fv) / range as f32;
                let g = match tiling {
                    Tiling::Clamp => super::sampler::Gradient::Clamped { from: from_c, min: from_c.min(to_c), max: from_c.max(to_c) },
                    Tiling::Repeat => super::sampler::Gradient::Repeat { from: from_c, range },
                    Tiling::Mirrored => super::sampler::Gradient::Mirrored { from: from_c, range },
                };
                Sampler::Gradient { axis: *ax, g, from_value: *fv, factor }
            }
            Distance(p, m) => Sampler::Distance { p: *p, metric: *m },
            EndIslands => {
                let mut r = Random::legacy(self.ctx.seed);
                r.consume(17292);
                Sampler::EndIslands(Arc::new(Simplex::new_scaled(&mut r, 0.0)))
            }
            OldBlended { xz_scale, y_scale, xz_factor, y_factor, smear } => {
                let mut r = self.ctx.random_for("minecraft:terrain");
                let xzm = 684.412 * xz_scale;
                let ym = 684.412 * y_scale;
                let limit_smear = ym * smear;
                let main_smear = limit_smear / y_factor;
                let min = Arc::new(noise::blended_fbm(&mut r, -15, limit_smear, 0.99998474f32 as f64));
                let max = Arc::new(noise::blended_fbm(&mut r, -15, limit_smear, 0.99998474f32 as f64));
                let main = Arc::new(noise::blended_fbm(&mut r, -7, main_smear, 12.75));
                let choice = Sampler::Clamp(b(Sampler::ConstAdd(b(Sampler::Noise { n: main, xz: xzm / xz_factor, y: ym / y_factor }), 0.5)), 0.0, 1.0);
                Sampler::Lerp(b(choice), b(Sampler::Noise { n: min, xz: xzm, y: ym }), b(Sampler::Noise { n: max, xz: xzm, y: ym }))
            }
            Round(t, i, m) => {
                let s = b(self.compile(i));
                if konst(m) == Some(1.0) { Sampler::Round(*t, s) } else { Sampler::RoundMultiple(*t, s, b(self.compile(m))) }
            }
            Pow(base, exp) => {
                let bs = self.compile(base);
                let es = self.compile(exp);
                if let Some(c) = konst(base) {
                    return Sampler::PowConstBase(c as f64, b(es));
                }
                if let Some(e) = konst(exp) {
                    let a = e.abs();
                    let special = if a == 0.5 {
                        Sampler::Sqrt(b(bs))
                    } else if a == 1.0 {
                        bs
                    } else if a == 2.0 {
                        Sampler::Square(b(bs))
                    } else if a == 3.0 {
                        Sampler::Cube(b(bs))
                    } else {
                        return Sampler::PowConstExp(b(bs), e as f64);
                    };
                    return if e >= 0.0 { special } else { Sampler::Reciprocal(b(special)) };
                }
                Sampler::Pow(b(bs), b(es))
            }
        }
    }
}

/// `DfRewriteRule.SliceUniformAxes`.
fn slice_uniform(f: &DfRef, parent: u8) -> DfRef {
    if matches!(**f, Df::Const(_)) {
        return f.clone();
    }
    let axes = f.axes();
    if parent == axes {
        return f.rewrite_children(&mut |c| slice_uniform(c, parent));
    }
    let nf = f.rewrite_children(&mut |c| slice_uniform(c, axes));
    let removed = parent & !axes;
    let mut existing = 0u8;
    let mut walk = &nf;
    while let Df::Slice(ax, _, inner) = &**walk {
        existing |= ax.bit();
        walk = inner;
    }
    let filtered = removed & !existing;
    let mut out = nf;
    if filtered & 1 != 0 {
        out = Arc::new(Df::Slice(Axis::X, 0, out));
    }
    if filtered & 4 != 0 {
        out = Arc::new(Df::Slice(Axis::Z, 0, out));
    }
    if filtered & 2 != 0 {
        out = Arc::new(Df::Slice(Axis::Y, 0, out));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::sampler::Ctx;
    use super::super::volume::Volume;
    use super::*;

    /// `gradient` that goes down from its first coordinate to the second, over and over.
    #[test]
    fn a_gradient_goes_down() {
        let anchors = Anchors { min_y: 0, height: 256, sea_level: 63 };
        let at = |from: i32, to: i32, tiling: &str| {
            let json = serde_json::json!({"type": "gradient", "axis": "x", "tiling": tiling, "from_coordinate": from, "to_coordinate": to, "from_value": 0, "to_value": 4});
            let s = Compiler::new(CompileCtx::new(1, false, anchors)).sampler(&Loader::default().parse(&json).unwrap());
            (-3..=9).map(|x| s.sample_value(&mut Ctx::uncached(), x, 0, 0) as i32).collect::<Vec<_>>()
        };
        assert_eq!(at(1, 5, "repeat"), [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3, 0]);
        assert_eq!(at(5, 1, "repeat"), [0, 3, 2, 1, 0, 3, 2, 1, 0, 3, 2, 1, 0]);
        assert_eq!(at(1, 5, "mirrored_repeat"), [4, 3, 2, 1, 0, 1, 2, 3, 4, 3, 2, 1, 0]);
        assert_eq!(at(5, 1, "mirrored_repeat"), [0, 1, 2, 3, 4, 3, 2, 1, 0, 1, 2, 3, 4]);
        assert_eq!(at(5, 1, "clamp_to_edge"), [4, 4, 4, 4, 4, 3, 2, 1, 0, 0, 0, 0, 0]);
        at(i32::MIN, i32::MAX, "repeat");
    }

    /// `domain_warp` gives what its input has at the place it moves to, asked for one block or for
    /// a chunk, whether the places lie close together or far apart.
    #[test]
    fn a_warp_looks_elsewhere() {
        let grad = |axis: &str| serde_json::json!({"type": "gradient", "axis": axis, "from_coordinate": -4096, "to_coordinate": 4096, "from_value": -4096, "to_value": 4096});
        let input = serde_json::json!({"type": "add", "left": {"type": "mul", "left": grad("x"), "right": 100}, "right": grad("z")});
        let deep = serde_json::json!({"type": "add", "left": input, "right": {"type": "mul", "left": grad("y"), "right": 0.25}});
        let anchors = Anchors { min_y: 0, height: 256, sea_level: 63 };
        let mut made = Compiler::new(CompileCtx::new(1, false, anchors));
        let mut check = |json: Value, to: &dyn Fn(i32, i32, i32) -> f32| {
            let f = Loader::default().parse(&json).unwrap();
            let s = made.sampler(&f);
            for vol in [Volume::blocks(16, 8, 16, -32, 4, 48), Volume::stepped(5, 3, 5, -8, 0, 16, 4, 8, 4)] {
                let mut parts = vec![0.0; vol.size()];
                s.sample_in_parts(&mut Ctx::cached(), &mut parts, &vol);
                for x in 0..vol.size_x {
                    for z in 0..vol.size_z {
                        for y in 0..vol.size_y {
                            let (bx, by, bz) = (vol.block_x(x), vol.block_y(y), vol.block_z(z));
                            assert_eq!(parts[vol.index(x, y, z)], to(bx, by, bz), "{json} at {bx} {by} {bz}");
                            assert_eq!(s.sample_value(&mut Ctx::uncached(), bx, by, bz), to(bx, by, bz), "{json} at {bx} {by} {bz}");
                        }
                    }
                }
            }
        };
        let at = |x: i32, y: i32, z: i32| x as f32 * 100.0 + z as f32 + y as f32 * 0.25;
        check(serde_json::json!({"type": "domain_warp", "input": deep, "offset_x": 3.9, "offset_z": -2.9}), &|x, y, z| at(x + 3, y, z - 2));
        check(serde_json::json!({"type": "domain_warp", "input": deep, "offset_y": grad("x")}), &|x, y, z| at(x, y + x, z));
        check(serde_json::json!({"type": "domain_warp", "input": input, "offset_x": {"type": "mul", "left": grad("z"), "right": 0.5}, "offset_y": 7}), &|x, _, z| at(x + z / 2, 0, z));
        // So far apart that every block is asked for by itself.
        check(serde_json::json!({"type": "domain_warp", "input": input, "offset_x": {"type": "mul", "left": grad("z"), "right": 9}, "offset_z": grad("x")}), &|x, _, z| at(x + z * 9, 0, z + x));
        let none = serde_json::json!({"type": "domain_warp", "input": 1, "offset_y": 0});
        assert_eq!(Loader::default().parse(&none).unwrap_err(), "At least one of offset_x, offset_y, or offset_z must be specified");
    }
}
