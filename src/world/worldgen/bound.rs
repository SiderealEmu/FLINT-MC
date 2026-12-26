//! Where a chunk's sky begins, before any of its noise is sampled.
//!
//! Most of a chunk's height is open sky, and working out its density there costs as much as
//! underground. So the density formula is first run on intervals instead of numbers, for
//! everything from some height to the top at once: what depends on x and z alone (offset,
//! factor, jaggedness: the shape of the land) is exact, each 3D noise is anything it could be.
//! If the density can't be positive however the noises turn out, nothing solid is there. The
//! lowest such height is found by halving, and nothing is sampled above it.

use super::interval::Interval;
use super::sampler::{self, Axis, Ctx, Sampler, squeeze};
use super::upscale::{self, Mode};
use super::volume::Volume;
use std::cell::Cell;

/// Heights are looked at in steps of this (the overworld's noise cells).
const STEP: i32 = 8;
/// How far below zero the highest possible density has to be. Far more than the rounding of
/// the few operations between a noise and the result.
const MARGIN: f32 = 1e-3;

/// The blocks a bound is for: all with a height from `y0` to `y1`, in each column of `grid`
/// by itself (`columns`), or in the whole of its area together. With `cells`, one bound for
/// each box of that size in `grid`, in the order of a volume's values; what does not look at
/// single boxes then answers for all of `grid`, which is right for each of them.
struct Over<'a> {
    grid: Volume,
    columns: bool,
    y0: i32,
    y1: i32,
    cells: Option<[i32; 3]>,
    /// Set if something in there may come to no number at all, which no bound tells.
    unsure: &'a Cell<bool>,
}

/// The lowest and the highest something can be.
type Pair = (f32, f32);
const ANYTHING: Pair = (f32::NEG_INFINITY, f32::INFINITY);

/// One `Pair` for each column or box: all lowest ones side by side, and all highest ones, so that the
/// loops below do several at once. (So what they do is without branches, and none of the numbers is NaN:
/// `bound` sees to that after each step.)
struct Bounds {
    low: Vec<f32>,
    high: Vec<f32>,
}

impl Bounds {
    /// What is in it is anything.
    fn new(ctx: &mut Ctx, n: usize) -> Self {
        Self { low: ctx.acquire(n), high: ctx.acquire(n) }
    }

    fn of(s: &Sampler, ctx: &mut Ctx, over: &Over, n: usize) -> Self {
        let mut b = Self::new(ctx, n);
        bound(s, ctx, over, &mut b);
        b
    }

    fn release(self, ctx: &mut Ctx) {
        ctx.release(self.low);
        ctx.release(self.high);
    }

    fn len(&self) -> usize {
        self.low.len()
    }

    fn fill(&mut self, (low, high): Pair) {
        self.low.fill(low);
        self.high.fill(high);
    }

    fn set(&mut self, i: usize, (low, high): Pair) {
        (self.low[i], self.high[i]) = (low, high);
    }

    fn iter(&self) -> impl Iterator<Item = Pair> + '_ {
        self.low.iter().copied().zip(self.high.iter().copied())
    }

    /// Those of its first `n` once more for each `n` that follow.
    fn repeat(&mut self, n: usize) {
        for of in [&mut self.low, &mut self.high] {
            let (first, rest) = of.split_at_mut(n);
            rest.chunks_exact_mut(n).for_each(|o| o.copy_from_slice(first));
        }
    }

    #[inline(always)]
    fn each(&mut self, f: impl Fn(Pair) -> Pair) {
        for (low, high) in self.low.iter_mut().zip(&mut self.high) {
            (*low, *high) = f((*low, *high));
        }
    }

    #[inline(always)]
    fn with(&mut self, other: &Self, f: impl Fn(Pair, Pair) -> Pair) {
        for ((low, high), other) in self.low.iter_mut().zip(&mut self.high).zip(other.low.iter().zip(&other.high)) {
            (*low, *high) = f((*low, *high), (*other.0, *other.1));
        }
    }
}

