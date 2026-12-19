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

    /// `doUpscale`.
    #[allow(clippy::too_many_arguments)]
    pub fn upscale(&self, x: &AxisPlan, y: &AxisPlan, z: &AxisPlan, out: &mut [f32], ov: &Volume, cells: &[f32], cv: &Volume) {
        let mut samples = vec![0f32; self.count[0] * self.count[1] * self.count[2]];
        let mut sx = vec![0f32; self.stride_x];
        let mut sz = vec![0f32; self.stride_z];
        for cz in 0..z.cell_count {
            let ozc = z.min_cell_output + cz * self.cell[2];
            for cx in 0..x.cell_count {
                let oxc = x.min_cell_output + cx * self.cell[0];
                for ox in 0..self.count[0] {
                    let px = (cx + ox as i32).min(cv.size_x - 1);
                    for oz in 0..self.count[2] {
                        let pz = (cz + oz as i32).min(cv.size_z - 1);
                        for oy in 0..self.count[1] {
                            let py = (oy as i32).min(cv.size_y - 1);
                            samples[ox * self.stride_x + oy * self.stride_y + oz * self.stride_z] = cells[cv.index(px, py, pz)];
                        }
                    }
                }
                self.fill_cell(out, ov, oxc, y.min_cell_output, ozc, &samples, &mut sx, &mut sz);
                for cy in 1..y.cell_count {
                    let oyc = y.min_cell_output + cy * self.cell[1];
                    let new_off = self.count[1] - 1;
                    let ny = (cy + new_off as i32).min(cv.size_y - 1);
                    for ox in 0..self.count[0] {
                        let px = (cx + ox as i32).min(cv.size_x - 1);
                        for oz in 0..self.count[2] {
                            let pz = (cz + oz as i32).min(cv.size_z - 1);
                            let col = ox * self.stride_x + oz * self.stride_z;
                            for oy in 1..self.count[1] {
                                let si = col + oy * self.stride_y;
                                samples[si - self.stride_y] = samples[si];
                            }
                            samples[col + new_off * self.stride_y] = cells[cv.index(px, ny, pz)];
                        }
                    }
                    self.fill_cell(out, ov, oxc, oyc, ozc, &samples, &mut sx, &mut sz);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_cell(&self, out: &mut [f32], ov: &Volume, cx: i32, cy: i32, cz: i32, samples: &[f32], sx: &mut [f32], sz: &mut [f32]) {
        let x0 = if self.cell[0] == 1 { 0 } else { 0.max(-cx) };
        let y0 = if self.cell[1] == 1 { 0 } else { 0.max(-cy) };
        let z0 = if self.cell[2] == 1 { 0 } else { 0.max(-cz) };
        let x1 = if self.cell[0] == 1 { 0 } else { self.cell[0].min(ov.size_x - cx) - 1 };
        let y1 = if self.cell[1] == 1 { 0 } else { self.cell[1].min(ov.size_y - cy) - 1 };
        let z1 = if self.cell[2] == 1 { 0 } else { self.cell[2].min(ov.size_z - cz) - 1 };
        let stride_x = ov.stride_x();
        let stride_z = ov.stride_z();
        let mut oi = ov.index(cx + x0, cy + y0, cz + z0);
        for x in x0..=x1 {
            let c = self.coef[0][x as usize];
            for i in 0..self.stride_x {
                sx[i] = c.mul(samples, i, self.stride_x);
            }
            self.fill_zy(out, sx, sz, z0, z1, y0, y1, oi, stride_z);
            oi += stride_x;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_zy(&self, out: &mut [f32], s: &[f32], sz: &mut [f32], z0: i32, z1: i32, y0: i32, y1: i32, mut oi: usize, stride_z: usize) {
        if self.mode[2] == Mode::Linear && self.mode[1] == Mode::Nearest {
            let (v0, v1) = (s[0], s[1]);
            let step = (v1 - v0) * self.inv_z;
            for z in z0..=z1 {
                sz[0] = v0 + step * z as f32;
                self.fill_y(out, sz, y0, y1, oi);
                oi += stride_z;
            }
        } else {
            for z in z0..=z1 {
                let c = self.coef[2][z as usize];
                for i in 0..self.stride_z {
                    sz[i] = c.mul(s, i, self.stride_z);
                }
                self.fill_y(out, sz, y0, y1, oi);
                oi += stride_z;
            }
        }
    }

    fn fill_y(&self, out: &mut [f32], s: &[f32], y0: i32, y1: i32, mut oi: usize) {
        match self.mode[1] {
            Mode::Nearest => {
                for _ in y0..=y1 {
                    out[oi] = s[0];
                    oi += 1;
                }
            }
            Mode::Linear => {
                let (v0, v1) = (s[0], s[self.stride_y]);
                let step = (v1 - v0) * self.inv_y;
                for y in y0..=y1 {
                    out[oi] = v0 + step * y as f32;
                    oi += 1;
                }
            }
            _ => {
                for y in y0..=y1 {
                    out[oi] = self.coef[1][y as usize].mul(s, 0, self.stride_y);
                    oi += 1;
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
