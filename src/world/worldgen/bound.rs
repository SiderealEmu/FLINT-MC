//! Where a chunk's sky begins, before any of its noise is sampled.
//!
//! Most of a chunk's height is open sky, and working out its density there costs as much as
//! underground. So the density formula is first run on intervals instead of numbers, for
//! everything from some height to the top at once: what depends on x and z alone (offset,
//! factor, jaggedness: the shape of the land) is exact, each 3D noise is anything it could be.
//! If the density can't be positive however the noises turn out, nothing solid is there. The
//! lowest such height is found by halving, and nothing is sampled above it.

use super::interval::{INFINITE, Interval};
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
            let mut b = [INFINITE];
            bound(density, ctx, &Over { grid: *vol, columns: false, y0: vol.block_y(from), y1: vol.max_y(), cells: None, unsure: &Cell::new(false) }, &mut b);
            b[0].max < -MARGIN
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
    let mut out = vec![INFINITE; n];
    let unsure = Cell::new(false);
    bound(s, ctx, &Over { grid: *vol, columns: false, y0: vol.min_y, y1: vol.max_y(), cells: Some(cell), unsure: &unsure }, &mut out);
    if unsure.get() {
        out.fill(INFINITE);
    }
    out
}

/// Whether `s` always comes to a number (unless one grows beyond all bounds, which takes more than packs do).
fn a_number(s: &Sampler) -> bool {
    use Sampler::*;
    match s {
        Const(v) => v.is_finite(),
        BlendAlpha | BlendOffset | Noise { .. } | ShiftB(_) | Beardifier | Land(_) | Gradient { .. } | Distance { .. } | EndIslands(_) => true,
        Sqrt(_) | Reciprocal(_) | Log(_) | Div(..) | ConstDiv(..) | PowConstBase(..) | PowConstExp(..) | Pow(..) | RoundMultiple(..) => false,
        Abs(i) | Square(i) | Cube(i) | LeakyRelu(i, _) | Negate(i) | Squeeze(i) | Sign(i) | ConstAdd(i, _) | ConstSub(_, i) | ConstMul(i, _) | ConstMin(i, _) | ConstMax(i, _) | Clamp(i, ..) => a_number(i),
        RangeChoiceConst { input: i, .. } | Blend(i) | UpscaleNearest { input: i, .. } | Upscale { input: i, .. } | Round(_, i) => a_number(i),
        SliceX(i, _) | SliceY(i, _) | SliceZ(i, _) | SliceXz(i, ..) | Moved(i, _) | Undivided(i) => a_number(i),
        Cache(_, i) => a_number(i),
        Add(a, b) | Sub(a, b) | Mul(a, b) | Min(a, b, _) | Max(a, b, _) | LerpConstFirst(a, _, b) | LerpConstSecond(a, b, _) => a_number(a) && a_number(b),
        NoiseXz { sx: a, sz: b, .. } | FindTopSurface { density: a, upper: b, .. } => a_number(a) && a_number(b),
        NoiseXyz { sx: a, sy: b, sz: c, .. } | Lerp(a, b, c) | RangeChoice { input: a, inside: b, outside: c, .. } | Select1 { input: a, below: b, above: c, .. } => a_number(a) && a_number(b) && a_number(c),
        Select { input, samplers, .. } => a_number(input) && samplers.iter().all(a_number),
        Warp { input, x, y, z } => [input, x, z].into_iter().chain(y).all(|s| a_number(s)),
        Spline(s) => s.coords.iter().all(a_number),
        _ => false,
    }
}

/// Calls `f` for each box: its place in the order, its lowest block and its highest.
fn each_cell(vol: &Volume, cell: [i32; 3], mut f: impl FnMut(usize, [i32; 3], [i32; 3])) {
    let mut i = 0;
    for x in (vol.min_x..=vol.max_x()).step_by(cell[0] as usize) {
        for z in (vol.min_z..=vol.max_z()).step_by(cell[2] as usize) {
            for y in (vol.min_y..=vol.max_y()).step_by(cell[1] as usize) {
                f(i, [x, y, z], [x + cell[0] - 1, y + cell[1] - 1, z + cell[2] - 1]);
                i += 1;
            }
        }
    }
}

