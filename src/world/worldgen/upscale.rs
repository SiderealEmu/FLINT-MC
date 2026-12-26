//! `Upscaler` / `PolymorphicUpscaler`: interpolates a coarse grid of samples up to block
//! resolution (the old "noise cells"). Float operations follow vanilla's order exactly.

use super::interval::Interval;
use super::volume::Volume;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Nearest,
    Linear,
    Cosine,
    Cubic,
    BSpline,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        Some(match s {
            "nearest_neighbor" => Mode::Nearest,
            "interpolate_linear" => Mode::Linear,
            "interpolate_cosine" => Mode::Cosine,
            "interpolate_cubic" => Mode::Cubic,
            "b_spline_cubic" => Mode::BSpline,
            _ => return None,
        })
    }
    pub fn before(self) -> i32 {
        match self {
            Mode::Cubic | Mode::BSpline => 1,
            _ => 0,
        }
    }
    pub fn after(self) -> i32 {
        match self {
            Mode::Nearest => 0,
            Mode::Linear | Mode::Cosine => 1,
            Mode::Cubic | Mode::BSpline => 2,
        }
    }
    pub fn exact_on_vertex(self) -> bool {
        self != Mode::BSpline
    }
    pub fn count(self) -> i32 {
        self.before() + 1 + self.after()
    }
}

/// `Upscaler.Coefficients`.
#[derive(Clone, Copy, Debug)]
pub enum Coef {
    Nearest,
    Linear(f32, f32),
    Cubic(f32, f32, f32, f32),
}

impl Coef {
    fn compute(mode: Mode, a: f32) -> Coef {
        match mode {
            Mode::Nearest => Coef::Nearest,
            Mode::Linear => Coef::Linear(1.0 - a, a),
            Mode::Cosine => {
                let e = -(super::mth::cos((std::f32::consts::PI * a) as f64) - 1.0) / 2.0;
                Coef::Linear(1.0 - e, e)
            }
            Mode::Cubic => {
                let (a3, a2) = (a * a * a, a * a);
                Coef::Cubic(-0.5 * a3 + a2 - 0.5 * a, 1.5 * a3 - 2.5 * a2 + 1.0, -1.5 * a3 + 2.0 * a2 + 0.5 * a, 0.5 * a3 - 0.5 * a2)
            }
            Mode::BSpline => {
                let (a3, a2) = (a * a * a, a * a);
                let b = 1.0 - a;
                Coef::Cubic(b * b * b / 6.0, (3.0 * a3 - 6.0 * a2 + 4.0) / 6.0, (-3.0 * a3 + 3.0 * a2 + 3.0 * a + 1.0) / 6.0, a3 / 6.0)
            }
        }
    }

    #[inline]
    fn mul(&self, s: &[f32], i: usize, stride: usize) -> f32 {
        match *self {
            Coef::Nearest => s[i],
            Coef::Linear(c1, c2) => c1 * s[i] + c2 * s[i + stride],
            Coef::Cubic(c1, c2, c3, c4) => c1 * s[i] + c2 * s[i + stride] + c3 * s[i + 2 * stride] + c4 * s[i + 3 * stride],
        }
    }

    /// `mul` for many values at once: `at(i)` is the i-th sample of each.
    #[inline]
    fn blend<'a>(&self, out: &mut [f32], at: impl Fn(i32) -> &'a [f32]) {
        match *self {
            Coef::Nearest => out.copy_from_slice(at(0)),
            Coef::Linear(c1, c2) => {
                for ((o, a), b) in out.iter_mut().zip(at(0)).zip(at(1)) {
                    *o = c1 * a + c2 * b;
                }
            }
            Coef::Cubic(c1, c2, c3, c4) => {
                for ((((o, a), b), c), d) in out.iter_mut().zip(at(0)).zip(at(1)).zip(at(2)).zip(at(3)) {
                    *o = c1 * a + c2 * b + c3 * c + c4 * d;
                }
            }
        }
    }

    fn values(&self) -> Vec<f32> {
        match *self {
            Coef::Nearest => vec![1.0],
            Coef::Linear(a, b) => vec![a, b],
            Coef::Cubic(a, b, c, d) => vec![a, b, c, d],
        }
    }

    fn modify_range(&self, input: Interval) -> Interval {
        let mut sum = Interval::exact(0.0);
        for c in self.values() {
            sum = Interval::add(sum, Interval::mul(Interval::exact(c), input));
        }
        sum
    }
}