#[inline(always)]
fn least(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline(always)]
fn most(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Nothing times anything is nothing, also if that may be infinite.
#[inline(always)]
fn product(a: f32, b: f32) -> f32 {
    let p = a * b;
    if p.is_nan() { 0.0 } else { p }
}

#[inline(always)]
fn add(a: Pair, b: Pair) -> Pair {
    (a.0 + b.0, a.1 + b.1)
}

#[inline(always)]
fn sub(a: Pair, b: Pair) -> Pair {
    (a.0 - b.1, a.1 - b.0)
}

#[inline(always)]
fn mul(a: Pair, b: Pair) -> Pair {
    let of = [product(a.0, b.0), product(a.0, b.1), product(a.1, b.0), product(a.1, b.1)];
    (least(least(of[0], of[1]), least(of[2], of[3])), most(most(of[0], of[1]), most(of[2], of[3])))
}

#[inline(always)]
fn either(a: Pair, b: Pair) -> Pair {
    (least(a.0, b.0), most(a.1, b.1))
}

/// Of something that only grows with its input, or only falls.
#[inline(always)]
fn steady(v: Pair, f: impl Fn(f32) -> f32) -> Pair {
    let (a, b) = (f(v.0), f(v.1));
    (least(a, b), most(a, b))
}

#[inline(always)]
fn abs(v: Pair) -> Pair {
    (most(most(v.0, -v.1), 0.0), most(-v.0, v.1))
}

/// How many layers of `vol`, from its bottom, may hold a density above zero.
pub fn layers_below_sky(density: &Sampler, ctx: &mut Ctx, vol: &Volume) -> i32 {
    // (Near land of older versions the ground can be anywhere.)
    if vol.step_y != 1 || ctx.blender.is_some() {
        return vol.size_y;
    }
    let (mut lo, mut hi) = (0, vol.size_y.div_euclid(STEP) + 1); // in steps; nothing is known of `hi`
    let steps = hi;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let from = mid * STEP;
        let empty = from >= vol.size_y || {
            let b = Bounds::of(density, ctx, &Over { grid: *vol, columns: false, y0: vol.block_y(from), y1: vol.max_y(), cells: None, unsure: &Cell::new(false) }, 1);
            let highest = b.high[0];
            b.release(ctx);
            highest < -MARGIN
        };
        if empty { hi = mid } else { lo = mid + 1 }
    }
    if lo >= steps { vol.size_y } else { (lo * STEP).min(vol.size_y) }
}

/// What `s` can be in each box of `cell` blocks of `vol`, which is made of whole ones, in the
/// order of a volume's values. The corners of its noise cells are sampled for that; the context
/// keeps them (`Ctx::whole`).
pub fn in_cells(s: &Sampler, ctx: &mut Ctx, vol: &Volume, cell: [i32; 3]) -> Vec<Interval> {
    let n = vol.size() / (cell[0] * cell[1] * cell[2]) as usize;
    let unsure = Cell::new(false);
    let mut out = Bounds::of(s, ctx, &Over { grid: *vol, columns: false, y0: vol.min_y, y1: vol.max_y(), cells: Some(cell), unsure: &unsure }, n);
    if unsure.get() {
        out.fill(ANYTHING);
    }
    let all = out.iter().map(|(low, high)| Interval::of(low, high)).collect();
    out.release(ctx);
    all
}

