//! Compiled density functions (`DensitySampler`s) and their per-chunk context: value caches
//! and scratch buffers. Each sampler fills a whole volume at once (the fast path vanilla uses
//! for terrain) or answers a single point; both paths follow vanilla's float operations.

use super::df::OfLand;
use super::edges::{self, Edges, Of};
use super::interval::{jclamp, jmax, jmin, jsignum};
use super::noise::{Blended, NoiseStack, Simplex, lerp};
use super::spline::{SampSpline, sample_spline};
use super::upscale::{self, AxisPlan, Mode, Upscaler};
use super::volume::Volume;
use std::sync::Arc;

/// Something that supplies a density per block, set per chunk (the beardifier).
pub trait FieldSampler: Send + Sync {
    fn sample_volume(&self, out: &mut [f32], vol: &Volume);
    fn sample_value(&self, x: i32, y: i32, z: i32) -> f32;
    /// It is 0 everywhere above this.
    fn max_y(&self) -> i32;
    /// The lowest and the highest block between which it may be anything but 0, if there is any.
    fn reach(&self) -> Option<(i32, i32)>;
    /// Of a `Beardifier`: ground that is made as high as a structure wants it.
    fn even_ground(&self) -> Option<&super::structure::even::Ground> {
        None
    }
}

/// The land round a chunk that a plugin made (`own::Around`).
pub trait KnowsLand {
    fn of_land(&self, what: OfLand, x: i32, y: i32, z: i32) -> f32;
}

#[derive(Default)]
struct CacheCell {
    volume: Option<Volume>,
    buf: Option<Vec<f32>>,
    key: i64,
    value: f32,
    /// `Sampler::of_place_here`, once somebody had to know.
    alone: Option<bool>,
}

thread_local! {
    /// The buffers the last context of this thread is done with, on a thread that keeps them.
    static KEPT: std::cell::RefCell<Option<Vec<Vec<f32>>>> = const { std::cell::RefCell::new(None) };
}

/// The smallest buffer worth keeping (in values).
const WORTH_KEEPING: usize = 2 * 1024;

/// How many blocks along x `sample_in_parts` takes at a time: a cell of the noise.
const PART: i32 = 4;

/// Buffers with more values than this are for whole chunks and are kept apart: were they
/// mixed, the many for one part would each grow to that size in time.
const LARGE: usize = PART as usize * 16 * 384;

/// Whether this thread hands buffers from one context to the next. A chunk of terrain fills
/// some 1 MB of them, so a thread that makes many keeps them, until it has nothing to do.
pub fn keep_buffers(on: bool) {
    KEPT.set(on.then(Vec::new));
}

/// `SamplerContext`: lives for one chunk (or one query) and holds the caches.
pub struct Ctx<'a> {
    cells: Option<Vec<CacheCell>>,
    pool: Vec<Vec<f32>>,
    large: Vec<Vec<f32>>,
    /// While a volume is sampled in parts: the whole of it, and the grids sampled for the
    /// whole of it (whose sampler, where, the values).
    pub(super) whole: Option<Volume>,
    pub(super) grids: Vec<(*const Sampler, Volume, Vec<f32>)>,
    /// What the chunk has in common with its neighbours, if it is one like any other.
    pub edges: Option<Box<Edges>>,
    pub beardifier: Option<&'a dyn FieldSampler>,
    /// The land, if a plugin made it and there are to be caves in it.
    pub land: Option<&'a dyn KnowsLand>,
    /// What this chunk takes up from land of older versions near it.
    pub blender: Option<&'a super::blend::Blender>,
}

impl Drop for Ctx<'_> {
    fn drop(&mut self) {
        KEPT.with_borrow_mut(|k| {
            if let Some(kept) = k {
                self.clear_caches();
                kept.extend(self.large.drain(..).take(8));
                kept.extend(self.pool.drain(..).filter(|b| b.capacity() >= WORTH_KEEPING).take(64));
            }
        });
    }
}

impl<'a> Ctx<'a> {
    /// A context with caches, like the one each `NoiseChunk` uses.
    pub fn cached() -> Self {
        let mut pool = KEPT.with_borrow_mut(|k| k.as_mut().map(std::mem::take)).unwrap_or_default();
        let large = pool.extract_if(.., |b| b.capacity() > LARGE).collect();
        Self { cells: Some(Vec::new()), pool, large, whole: None, grids: Vec::new(), edges: None, beardifier: None, land: None, blender: None }
    }
    /// `SamplerContext.EMPTY_UNCACHED`.
    pub fn uncached() -> Self {
        Self { cells: None, pool: Vec::new(), large: Vec::new(), whole: None, grids: Vec::new(), edges: None, beardifier: None, land: None, blender: None }
    }

    /// A buffer of `n` values, to be written in full: what is in it is anything.
    pub fn acquire(&mut self, n: usize) -> Vec<f32> {
        let mut v = if n > LARGE { self.large.pop() } else { self.pool.pop() }.unwrap_or_default();
        v.resize(n, 0.0);
        v.truncate(n);
        v
    }

    pub fn release(&mut self, v: Vec<f32>) {
        let pool = if v.capacity() > LARGE { &mut self.large } else { &mut self.pool };
        if pool.len() < 64 {
            pool.push(v);
        }
    }

    /// Lets go of all grids of whole volumes but the first `keep`.
    pub(super) fn release_grids(&mut self, keep: usize) {
        while self.grids.len() > keep {
            let (_, _, b) = self.grids.pop().unwrap();
            self.release(b);
        }
    }

    pub fn clear_caches(&mut self) {
        if let Some(cells) = self.cells.take() {
            let mut cells = cells;
            for c in cells.iter_mut() {
                if let Some(b) = c.buf.take() {
                    self.release(b);
                }
                c.value = f32::NAN;
                c.volume = None;
            }
            self.cells = Some(cells);
        }
    }

    /// Whether a kept grid comes within `reach` blocks of a column. `sample_value` answers
    /// with a grid's value where it can, which may be rounded another way than the point's
    /// own; away from them a point has one value, whatever this context did before.
    pub fn grid_near(&self, x: i32, z: i32, reach: i32) -> bool {
        self.cells.iter().flatten().any(|c| {
            c.buf.is_some() && c.volume.as_ref().is_some_and(|v| x >= v.min_x - reach && x <= v.max_x() + reach && z >= v.min_z - reach && z <= v.max_z() + reach)
        })
    }

    fn cell(&mut self, id: usize) -> Option<&mut CacheCell> {
        let cells = self.cells.as_mut()?;
        if id >= cells.len() {
            let n = (id + 1).div_ceil(16) * 16;
            cells.resize_with(n, || CacheCell { value: f32::NAN, ..Default::default() });
        }
        Some(&mut cells[id])
    }

    fn volume_cached(&mut self, id: usize, input: &Sampler, out: &mut [f32], vol: &Volume) {
        let Some(cell) = self.cell(id) else {
            input.sample_volume(self, out, vol);
            return;
        };
        if let (Some(b), Some(kept)) = (&cell.buf, &cell.volume)
            && vol == kept
        {
            return out.copy_from_slice(b);
        }
        // Some of the same places, or more.
        let alone = cell.volume.is_some() && *cell.alone.get_or_insert_with(|| input.of_place_here());
        if let (Some(b), Some(kept), true) = (&cell.buf, &cell.volume, alone)
            && let Some([x, y, z]) = place_in(vol, kept)
        {
            let from = kept.index(x, y, z);
            for (i, column) in out.chunks_exact_mut(vol.size_y as usize).enumerate() {
                let (x, z) = (i / vol.size_z as usize, i % vol.size_z as usize);
                column.copy_from_slice(&b[from + (x * kept.size_z as usize + z) * kept.size_y as usize..][..vol.size_y as usize]);
            }
            return;
        }
        let old = cell.volume.take().zip(cell.buf.take());
        let (all, b) = match old {
            // The same columns, of which some more layers are asked for.
            Some((kept, b)) if vol.size_y > 1 && meet(&kept, vol) && alone => self.add_layers(input, kept, b, vol),
            old => {
                if let Some((_, b)) = old {
                    self.release(b);
                }
                let mut b = self.acquire(vol.size());
                edges::sample(Of::Cache(id), input, self, &mut b, vol);
                (*vol, b)
            }
        };
        let skip = ((vol.min_y - all.min_y) / vol.step_y) as usize;
        for (column, all) in out.chunks_exact_mut(vol.size_y as usize).zip(b.chunks_exact(all.size_y as usize)) {
            column.copy_from_slice(&all[skip..][..vol.size_y as usize]);
        }
        let cell = self.cell(id).unwrap();
        (cell.volume, cell.buf) = (Some(all), Some(b));
    }