fn table(cell: i32, mode: Mode) -> Vec<Coef> {
    (0..cell).map(|i| Coef::compute(mode, i as f32 / cell as f32)).collect()
}

pub fn modify_range(input: Interval, cell: i32, mode: Mode) -> Interval {
    Interval::encapsulating(table(cell, mode).iter().map(|c| c.modify_range(input)))
}

/// `Upscaler.AxisPlan`.
#[derive(Clone, Copy, Debug)]
pub struct AxisPlan {
    pub mode: Mode,
    pub exact: bool,
    pub sample_count: i32,
    pub sample_min: i32,
    pub sample_step: i32,
    pub cell_count: i32,
    pub min_cell_output: i32,
    pub cell_size: i32,
}

/// `UpscaleFunction.Axis.planUpsample`.
pub fn plan(mode: Mode, cell: i32, out_min: i32, out_size: i32, mut out_step: i32) -> Option<AxisPlan> {
    if out_size == 1 {
        out_step = cell;
    }
    let out_max = out_min + (out_size - 1) * out_step;
    let min_aligned = out_min % cell == 0;
    let max_aligned = out_max % cell == 0;
    let cell_divides = out_step % cell == 0;
    if cell_divides && min_aligned && mode.exact_on_vertex() {
        return Some(AxisPlan {
            mode: Mode::Nearest,
            exact: true,
            sample_count: out_size,
            sample_min: out_min,
            sample_step: out_step,
            cell_count: out_size,
            min_cell_output: 0,
            cell_size: 1,
        });
    }
    if cell % out_step != 0 {
        return None;
    }
    let min_cell = out_min.div_euclid(cell);
    let max_cell = out_max.div_euclid(cell);
    let min_sample = min_cell - mode.before();
    let max_sample = max_cell + (mode.after() - if mode.exact_on_vertex() && max_aligned { 1 } else { 0 }).max(0);
    let rel = min_cell * cell - out_min;
    let (min_out, cell_out) = if out_step != 1 && out_size != 1 {
        if rel % out_step != 0 {
            return None;
        }
        (rel / out_step, cell / out_step)
    } else {
        (rel, cell)
    };
    Some(AxisPlan {
        mode,
        exact: false,
        sample_count: max_sample - min_sample + 1,
        sample_min: min_sample * cell,
        sample_step: cell,
        cell_count: max_cell - min_cell + 1,
        min_cell_output: min_out,
        cell_size: cell_out,
    })
}

/// `PolymorphicUpscaler` for one combination of modes and cell sizes.
#[derive(Debug)]
pub struct Upscaler {
    mode: [Mode; 3],
    count: [usize; 3],
    stride_y: usize,
    stride_z: usize,
    stride_x: usize,
    cell: [i32; 3],
    inv_y: f32,
    inv_z: f32,
    coef: [Vec<Coef>; 3],
}

impl Upscaler {
    pub fn new(mode: [Mode; 3], cell: [i32; 3]) -> Self {
        let count = [mode[0].count() as usize, mode[1].count() as usize, mode[2].count() as usize];
        Self {
            mode,
            count,
            stride_y: 1,
            stride_z: count[1],
            stride_x: count[2] * count[1],
            cell,
            inv_y: 1.0 / cell[1] as f32,
            inv_z: 1.0 / cell[2] as f32,
            coef: [table(cell[0], mode[0]), table(cell[1], mode[1]), table(cell[2], mode[2])],
        }
    }

    pub fn matches(&self, p: [&AxisPlan; 3]) -> bool {
        (0..3).all(|i| p[i].mode == self.mode[i] && p[i].cell_size == self.cell[i])
    }