/// Whether `s` always comes to a number (unless one grows beyond all bounds, which takes more than packs do).
fn a_number(s: &Sampler) -> bool {
    use Sampler::*;
    match s {
        Const(v) => v.is_finite(),
        BlendAlpha | BlendOffset | Noise { .. } | ShiftB(_) | Blended(_) | Beardifier | Land(_) | Gradient { .. } | Distance { .. } | EndIslands(_) => true,
        Sqrt(_) | Reciprocal(_) | Log(_) | Div(..) | ConstDiv(..) | PowConstBase(..) | PowConstExp(..) | Pow(..) | RoundMultiple(..) => false,
        Abs(i) | Square(i) | Cube(i) | LeakyRelu(i, _) | Negate(i) | Squeeze(i) | Sign(i) | ConstAdd(i, _) | ConstSub(_, i) | ConstMul(i, _) | ConstMin(i, _) | ConstMax(i, _) | Clamp(i, ..) => a_number(i),
        RangeChoiceConst { input: i, .. } | Blend(i) | UpscaleNearest { input: i, .. } | Upscale { input: i, .. } | Round(_, i) => a_number(i),
        SliceX(i, _) | SliceY(i, _) | SliceZ(i, _) | SliceXz(i, ..) | Moved(i, _) | Undivided(i) => a_number(i),
        Cache(_, i) => a_number(i),
        AddBlended { to, .. } => a_number(to),
        Add(a, b) | Sub(a, b) | Mul(a, b) | Min(a, b, _) | Max(a, b, _) | LerpConstFirst(a, _, b) | LerpConstSecond(a, b, _) => a_number(a) && a_number(b),
        NoiseXz { sx: a, sz: b, .. } | FindTopSurface { density: a, upper: b, .. } => a_number(a) && a_number(b),
        NoiseXyz { sx: a, sy: b, sz: c, .. } | Lerp(a, b, c) | RangeChoice { input: a, inside: b, outside: c, .. } | Select1 { input: a, below: b, above: c, .. } => a_number(a) && a_number(b) && a_number(c),
        Select { input, samplers, .. } => a_number(input) && samplers.iter().all(a_number),
        Warp { input, x, y, z } => [input, x, z].into_iter().chain(y).all(|s| a_number(s)),
        Spline(s) => s.coords.iter().all(a_number),
    }
}

/// Every block of a box is a mix of the samples at its corners, so it is between the lowest and
/// the highest of them. `cells` are the samples of `grid`, one box apart. False if some are no numbers.
fn between_corners(cells: &[f32], grid: &Volume, of: [i32; 3], out: &mut Bounds) -> bool {
    // (A sum of numbers is a number: one that is not would be lost among the lowest and highest.)
    if !cells.iter().sum::<f32>().is_finite() {
        return false;
    }
    let rows = grid.size_y as usize;
    let column = |x: i32, z: i32| &cells[grid.index(x.min(grid.size_x - 1), 0, z.min(grid.size_z - 1))..][..rows];
    // (The last sample once more, for boxes that end with it.)
    let (mut low, mut high) = (vec![0f32; rows + 1], vec![0f32; rows + 1]);
    let mut boxes = out.low.chunks_exact_mut(of[1] as usize).zip(out.high.chunks_exact_mut(of[1] as usize));
    for x in 0..of[0] {
        for z in 0..of[2] {
            low[..rows].copy_from_slice(column(x, z));
            high[..rows].copy_from_slice(column(x, z));
            for next in [column(x + 1, z), column(x, z + 1), column(x + 1, z + 1)] {
                for ((l, h), v) in low.iter_mut().zip(&mut high).zip(next) {
                    (*l, *h) = (least(*v, *l), most(*v, *h));
                }
            }
            (low[rows], high[rows]) = (low[rows - 1], high[rows - 1]);
            let (lows, highs) = boxes.next().unwrap();
            for ((o_low, o_high), (l, h)) in lows.iter_mut().zip(highs).zip(low.windows(2).zip(high.windows(2))) {
                let (l, h) = (least(l[0], l[1]), most(h[0], h[1]));
                // The mix is rounded a few times.
                let e = 1e-5 * most(l.abs(), h.abs());
                (*o_low, *o_high) = (l - e, h + e);
            }
        }
    }
    true
}