/// Every block of a box is a mix of the samples at its corners, so it is between the lowest and
/// the highest of them. `cells` are the samples of `grid`, one box apart. False if some are no numbers.
fn between_corners(cells: &[f32], grid: &Volume, of: [i32; 3], out: &mut [Interval]) -> bool {
    // (A sum of numbers is a number: one that is not would be lost among the lowest and highest.)
    if !cells.iter().sum::<f32>().is_finite() {
        return false;
    }
    let rows = grid.size_y as usize;
    let column = |x: i32, z: i32| &cells[grid.index(x.min(grid.size_x - 1), 0, z.min(grid.size_z - 1))..][..rows];
    let (mut low, mut high) = (vec![0f32; rows], vec![0f32; rows]);
    let mut boxes = out.chunks_exact_mut(of[1] as usize);
    for x in 0..of[0] {
        for z in 0..of[2] {
            low.copy_from_slice(column(x, z));
            high.copy_from_slice(&low);
            for next in [column(x + 1, z), column(x, z + 1), column(x + 1, z + 1)] {
                for ((l, h), v) in low.iter_mut().zip(&mut high).zip(next) {
                    *l = if *v < *l { *v } else { *l };
                    *h = if *v > *h { *v } else { *h };
                }
            }
            for (y, o) in boxes.next().unwrap().iter_mut().enumerate() {
                let up = (y + 1).min(rows - 1);
                let (l, h) = (low[y].min(low[up]), high[y].max(high[up]));
                // The mix is rounded a few times.
                let e = 1e-5 * l.abs().max(h.abs());
                *o = Interval::of(l - e, h + e);
            }
        }
    }
    true
}