    /// The samples of `kept` with those layers of `vol` it has not got.
    fn add_layers(&mut self, input: &Sampler, kept: Volume, b: Vec<f32>, vol: &Volume) -> (Volume, Vec<f32>) {
        let step = vol.step_y;
        let (low, high) = (kept.min_y.min(vol.min_y), kept.max_y().max(vol.max_y()));
        let all = Volume { min_y: low, size_y: (high - low) / step + 1, ..kept };
        let mut to = self.acquire(all.size());
        let mut put = |from: &[f32], layers: &Volume| {
            let skip = ((layers.min_y - low) / step) as usize;
            for (to, from) in to.chunks_exact_mut(all.size_y as usize).zip(from.chunks_exact(layers.size_y as usize)) {
                to[skip..][..from.len()].copy_from_slice(from);
            }
        };
        put(&b, &kept);
        self.release(b);
        for (from, to) in [(low, kept.min_y - step), (kept.max_y() + step, high)] {
            if from <= to {
                let layers = Volume { min_y: from, size_y: (to - from) / step + 1, ..kept };
                let mut b = self.acquire(layers.size());
                input.sample_volume(self, &mut b, &layers);
                put(&b, &layers);
                self.release(b);
            }
        }
        (all, to)
    }

    fn value_cached(&mut self, id: usize, input: &Sampler, x: i32, y: i32, z: i32) -> f32 {
        let Some(cell) = self.cell(id) else {
            return input.sample_value(self, x, y, z);
        };
        let key = super::mth::pack_pos(x, y, z);
        if cell.key == key && !cell.value.is_nan() {
            return cell.value;
        }
        if let (Some(b), Some(v)) = (&cell.buf, &cell.volume)
            && let Some(i) = v.index_of_block(x, y, z)
        {
            return b[i];
        }
        let value = input.sample_value(self, x, y, z);
        let cell = self.cell(id).unwrap();
        cell.key = key;
        cell.value = value;
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    #[inline]
    pub fn choose(self, x: i32, y: i32, z: i32) -> i32 {
        match self {
            Axis::X => x,
            Axis::Y => y,
            Axis::Z => z,
        }
    }
    pub fn bit(self) -> u8 {
        match self {
            Axis::X => 1,
            Axis::Y => 2,
            Axis::Z => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Metric {
    Euclidean,
    EuclideanSquared,
    Manhattan,
    Chebyshev,
}

impl Metric {
    fn compute(self, dx: f32, dy: f32, dz: f32) -> f32 {
        match self {
            Metric::Euclidean => ((dx * dx + dy * dy + dz * dz) as f64).sqrt() as f32,
            Metric::EuclideanSquared => dx * dx + dy * dy + dz * dz,
            Metric::Manhattan => dx.abs() + dy.abs() + dz.abs(),
            Metric::Chebyshev => jmax(jmax(dx.abs(), dy.abs()), dz.abs()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoundTy {
    Floor,
    Round,
    Ceil,
    Truncate,
}

pub fn round_to_int(v: f32, t: RoundTy) -> f32 {
    match t {
        RoundTy::Floor => (v as f64).floor() as f32,
        // Java's Math.round(float): floor(v + 0.5) as int, back to float.
        RoundTy::Round => {
            if v.is_nan() {
                0.0
            } else {
                (v as f64 + 0.5).floor().clamp(i32::MIN as f64, i32::MAX as f64) as i32 as f32
            }
        }
        RoundTy::Ceil => (v as f64).ceil() as f32,
        RoundTy::Truncate => {
            if v > 0.0 {
                (v as f64).floor() as f32
            } else {
                (v as f64).ceil() as f32
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Gradient {
    Clamped { from: i32, min: i32, max: i32 },
    Repeat { from: i32, range: i32 },
    Mirrored { from: i32, range: i32 },
}

/// A compiled density function.
pub enum Sampler {
    Const(f32),
    /// How much of the land is its own (1 but near land of older versions), and what is added to
    /// its height for the rest (`Blender`).
    BlendAlpha,
    BlendOffset,
    Noise { n: Arc<NoiseStack>, xz: f64, y: f64 },
    NoiseXz { sx: Box<Sampler>, sz: Box<Sampler>, n: Arc<NoiseStack>, xz: f64, y: f64 },
    NoiseXyz { sx: Box<Sampler>, sy: Box<Sampler>, sz: Box<Sampler>, n: Arc<NoiseStack>, xz: f64, y: f64 },
    ShiftB(Arc<NoiseStack>),
    Blended(Arc<Blended>),
    /// A `Blended` added to something. Whoever asks for it does not care by how much it is above `enough`
    /// (`Df::enough_of`), and what is above that however the noise turns out does without it.
    AddBlended { to: Box<Sampler>, n: Arc<Blended>, enough: f32 },
    Abs(Box<Sampler>),
    Square(Box<Sampler>),
    Cube(Box<Sampler>),
    Sqrt(Box<Sampler>),
    LeakyRelu(Box<Sampler>, f32),
    Reciprocal(Box<Sampler>),
    Negate(Box<Sampler>),
    Squeeze(Box<Sampler>),
    Log(Box<Sampler>),
    Sign(Box<Sampler>),
    Add(Box<Sampler>, Box<Sampler>),
    ConstAdd(Box<Sampler>, f32),
    Sub(Box<Sampler>, Box<Sampler>),
    ConstSub(f32, Box<Sampler>),
    Mul(Box<Sampler>, Box<Sampler>),
    ConstMul(Box<Sampler>, f32),
    Div(Box<Sampler>, Box<Sampler>),
    ConstDiv(f32, Box<Sampler>),
    Min(Box<Sampler>, Box<Sampler>, f32),
    ConstMin(Box<Sampler>, f32),
    Max(Box<Sampler>, Box<Sampler>, f32),
    ConstMax(Box<Sampler>, f32),
    Clamp(Box<Sampler>, f32, f32),
    Lerp(Box<Sampler>, Box<Sampler>, Box<Sampler>),
    LerpConstFirst(Box<Sampler>, f32, Box<Sampler>),
    LerpConstSecond(Box<Sampler>, Box<Sampler>, f32),
    RangeChoiceConst { input: Box<Sampler>, min: f32, max: f32, inside: f32, outside: f32 },
    RangeChoice { input: Box<Sampler>, min: f32, max: f32, inside: Box<Sampler>, outside: Box<Sampler> },
    Select1 { input: Box<Sampler>, threshold: f32, below: Box<Sampler>, above: Box<Sampler> },
    Select { input: Box<Sampler>, thresholds: Vec<f32>, samplers: Vec<Sampler> },
    /// `CachingDensitySampler`: shared by every use of the same cached function.
    Cache(usize, Arc<Sampler>),
    Blend(Box<Sampler>),
    Beardifier,
    Land(OfLand),
    UpscaleNearest { input: Box<Sampler>, cell: [i32; 3] },
    Upscale { input: Box<Sampler>, up: Arc<Upscaler>, mode: [Mode; 3], cell: [i32; 3] },
    SliceX(Box<Sampler>, i32),
    SliceY(Box<Sampler>, i32),
    SliceZ(Box<Sampler>, i32),
    SliceXz(Box<Sampler>, i32, i32),
    /// The input at a place so many blocks away.
    Moved(Box<Sampler>, [i32; 3]),
    /// The input at a place as many blocks away as these say (no `y`: the input is the same at all
    /// heights, and is asked at 0).
    Warp { input: Box<Sampler>, x: Box<Sampler>, y: Option<Box<Sampler>>, z: Box<Sampler> },
    /// To be asked for a chunk at once, never in parts (`sample_in_parts`): how a `Warp` goes about
    /// it hangs on how many blocks are asked for.
    Undivided(Box<Sampler>),
    FindTopSurface { density: Box<Sampler>, upper: Box<Sampler>, lower: i32, cell: i32 },
    Spline(Box<SampSpline>),
    Gradient { axis: Axis, g: Gradient, from_value: f32, factor: f32 },
    Distance { p: [i32; 3], metric: Metric },
    EndIslands(Arc<Simplex>),
    Round(RoundTy, Box<Sampler>),
    RoundMultiple(RoundTy, Box<Sampler>, Box<Sampler>),
    PowConstBase(f64, Box<Sampler>),
    PowConstExp(Box<Sampler>, f64),
    Pow(Box<Sampler>, Box<Sampler>),
}

#[inline]
pub(super) fn squeeze(v: f32) -> f32 {
    let c = jclamp(v, -1.0, 1.0);
    c / 2.0 - c * c * c / 24.0
}

/// `Math.floorMod`: of the sign of `of`, which is below 0 where a gradient goes down.
#[inline]
fn floor_mod(v: i32, of: i32) -> i32 {
    let m = v.wrapping_rem(of);
    if m != 0 && (m ^ of) < 0 { m + of } else { m }
}

impl Gradient {
    #[inline]
    pub(super) fn compute(&self, c: i32, from_value: f32, factor: f32) -> f32 {
        match *self {
            Gradient::Clamped { from, min, max } => from_value + c.clamp(min, max).wrapping_sub(from) as f32 * factor,
            Gradient::Repeat { from, range } => from_value + floor_mod(c.wrapping_sub(from), range) as f32 * factor,
            Gradient::Mirrored { from, range } => {
                let rel = c.wrapping_sub(from);
                let local = floor_mod(rel, range);
                let tile = rel.wrapping_sub(local).wrapping_div(range);
                if tile & 1 == 0 { from_value + local as f32 * factor } else { from_value + range.wrapping_sub(local) as f32 * factor }
            }
        }
    }
}

fn end_height(n: &Simplex, sx: i32, sz: i32) -> f32 {
    let (cx, cz) = (sx / 2, sz / 2);
    let (ssx, ssz) = (sx % 2, sz % 2);
    let mut doffs = -100f32;
    for xo in -12..=12 {
        for zo in -12..=12 {
            let tx = (cx + xo) as i64;
            let tz = (cz + zo) as i64;
            if tx * tx + tz * tz > 4096 && n.get2(tx as f64, tz as f64) < -0.9 {
                let size = ((tx as f32).abs() * 3439.0 + (tz as f32).abs() * 147.0) % 13.0 + 9.0;
                let xd = (ssx - xo * 2) as f32;
                let zd = (ssz - zo * 2) as f32;
                let mut nd = 100.0 - ((xd * xd + zd * zd) as f64).sqrt() as f32 * size;
                nd = jclamp(nd, -100.0, 80.0);
                doffs = jmax(doffs, nd);
            }
        }
    }
    doffs
}

macro_rules! map_in_place {
    ($self:ident, $ctx:ident, $out:ident, $vol:ident, $input:expr, |$v:ident| $e:expr) => {{
        $input.sample_volume($ctx, $out, $vol);
        for slot in $out.iter_mut() {
            let $v = *slot;
            *slot = $e;
        }
    }};
}

impl Sampler {
    /// Whether the value of a place is always the same, but near land of older versions, whatever
    /// chunk asks for it and for how many places at once.
    pub fn of_place_alone(&self) -> bool {
        self.of_place(false)
    }

    /// The same for one chunk (one `Ctx`): what a plugin says of its land does not change meanwhile.
    fn of_place_here(&self) -> bool {
        self.of_place(true)
    }

    fn of_place(&self, land: bool) -> bool {
        use Sampler::*;
        match self {
            Land(_) => land,
            Beardifier | Warp { .. } | Undivided(_) => false,
            Const(_) | BlendAlpha | BlendOffset | Noise { .. } | ShiftB(_) | Blended(_) | Gradient { .. } | Distance { .. } | EndIslands(_) => true,
            Abs(i) | Square(i) | Cube(i) | Sqrt(i) | LeakyRelu(i, _) | Reciprocal(i) | Negate(i) | Squeeze(i) | Log(i) | Sign(i) => i.of_place(land),
            ConstAdd(i, _) | ConstSub(_, i) | ConstMul(i, _) | ConstDiv(_, i) | ConstMin(i, _) | ConstMax(i, _) | Clamp(i, ..) => i.of_place(land),
            Blend(i) | SliceX(i, _) | SliceY(i, _) | SliceZ(i, _) | SliceXz(i, ..) | Moved(i, _) | Round(_, i) | PowConstBase(_, i) | PowConstExp(i, _) => i.of_place(land),
            RangeChoiceConst { input, .. } | UpscaleNearest { input, .. } | Upscale { input, .. } => input.of_place(land),
            Cache(_, i) => i.of_place(land),
            AddBlended { to, .. } => to.of_place(land),
            NoiseXz { sx: a, sz: b, .. } | FindTopSurface { density: a, upper: b, .. } => a.of_place(land) && b.of_place(land),
            Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) | Min(a, b, _) | Max(a, b, _) | Pow(a, b) | RoundMultiple(_, a, b) => a.of_place(land) && b.of_place(land),
            LerpConstFirst(a, _, b) | LerpConstSecond(a, b, _) => a.of_place(land) && b.of_place(land),
            NoiseXyz { sx: a, sy: b, sz: c, .. } | Lerp(a, b, c) | RangeChoice { input: a, inside: b, outside: c, .. } | Select1 { input: a, below: b, above: c, .. } => {
                a.of_place(land) && b.of_place(land) && c.of_place(land)
            }
            Select { input, samplers, .. } => input.of_place(land) && samplers.iter().all(|s| s.of_place(land)),
            Spline(s) => s.coords.iter().all(|s| s.of_place(land)),
        }
    }

    /// `sample_volume` for a chunk's blocks, a few columns at a time: the many buffers this
    /// takes are only as large as one part. What the parts share, the noise at the corners
    /// of the cells, is sampled once for the whole volume (`upscale_planned`).
    pub fn sample_in_parts(&self, ctx: &mut Ctx, out: &mut [f32], vol: &Volume) {
        if vol.size_x <= PART || vol.size_y == 1 || vol.step_x != 1 || ctx.whole.is_some() || matches!(self, Sampler::Undivided(_)) {
            return self.sample_volume(ctx, out, vol);
        }
        let kept = ctx.grids.len();
        ctx.whole = Some(*vol);
        for (i, out) in out.chunks_mut(PART as usize * vol.stride_x()).enumerate() {
            let x = i as i32 * PART;
            let part = Volume { min_x: vol.min_x + x, size_x: PART.min(vol.size_x - x), ..*vol };
            self.sample_volume(ctx, out, &part);
        }
        ctx.whole = None;
        ctx.release_grids(kept);
    }

    pub fn sample_volume(&self, ctx: &mut Ctx, out: &mut [f32], vol: &Volume) {
        use Sampler::*;
        match self {
            Const(v) => out.fill(*v),
            BlendAlpha | BlendOffset => match ctx.blender {
                None => out.fill(if matches!(self, BlendAlpha) { 1.0 } else { 0.0 }),
                Some(b) => {
                    for x in 0..vol.size_x {
                        for z in 0..vol.size_z {
                            let (alpha, offset) = b.offset(vol.block_x(x), vol.block_z(z));
                            let from = vol.index(x, 0, z);
                            out[from..from + vol.size_y as usize].fill(if matches!(self, BlendAlpha) { alpha } else { offset });
                        }
                    }
                }
            },
            Noise { n, xz, y } => {
                out.fill(0.0);
                n.add_to_volume(out, vol, *xz, *y, 1.0);
            }
            Blended(n) => {
                out.fill(0.0);
                n.add_to_volume(out, vol, None);
            }
            AddBlended { to, n, enough } => {
                to.sample_volume(ctx, out, vol);
                n.add_to_volume(out, vol, Some(*enough));
            }
            NoiseXz { sx, sz, n, xz, y } => {
                sx.sample_volume(ctx, out, vol);
                let mut bz = ctx.acquire(vol.size());
                sz.sample_volume(ctx, &mut bz, vol);
                let mut i = 0;
                for x in 0..vol.size_x {
                    let bx = vol.block_x(x) as f64 * xz;
                    for z in 0..vol.size_z {
                        let bzz = vol.block_z(z) as f64 * xz;
                        for yy in 0..vol.size_y {
                            let nx = bx + out[i] as f64;
                            let ny = vol.block_y(yy) as f64 * y;
                            let nz = bzz + bz[i] as f64;
                            out[i] = n.get(nx, ny, nz);
                            i += 1;
                        }
                    }
                }
                ctx.release(bz);
            }
            NoiseXyz { sx, sy, sz, n, xz, y } => {
                sx.sample_volume(ctx, out, vol);
                let mut by = ctx.acquire(vol.size());
                sy.sample_volume(ctx, &mut by, vol);
                let mut bz = ctx.acquire(vol.size());
                sz.sample_volume(ctx, &mut bz, vol);
                let mut i = 0;
                for x in 0..vol.size_x {
                    let bx = vol.block_x(x) as f64 * xz;
                    for z in 0..vol.size_z {
                        let bzz = vol.block_z(z) as f64 * xz;
                        for yy in 0..vol.size_y {
                            let nx = bx + out[i] as f64;
                            let ny = vol.block_y(yy) as f64 * y + by[i] as f64;
                            let nz = bzz + bz[i] as f64;
                            out[i] = n.get(nx, ny, nz);
                            i += 1;
                        }
                    }
                }
                ctx.release(bz);
                ctx.release(by);
            }
            ShiftB(n) => {
                let tv = Volume::stepped(vol.size_z, vol.size_x, 1, vol.min_z, vol.min_x, 0, vol.step_z, vol.step_x, 1);
                let mut t = ctx.acquire(tv.size());
                t.fill(0.0);
                n.add_to_volume(&mut t, &tv, 0.25, 0.25, 4.0);
                let sy = vol.size_y as usize;
                for x in 0..vol.size_x {
                    for z in 0..vol.size_z {
                        let v = t[tv.index(z, x, 0)];
                        let s = vol.index(x, 0, z);
                        out[s..s + sy].fill(v);
                    }
                }
                ctx.release(t);
            }
            Abs(i) => map_in_place!(self, ctx, out, vol, i, |v| v.abs()),
            Square(i) => map_in_place!(self, ctx, out, vol, i, |v| v * v),
            Cube(i) => map_in_place!(self, ctx, out, vol, i, |v| v * v * v),
            Sqrt(i) => map_in_place!(self, ctx, out, vol, i, |v| (v as f64).sqrt() as f32),
            LeakyRelu(i, f) => map_in_place!(self, ctx, out, vol, i, |v| if v > 0.0 { v } else { v * *f }),
            Reciprocal(i) => map_in_place!(self, ctx, out, vol, i, |v| 1.0 / v),
            Negate(i) => map_in_place!(self, ctx, out, vol, i, |v| -v),
            Squeeze(i) => map_in_place!(self, ctx, out, vol, i, |v| squeeze(v)),
            Log(i) => map_in_place!(self, ctx, out, vol, i, |v| (v as f64).ln() as f32),
            Sign(i) => map_in_place!(self, ctx, out, vol, i, |v| jsignum(v)),
            ConstAdd(i, c) => map_in_place!(self, ctx, out, vol, i, |v| v + *c),
            ConstSub(c, i) => map_in_place!(self, ctx, out, vol, i, |v| *c - v),
            ConstMul(i, c) => map_in_place!(self, ctx, out, vol, i, |v| v * *c),
            ConstDiv(c, i) => map_in_place!(self, ctx, out, vol, i, |v| *c / v),
            ConstMin(i, c) => map_in_place!(self, ctx, out, vol, i, |v| if *c < v { *c } else { v }),
            ConstMax(i, c) => map_in_place!(self, ctx, out, vol, i, |v| if *c > v { *c } else { v }),
            Clamp(i, lo, hi) => map_in_place!(self, ctx, out, vol, i, |v| jclamp(v, *lo, *hi)),
            Round(t, i) => map_in_place!(self, ctx, out, vol, i, |v| round_to_int(v, *t)),
            PowConstBase(b, i) => map_in_place!(self, ctx, out, vol, i, |v| b.powf(v as f64) as f32),
            PowConstExp(i, e) => map_in_place!(self, ctx, out, vol, i, |v| (v as f64).powf(*e) as f32),
            RangeChoiceConst { input, min, max, inside, outside } => {
                map_in_place!(self, ctx, out, vol, input, |v| if v >= *min && v < *max { *inside } else { *outside })
            }
            Add(l, r) | Sub(l, r) | Mul(l, r) | Div(l, r) | Min(l, r, _) | Max(l, r, _) | RoundMultiple(_, l, r) | Pow(l, r) => {
                l.sample_volume(ctx, out, vol);
                let mut rb = ctx.acquire(vol.size());
                r.sample_volume(ctx, &mut rb, vol);
                match self {
                    Add(..) => out.iter_mut().zip(&rb).for_each(|(o, r)| *o += *r),
                    Sub(..) => out.iter_mut().zip(&rb).for_each(|(o, r)| *o += -*r),
                    Mul(..) => out.iter_mut().zip(&rb).for_each(|(o, r)| *o *= *r),
                    Div(..) => out.iter_mut().zip(&rb).for_each(|(o, r)| *o /= *r),
                    // (Writing in both cases lets four go at once; an `if` round the writing is a jump for each.)
                    Min(..) => out.iter_mut().zip(&rb).for_each(|(o, r)| *o = if *r < *o { *r } else { *o }),
                    Max(..) => out.iter_mut().zip(&rb).for_each(|(o, r)| *o = if *r > *o { *r } else { *o }),
                    RoundMultiple(t, ..) => out.iter_mut().zip(&rb).for_each(|(o, m)| {
                        *o = if *m == 0.0 { *o } else { round_to_int(*o / *m, *t) * *m };
                    }),
                    _ => out.iter_mut().zip(&rb).for_each(|(o, e)| *o = (*o as f64).powf(*e as f64) as f32),
                }
                ctx.release(rb);
            }
            Lerp(a, f, s) => {
                a.sample_volume(ctx, out, vol);
                let mut fb = ctx.acquire(vol.size());
                f.sample_volume(ctx, &mut fb, vol);
                let mut sb = ctx.acquire(vol.size());
                s.sample_volume(ctx, &mut sb, vol);
                for i in 0..out.len() {
                    let al = out[i];
                    out[i] = if al == 0.0 {
                        fb[i]
                    } else if al == 1.0 {
                        sb[i]
                    } else {
                        lerp(al, fb[i], sb[i])
                    };
                }
                ctx.release(sb);
                ctx.release(fb);
            }
            LerpConstFirst(a, f, s) => {
                a.sample_volume(ctx, out, vol);
                let mut sb = ctx.acquire(vol.size());
                s.sample_volume(ctx, &mut sb, vol);
                for i in 0..out.len() {
                    let al = out[i];
                    out[i] = if al == 0.0 {
                        *f
                    } else if al == 1.0 {
                        sb[i]
                    } else {
                        lerp(al, *f, sb[i])
                    };
                }
                ctx.release(sb);
            }
            LerpConstSecond(a, f, s) => {
                a.sample_volume(ctx, out, vol);
                let mut fb = ctx.acquire(vol.size());
                f.sample_volume(ctx, &mut fb, vol);
                for i in 0..out.len() {
                    let al = out[i];
                    out[i] = if al == 0.0 {
                        fb[i]
                    } else if al == 1.0 {
                        *s
                    } else {
                        lerp(al, fb[i], *s)
                    };
                }
                ctx.release(fb);
            }
            RangeChoice { input, min, max, inside, outside } => choose(ctx, input, |v| (v >= *min) & (v < *max), inside, outside, out, vol),
            Select1 { input, threshold, below, above } => choose(ctx, input, |v| v < *threshold, below, above, out, vol),
            Select { input, thresholds, samplers } => {
                let pick = |v: f32| thresholds.iter().position(|t| v < *t).unwrap_or(samplers.len() - 1);
                let mut ib = ctx.acquire(vol.size());
                input.sample_volume(ctx, &mut ib, vol);
                let first = pick(ib[0]);
                samplers[first].sample_volume(ctx, out, vol);
                let mut i = 1;
                while i < ib.len() && pick(ib[i]) == first {
                    i += 1;
                }
                if i < ib.len() {
                    let mut bufs: Vec<Option<Vec<f32>>> = (0..samplers.len()).map(|_| None).collect();
                    while i < ib.len() {
                        let k = pick(ib[i]);
                        if k != first {
                            if bufs[k].is_none() {
                                let mut b = ctx.acquire(vol.size());
                                samplers[k].sample_volume(ctx, &mut b, vol);
                                bufs[k] = Some(b);
                            }
                            out[i] = bufs[k].as_ref().unwrap()[i];
                        }
                        i += 1;
                    }
                    for b in bufs.into_iter().flatten() {
                        ctx.release(b);
                    }
                }
                ctx.release(ib);
            }
            Cache(id, input) => ctx.volume_cached(*id, input, out, vol),
            Blend(i) => {
                i.sample_volume(ctx, out, vol);
                if let Some(b) = ctx.blender {
                    let mut i = 0;
                    for x in 0..vol.size_x {
                        for z in 0..vol.size_z {
                            for y in 0..vol.size_y {
                                out[i] = b.density(vol.block_x(x), vol.block_y(y), vol.block_z(z), out[i]);
                                i += 1;
                            }
                        }
                    }
                }
            }
            Beardifier => match ctx.beardifier {
                Some(_) if let Some(at) = beard_of_whole(ctx, self, vol) => {
                    let (_, whole, values) = &ctx.grids[at];
                    let from = whole.index(vol.min_x - whole.min_x, vol.min_y - whole.min_y, vol.min_z - whole.min_z);
                    for (i, column) in out.chunks_exact_mut(vol.size_y as usize).enumerate() {
                        let (x, z) = (i / vol.size_z as usize, i % vol.size_z as usize);
                        column.copy_from_slice(&values[from + (x * whole.size_z as usize + z) * whole.size_y as usize..][..vol.size_y as usize]);
                    }
                }
                Some(b) => b.sample_volume(out, vol),
                None => out.fill(0.0),
            },
            Land(what) => match ctx.land {
                Some(l) => {
                    for x in 0..vol.size_x {
                        for z in 0..vol.size_z {
                            for y in 0..vol.size_y {
                                out[vol.index(x, y, z)] = l.of_land(*what, vol.block_x(x), vol.block_y(y), vol.block_z(z));
                            }
                        }
                    }
                }
                None => out.fill(0.0),
            },
            UpscaleNearest { input, cell } => {
                if vol.fits_on_grid(cell[0], cell[1], cell[2]) {
                    input.sample_volume(ctx, out, vol);
                } else {
                    upscale_nearest(ctx, input, *cell, out, vol);
                }
            }
            Upscale { input, up, mode, cell } => {
                let px = upscale::plan(mode[0], cell[0], vol.min_x, vol.size_x, vol.step_x);
                let py = upscale::plan(mode[1], cell[1], vol.min_y, vol.size_y, vol.step_y);
                let pz = upscale::plan(mode[2], cell[2], vol.min_z, vol.size_z, vol.step_z);
                if let (Some(px), Some(py), Some(pz)) = (px, py, pz) {
                    upscale_planned(ctx, input, *mode, *cell, up, out, vol, &px, &py, &pz);
                } else {
                    let bv = Volume::blocks(
                        (vol.size_x - 1) * vol.step_x + 1,
                        (vol.size_y - 1) * vol.step_y + 1,
                        (vol.size_z - 1) * vol.step_z + 1,
                        vol.min_x,
                        vol.min_y,
                        vol.min_z,
                    );
                    let mut bb = ctx.acquire(bv.size());
                    let px = upscale::plan(mode[0], cell[0], bv.min_x, bv.size_x, 1).unwrap();
                    let py = upscale::plan(mode[1], cell[1], bv.min_y, bv.size_y, 1).unwrap();
                    let pz = upscale::plan(mode[2], cell[2], bv.min_z, bv.size_z, 1).unwrap();
                    upscale_planned(ctx, input, *mode, *cell, up, &mut bb, &bv, &px, &py, &pz);
                    for x in 0..vol.size_x {
                        for z in 0..vol.size_z {
                            for y in 0..vol.size_y {
                                out[vol.index(x, y, z)] = bb[bv.index(x * vol.step_x, y * vol.step_y, z * vol.step_z)];
                            }
                        }
                    }
                    ctx.release(bb);
                }
            }
            SliceX(input, sx) => {
                if vol.size_x == 1 && vol.min_x == *sx {
                    input.sample_volume(ctx, out, vol);
                } else {
                    let iv = Volume::stepped(1, vol.size_y, vol.size_z, *sx, vol.min_y, vol.min_z, vol.step_x, vol.step_y, vol.step_z);
                    let n = iv.size();
                    input.sample_volume(ctx, &mut out[..n], &iv);
                    let mut i = n;
                    while i < vol.size() {
                        out.copy_within(0..n, i);
                        i += n;
                    }
                }
            }
            SliceXz(input, sx, sz) => {
                if vol.size_x == 1 && vol.size_z == 1 && vol.min_x == *sx && vol.min_z == *sz {
                    input.sample_volume(ctx, out, vol);
                } else {
                    let iv = Volume::stepped(1, vol.size_y, 1, *sx, vol.min_y, *sz, vol.step_x, vol.step_y, vol.step_z);
                    let n = vol.size_y as usize;
                    input.sample_volume(ctx, &mut out[..n], &iv);
                    let mut i = n;
                    while i < vol.size() {
                        out.copy_within(0..n, i);
                        i += n;
                    }
                }
            }
            SliceY(input, sy) => {
                if vol.size_y == 1 && vol.min_y == *sy {
                    input.sample_volume(ctx, out, vol);
                } else {
                    let iv = Volume::stepped(vol.size_x, 1, vol.size_z, vol.min_x, *sy, vol.min_z, vol.step_x, vol.step_y, vol.step_z);
                    let mut ib = ctx.acquire(iv.size());
                    input.sample_volume(ctx, &mut ib, &iv);
                    let n = vol.size_y as usize;
                    for (i, v) in ib.iter().enumerate() {
                        out[i * n..(i + 1) * n].fill(*v);
                    }
                    ctx.release(ib);
                }
            }
            SliceZ(input, sz) => {
                if vol.size_z == 1 && vol.min_z == *sz {
                    input.sample_volume(ctx, out, vol);
                } else {
                    let iv = Volume::stepped(vol.size_x, vol.size_y, 1, vol.min_x, vol.min_y, *sz, vol.step_x, vol.step_y, vol.step_z);
                    let mut ib = ctx.acquire(iv.size());
                    input.sample_volume(ctx, &mut ib, &iv);
                    let n = vol.size_y as usize;
                    let mut oi = 0;
                    for x in 0..vol.size_x as usize {
                        let ii = x * n;
                        for _ in 0..vol.size_z {
                            out[oi..oi + n].copy_from_slice(&ib[ii..ii + n]);
                            oi += n;
                        }
                    }
                    ctx.release(ib);
                }
            }
            Moved(input, [x, y, z]) => {
                let iv = Volume { min_x: vol.min_x.wrapping_add(*x), min_y: vol.min_y.wrapping_add(*y), min_z: vol.min_z.wrapping_add(*z), ..*vol };
                input.sample_volume(ctx, out, &iv);
            }
            Warp { input, x, y, z } => warp(ctx, input, [Some(x), y.as_ref(), Some(z)], out, vol),
            Undivided(i) => i.sample_volume(ctx, out, vol),
            FindTopSurface { density, upper, lower, cell } => {
                assert_eq!(vol.size_y, 1, "find_top_surface needs a flat volume");
                upper.sample_volume(ctx, out, vol);
                let mut i = 0;
                for x in 0..vol.size_x {
                    let bx = vol.block_x(x);
                    for z in 0..vol.size_z {
                        let bz = vol.block_z(z);
                        let ub = out[i];
                        out[i] = find_surface(ctx, density, bx, bz, ub, *lower, *cell) as f32;
                        i += 1;
                    }
                }
            }
            Spline(s) => super::spline::sample_volume(s, ctx, out, vol),
            Gradient { axis, g, from_value, factor } => match axis {
                Axis::X => {
                    let st = vol.stride_x();
                    for x in 0..vol.size_x {
                        let v = g.compute(vol.block_x(x), *from_value, *factor);
                        let s = vol.index(x, 0, 0);
                        out[s..s + st].fill(v);
                    }
                }
                Axis::Y => {
                    for y in 0..vol.size_y {
                        let v = g.compute(vol.block_y(y), *from_value, *factor);
                        for x in 0..vol.size_x {
                            for z in 0..vol.size_z {
                                out[vol.index(x, y, z)] = v;
                            }
                        }
                    }
                }
                Axis::Z => {
                    let st = vol.stride_z();
                    for z in 0..vol.size_z {
                        let v = g.compute(vol.block_z(z), *from_value, *factor);
                        for x in 0..vol.size_x {
                            let s = vol.index(x, 0, z);
                            out[s..s + st].fill(v);
                        }
                    }
                }
            },
            Distance { .. } => {
                let mut i = 0;
                for x in 0..vol.size_x {
                    let bx = vol.block_x(x);
                    for z in 0..vol.size_z {
                        let bz = vol.block_z(z);
                        for y in 0..vol.size_y {
                            out[i] = self.sample_value(ctx, bx, vol.block_y(y), bz);
                            i += 1;
                        }
                    }
                }
            }
            EndIslands(n) => {
                let sy = vol.size_y as usize;
                for x in 0..vol.size_x {
                    let bx = vol.block_x(x);
                    for z in 0..vol.size_z {
                        let bz = vol.block_z(z);
                        let v = (end_height(n, bx / 8, bz / 8) - 8.0) / 128.0;
                        let s = vol.index(x, 0, z);
                        out[s..s + sy].fill(v);
                    }
                }
            }
        }
    }

    pub fn sample_value(&self, ctx: &mut Ctx, x: i32, y: i32, z: i32) -> f32 {
        use Sampler::*;
        match self {
            Const(v) => *v,
            BlendAlpha => ctx.blender.map_or(1.0, |b| b.offset(x, z).0),
            BlendOffset => ctx.blender.map_or(0.0, |b| b.offset(x, z).1),
            Noise { n, xz, y: ys } => n.get(x as f64 * xz, y as f64 * ys, z as f64 * xz),
            Blended(n) => n.get(x, y, z),
            AddBlended { to, n, .. } => to.sample_value(ctx, x, y, z) + n.get(x, y, z),
            NoiseXz { sx, sz, n, xz, y: ys } => {
                let nx = x as f64 * xz + sx.sample_value(ctx, x, y, z) as f64;
                let ny = y as f64 * ys;
                let nz = z as f64 * xz + sz.sample_value(ctx, x, y, z) as f64;
                n.get(nx, ny, nz)
            }
            NoiseXyz { sx, sy, sz, n, xz, y: ys } => {
                let nx = x as f64 * xz + sx.sample_value(ctx, x, y, z) as f64;
                let ny = y as f64 * ys + sy.sample_value(ctx, x, y, z) as f64;
                let nz = z as f64 * xz + sz.sample_value(ctx, x, y, z) as f64;
                n.get(nx, ny, nz)
            }
            ShiftB(n) => n.get(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0,
            Abs(i) => i.sample_value(ctx, x, y, z).abs(),
            Square(i) => {
                let v = i.sample_value(ctx, x, y, z);
                v * v
            }
            Cube(i) => {
                let v = i.sample_value(ctx, x, y, z);
                v * v * v
            }
            Sqrt(i) => (i.sample_value(ctx, x, y, z) as f64).sqrt() as f32,
            LeakyRelu(i, f) => {
                let v = i.sample_value(ctx, x, y, z);
                if v > 0.0 { v } else { v * *f }
            }
            Reciprocal(i) => 1.0 / i.sample_value(ctx, x, y, z),
            Negate(i) => -i.sample_value(ctx, x, y, z),
            Squeeze(i) => squeeze(i.sample_value(ctx, x, y, z)),
            Log(i) => (i.sample_value(ctx, x, y, z) as f64).ln() as f32,
            Sign(i) => jsignum(i.sample_value(ctx, x, y, z)),
            Add(l, r) => l.sample_value(ctx, x, y, z) + r.sample_value(ctx, x, y, z),
            ConstAdd(i, c) => i.sample_value(ctx, x, y, z) + *c,
            Sub(l, r) => l.sample_value(ctx, x, y, z) - r.sample_value(ctx, x, y, z),
            ConstSub(c, i) => *c - i.sample_value(ctx, x, y, z),
            Mul(l, r) => {
                let a = l.sample_value(ctx, x, y, z);
                if a == 0.0 { 0.0 } else { a * r.sample_value(ctx, x, y, z) }
            }
            ConstMul(i, c) => i.sample_value(ctx, x, y, z) * *c,
            Div(l, r) => {
                let a = l.sample_value(ctx, x, y, z);
                if a == 0.0 { 0.0 } else { a / r.sample_value(ctx, x, y, z) }
            }
            ConstDiv(c, i) => *c / i.sample_value(ctx, x, y, z),
            Min(l, r, rmin) => {
                let a = l.sample_value(ctx, x, y, z);
                if a <= *rmin { a } else { jmin(a, r.sample_value(ctx, x, y, z)) }
            }
            ConstMin(i, c) => jmin(i.sample_value(ctx, x, y, z), *c),
            Max(l, r, rmax) => {
                let a = l.sample_value(ctx, x, y, z);
                if a >= *rmax { a } else { jmax(a, r.sample_value(ctx, x, y, z)) }
            }
            ConstMax(i, c) => jmax(i.sample_value(ctx, x, y, z), *c),
            Clamp(i, lo, hi) => jclamp(i.sample_value(ctx, x, y, z), *lo, *hi),
            Lerp(a, f, s) => {
                let al = a.sample_value(ctx, x, y, z);
                if al == 0.0 {
                    f.sample_value(ctx, x, y, z)
                } else if al == 1.0 {
                    s.sample_value(ctx, x, y, z)
                } else {
                    let fv = f.sample_value(ctx, x, y, z);
                    lerp(al, fv, s.sample_value(ctx, x, y, z))
                }
            }
            LerpConstFirst(a, f, s) => {
                let al = a.sample_value(ctx, x, y, z);
                if al == 0.0 {
                    *f
                } else if al == 1.0 {
                    s.sample_value(ctx, x, y, z)
                } else {
                    lerp(al, *f, s.sample_value(ctx, x, y, z))
                }
            }
            LerpConstSecond(a, f, s) => {
                let al = a.sample_value(ctx, x, y, z);
                if al == 0.0 {
                    f.sample_value(ctx, x, y, z)
                } else if al == 1.0 {
                    *s
                } else {
                    lerp(al, f.sample_value(ctx, x, y, z), *s)
                }
            }
            RangeChoiceConst { input, min, max, inside, outside } => {
                let v = input.sample_value(ctx, x, y, z);
                if v >= *min && v < *max { *inside } else { *outside }
            }
            RangeChoice { input, min, max, inside, outside } => {
                let v = input.sample_value(ctx, x, y, z);
                if v >= *min && v < *max { inside.sample_value(ctx, x, y, z) } else { outside.sample_value(ctx, x, y, z) }
            }
            Select1 { input, threshold, below, above } => {
                if input.sample_value(ctx, x, y, z) < *threshold { below.sample_value(ctx, x, y, z) } else { above.sample_value(ctx, x, y, z) }
            }
            Select { input, thresholds, samplers } => {
                let v = input.sample_value(ctx, x, y, z);
                let k = thresholds.iter().position(|t| v < *t).unwrap_or(samplers.len() - 1);
                samplers[k].sample_value(ctx, x, y, z)
            }
            Cache(id, input) => ctx.value_cached(*id, input, x, y, z),
            Blend(i) => {
                let own = i.sample_value(ctx, x, y, z);
                ctx.blender.map_or(own, |b| b.density(x, y, z, own))
            }
            Beardifier => ctx.beardifier.map(|b| b.sample_value(x, y, z)).unwrap_or(0.0),
            Land(what) => ctx.land.map_or(0.0, |l| l.of_land(*what, x, y, z)),
            UpscaleNearest { input, cell } => {
                input.sample_value(ctx, x.div_euclid(cell[0]) * cell[0], y.div_euclid(cell[1]) * cell[1], z.div_euclid(cell[2]) * cell[2])
            }
            Upscale { input, up, mode, cell } => {
                let xc = x.rem_euclid(cell[0]);
                let yc = y.rem_euclid(cell[1]);
                let zc = z.rem_euclid(cell[2]);
                if xc == 0 && yc == 0 && zc == 0 && mode.iter().all(|m| m.exact_on_vertex()) {
                    return input.sample_value(ctx, x, y, z);
                }
                let v = Volume::stepped(
                    mode[0].count(),
                    mode[1].count(),
                    mode[2].count(),
                    x - xc - mode[0].before() * cell[0],
                    y - yc - mode[1].before() * cell[1],
                    z - zc - mode[2].before() * cell[2],
                    cell[0],
                    cell[1],
                    cell[2],
                );
                let mut b = ctx.acquire(v.size());
                input.sample_volume(ctx, &mut b, &v);
                let r = up.value(xc, yc, zc, &b);
                ctx.release(b);
                r
            }
            SliceX(i, sx) => i.sample_value(ctx, *sx, y, z),
            SliceY(i, sy) => i.sample_value(ctx, x, *sy, z),
            SliceZ(i, sz) => i.sample_value(ctx, x, y, *sz),
            SliceXz(i, sx, sz) => i.sample_value(ctx, *sx, y, *sz),
            Moved(i, by) => i.sample_value(ctx, x.wrapping_add(by[0]), y.wrapping_add(by[1]), z.wrapping_add(by[2])),
            Warp { input, x: bx, y: by, z: bz } => {
                let to_x = x.wrapping_add(bx.sample_value(ctx, x, y, z) as i32);
                let to_y = by.as_ref().map_or(0, |by| y.wrapping_add(by.sample_value(ctx, x, y, z) as i32));
                let to_z = z.wrapping_add(bz.sample_value(ctx, x, y, z) as i32);
                input.sample_value(ctx, to_x, to_y, to_z)
            }
            Undivided(i) => i.sample_value(ctx, x, y, z),
            FindTopSurface { density, upper, lower, cell } => {
                let ub = upper.sample_value(ctx, x, y, z);
                find_surface(ctx, density, x, z, ub, *lower, *cell) as f32
            }
            Spline(s) => sample_spline(s, ctx, x, y, z),
            Gradient { axis, g, from_value, factor } => g.compute(axis.choose(x, y, z), *from_value, *factor),
            Distance { p, metric } => metric.compute((p[0] - x) as f32, (p[1] - y) as f32, (p[2] - z) as f32),
            EndIslands(n) => (end_height(n, x / 8, z / 8) - 8.0) / 128.0,
            Round(t, i) => round_to_int(i.sample_value(ctx, x, y, z), *t),
            RoundMultiple(t, i, m) => {
                let v = i.sample_value(ctx, x, y, z);
                let m = m.sample_value(ctx, x, y, z);
                if m == 0.0 { v } else { round_to_int(v / m, *t) * m }
            }
            PowConstBase(b, i) => b.powf(i.sample_value(ctx, x, y, z) as f64) as f32,
            PowConstExp(i, e) => (i.sample_value(ctx, x, y, z) as f64).powf(*e) as f32,
            Pow(b, e) => {
                let bv = b.sample_value(ctx, x, y, z);
                (bv as f64).powf(e.sample_value(ctx, x, y, z) as f64) as f32
            }
        }
    }
}

/// Samples `yes` where that is what `pick` says of `input`, and `no` elsewhere.
///
/// Vanilla samples both for the whole volume if both are asked for. Of the corners of noise cells
/// each is only sampled at the heights where it is asked for: the dearest are the noises of caves,
/// which the air and the ground right below it do without.
fn choose(ctx: &mut Ctx, input: &Sampler, pick: impl Fn(f32) -> bool, yes: &Sampler, no: &Sampler, out: &mut [f32], vol: &Volume) {
    let rows = vol.size_y as usize;
    let mut ib = ctx.acquire(vol.size());
    input.sample_volume(ctx, &mut ib, vol);
    // At each height, how many columns pick `yes`.
    let mut picked = ctx.acquire(rows);
    picked.fill(0.0);
    for column in ib.chunks_exact(rows) {
        for (n, &v) in picked.iter_mut().zip(column) {
            *n += pick(v) as u8 as f32;
        }
    }
    let columns = (vol.size_x * vol.size_z) as f32;
    // From where to where `no` is asked for, and `yes`.
    let range = |asked: &dyn Fn(f32) -> bool| picked.iter().position(|&n| asked(n)).zip(picked.iter().rposition(|&n| asked(n)).map(|y| y + 1));
    let ranges = (range(&|n| n < columns), range(&|n| n > 0.0));
    ctx.release(picked);
    let mut ranges = match ranges {
        (Some(no), Some(yes)) => [no, yes],
        (all_no, _) => {
            ctx.release(ib);
            return if all_no.is_some() { no } else { yes }.sample_volume(ctx, out, vol);
        }
    };
    if ranges != [(0, rows); 2] && !(vol.step_y > 1 && yes.of_place_here() && no.of_place_here()) {
        ranges = [(0, rows); 2];
    }
    let first = pick(ib[0]);
    for which in [first, !first] {
        let (s, (from, to)) = (if which { yes } else { no }, ranges[which as usize]);
        if which == first && (from, to) == (0, rows) {
            s.sample_volume(ctx, out, vol);
            continue;
        }
        let part = Volume { min_y: vol.block_y(from as i32), size_y: (to - from) as i32, ..*vol };
        let mut b = ctx.acquire(part.size());
        s.sample_volume(ctx, &mut b, &part);
        let n = to - from;
        for column in 0..b.len() / n {
            let at = column * rows + from;
            let (out, input, b) = (&mut out[at..at + n], &ib[at..at + n], &b[column * n..][..n]);
            if which {
                for i in 0..n {
                    out[i] = if pick(input[i]) { b[i] } else { out[i] };
                }
            } else {
                for i in 0..n {
                    out[i] = if pick(input[i]) { out[i] } else { b[i] };
                }
            }
        }
        ctx.release(b);
    }
    ctx.release(ib);
}

/// `DomainWarpFunction`: `input` where the blocks of `vol` are moved to. If those places lie close
/// together, all of the box round them is asked for at once, else each by itself.
fn warp(ctx: &mut Ctx, input: &Sampler, by: [Option<&Box<Sampler>>; 3], out: &mut [f32], vol: &Volume) {
    let mut places = vec![[0i32; 3]; vol.size()];
    let (mut min, mut max) = ([0i32; 3], [0i32; 3]);
    for (axis, by) in by.iter().enumerate() {
        let Some(by) = by else { continue };
        by.sample_volume(ctx, out, vol);
        (min[axis], max[axis]) = (i32::MAX, i32::MIN);
        let mut i = 0;
        for x in 0..vol.size_x {
            for z in 0..vol.size_z {
                for y in 0..vol.size_y {
                    let here = [vol.block_x(x), vol.block_y(y), vol.block_z(z)][axis];
                    let to = here.wrapping_add(out[i] as i32);
                    places[i][axis] = to;
                    min[axis] = min[axis].min(to);
                    max[axis] = max[axis].max(to);
                    i += 1;
                }
            }
        }
    }
    let size = [0, 1, 2].map(|a| max[a] as i64 - min[a] as i64 + 1);
    let all = size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(size[2]));
    if all.is_none_or(|n| n > i32::MAX as i64 || n > vol.size() as i64 * 16) {
        for (o, p) in out.iter_mut().zip(&places) {
            *o = input.sample_value(ctx, p[0], p[1], p[2]);
        }
        return;
    }
    let iv = Volume::blocks(size[0] as i32, size[1] as i32, size[2] as i32, min[0], min[1], min[2]);
    let mut ib = ctx.acquire(iv.size());
    input.sample_volume(ctx, &mut ib, &iv);
    for (o, p) in out.iter_mut().zip(&places) {
        *o = ib[iv.index(p[0] - min[0], p[1] - min[1], p[2] - min[2])];
    }
    ctx.release(ib);
}

fn find_surface(ctx: &mut Ctx, density: &Sampler, x: i32, z: i32, upper: f32, lower: i32, cell: i32) -> i32 {
    let top = (upper / cell as f32).floor() as i32 * cell;
    if top <= lower {
        return lower;
    }
    let mut y = top;
    while y >= lower {
        if density.sample_value(ctx, x, y, z) > 0.0 {
            return y;
        }
        y -= cell;
    }
    lower
}

fn upscale_nearest(ctx: &mut Ctx, input: &Sampler, cell: [i32; 3], out: &mut [f32], vol: &Volume) {
    let (minx, miny, minz) = (vol.min_x.div_euclid(cell[0]), vol.min_y.div_euclid(cell[1]), vol.min_z.div_euclid(cell[2]));
    let (maxx, maxy, maxz) = (vol.max_x().div_euclid(cell[0]), vol.max_y().div_euclid(cell[1]), vol.max_z().div_euclid(cell[2]));
    let cv = Volume::stepped(
        maxx - minx + 1,
        maxy - miny + 1,
        maxz - minz + 1,
        minx * cell[0],
        miny * cell[1],
        minz * cell[2],
        cell[0],
        cell[1],
        cell[2],
    );
    let mut cb = ctx.acquire(cv.size());
    input.sample_volume(ctx, &mut cb, &cv);
    let fx = vol.min_x.rem_euclid(cell[0]);
    let fy = vol.min_y.rem_euclid(cell[1]);
    let fz = vol.min_z.rem_euclid(cell[2]);
    let mut i = 0;
    let (mut cx, mut xin) = (0, fx);
    for _ in 0..vol.size_x {
        let (mut cz, mut zin) = (0, fz);
        for _ in 0..vol.size_z {
            let mut yin = fy;
            let mut ci = cv.index(cx, 0, cz);
            let mut v = cb[ci];
            for _ in 0..vol.size_y {
                if yin >= cell[1] {
                    let step = yin / cell[1];
                    ci += step as usize;
                    yin -= step * cell[1];
                    v = cb[ci];
                }
                out[i] = v;
                i += 1;
                yin += vol.step_y;
            }
            zin += vol.step_z;
            if zin >= cell[2] {
                let step = zin / cell[2];
                cz += step;
                zin -= step * cell[2];
            }
        }
        xin += vol.step_x;
        if xin >= cell[0] {
            let step = xin / cell[0];
            cx += step;
            xin -= step * cell[0];
        }
    }
    ctx.release(cb);
}

#[allow(clippy::too_many_arguments)]
fn upscale_planned(
    ctx: &mut Ctx,
    input: &Sampler,
    mode: [Mode; 3],
    cell: [i32; 3],
    up: &Upscaler,
    out: &mut [f32],
    vol: &Volume,
    px: &AxisPlan,
    py: &AxisPlan,
    pz: &AxisPlan,
) {
    if px.exact && py.exact && pz.exact {
        input.sample_volume(ctx, out, vol);
        return;
    }
    let cv = Volume::stepped(
        px.sample_count,
        py.sample_count,
        pz.sample_count,
        px.sample_min,
        py.sample_min,
        pz.sample_min,
        px.sample_step,
        py.sample_step,
        pz.sample_step,
    );
    let mut upscale = |cells: &[f32]| {
        if up.matches([px, py, pz]) {
            up.upscale(px, py, pz, out, vol, cells, &cv);
        } else {
            // Mixed exact/interpolated axes use an upscaler made for those plans (vanilla's cache).
            upscale::get([px.mode, py.mode, pz.mode], [px.cell_size, py.cell_size, pz.cell_size]).upscale(px, py, pz, out, vol, cells, &cv);
        }
    };
    // One part of a larger volume: its corners are some of the whole volume's.
    if let Some(at) = corners_of_whole(ctx, input, mode, cell)
        && let Some([x, y, z]) = place_in(&cv, &ctx.grids[at].1)
    {
        let grid = ctx.grids[at].1;
        if cv.size_y == grid.size_y && cv.size_z == grid.size_z {
            let from = grid.index(x, 0, 0);
            return upscale(&ctx.grids[at].2[from..from + cv.size()]);
        }
        let mut cb = ctx.acquire(cv.size());
        let rows = cv.size_y as usize;
        for (i, to) in cb.chunks_exact_mut(rows).enumerate() {
            let i = i as i32;
            let from = grid.index(x + i / cv.size_z, y, z + i % cv.size_z);
            to.copy_from_slice(&ctx.grids[at].2[from..from + rows]);
        }
        upscale(&cb);
        return ctx.release(cb);
    }
    let mut cb = ctx.acquire(cv.size());
    input.sample_volume(ctx, &mut cb, &cv);
    upscale(&cb);
    ctx.release(cb);
}

/// The samples of an `Upscale`'s input for all of the volume that is sampled in parts: their
/// place in `Ctx::grids`. None if there is no such volume, or its blocks are the samples.
pub(super) fn corners_of_whole(ctx: &mut Ctx, input: &Sampler, mode: [Mode; 3], cell: [i32; 3]) -> Option<usize> {
    let whole = ctx.whole?;
    let x = upscale::plan(mode[0], cell[0], whole.min_x, whole.size_x, whole.step_x).filter(|x| !x.exact)?;
    let y = upscale::plan(mode[1], cell[1], whole.min_y, whole.size_y, whole.step_y)?;
    let z = upscale::plan(mode[2], cell[2], whole.min_z, whole.size_z, whole.step_z)?;
    let grid = Volume::stepped(x.sample_count, y.sample_count, z.sample_count, x.sample_min, y.sample_min, z.sample_min, x.sample_step, y.sample_step, z.sample_step);
    if let Some(at) = ctx.grids.iter().position(|g| std::ptr::eq(g.0, input) && g.1 == grid) {
        return Some(at);
    }
    let mut b = ctx.acquire(grid.size());
    ctx.whole = None;
    edges::sample(Of::At(std::ptr::from_ref(input).addr()), input, ctx, &mut b, &grid);
    ctx.whole = Some(whole);
    ctx.grids.push((input, grid, b));
    Some(ctx.grids.len() - 1)
}

/// The values of a `Beardifier` for all blocks of the volume that is sampled in parts, if they were
/// worked out (`bound::in_cells`) and `part` is one of those: their place in `Ctx::grids`.
fn beard_of_whole(ctx: &Ctx, beardifier: &Sampler, part: &Volume) -> Option<usize> {
    let whole = ctx.whole?;
    let at = ctx.grids.iter().position(|g| std::ptr::eq(g.0, beardifier) && g.1 == whole)?;
    place_in(part, &whole).map(|_| at)
}

/// Whether these are layers of the same columns, with none missing between them.
fn meet(a: &Volume, b: &Volume) -> bool {
    Volume { min_y: a.min_y, size_y: a.size_y, ..*b } == *a && (a.min_y - b.min_y) % a.step_y == 0 && a.min_y <= b.max_y() + a.step_y && b.min_y <= a.max_y() + a.step_y
}

/// Where in `grid` the points of `part` start, if all of them are points of `grid`.
fn place_in(part: &Volume, grid: &Volume) -> Option<[i32; 3]> {
    let along = |min: i32, step: i32, n: i32, of_min: i32, of_step: i32, of_n: i32| {
        let from = (min - of_min) / of_step;
        ((step == of_step || n == 1) && min >= of_min && (min - of_min) % of_step == 0 && from + n <= of_n).then_some(from)
    };
    Some([
        along(part.min_x, part.step_x, part.size_x, grid.min_x, grid.step_x, grid.size_x)?,
        along(part.min_y, part.step_y, part.size_y, grid.min_y, grid.step_y, grid.size_y)?,
        along(part.min_z, part.step_z, part.size_z, grid.min_z, grid.step_z, grid.size_z)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::super::noise::Perlin;
    use super::super::rand::Random;
    use super::*;

    /// What is picked at each point is what vanilla gets, which samples both for the whole grid, whether one is
    /// asked for everywhere, at some heights, or all over the place.
    #[test]
    fn picks_what_was_asked_for() {
        let mut r = Random::xoroshiro(23);
        let mut noise = |xz: f64, y: f64| Sampler::Noise { n: Arc::new(NoiseStack::new(vec![(Perlin::new(&mut r), 1.0, 1.0)])), xz, y };
        let mut seen = [0; 3];
        for i in 0..600 {
            let (yes, no) = (noise(0.01, 0.02), noise(0.1, 0.1));
            let input = noise([0.0, 0.003, 0.3][i % 3], [0.004, 0.02, 0.3][i / 3 % 3]);
            let vol = Volume::stepped(4, [1, 5, 22, 48][i / 9 % 4], 4, i as i32 * 16, -64, 48, 4, [8, 1][i % 2], 4);
            let mut ctx = Ctx::uncached();
            let mut of = |s: &Sampler| {
                let mut b = vec![0f32; vol.size()];
                s.sample_volume(&mut ctx, &mut b, &vol);
                b
            };
            let (picked, first, second) = (of(&input), of(&yes), of(&no));
            let mut check = |s: Sampler, pick: &dyn Fn(f32) -> bool| {
                let many = picked.iter().filter(|&&v| pick(v)).count();
                seen[(many > 0) as usize + (many == picked.len()) as usize] += 1;
                for (j, v) in of(&s).iter().enumerate() {
                    let want = if pick(picked[j]) { first[j] } else { second[j] };
                    assert_eq!(v.to_bits(), want.to_bits(), "{vol:?} at {j}, {many} picked");
                }
            };
            let [input, input2, yes, yes2, no, no2] = [&input, &input, &yes, &yes, &no, &no].map(|s| Box::new(copy(s)));
            check(Sampler::Select1 { input, threshold: 0.1, below: yes, above: no }, &|v| v < 0.1);
            check(Sampler::RangeChoice { input: input2, min: -0.2, max: 0.3, inside: yes2, outside: no2 }, &|v| (-0.2..0.3).contains(&v));
        }
        assert!(seen.iter().all(|&n| n > 50), "{seen:?}");
    }

    fn copy(of: &Sampler) -> Sampler {
        match of {
            Sampler::Noise { n, xz, y } => Sampler::Noise { n: n.clone(), xz: *xz, y: *y },
            _ => unreachable!(),
        }
    }
}