/// What `s` can be for each column of `over`. What is not worked out here may be anything.
fn bound(s: &Sampler, ctx: &mut Ctx, over: &Over, out: &mut Bounds) {
    use Sampler::*;
    macro_rules! each {
        ($input:expr, |$v:ident| $e:expr) => {{
            bound($input, ctx, over, out);
            out.each(|$v| $e);
        }};
    }
    macro_rules! both {
        ($l:expr, $r:expr, |$a:ident, $b:ident| $e:expr) => {{
            bound($l, ctx, over, out);
            let right = Bounds::of($r, ctx, over, out.len());
            out.with(&right, |$a, $b| $e);
            right.release(ctx);
        }};
    }
    let c = |v: f32| (v, v);
    let ends = |i: Interval| (i.min, i.max);
    match s {
        Const(v) => out.fill(c(*v)),
        BlendAlpha if ctx.blender.is_none() => out.fill(c(1.0)),
        BlendOffset if ctx.blender.is_none() => out.fill(c(0.0)),
        Noise { n, .. } => out.fill(ends(n.bound())),
        Blended(n) => out.fill(ends(n.bound())),
        AddBlended { to, n, .. } => {
            let n = ends(n.bound());
            each!(to, |v| add(v, n))
        }
        NoiseXz { n, .. } | NoiseXyz { n, .. } if !over.columns => out.fill(ends(n.bound())),
        // The same at every height, so this is the exact value (and the chunk's caches keep it).
        SliceY(..) if over.columns => {
            let mut v = ctx.acquire(out.len());
            s.sample_volume(ctx, &mut v, &over.grid);
            // (One that is no number is found below.)
            out.low.copy_from_slice(&v);
            out.high.copy_from_slice(&v);
            ctx.release(v);
        }
        // Of the boxes of one column, for those of all.
        SliceXz(i, x, z) if let Some([_, height, _]) = over.cells => {
            let g = &over.grid;
            let grid = Volume::stepped(1, g.size_y, 1, *x, g.min_y, *z, 1, g.step_y, 1);
            let rows = (g.size_y / height) as usize;
            let v = Bounds::of(i, ctx, &Over { grid, cells: Some([1, height, 1]), ..*over }, rows);
            out.low[..rows].copy_from_slice(&v.low);
            out.high[..rows].copy_from_slice(&v.high);
            out.repeat(rows);
            v.release(ctx);
        }
        // Of one column, for all of them.
        SliceXz(i, x, z) => {
            let grid = Volume::stepped(1, 1, 1, *x, 0, *z, over.grid.step_x, over.grid.step_y, over.grid.step_z);
            let v = Bounds::of(i, ctx, &Over { grid, columns: true, ..*over }, 1);
            out.fill((v.low[0], v.high[0]));
            v.release(ctx);
        }
        Gradient { axis: Axis::Y, g: g @ sampler::Gradient::Clamped { .. }, from_value, factor } if let Some([_, height, _]) = over.cells => {
            let rows = (over.grid.size_y / height) as usize;
            for y in 0..rows {
                let low = over.grid.min_y + y as i32 * height;
                out.set(y, steady((low as f32, (low + height - 1) as f32), |y| g.compute(y as i32, *from_value, *factor)));
            }
            out.repeat(rows);
        }
        Gradient { axis: Axis::Y, g: g @ sampler::Gradient::Clamped { .. }, from_value, factor } => {
            out.fill(either(c(g.compute(over.y0, *from_value, *factor)), c(g.compute(over.y1, *from_value, *factor))));
        }
        Abs(i) => each!(i, |v| abs(v)),
        Square(i) => each!(i, |v| {
            let (low, high) = abs(v);
            (low * low, high * high)
        }),
        Cube(i) => each!(i, |v| steady(v, |v| v * v * v)),
        LeakyRelu(i, f) if *f >= 0.0 => each!(i, |v| steady(v, |v| if v > 0.0 { v } else { v * *f })),
        Negate(i) => each!(i, |v| (-v.1, -v.0)),
        Squeeze(i) => each!(i, |v| steady(v, squeeze)),
        ConstAdd(i, k) => each!(i, |v| (v.0 + *k, v.1 + *k)),
        ConstSub(k, i) => each!(i, |v| (*k - v.1, *k - v.0)),
        ConstMul(i, k) => each!(i, |v| steady(v, |v| product(v, *k))),
        ConstMin(i, k) => each!(i, |v| (least(v.0, *k), least(v.1, *k))),
        ConstMax(i, k) => each!(i, |v| (most(v.0, *k), most(v.1, *k))),
        Clamp(i, lo, hi) => each!(i, |v| steady(v, |v| most(least(v, *hi), *lo))),
        Add(l, r) => both!(l, r, |a, b| add(a, b)),
        Sub(l, r) => both!(l, r, |a, b| sub(a, b)),
        Mul(l, r) => both!(l, r, |a, b| mul(a, b)),
        Min(l, r, _) => both!(l, r, |a, b| (least(a.0, b.0), least(a.1, b.1))),
        Max(l, r, _) => both!(l, r, |a, b| (most(a.0, b.0), most(a.1, b.1))),
        Lerp(a, f, t) => {
            let (from, to) = (Bounds::of(f, ctx, over, out.len()), Bounds::of(t, ctx, over, out.len()));
            bound(a, ctx, over, out);
            for (((low, high), from), to) in out.low.iter_mut().zip(&mut out.high).zip(from.low.iter().zip(&from.high)).zip(to.low.iter().zip(&to.high)) {
                (*low, *high) = lerp((*low, *high), (*from.0, *from.1), (*to.0, *to.1));
            }
            from.release(ctx);
            to.release(ctx);
        }
        LerpConstFirst(a, k, t) => both!(a, t, |a, t| lerp(a, c(*k), t)),
        LerpConstSecond(a, f, k) => both!(a, f, |a, f| lerp(a, f, c(*k))),
        Select1 { below, above, .. } => both!(below, above, |a, b| either(a, b)),
        Select { samplers, .. } => {
            bound(&samplers[0], ctx, over, out);
            for s in &samplers[1..] {
                let other = Bounds::of(s, ctx, over, out.len());
                out.with(&other, either);
                other.release(ctx);
            }
        }
        RangeChoiceConst { input, min, max, inside, outside } => each!(input, |v| choice(in_range(v, *min, *max), c(*inside), c(*outside))),
        RangeChoice { input, min, max, inside, outside } => {
            let v = Bounds::of(input, ctx, over, out.len());
            if v.iter().all(|v| in_range(v, *min, *max).0) {
                v.release(ctx);
                return bound(inside, ctx, over, out);
            }
            bound(outside, ctx, over, out);
            if v.iter().all(|v| in_range(v, *min, *max).1) {
                return v.release(ctx);
            }
            let other = Bounds::of(inside, ctx, over, out.len());
            for (((low, high), inside), v) in out.low.iter_mut().zip(&mut out.high).zip(other.low.iter().zip(&other.high)).zip(v.low.iter().zip(&v.high)) {
                (*low, *high) = choice(in_range((*v.0, *v.1), *min, *max), (*inside.0, *inside.1), (*low, *high));
            }
            other.release(ctx);
            v.release(ctx);
        }
        Cache(_, i) => bound(i, ctx, over, out),
        Undivided(i) => bound(i, ctx, over, out),
        Blend(i) => bound(i, ctx, over, out),
        Beardifier if ctx.beardifier.is_none_or(|b| over.y0 > b.max_y()) => out.fill(c(0.0)),
        Beardifier if let (Some(b), Some(cell)) = (ctx.beardifier, over.cells) => {
            // (All of its blocks: that takes less than one cell's density does, and the cells
            // that are worked out need them.)
            let g = over.grid;
            let mut v = ctx.acquire(g.size());
            b.sample_volume(&mut v, &g);
            out.fill((f32::INFINITY, f32::NEG_INFINITY));
            let (rows, across) = ((g.size_y / cell[1]) as usize, (g.size_z / cell[2]) as usize);
            for (i, column) in v.chunks_exact(g.size_y as usize).enumerate() {
                let (x, z) = (i / g.size_z as usize / cell[0] as usize, i % g.size_z as usize / cell[2] as usize);
                let of = (x * across + z) * rows;
                for ((low, high), blocks) in out.low[of..][..rows].iter_mut().zip(&mut out.high[of..][..rows]).zip(column.chunks_exact(cell[1] as usize)) {
                    for &v in blocks {
                        (*low, *high) = either((*low, *high), c(v));
                    }
                }
            }
            ctx.grids.push((s, g, v));
        }
        // The corners of the boxes are samples of it.
        Upscale { input, mode, cell, .. } if over.cells == Some(*cell) && mode.iter().all(|m| matches!(m, Mode::Linear | Mode::Nearest)) => {
            let g = &over.grid;
            let of = [g.size_x / cell[0], g.size_y / cell[1], g.size_z / cell[2]];
            match sampler::corners_of_whole(ctx, input, *mode, *cell) {
                Some(at) if ctx.grids[at].1.size_x > of[0] && ctx.grids[at].1.size_y > of[1] && ctx.grids[at].1.size_z > of[2] => {
                    let (_, grid, samples) = &ctx.grids[at];
                    if !between_corners(samples, grid, of, out) {
                        over.unsure.set(true);
                        out.fill(ANYTHING);
                    }
                }
                _ => {
                    over.unsure.set(over.unsure.get() || !a_number(input));
                    out.fill(ANYTHING);
                }
            }
        }
        // Every block is a mix of the grid points around it.
        Upscale { input, mode, cell, .. } if !over.columns && mode.iter().all(|m| matches!(m, Mode::Linear | Mode::Nearest)) => {
            let g = &over.grid;
            let (Some(px), Some(pz)) = (upscale::plan(mode[0], cell[0], g.min_x, g.size_x, g.step_x), upscale::plan(mode[2], cell[2], g.min_z, g.size_z, g.step_z)) else {
                over.unsure.set(over.unsure.get() || !a_number(input));
                return out.fill(ANYTHING);
            };
            let grid = Volume::stepped(px.sample_count, 1, pz.sample_count, px.sample_min, 0, pz.sample_min, px.sample_step, cell[1], pz.sample_step);
            let columns = Over { grid, columns: true, y0: over.y0.div_euclid(cell[1]) * cell[1], y1: (over.y1.div_euclid(cell[1]) + 1) * cell[1], cells: None, unsure: over.unsure };
            let v = Bounds::of(input, ctx, &columns, grid.size());
            let (low, high) = v.iter().fold((f32::INFINITY, f32::NEG_INFINITY), either);
            v.release(ctx);
            // The mix is rounded a few times.
            let e = 1e-5 * most(low.abs(), high.abs());
            out.fill((low - e, high + e));
        }
        _ => {
            over.unsure.set(over.unsure.get() || !a_number(s));
            out.fill(ANYTHING);
        }
    }
    // What came to no number.
    let mut odd = false;
    for (low, high) in out.low.iter().zip(&out.high) {
        odd |= low.is_nan() | high.is_nan();
    }
    if odd {
        over.unsure.set(true);
        out.each(|v| if v.0.is_nan() || v.1.is_nan() { ANYTHING } else { v });
    }
}