    /// `doUpscale`. Vanilla goes from cell to cell; here every step is done for a whole row of
    /// samples along Y at once: first the plane of samples at an output X, from that the
    /// column of samples at an output Z, from that the output column. The float operations
    /// each value goes through are the same.
    #[allow(clippy::too_many_arguments)]
    pub fn upscale(&self, x: &AxisPlan, y: &AxisPlan, z: &AxisPlan, out: &mut [f32], ov: &Volume, cells: &[f32], cv: &Volume) {
        if !self.whole_cells(x, y, z, out, ov, cells, cv) {
            self.any_cells(x, y, z, out, ov, cells, cv);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn any_cells(&self, x: &AxisPlan, y: &AxisPlan, z: &AxisPlan, out: &mut [f32], ov: &Volume, cells: &[f32], cv: &Volume) {
        let rows = cv.size_y as usize;
        let mut plane = vec![0f32; cv.stride_x()];
        let mut column = vec![0f32; rows];
        for cx in 0..x.cell_count {
            for (ix, out_x) in self.inside(0, x, cx, ov.size_x) {
                let at = |i: i32| &cells[cv.index((cx + i).min(cv.size_x - 1), 0, 0)..][..cv.stride_x()];
                self.coef[0][ix as usize].blend(&mut plane, at);
                for cz in 0..z.cell_count {
                    for (iz, out_z) in self.inside(2, z, cz, ov.size_z) {
                        let at = |i: i32| &plane[(cz + i).min(cv.size_z - 1) as usize * rows..][..rows];
                        if self.mode[2] == Mode::Linear && self.mode[1] == Mode::Nearest {
                            for ((o, &v0), &v1) in column.iter_mut().zip(at(0)).zip(at(1)) {
                                let step = (v1 - v0) * self.inv_z;
                                *o = v0 + step * iz as f32;
                            }
                        } else {
                            self.coef[2][iz as usize].blend(&mut column, at);
                        }
                        let start = ov.index(out_x, 0, out_z);
                        self.fill_y(&mut out[start..start + ov.size_y as usize], y, &column);
                    }
                }
            }
        }
    }

    /// `upscale` for whole cells that are as high as vanilla's and mixed evenly between their
    /// corners, which is what terrain asks for. False if it is something else.
    ///
    /// Goes through one stack of cells after the other, with all that is on the way in reach.
    #[allow(clippy::too_many_arguments)]
    fn whole_cells(&self, x: &AxisPlan, y: &AxisPlan, z: &AxisPlan, out: &mut [f32], ov: &Volume, cells: &[f32], cv: &Volume) -> bool {
        const HIGH: usize = 8;
        const MOST: usize = 64;
        let whole = |a: &AxisPlan, cell: i32, out: i32, samples: i32| a.min_cell_output == 0 && a.cell_count * cell == out && a.cell_count < samples;
        let rows = y.cell_count as usize + 1;
        if self.mode != [Mode::Linear; 3]
            || self.cell[1] != HIGH as i32
            || rows > MOST
            || !whole(x, self.cell[0], ov.size_x, cv.size_x)
            || !whole(y, self.cell[1], ov.size_y, cv.size_y)
            || !whole(z, self.cell[2], ov.size_z, cv.size_z)
        {
            return false;
        }
        let line = |c: &Coef| match *c {
            Coef::Linear(a, b) => (a, b),
            _ => unreachable!("an even mix"),
        };
        // The samples of two of the four corners' stacks mixed along x, and those along z.
        let (mut near, mut far, mut column) = ([0f32; MOST], [0f32; MOST], [0f32; MOST]);
        let (near, far, column) = (&mut near[..rows], &mut far[..rows], &mut column[..rows]);
        for cx in 0..x.cell_count {
            for cz in 0..z.cell_count {
                let corner = |dx: i32, dz: i32| &cells[cv.index(cx + dx, 0, cz + dz)..][..rows];
                let (c00, c01, c10, c11) = (corner(0, 0), corner(0, 1), corner(1, 0), corner(1, 1));
                for (ix, c) in self.coef[0].iter().enumerate() {
                    let (a, b) = line(c);
                    for r in 0..rows {
                        near[r] = a * c00[r] + b * c10[r];
                        far[r] = a * c01[r] + b * c11[r];
                    }
                    for (iz, c) in self.coef[2].iter().enumerate() {
                        let (a, b) = line(c);
                        for r in 0..rows {
                            column[r] = a * near[r] + b * far[r];
                        }
                        let at = ov.index(cx * self.cell[0] + ix as i32, 0, cz * self.cell[2] + iz as i32);
                        let out = &mut out[at..][..(rows - 1) * HIGH];
                        for (out, r) in out.as_chunks_mut::<HIGH>().0.iter_mut().zip(0..rows - 1) {
                            let v0 = column[r];
                            let step = (column[r + 1] - v0) * self.inv_y;
                            for i in 0..HIGH {
                                out[i] = v0 + step * i as f32;
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// The outputs of an axis that lie in one of its cells: their place in the cell, and in
    /// the output.
    fn inside(&self, axis: usize, plan: &AxisPlan, cell: i32, size: i32) -> impl Iterator<Item = (i32, i32)> + use<> {
        let start = plan.min_cell_output + cell * self.cell[axis];
        (0.max(-start)..self.cell[axis].min(size - start)).map(move |i| (i, start + i))
    }

    fn fill_y(&self, out: &mut [f32], y: &AxisPlan, column: &[f32]) {
        let size = self.cell[1];
        let sample = |i: i32| column[(i as usize).min(column.len() - 1)];
        for cy in 0..y.cell_count {
            let start = y.min_cell_output + cy * size;
            let (y0, y1) = (0.max(-start), size.min(out.len() as i32 - start));
            if y0 >= y1 {
                continue;
            }
            let out = &mut out[(start + y0) as usize..(start + y1) as usize];
            match self.mode[1] {
                Mode::Nearest => out.fill(sample(cy)),
                Mode::Linear => {
                    let (v0, v1) = (sample(cy), sample(cy + 1));
                    let step = (v1 - v0) * self.inv_y;
                    if let (Ok(out), 0) = (<&mut [f32; 8]>::try_from(&mut *out), y0) {
                        // (Vanilla's cells are 8 blocks high: all of one in two steps.)
                        for i in 0..8 {
                            out[i] = v0 + step * i as f32;
                        }
                    } else {
                        for (o, y) in out.iter_mut().zip(y0..) {
                            *o = v0 + step * y as f32;
                        }
                    }
                }
                _ => {
                    let s = [sample(cy), sample(cy + 1), sample(cy + 2), sample(cy + 3)];
                    for (o, y) in out.iter_mut().zip(y0..) {
                        *o = self.coef[1][y as usize].mul(&s, 0, 1);
                    }
                }
            }
        }
    }

    /// `upscaleValue`: one block from a `count`-sized cell sample grid.
    pub fn value(&self, xc: i32, yc: i32, zc: i32, cells: &[f32]) -> f32 {
        let cx = self.coef[0][xc as usize];
        let mut sx = vec![0f32; self.stride_x];
        for (i, v) in sx.iter_mut().enumerate() {
            *v = cx.mul(cells, i, self.stride_x);
        }
        let cz = self.coef[2][zc as usize];
        let mut sz = vec![0f32; self.stride_z];
        for (i, v) in sz.iter_mut().enumerate() {
            *v = cz.mul(&sx, i, self.stride_z);
        }
        self.coef[1][yc as usize].mul(&sz, 0, self.stride_y)
    }
}

/// `Upscaler.Cache.getOrCreate`, shared by every world.
pub fn get(mode: [Mode; 3], cell: [i32; 3]) -> std::sync::Arc<Upscaler> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<([Mode; 3], [i32; 3]), Arc<Upscaler>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default).lock().unwrap().entry((mode, cell)).or_insert_with(|| Arc::new(Upscaler::new(mode, cell))).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole cells come out the same, bit by bit, as the general way has them.
    #[test]
    fn whole_cells_are_the_same() {
        let mut r = fastrand::Rng::with_seed(5);
        for (cell, n) in [([4, 8, 4], [1, 1, 1]), ([4, 8, 4], [1, 11, 1]), ([4, 8, 4], [4, 48, 4]), ([8, 8, 2], [2, 3, 5])] {
            let up = Upscaler::new([Mode::Linear; 3], cell);
            let min = [-32, 64, 16];
            let size = [0, 1, 2].map(|i| cell[i] * n[i]);
            let [x, y, z] = [0, 1, 2].map(|i| plan(Mode::Linear, cell[i], min[i], size[i], 1).unwrap());
            let ov = Volume::blocks(size[0], size[1], size[2], min[0], min[1], min[2]);
            let cv = Volume::stepped(x.sample_count, y.sample_count, z.sample_count, x.sample_min, y.sample_min, z.sample_min, cell[0], cell[1], cell[2]);
            let cells: Vec<f32> = (0..cv.size()).map(|_| if r.u8(..9) == 0 { 0.0 } else { r.f32() * 3.0 - 1.5 }).collect();
            let (mut a, mut b) = (vec![7f32; ov.size()], vec![8f32; ov.size()]);
            assert!(up.whole_cells(&x, &y, &z, &mut a, &ov, &cells, &cv), "{cell:?}");
            up.any_cells(&x, &y, &z, &mut b, &ov, &cells, &cv);
            assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()), "{cell:?} {n:?}");
        }
    }
}