/// What `s` can be for each column of `over`. What is not worked out here may be anything.
fn bound(s: &Sampler, ctx: &mut Ctx, over: &Over, out: &mut [Interval]) {
    use Sampler::*;
    macro_rules! each {
        ($input:expr, |$v:ident| $e:expr) => {{
            bound($input, ctx, over, out);
            for o in out.iter_mut() {
                let $v = *o;
                *o = $e;
            }
        }};
    }
    macro_rules! both {
        ($l:expr, $r:expr, |$a:ident, $b:ident| $e:expr) => {{
            bound($l, ctx, over, out);
            let mut right = vec![INFINITE; out.len()];
            bound($r, ctx, over, &mut right);
            for (o, $b) in out.iter_mut().zip(right) {
                let $a = *o;
                *o = $e;
            }
        }};
    }
    let c = Interval::exact;
    match s {
        Const(v) => out.fill(c(*v)),
        BlendAlpha if ctx.blender.is_none() => out.fill(c(1.0)),
        BlendOffset if ctx.blender.is_none() => out.fill(c(0.0)),
        Noise { n, .. } => out.fill(n.bound()),
        NoiseXz { n, .. } | NoiseXyz { n, .. } if !over.columns => out.fill(n.bound()),
        // The same at every height, so this is the exact value (and the chunk's caches keep it).
        SliceY(..) if over.columns => {
            let mut v = ctx.acquire(out.len());
            s.sample_volume(ctx, &mut v, &over.grid);
            for (o, v) in out.iter_mut().zip(&v) {
                *o = if v.is_nan() {
                    over.unsure.set(true);
                    INFINITE
                } else {
                    c(*v)
                };
            }
            ctx.release(v);
        }
        // Of the boxes of one column, for those of all.
        SliceXz(i, x, z) if let Some([_, height, _]) = over.cells => {
            let g = &over.grid;
            let grid = Volume::stepped(1, g.size_y, 1, *x, g.min_y, *z, 1, g.step_y, 1);
            let mut v = vec![INFINITE; (g.size_y / height) as usize];
            bound(i, ctx, &Over { grid, cells: Some([1, height, 1]), ..*over }, &mut v);
            out.chunks_exact_mut(v.len()).for_each(|o| o.copy_from_slice(&v));
        }
        // Of one column, for all of them.
        SliceXz(i, x, z) => {
            let grid = Volume::stepped(1, 1, 1, *x, 0, *z, over.grid.step_x, over.grid.step_y, over.grid.step_z);
            let mut v = [INFINITE];
            bound(i, ctx, &Over { grid, columns: true, ..*over }, &mut v);
            out.fill(v[0]);
        }
        Gradient { axis: Axis::Y, g: g @ sampler::Gradient::Clamped { .. }, from_value, factor } if over.cells.is_some() => {
            each_cell(&over.grid, over.cells.unwrap(), |i, low, high| {
                out[i] = Interval::encapsulating2(g.compute(low[1], *from_value, *factor), g.compute(high[1], *from_value, *factor));
            });
        }
        Gradient { axis: Axis::Y, g: g @ sampler::Gradient::Clamped { .. }, from_value, factor } => {
            out.fill(Interval::encapsulating2(g.compute(over.y0, *from_value, *factor), g.compute(over.y1, *from_value, *factor)));
        }
        Abs(i) => each!(i, |v| Interval::abs(v)),
        Square(i) => each!(i, |v| Interval::square(v)),
        Cube(i) => each!(i, |v| Interval::map_monotonic(v, |v| v * v * v)),
        LeakyRelu(i, f) if *f >= 0.0 => each!(i, |v| Interval::map_monotonic(v, |v| if v > 0.0 { v } else { v * *f })),
        Negate(i) => each!(i, |v| Interval::sub(c(0.0), v)),
        Squeeze(i) => each!(i, |v| Interval::map_monotonic(v, squeeze)),
        ConstAdd(i, k) => each!(i, |v| Interval::add(v, c(*k))),
        ConstSub(k, i) => each!(i, |v| Interval::sub(c(*k), v)),
        ConstMul(i, k) => each!(i, |v| Interval::mul(v, c(*k))),
        ConstMin(i, k) => each!(i, |v| Interval::min(v, c(*k))),
        ConstMax(i, k) => each!(i, |v| Interval::max(v, c(*k))),
        Clamp(i, lo, hi) => each!(i, |v| Interval::clamp(v, *lo, *hi)),
        Add(l, r) => both!(l, r, |a, b| Interval::add(a, b)),
        Sub(l, r) => both!(l, r, |a, b| Interval::sub(a, b)),
        Mul(l, r) => both!(l, r, |a, b| Interval::mul(a, b)),
        Min(l, r, _) => both!(l, r, |a, b| Interval::min(a, b)),
        Max(l, r, _) => both!(l, r, |a, b| Interval::max(a, b)),
        Lerp(a, f, t) => {
            let (mut from, mut to) = (vec![INFINITE; out.len()], vec![INFINITE; out.len()]);
            bound(f, ctx, over, &mut from);
            bound(t, ctx, over, &mut to);
            bound(a, ctx, over, out);
            for ((o, f), t) in out.iter_mut().zip(from).zip(to) {
                *o = lerp(*o, f, t);
            }
        }
        LerpConstFirst(a, k, t) => both!(a, t, |a, t| lerp(a, c(*k), t)),
        LerpConstSecond(a, f, k) => both!(a, f, |a, f| lerp(a, f, c(*k))),
        Select1 { below, above, .. } => both!(below, above, |a, b| Interval::encapsulating([a, b])),
        Select { samplers, .. } => {
            bound(&samplers[0], ctx, over, out);
            let mut other = vec![INFINITE; out.len()];
            for s in &samplers[1..] {
                bound(s, ctx, over, &mut other);
                for (o, other) in out.iter_mut().zip(&other) {
                    *o = Interval::encapsulating([*o, *other]);
                }
            }
        }
        RangeChoiceConst { input, min, max, inside, outside } => each!(input, |v| match in_range(&v, *min, *max) {
            Some(true) => c(*inside),
            Some(false) => c(*outside),
            None => Interval::encapsulating2(*inside, *outside),
        }),
        RangeChoice { input, min, max, inside, outside } => {
            let mut v = vec![INFINITE; out.len()];
            bound(input, ctx, over, &mut v);
            let surely = |yes: bool| v.iter().all(|v| in_range(v, *min, *max) == Some(yes));
            if surely(true) {
                return bound(inside, ctx, over, out);
            }
            bound(outside, ctx, over, out);
            if surely(false) {
                return;
            }
            let mut other = vec![INFINITE; out.len()];
            bound(inside, ctx, over, &mut other);
            for ((o, inside), v) in out.iter_mut().zip(other).zip(&v) {
                match in_range(v, *min, *max) {
                    Some(true) => *o = inside,
                    Some(false) => {}
                    None => *o = Interval::encapsulating([*o, inside]),
                }
            }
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
            let mut most = vec![(f32::INFINITY, f32::NEG_INFINITY); out.len()];
            let (rows, across) = ((g.size_y / cell[1]) as usize, (g.size_z / cell[2]) as usize);
            for (i, column) in v.chunks_exact(g.size_y as usize).enumerate() {
                let (x, z) = (i / g.size_z as usize / cell[0] as usize, i % g.size_z as usize / cell[2] as usize);
                let boxes = &mut most[(x * across + z) * rows..][..rows];
                for ((low, high), blocks) in boxes.iter_mut().zip(column.chunks_exact(cell[1] as usize)) {
                    for &v in blocks {
                        *low = if v < *low { v } else { *low };
                        *high = if v > *high { v } else { *high };
                    }
                }
            }
            for (o, (low, high)) in out.iter_mut().zip(most) {
                *o = Interval::of(low, high);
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
                        out.fill(INFINITE);
                    }
                }
                _ => {
                    over.unsure.set(over.unsure.get() || !a_number(input));
                    out.fill(INFINITE);
                }
            }
        }
        // Every block is a mix of the grid points around it.
        Upscale { input, mode, cell, .. } if !over.columns && mode.iter().all(|m| matches!(m, Mode::Linear | Mode::Nearest)) => {
            let g = &over.grid;
            let (Some(px), Some(pz)) = (upscale::plan(mode[0], cell[0], g.min_x, g.size_x, g.step_x), upscale::plan(mode[2], cell[2], g.min_z, g.size_z, g.step_z)) else {
                over.unsure.set(over.unsure.get() || !a_number(input));
                return out.fill(INFINITE);
            };
            let grid = Volume::stepped(px.sample_count, 1, pz.sample_count, px.sample_min, 0, pz.sample_min, px.sample_step, cell[1], pz.sample_step);
            let columns = Over { grid, columns: true, y0: over.y0.div_euclid(cell[1]) * cell[1], y1: (over.y1.div_euclid(cell[1]) + 1) * cell[1], cells: None, unsure: over.unsure };
            let mut v = vec![INFINITE; grid.size()];
            bound(input, ctx, &columns, &mut v);
            let all = Interval::encapsulating(v);
            // The mix is rounded a few times.
            let e = 1e-5 * all.min.abs().max(all.max.abs());
            out.fill(Interval::add(all, Interval::symmetric(e)));
        }
        _ => {
            over.unsure.set(over.unsure.get() || !a_number(s));
            out.fill(INFINITE);
        }
    }
    for o in out.iter_mut() {
        if o.is_nai() {
            over.unsure.set(true);
            *o = INFINITE;
        }
    }
}

/// Whether all numbers of `v` are from `min` to below `max`, or none is. None if it may be either.
fn in_range(v: &Interval, min: f32, max: f32) -> Option<bool> {
    if v.min >= min + MARGIN && v.max < max - MARGIN {
        Some(true)
    } else if v.max < min - MARGIN || v.min >= max + MARGIN {
        Some(false)
    } else {
        None
    }
}

fn lerp(alpha: Interval, from: Interval, to: Interval) -> Interval {
    let known = |i: &Interval| i.min.is_finite() && i.max.is_finite();
    if [alpha, from, to].iter().all(known) { Interval::lerp(alpha, from, to) } else { INFINITE }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::{self, Source};
    use crate::world::worldgen::router;
    use crate::world::worldgen::terrain::Generator;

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