/// Whether all numbers of `v` are from `min` to below `max`, and whether none is.
#[inline(always)]
fn in_range(v: Pair, min: f32, max: f32) -> (bool, bool) {
    ((v.0 >= min + MARGIN) & (v.1 < max - MARGIN), (v.1 < min - MARGIN) | (v.0 >= max + MARGIN))
}

#[inline(always)]
fn choice((all, none): (bool, bool), inside: Pair, outside: Pair) -> Pair {
    let any = either(inside, outside);
    let of = |any: f32, inside: f32, outside: f32| {
        let v = if none { outside } else { any };
        if all { inside } else { v }
    };
    (of(any.0, inside.0, outside.0), of(any.1, inside.1, outside.1))
}

#[inline(always)]
fn lerp(alpha: Pair, from: Pair, to: Pair) -> Pair {
    let mix = |from: f32, to: f32| steady(alpha, |a| from + product(a, to - from));
    let (low, high) = either(either(mix(from.0, to.0), mix(from.1, to.0)), either(mix(from.0, to.1), mix(from.1, to.1)));
    let known = alpha.0.abs() + alpha.1.abs() + from.0.abs() + from.1.abs() + to.0.abs() + to.1.abs() < f32::INFINITY;
    (if known { low } else { ANYTHING.0 }, if known { high } else { ANYTHING.1 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::{self, Source};
    use crate::world::worldgen::router;
    use crate::world::worldgen::terrain::Generator;

    /// Whatever numbers go in, what comes out lies within what is said of it.
    #[test]
    fn pairs_hold_all_there_is() {
        let mut r = crate::world::worldgen::rand::Random::xoroshiro(1);
        for _ in 0..100_000 {
            let ends = [f32::NEG_INFINITY, -2.0, -1.0, -0.5, 0.0, 0.25, 1.0, 3.0, f32::INFINITY];
            // A pair and a number in it.
            let mut any = || {
                let (i, j) = (r.next_int_bound(9) as usize, r.next_int_bound(9) as usize);
                let (low, high) = (ends[i.min(j)], ends[i.max(j)]);
                let within = low.max(-1e6) + (high.min(1e6) - low.max(-1e6)) * r.next_float();
                ((low, high), if low == high && low.is_infinite() { low } else { within.clamp(low, high) })
            };
            let ((a, x), (b, y), (c, z)) = (any(), any(), any());
            let holds = |v: Pair, of: f32| {
                let e = if of.is_finite() { of.abs() * 1e-5 + 1e-5 } else { 0.0 };
                of.is_nan() || v.0.is_nan() || v.1.is_nan() || v.0 <= of + e && of - e <= v.1
            };
            assert!(holds(add(a, b), x + y), "{x} + {y}");
            assert!(holds(sub(a, b), x - y), "{x} - {y}");
            assert!(holds(mul(a, b), x * y), "{x} * {y}");
            assert!(holds(abs(a), x.abs()), "|{x}|");
            assert!(holds(either(a, b), x) && holds(either(a, b), y), "{x} or {y}");
            assert!(holds(lerp(a, b, c), y + x * (z - y)), "{x} from {y} to {z}");
            let (all, none) = in_range(a, -0.5, 1.0);
            assert!(!all || (-0.5..1.0).contains(&x), "{x} surely");
            assert!(!none || !(-0.5..1.0).contains(&x), "{x} surely not");
            assert!(holds(choice((all, none), b, c), if (-0.5..1.0).contains(&x) { y } else { z }));
        }
    }

    /// No density above the sky's start is above zero, in all dimensions; and most of the
    /// overworld's height is found to be sky.
    #[test]
    fn nothing_solid_above() {
        for (dim, src) in [
            ("overworld", Source::MultiNoise(biome::preset("overworld").unwrap())),
            ("amplified", Source::MultiNoise(biome::preset("overworld").unwrap())),
            ("nether", Source::MultiNoise(biome::preset("nether").unwrap())),
            ("end", Source::the_end()),
        ] {
            let g = Generator::new(dim, src, 12345, -64, 384).unwrap();
            let s = &g.settings;
            let density = &g.rs.router[router::FINAL_DENSITY];
            let mut layers = 0;
            let places = [(6, -2), (0, 0), (-140, 30), (37, 112), (-5, 1774), (1000, -2000), (300, 300), (-70, -900)];
            for (cx, cz) in places {
                let vol = Volume::blocks(16, s.height, 16, cx << 4, s.min_y, cz << 4);
                let ground = layers_below_sky(density, &mut Ctx::cached(), &vol);
                let mut full = vec![0f32; vol.size()];
                density.sample_volume(&mut Ctx::cached(), &mut full, &vol);
                let top = (0..vol.size()).filter(|&i| full[i] > 0.0).map(|i| i as i32 % vol.size_y + 1).max().unwrap_or(0);
                assert!(top <= ground, "{dim} chunk {cx},{cz}: solid up to {top}, sky from {ground}");
                eprintln!("{dim} chunk {cx},{cz}: solid up to {top}, sky from {ground} of {}", s.height);
                layers += ground;
            }
            if dim == "overworld" {
                assert!(layers < 220 * places.len() as i32, "{layers} layers");
            }
        }
    }
}
