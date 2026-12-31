//! Vanilla 26.x noise generators, bit for bit: gradient (Perlin) noise with its float
//! interpolation, the "smeared" Perlin of the old blended noise, simplex noise, noise stacks
//! (octaves) and `NormalNoise` parameters with their normalization.
//!
//! Every noise has two paths, as in vanilla: `get` for one point and `add_to_volume` for a
//! grid. They round slightly differently in rare cases, and vanilla's caches mix the two, so
//! both are ported exactly.

use super::interval::{Interval, jclamp};
use super::providers::Whole;
use super::rand::{Positional, Random};
use super::volume::Volume;

const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
    [1, 1, 0],
    [0, -1, 1],
    [-1, 1, 0],
    [0, -1, -1],
];

/// `GRADIENT` as floats.
const GRADIENT_F: [[f32; 3]; 16] = {
    let mut out = [[0f32; 3]; 16];
    let mut i = 0;
    while i < 48 {
        out[i / 3][i % 3] = GRADIENT[i / 3][i % 3] as f32;
        i += 1;
    }
    out
};

#[inline]
fn grad_dot(hash: i32, x: f32, y: f32, z: f32) -> f32 {
    let g = GRADIENT[(hash & 15) as usize];
    g[0] as f32 * x + g[1] as f32 * y + g[2] as f32 * z
}

#[inline]
pub fn smoothstep(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

#[inline]
pub fn lerp(a: f32, p0: f32, p1: f32) -> f32 {
    p0 + a * (p1 - p0)
}

#[inline]
pub fn lerp_d(a: f64, p0: f64, p1: f64) -> f64 {
    p0 + a * (p1 - p0)
}

#[inline]
pub fn lerp2(a1: f32, a2: f32, x00: f32, x10: f32, x01: f32, x11: f32) -> f32 {
    lerp(a2, lerp(a1, x00, x10), lerp(a1, x01, x11))
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub fn lerp3(a1: f32, a2: f32, a3: f32, x000: f32, x100: f32, x010: f32, x110: f32, x001: f32, x101: f32, x011: f32, x111: f32) -> f32 {
    lerp(a3, lerp2(a1, a2, x000, x100, x010, x110), lerp2(a1, a2, x001, x101, x011, x111))
}

/// `Mth.floor(double)`.
#[inline]
pub fn floor(v: f64) -> i32 {
    // Same result as `v.floor() as i32` for every input (the cast saturates and maps NaN to
    // 0 either way), without the software `floor` call the baseline x86-64 target makes.
    let i = v as i32;
    if v < i as f64 { i.saturating_sub(1) } else { i }
}

/// `GradientNoise.wrap`: keeps coordinates in range so far-away terrain stays detailed.
#[inline]
fn wrap(x: f64) -> f64 {
    const HALF_ROUND_OFF: f64 = 16777215.999999998; // Math.nextDown(2^24)
    if (-HALF_ROUND_OFF..HALF_ROUND_OFF).contains(&x) { x } else { x - (x / 3.3554432E7 + 0.5).floor() * 3.3554432E7 }
}

/// One octave of gradient noise (`PerlinNoise`, or `SmearedPerlinNoise` when `fudge_y` is set).
#[derive(Clone, Debug)]
pub struct Perlin {
    perms: [u8; 256],
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    /// `SmearedPerlinNoise.fudgeYScale`; `None` for plain Perlin noise.
    fudge_y: Option<f64>,
}

impl Perlin {
    pub fn new(r: &mut Random) -> Self {
        Self::with_offset(r, 256.0, None)
    }

    pub fn smeared(r: &mut Random, fudge_y: f64) -> Self {
        Self::with_offset(r, 256.0, Some(fudge_y))
    }

    fn with_offset(r: &mut Random, scale: f64, fudge_y: Option<f64>) -> Self {
        let ox = r.next_double() * scale;
        let oy = r.next_double() * scale;
        let oz = r.next_double() * scale;
        let mut perms: [u8; 256] = std::array::from_fn(|i| i as u8);
        for i in 0..256 {
            let off = r.next_int_bound(256 - i as i32) as usize;
            perms.swap(i, off + i);
        }
        Self { perms, ox, oy, oz, fudge_y }
    }

    #[inline]
    fn p(&self, x: i32) -> i32 {
        self.perms[(x & 0xFF) as usize] as i32
    }

    pub fn range(&self) -> Interval {
        match self.fudge_y {
            None => Interval::symmetric(2.0),
            Some(f) => Interval::symmetric((f.abs() + 2.0) as f32),
        }
    }

    /// No value is further from 0 than this. A value is the mean of eight corners, weighted by
    /// the smoothstep of the place in the cube, and a corner gives at most the sum of the two
    /// largest distances to it along the axes. The most that comes to is 1.0364, and 1.5353
    /// when the height the corners see is anything below the one the weights use (smeared).
    /// `noise_stays_in_its_bound` goes over the cube.
    fn bound(&self) -> f32 {
        if self.fudge_y.is_none() { 1.04 } else { 1.56 }
    }

    pub fn get2(&self, x: f64, y: f64) -> f32 {
        self.get(wrap(x), 0.0, wrap(y))
    }

    pub fn get(&self, x0: f64, y0: f64, z0: f64) -> f32 {
        let x = wrap(x0) + self.ox;
        let y = wrap(y0) + self.oy;
        let z = wrap(z0) + self.oz;
        let fx = floor(x);
        let fy = floor(y);
        let fz = floor(z);
        let rx = (x - fx as f64) as f32;
        let rz = (z - fz as f64) as f32;
        match self.fudge_y {
            None => {
                let ry = (y - fy as f64) as f32;
                self.sample_and_lerp(fx, fy, fz, rx, ry, rz, ry)
            }
            Some(_) => {
                let ry = y - fy as f64;
                let fudged = (ry - self.fudge(y0, ry)) as f32;
                self.sample_and_lerp(fx, fy, fz, rx, fudged, rz, ry as f32)
            }
        }
    }

    #[inline]
    fn fudge(&self, original_y: f64, ry: f64) -> f64 {
        let scale = self.fudge_y.unwrap_or(1.0);
        let limit = if original_y >= 0.0 && original_y < ry { original_y } else { ry };
        floor(limit / scale + 1.0E-7f32 as f64) as f64 * scale
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn sample_and_lerp(&self, x: i32, y: i32, z: i32, rx: f32, ry: f32, rz: f32, ory: f32) -> f32 {
        let x0 = self.p(x);
        let x1 = self.p(x.wrapping_add(1));
        let xy00 = self.p(x0.wrapping_add(y));
        let xy01 = self.p(x0.wrapping_add(y).wrapping_add(1));
        let xy10 = self.p(x1.wrapping_add(y));
        let xy11 = self.p(x1.wrapping_add(y).wrapping_add(1));
        let d000 = grad_dot(self.p(xy00.wrapping_add(z)), rx, ry, rz);
        let d100 = grad_dot(self.p(xy10.wrapping_add(z)), rx - 1.0, ry, rz);
        let d010 = grad_dot(self.p(xy01.wrapping_add(z)), rx, ry - 1.0, rz);
        let d110 = grad_dot(self.p(xy11.wrapping_add(z)), rx - 1.0, ry - 1.0, rz);
        let d001 = grad_dot(self.p(xy00.wrapping_add(z).wrapping_add(1)), rx, ry, rz - 1.0);
        let d101 = grad_dot(self.p(xy10.wrapping_add(z).wrapping_add(1)), rx - 1.0, ry, rz - 1.0);
        let d011 = grad_dot(self.p(xy01.wrapping_add(z).wrapping_add(1)), rx, ry - 1.0, rz - 1.0);
        let d111 = grad_dot(self.p(xy11.wrapping_add(z).wrapping_add(1)), rx - 1.0, ry - 1.0, rz - 1.0);
        lerp3(smoothstep(rx), smoothstep(ory), smoothstep(rz), d000, d100, d010, d110, d001, d101, d011, d111)
    }

    /// Four corners of a noise cube for `add_to_volume`, those on one side along X. (Plain
    /// loops here and there: closures given to `array::map` are not always inlined, which
    /// took a fifth of all the time land is made in.)
    #[inline(always)]
    fn corners(&self, xy: i32, fz: i32, rx: f32, rz: f32, flat: &mut [f32; 4], up: &mut [f32; 4]) {
        let y0 = self.p(xy).wrapping_add(fz);
        let y1 = self.p(xy.wrapping_add(1)).wrapping_add(fz);
        let (h, z) = ([y0, y1, y0.wrapping_add(1), y1.wrapping_add(1)], [rz, rz, rz - 1.0, rz - 1.0]);
        for i in 0..4 {
            let g = &GRADIENT_F[(self.p(h[i]) & 15) as usize];
            flat[i] = g[0] * rx + g[2] * z[i];
            up[i] = g[1];
        }
    }

    /// The noise at every point of a grid, times `amplitude`, added to `buf`. What depends on
    /// a point's Z or Y alone is worked out once for the whole grid (`along`), and the eight
    /// corners of a noise cube are blended four at a time.
    fn add_to_volume(&self, buf: &mut [f32], vol: &Volume, xz_scale: f64, y_scale: f64, amplitude: f32, along: &mut Along) {
        along.z.clear();
        along.z.extend((0..vol.size_z).map(|iz| {
            let z = wrap(vol.block_z(iz) as f64 * xz_scale) + self.oz;
            let fz = floor(z);
            let rz = (z - fz as f64) as f32;
            (fz, rz, smoothstep(rz))
        }));
        along.y.clear();
        along.y.extend((0..vol.size_y).map(|iy| {
            let original_y = vol.block_y(iy) as f64 * y_scale;
            let y = wrap(original_y) + self.oy;
            let fy = floor(y);
            match self.fudge_y {
                None => {
                    let ry = (y - fy as f64) as f32;
                    (fy, ry, smoothstep(ry))
                }
                Some(_) => {
                    let ry = y - fy as f64;
                    (fy, (ry - self.fudge(original_y, ry)) as f32, smoothstep(ry as f32))
                }
            }
        }));
        let mut columns = buf.chunks_exact_mut(vol.size_y as usize);
        for ix in 0..vol.size_x {
            let x = wrap(vol.block_x(ix) as f64 * xz_scale) + self.ox;
            let fx = floor(x);
            let rx = (x - fx as f64) as f32;
            let x0 = self.p(fx);
            let x1 = self.p(fx.wrapping_add(1));
            let ax = smoothstep(rx);
            for (&(fz, rz, az), column) in along.z.iter().zip(&mut columns) {
                // The corners at the lower X and at the higher one, each in the order
                // (y0, z0), (y1, z0), (y0, z1), (y1, z1): what the gradient gives along X and
                // Z, and its part along Y.
                let (mut low, mut low_y, mut high, mut high_y) = ([0f32; 4], [0f32; 4], [0f32; 4], [0f32; 4]);
                let mut last_fy = i32::MIN;
                for (&(fy, ry, ay), out) in along.y.iter().zip(column) {
                    if last_fy != fy {
                        self.corners(x0.wrapping_add(fy), fz, rx, rz, &mut low, &mut low_y);
                        self.corners(x1.wrapping_add(fy), fz, rx - 1.0, rz, &mut high, &mut high_y);
                        last_fy = fy;
                    }
                    let y = [ry, ry - 1.0, ry, ry - 1.0];
                    let mut across = [0f32; 4];
                    for i in 0..4 {
                        across[i] = lerp(ax, low[i] + low_y[i] * y[i], high[i] + high_y[i] * y[i]);
                    }
                    *out += amplitude * lerp(az, lerp(ay, across[0], across[1]), lerp(ay, across[2], across[3]));
                }
            }
        }
    }
}

/// What `Perlin::add_to_volume` works out once per grid: the cube, the place in it and its
/// smoothstep, along Z and along Y.
#[derive(Default)]
struct Along {
    z: Vec<(i32, f32, f32)>,
    y: Vec<(i32, f32, f32)>,
}

/// `SimplexNoise` (used by the End islands and biome temperature variation).
#[derive(Clone, Debug)]
pub struct Simplex {
    perms: [u8; 256],
    ox: f64,
    oy: f64,
    oz: f64,
}

impl Simplex {
    pub fn new(r: &mut Random) -> Self {
        Self::new_scaled(r, 256.0)
    }

    /// `SimplexNoise(random, discardNoiseOffset)`: offset scale 0 or 256.
    pub fn new_scaled(r: &mut Random, scale: f64) -> Self {
        let p = Perlin::with_offset(r, scale, None);
        Self { perms: p.perms, ox: p.ox, oy: p.oy, oz: p.oz }
    }

    #[inline]
    fn p(&self, x: i32) -> i32 {
        self.perms[(x & 0xFF) as usize] as i32
    }

    fn corner(index: i32, x: f64, y: f64, z: f64, base: f64) -> f64 {
        let mut t0 = base - x * x - y * y - z * z;
        if t0 < 0.0 {
            0.0
        } else {
            t0 *= t0;
            let g = GRADIENT[index as usize];
            t0 * t0 * (g[0] as f64 * x + g[1] as f64 * y + g[2] as f64 * z)
        }
    }

    pub fn get2(&self, xin0: f64, yin0: f64) -> f32 {
        let sqrt3 = 3f64.sqrt();
        let f2 = 0.5 * (sqrt3 - 1.0);
        let g2 = (3.0 - sqrt3) / 6.0;
        let xin = xin0 + self.ox;
        let yin = yin0 + self.oy;
        let s = (xin + yin) * f2;
        let i = floor(xin + s);
        let j = floor(yin + s);
        let t = (i.wrapping_add(j)) as f64 * g2;
        let x0 = xin - (i as f64 - t);
        let y0 = yin - (j as f64 - t);
        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let x1 = x0 - i1 as f64 + g2;
        let y1 = y0 - j1 as f64 + g2;
        let x2 = x0 - 1.0 + 2.0 * g2;
        let y2 = y0 - 1.0 + 2.0 * g2;
        let ii = i & 0xFF;
        let jj = j & 0xFF;
        let gi0 = self.p(ii + self.p(jj)) % 12;
        let gi1 = self.p(ii + i1 + self.p(jj + j1)) % 12;
        let gi2 = self.p(ii + 1 + self.p(jj + 1)) % 12;
        let n0 = Self::corner(gi0, x0, y0, 0.0, 0.5);
        let n1 = Self::corner(gi1, x1, y1, 0.0, 0.5);
        let n2 = Self::corner(gi2, x2, y2, 0.0, 0.5);
        (70.0 * (n0 + n1 + n2)) as f32
    }

    pub fn get3(&self, xin0: f64, yin0: f64, zin0: f64) -> f32 {
        let xin = xin0 + self.ox;
        let yin = yin0 + self.oy;
        let zin = zin0 + self.oz;
        let s = (xin + yin + zin) * 0.3333333333333333;
        let i = floor(xin + s);
        let j = floor(yin + s);
        let k = floor(zin + s);
        let t = (i.wrapping_add(j).wrapping_add(k)) as f64 * 0.16666666666666666;
        let x0 = xin - (i as f64 - t);
        let y0 = yin - (j as f64 - t);
        let z0 = zin - (k as f64 - t);
        let (i1, j1, k1, i2, j2, k2) = if x0 >= y0 {
            if y0 >= z0 {
                (1, 0, 0, 1, 1, 0)
            } else if x0 >= z0 {
                (1, 0, 0, 1, 0, 1)
            } else {
                (0, 0, 1, 1, 0, 1)
            }
        } else if y0 < z0 {
            (0, 0, 1, 0, 1, 1)
        } else if x0 < z0 {
            (0, 1, 0, 0, 1, 1)
        } else {
            (0, 1, 0, 1, 1, 0)
        };
        let x1 = x0 - i1 as f64 + 0.16666666666666666;
        let y1 = y0 - j1 as f64 + 0.16666666666666666;
        let z1 = z0 - k1 as f64 + 0.16666666666666666;
        let x2 = x0 - i2 as f64 + 0.3333333333333333;
        let y2 = y0 - j2 as f64 + 0.3333333333333333;
        let z2 = z0 - k2 as f64 + 0.3333333333333333;
        let x3 = x0 - 1.0 + 0.5;
        let y3 = y0 - 1.0 + 0.5;
        let z3 = z0 - 1.0 + 0.5;
        let ii = i & 0xFF;
        let jj = j & 0xFF;
        let kk = k & 0xFF;
        let gi0 = self.p(ii + self.p(jj + self.p(kk))) % 12;
        let gi1 = self.p(ii + i1 + self.p(jj + j1 + self.p(kk + k1))) % 12;
        let gi2 = self.p(ii + i2 + self.p(jj + j2 + self.p(kk + k2))) % 12;
        let gi3 = self.p(ii + 1 + self.p(jj + 1 + self.p(kk + 1))) % 12;
        let n0 = Self::corner(gi0, x0, y0, z0, 0.6);
        let n1 = Self::corner(gi1, x1, y1, z1, 0.6);
        let n2 = Self::corner(gi2, x2, y2, z2, 0.6);
        let n3 = Self::corner(gi3, x3, y3, z3, 0.6);
        (32.0 * (n0 + n1 + n2 + n3)) as f32
    }
}

/// A sum of octaves (`NoiseStack`): what a `NormalNoise` turns into once seeded.
#[derive(Clone, Debug)]
pub struct NoiseStack {
    pub layers: Vec<(Perlin, f64, f32)>,
    range: Interval,
    bound: Interval,
    /// The octaves from the first on in eights, for `get`. What is left over is asked one by one.
    eights: Vec<Eight>,
}

/// The permutations of eight octaves as walks through them ask for them: of a coordinate and the next at once.
#[derive(Clone, Debug)]
struct Walks {
    /// The permutations, with the first one again at the end.
    perms: [[u8; 257]; 8],
    /// Which gradients a corner of a cube and the one behind it along Z have: four bits for each.
    ends: [[u8; 256]; 8],
}

impl Walks {
    /// Of up to eight octaves; the last one stands in for those that are not there.
    fn new(of: &[(Perlin, f64, f32)]) -> Self {
        let mut w = Self { perms: [[0; 257]; 8], ends: [[0; 256]; 8] };
        for i in 0..8 {
            let of = &of[i.min(of.len() - 1)].0;
            for at in 0..257 {
                w.perms[i][at as usize] = of.p(at) as u8;
            }
            for at in 0..256 {
                w.ends[i][at as usize] = (of.p(at) & 15 | (of.p(at + 1) & 15) << 4) as u8;
            }
        }
        w
    }

    /// What octave `i` says to a coordinate and to the next one.
    #[inline(always)]
    fn two(&self, i: usize, at: i32) -> [i32; 2] {
        let at = (at & 0xFF) as usize;
        [self.perms[i][at] as i32, self.perms[i][at + 1] as i32]
    }

    /// Which gradients the corners of a cube have (see `mix`). `x`: `two` of the cube's X.
    #[inline(always)]
    fn gradients(&self, i: usize, x: [i32; 2], y: i32, z: i32) -> u32 {
        let (low, high) = (self.two(i, x[0].wrapping_add(y)), self.two(i, x[1].wrapping_add(y)));
        let end = |of: i32| self.ends[i][(of.wrapping_add(z) & 0xFF) as usize] as u32;
        end(low[0]) | end(high[0]) << 8 | end(low[1]) << 16 | end(high[1]) << 24
    }
}

/// Eight octaves of plain noise with their numbers side by side: a point is asked of all of them at
/// once. Only the walks through the permutations are still made one by one. (AVX2's `gather` can
/// make those side by side as well, but is no faster.)
#[derive(Clone, Debug)]
struct Eight {
    freq: [f64; 8],
    /// Where each octave's own places start.
    from: [[f64; 8]; 3],
    amplitude: [f32; 8],
    /// The largest of `freq`.
    most: f64,
    walks: Walks,
}

/// From here on `wrap` moves a coordinate.
const FAR: f64 = 16777215.0;

impl Eight {
    /// Fewer octaves are as fast one by one.
    const FEWEST: usize = 6;

    /// Of up to eight octaves; the last one stands in for those that are not there.
    fn new(of: &[(Perlin, f64, f32)]) -> Self {
        let mut e = Self { freq: [0.0; 8], from: [[0.0; 8]; 3], amplitude: [0.0; 8], most: 0.0, walks: Walks::new(of) };
        for i in 0..8 {
            let (n, f, a) = &of[i.min(of.len() - 1)];
            (e.freq[i], e.amplitude[i]) = (*f, *a);
            (e.from[0][i], e.from[1][i], e.from[2][i]) = (n.ox, n.oy, n.oz);
            e.most = e.most.max(f.abs());
        }
        e
    }

    /// Whether a coordinate is one that no octave has to wrap.
    #[inline]
    fn reaches(&self, at: f64) -> bool {
        at.abs() * self.most < FAR
    }

    /// The octaves' values at a point, times their amplitudes. Each coordinate must be in reach.
    #[inline(always)]
    fn work_out(&self, point: [f64; 3]) -> [f32; 8] {
        let (mut cube, mut place) = ([[0i32; 8]; 3], [[0f32; 8]; 3]);
        for a in 0..3 {
            for i in 0..8 {
                let v = point[a] * self.freq[i] + self.from[a][i];
                // SAFETY: a number below `FAR` and one below 256 (`Perlin::with_offset`).
                let whole = unsafe { v.to_int_unchecked::<i32>() };
                let whole = whole - (v < whole as f64) as i32;
                cube[a][i] = whole;
                place[a][i] = (v - whole as f64) as f32;
            }
        }
        let mut hash = [0u32; 8];
        for i in 0..8 {
            hash[i] = self.walks.gradients(i, self.walks.two(i, cube[0][i]), cube[1][i], cube[2][i]);
        }
        let mut smooth = [[0f32; 8]; 3];
        for a in 0..3 {
            for i in 0..8 {
                smooth[a][i] = smoothstep(place[a][i]);
            }
        }
        mix(&hash, [&place[0], &place[1], &place[2]], [&smooth[0], &smooth[1], &smooth[2]], &self.amplitude)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn work_out_wide(&self, point: [f64; 3]) -> [f32; 8] {
        self.work_out(point)
    }

    #[inline]
    fn get(&self, point: [f64; 3]) -> [f32; 8] {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has it.
            return unsafe { self.work_out_wide(point) };
        }
        self.work_out(point)
    }
}

/// Eight octaves at a point: which gradients their corners have, where in its cube the point is along
/// each axis, and what weights that gives the corners (`smoothstep`). The gradients: four bits for each
/// corner, first those of the lowest one and the one behind it along Z, then those of the two next to
/// these along X, above these, and next to these and above.
#[inline(always)]
fn mix(hash: &[u32; 8], place: [&[f32; 8]; 3], smooth: [&[f32; 8]; 3], amplitude: &[f32; 8]) -> [f32; 8] {
    let mut out = [0f32; 8];
    // (One loop with all there is to do, without a branch: that is what compilers do side by side.
    // Loops in here would be unrolled first, and then it goes one by one.)
    for i in 0..8 {
        let (px, py, pz) = (place[0][i], place[1][i], place[2][i]);
        let at = |c: u32| {
            let h = hash[i] >> (8 * (c & 3) + 4 * (c >> 2));
            let x = (px - (c & 1) as f32).to_bits();
            let y = (py - (c >> 1 & 1) as f32).to_bits();
            let z = (pz - (c >> 2) as f32).to_bits();
            // `GRADIENT`: two of the three, each with its sign: X (or Y if `h & 8`), and Y (if not
            // `h & 12`), X (if `h & 13` is 12) or Z.
            let all = |bit: u32| 0u32.wrapping_sub(h >> bit & 1);
            let (b0, b2, b3) = (all(0), all(2), all(3));
            let (is_y, is_x) = (!(b2 | b3), b2 & b3 & !b0);
            let u = x & !b3 | y & b3;
            let v = y & is_y | x & is_x | z & !(is_y | is_x);
            f32::from_bits(u ^ h << 31) + f32::from_bits(v ^ (h & 2) << 30)
        };
        out[i] = amplitude[i] * lerp3(smooth[0][i], smooth[1][i], smooth[2][i], at(0), at(1), at(2), at(3), at(4), at(5), at(6), at(7));
    }
    out
}

/// Where eight octaves have a coordinate: the cube, the place in it (for the corners' distances)
/// and its smoothstep.
#[derive(Clone, Copy)]
struct Side {
    cube: [i32; 8],
    place: [f32; 8],
    smooth: [f32; 8],
}

/// The old blended noise: a noise that says how much of two others there is at a place. Mostly that
/// is all of the one or all of the other, so only the one is worked out.
///
/// It takes 40 octaves, so many that it is most of the noise there is in land. Its octaves are as fine
/// as blocks: from one sample of a grid to the next nearly each is in another cube, and a column has
/// nothing to share. So a grid is worked out point by point, eight octaves at a time, which leaves
/// out the points nobody needs.
#[derive(Debug)]
pub struct Blended {
    main: (NoiseStack, Vec<Walks>),
    low: (NoiseStack, Vec<Walks>),
    high: (NoiseStack, Vec<Walks>),
    /// By how much blocks are multiplied for the main one, along X and Z and along Y; then for the others.
    main_scale: [f64; 2],
    scale: [f64; 2],
}

impl Blended {
    /// `BlendedNoise`, as a density function says it.
    pub fn new(r: &mut Random, xz_scale: f64, y_scale: f64, xz_factor: f64, y_factor: f64, smear: f64) -> Self {
        let xz = 684.412 * xz_scale;
        let y = 684.412 * y_scale;
        let limit_smear = y * smear;
        let main_smear = limit_smear / y_factor;
        let low = blended_fbm(r, -15, limit_smear, 0.99998474f32 as f64);
        let high = blended_fbm(r, -15, limit_smear, 0.99998474f32 as f64);
        let main = blended_fbm(r, -7, main_smear, 12.75);
        let [main, low, high] = [main, low, high].map(|of| {
            assert!(of.layers.len() % 8 == 0);
            let walks = of.layers.chunks_exact(8).map(Walks::new).collect();
            (of, walks)
        });
        Self { main, low, high, main_scale: [xz / xz_factor, y / y_factor], scale: [xz, y] }
    }

    /// No value is outside this.
    pub fn bound(&self) -> Interval {
        Interval::encapsulating([self.low.0.bound(), self.high.0.bound()])
    }

    /// How much there is of the higher one.
    #[inline(always)]
    fn share(main: f32) -> f32 {
        jclamp(main + 0.5, 0.0, 1.0)
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> f32 {
        let at = |of: &(NoiseStack, Vec<Walks>), [xz, ys]: [f64; 2]| of.0.get(x as f64 * xz, y as f64 * ys, z as f64 * xz);
        let share = Self::share(at(&self.main, self.main_scale));
        if share == 0.0 {
            at(&self.low, self.scale)
        } else if share == 1.0 {
            at(&self.high, self.scale)
        } else {
            let low = at(&self.low, self.scale);
            lerp(share, low, at(&self.high, self.scale))
        }
    }

    /// Adds the noise to each value of a grid. With `enough`, all sums from there on up are the same to
    /// whoever asks: where a value is so high that no noise brings it below that, it gets the least
    /// there can be of it.
    pub fn add_to_volume(&self, buf: &mut [f32], vol: &Volume, enough: Option<f32>) {
        let least = self.bound().min;
        // (The margin is far more than a sum is rounded by.)
        let enough = enough.map_or(f32::INFINITY, |e| e + 1e-3);
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has it.
            return unsafe { self.add_wide(buf, vol, least, enough) };
        }
        self.add(buf, vol, least, enough);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn add_wide(&self, buf: &mut [f32], vol: &Volume, least: f32, enough: f32) {
        self.add(buf, vol, least, enough);
    }

    #[inline(always)]
    fn add(&self, buf: &mut [f32], vol: &Volume, least: f32, enough: f32) {
        // Mostly one of the two is not asked for, or nothing at all.
        let part = |of, scale| Part { of, scale, sides: None };
        let (mut main, mut low, mut high) = (part(&self.main, self.main_scale), part(&self.low, self.scale), part(&self.high, self.scale));
        for (column, values) in buf.chunks_exact_mut(vol.size_y as usize).enumerate() {
            let (x, z) = (column / vol.size_z as usize, column % vol.size_z as usize);
            for (y, v) in values.iter_mut().enumerate() {
                if *v + least >= enough {
                    *v += least;
                    continue;
                }
                let share = Self::share(main.at(vol, x, y, z));
                *v += if share == 0.0 {
                    low.at(vol, x, y, z)
                } else if share == 1.0 {
                    high.at(vol, x, y, z)
                } else {
                    let low = low.at(vol, x, y, z);
                    lerp(share, low, high.at(vol, x, y, z))
                };
            }
        }
    }
}

/// One of the three noises for a grid; its `Sides` are worked out when the first point asks for it.
struct Part<'a> {
    of: &'a (NoiseStack, Vec<Walks>),
    scale: [f64; 2],
    sides: Option<Sides>,
}

impl Part<'_> {
    #[inline(always)]
    fn at(&mut self, vol: &Volume, x: usize, y: usize, z: usize) -> f32 {
        self.sides.get_or_insert_with(|| Sides::new(self.of, vol, self.scale)).at(self.of, x, y, z)
    }
}

/// What the octaves of a stack have in common along the axes of a grid: for each coordinate all eights
/// one after the other.
struct Sides {
    /// Also what the permutations say to the lower X of the cube and to the higher one.
    x: Vec<(Side, [[i32; 2]; 8])>,
    y: Vec<Side>,
    z: Vec<Side>,
}

impl Sides {
    /// The places are those `Perlin::add_to_volume` has.
    fn new((of, walks): &(NoiseStack, Vec<Walks>), vol: &Volume, [xz_scale, y_scale]: [f64; 2]) -> Self {
        let sides = |n: i32, place: &dyn Fn(&Perlin, f64, i32) -> (i32, f32, f32)| {
            let mut all = Vec::with_capacity(n as usize * of.layers.len() / 8);
            for at in 0..n {
                for octaves in of.layers.chunks_exact(8) {
                    let mut s = Side { cube: [0; 8], place: [0.0; 8], smooth: [0.0; 8] };
                    for (i, (n, f, _)) in octaves.iter().enumerate() {
                        let (cube, place, weight) = place(n, *f, at);
                        (s.cube[i], s.place[i], s.smooth[i]) = (cube, place, smoothstep(weight));
                    }
                    all.push(s);
                }
            }
            all
        };
        let across = |block: i32, scale: f64, from: f64| {
            let at = wrap(block as f64 * scale) + from;
            let cube = floor(at);
            let place = (at - cube as f64) as f32;
            (cube, place, place)
        };
        let x = sides(vol.size_x, &|n, f, i| across(vol.block_x(i), xz_scale * f, n.ox));
        let z = sides(vol.size_z, &|n, f, i| across(vol.block_z(i), xz_scale * f, n.oz));
        let y = sides(vol.size_y, &|n, f, i| {
            let original_y = vol.block_y(i) as f64 * (y_scale * f);
            let y = wrap(original_y) + n.oy;
            let cube = floor(y);
            let at = y - cube as f64;
            (cube, (at - n.fudge_y.map_or(0.0, |_| n.fudge(original_y, at))) as f32, at as f32)
        });
        let x = x.into_iter().zip(walks.iter().cycle()).map(|(s, of)| (s, std::array::from_fn(|i| of.two(i, s.cube[i]))));
        Self { x: x.collect(), y, z }
    }

    /// The noise at a point of the grid.
    #[inline(always)]
    fn at(&self, (of, walks): &(NoiseStack, Vec<Walks>), x: usize, y: usize, z: usize) -> f32 {
        let n = walks.len();
        let mut sum = 0f32;
        for (e, (octaves, walks)) in of.layers.chunks_exact(8).zip(walks).enumerate() {
            let ((x, first), y, z) = (&self.x[x * n + e], &self.y[y * n + e], &self.z[z * n + e]);
            let (mut hash, mut amplitude) = ([0u32; 8], [0f32; 8]);
            for i in 0..8 {
                hash[i] = walks.gradients(i, first[i], y.cube[i], z.cube[i]);
                amplitude[i] = octaves[i].2;
            }
            for v in mix(&hash, [&x.place, &y.place, &z.place], [&x.smooth, &y.smooth, &z.smooth], &amplitude) {
                sum += v;
            }
        }
        sum
    }
}

impl NoiseStack {
    pub fn new(layers: Vec<(Perlin, f64, f32)>) -> Self {
        let mut range = Interval::exact(0.0);
        for (n, _, amp) in &layers {
            range = Interval::add(range, Interval::mul(n.range(), Interval::exact(*amp)));
        }
        let bound = Interval::symmetric(layers.iter().map(|(n, _, amp)| n.bound() * amp.abs()).sum());
        let mut eights = Vec::new();
        if layers.iter().all(|(n, _, _)| n.fudge_y.is_none()) {
            eights.extend(layers.chunks(8).filter(|of| of.len() >= Eight::FEWEST).map(Eight::new));
        }
        Self { layers, range, bound, eights }
    }

    /// No value is outside this. Tighter than `range`, which is vanilla's and decides how
    /// formulas are compiled.
    pub fn bound(&self) -> Interval {
        self.bound
    }

    pub fn range(&self) -> Interval {
        self.range
    }

    pub fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut v = 0f32;
        let mut octaves = &self.layers[..];
        for e in &self.eights {
            if !e.reaches(x) || !e.reaches(y) || !e.reaches(z) {
                break;
            }
            let (of, rest) = octaves.split_at(octaves.len().min(8));
            for v_of in &e.get([x, y, z])[..of.len()] {
                v += v_of;
            }
            octaves = rest;
        }
        for (n, f, a) in octaves {
            v += *a * n.get(x * f, y * f, z * f);
        }
        v
    }

    pub fn get2(&self, x: f64, y: f64) -> f32 {
        let mut v = 0f32;
        for (n, f, a) in &self.layers {
            v += *a * n.get2(x * f, y * f);
        }
        v
    }

    pub fn add_to_volume(&self, buf: &mut [f32], vol: &Volume, xz_scale: f64, y_scale: f64, amplitude: f32) {
        // (With few columns most of a layer would be worked out for nobody.)
        if vol.size_x * vol.size_z >= 8 && self.layers.iter().all(|(n, _, _)| n.fudge_y.is_none()) {
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("avx2") {
                // SAFETY: the processor has it.
                return unsafe { self.add_layers_wide(buf, vol, xz_scale, y_scale, amplitude) };
            }
            return self.add_layers(buf, vol, xz_scale, y_scale, amplitude);
        }
        let mut along = Along::default();
        for (n, f, a) in &self.layers {
            n.add_to_volume(buf, vol, xz_scale * f, y_scale * f, amplitude * a, &mut along);
        }
    }
}

// The noise of a grid by layers: all columns' values at one height side by side.

/// How many columns are worked out side by side, and how many places along one axis.
const COLUMNS: usize = 16;
const PLACES: usize = 8;

/// The corners' gradients along X, Y and Z (`GRADIENT` plus 1), two bits for each of the 16. (Shifting
/// by many numbers at once is quick, looking them up in a table is not.)
const GRADIENT_BITS: [u32; 3] = {
    let mut out = [0; 3];
    let mut i = 0;
    while i < 48 {
        out[i % 3] |= ((GRADIENT[i / 3][i % 3] + 1) as u32) << (i / 3 * 2);
        i += 1;
    }
    out
};

/// Places one after the other along an axis: the cube each is in, where in it, and the smoothstep of that.
struct Places {
    cube: [i32; PLACES],
    within: [f32; PLACES],
    smooth: [f32; PLACES],
}

impl Places {
    /// (There are always as many, also when nobody asks for the last ones.)
    #[inline(always)]
    fn new(first: i32, step: i32, scale: f64, offset: f64) -> Self {
        let mut at = [0f64; PLACES];
        for i in 0..PLACES {
            at[i] = first.wrapping_add((i as i32).wrapping_mul(step)) as f64 * scale;
        }
        // Hardly any land is so far out that `wrap` changes a thing.
        let mut near = true;
        for v in at {
            near &= v.abs() < 16777215.0;
        }
        if !near {
            for v in &mut at {
                *v = wrap(*v);
            }
        }
        let mut out = Self { cube: [0; PLACES], within: [0.0; PLACES], smooth: [0.0; PLACES] };
        for i in 0..PLACES {
            at[i] += offset;
        }
        for i in 0..PLACES {
            let whole = at[i] as i32;
            out.cube[i] = whole - (at[i] < whole as f64) as i32;
        }
        for i in 0..PLACES {
            out.within[i] = (at[i] - out.cube[i] as f64) as f32;
        }
        for i in 0..PLACES {
            out.smooth[i] = smoothstep(out.within[i]);
        }
        out
    }
}

/// A value for each column.
type Layer = [f32; COLUMNS];

impl NoiseStack {
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn add_layers_wide(&self, buf: &mut [f32], vol: &Volume, xz_scale: f64, y_scale: f64, amplitude: f32) {
        self.add_layers(buf, vol, xz_scale, y_scale, amplitude);
    }

    /// `add_to_volume` for plain octaves, up to `COLUMNS` columns at a time.
    #[inline(always)]
    fn add_layers(&self, buf: &mut [f32], vol: &Volume, xz_scale: f64, y_scale: f64, amplitude: f32) {
        let (size_x, size_y, size_z) = (vol.size_x as usize, vol.size_y as usize, vol.size_z as usize);
        let deep = size_z.min(PLACES);
        let wide = (COLUMNS / deep).min(PLACES);
        let mut layers: Vec<Layer> = vec![[0.0; COLUMNS]; size_y];
        let mut corners = [[[0.0; COLUMNS]; 8]; 2];
        for x in (0..size_x).step_by(wide) {
            for z in (0..size_z).step_by(deep) {
                let (wide, deep) = (wide.min(size_x - x), deep.min(size_z - z));
                let part = Volume { size_x: wide as i32, size_z: deep as i32, min_x: vol.block_x(x as i32), min_z: vol.block_z(z as i32), ..*vol };
                let columns = (x..x + wide).flat_map(|x| (z..z + deep).map(move |z| (x * size_z + z) * size_y));
                for (i, from) in columns.clone().enumerate() {
                    for (layer, v) in layers.iter_mut().zip(&buf[from..from + size_y]) {
                        layer[i] = *v;
                    }
                }
                for (n, f, a) in &self.layers {
                    n.add_to_layers(&mut layers, &mut corners, &part, xz_scale * f, y_scale * f, amplitude * a);
                }
                for (i, from) in columns.enumerate() {
                    for (layer, v) in layers.iter().zip(&mut buf[from..from + size_y]) {
                        *v = layer[i];
                    }
                }
            }
        }
    }
}

impl Perlin {
    /// The noise at every point of a grid, times `amplitude`, added to its layers from the lowest up. To the
    /// last bit what `add_to_volume` adds.
    #[inline(always)]
    fn add_to_layers(&self, layers: &mut [Layer], corners: &mut [[Layer; 8]; 2], vol: &Volume, xz_scale: f64, y_scale: f64, amplitude: f32) {
        let along_x = Places::new(vol.min_x, vol.step_x, xz_scale, self.ox);
        let along_z = Places::new(vol.min_z, vol.step_z, xz_scale, self.oz);
        let (wide, deep) = (vol.size_x as usize, vol.size_z as usize);
        // Of each column: the way to the cube's lower side along X, to the higher one, and the same along Z.
        let (mut xs, mut zs) = ([[0f32; COLUMNS]; 2], [[0f32; COLUMNS]; 2]);
        let (mut ax, mut az) = ([0f32; COLUMNS], [0f32; COLUMNS]);
        for x in 0..wide {
            for z in 0..deep {
                let i = x * deep + z;
                (xs[0][i], ax[i]) = (along_x.within[x], along_x.smooth[x]);
                (zs[0][i], az[i]) = (along_z.within[z], along_z.smooth[z]);
            }
        }
        for i in 0..COLUMNS {
            xs[1][i] = xs[0][i] - 1.0;
            zs[1][i] = zs[0][i] - 1.0;
        }
        // Of the eight corners of each column's cube: what the gradient gives along X and Z, and its part
        // along Y. In the order of `corners`, first those at the lower X.
        let [flat, up] = corners;
        let mut last = None;
        for (part, layers) in layers.chunks_mut(PLACES).enumerate() {
            let along_y = Places::new(vol.block_y((part * PLACES) as i32), vol.step_y, y_scale, self.oy);
            for (y, layer) in layers.iter_mut().enumerate() {
                let (cube, ry, ay) = (along_y.cube[y], along_y.within[y], along_y.smooth[y]);
                if last != Some(cube) {
                    last = Some(cube);
                    let hashes = self.hashes(&along_x.cube[..wide], cube, &along_z.cube[..deep]);
                    for corner in 0..8 {
                        let (x, z) = (&xs[corner / 4], &zs[corner / 2 % 2]);
                        let (hashes, flat, up) = (&hashes[corner], &mut flat[corner], &mut up[corner]);
                        for i in 0..COLUMNS {
                            let shift = (hashes[i] as u32 & 15) * 2;
                            let along = |bits: u32| (bits.wrapping_shr(shift) & 3) as f32 - 1.0;
                            flat[i] = along(GRADIENT_BITS[0]) * x[i] + along(GRADIENT_BITS[2]) * z[i];
                            up[i] = along(GRADIENT_BITS[1]);
                        }
                    }
                }
                let below = ry - 1.0;
                let ([f0, f1, f2, f3, f4, f5, f6, f7], [u0, u1, u2, u3, u4, u5, u6, u7]) = (&*flat, &*up);
                for i in 0..COLUMNS {
                    let across0 = lerp(ax[i], f0[i] + u0[i] * ry, f4[i] + u4[i] * ry);
                    let across1 = lerp(ax[i], f1[i] + u1[i] * below, f5[i] + u5[i] * below);
                    let across2 = lerp(ax[i], f2[i] + u2[i] * ry, f6[i] + u6[i] * ry);
                    let across3 = lerp(ax[i], f3[i] + u3[i] * below, f7[i] + u7[i] * below);
                    layer[i] += amplitude * lerp(az[i], lerp(ay, across0, across1), lerp(ay, across2, across3));
                }
            }
        }
    }

    /// What the permutations say to the eight corners of each column's cube, in the order of `corners`, first
    /// those at the lower X.
    #[inline]
    fn hashes(&self, cubes_x: &[i32], cube_y: i32, cubes_z: &[i32]) -> [[u8; COLUMNS]; 8] {
        let of = |i: u8| self.perms[i as usize];
        let mut out = [[0; COLUMNS]; 8];
        // Often one cube holds all columns.
        let (last_x, last_z) = (cubes_x.len() - 1, cubes_z.len() - 1);
        if last_x + last_z > 0 && cubes_x[0] == cubes_x[last_x] && cubes_z[0] == cubes_z[last_z] {
            let one = self.hashes(&cubes_x[..1], cube_y, &cubes_z[..1]);
            for (out, one) in out.iter_mut().zip(one) {
                *out = [one[0]; COLUMNS];
            }
            return out;
        }
        let [low00, low10, low01, low11, high00, high10, high01, high11] = &mut out;
        for (x, &cube_x) in cubes_x.iter().enumerate() {
            let (low, high) = (of(cube_x as u8).wrapping_add(cube_y as u8), of((cube_x as u8).wrapping_add(1)).wrapping_add(cube_y as u8));
            let (low0, low1, high0, high1) = (of(low), of(low.wrapping_add(1)), of(high), of(high.wrapping_add(1)));
            for (z, &cube_z) in cubes_z.iter().enumerate() {
                let i = (x * cubes_z.len() + z) % COLUMNS;
                let z = cube_z as u8;
                (low00[i], low10[i], high00[i], high10[i]) = (of(low0.wrapping_add(z)), of(low1.wrapping_add(z)), of(high0.wrapping_add(z)), of(high1.wrapping_add(z)));
                let z = z.wrapping_add(1);
                (low01[i], low11[i], high01[i], high11[i]) = (of(low0.wrapping_add(z)), of(low1.wrapping_add(z)), of(high0.wrapping_add(z)), of(high1.wrapping_add(z)));
            }
        }
        out
    }
}

/// `NoiseStack::get` for blocks one below the other, to the last bit: what an octave needs of
/// a column, and of the noise cube the last block was in, is kept for the next block.
#[derive(Clone, Default)]
pub struct ColumnNoise {
    /// The column it is about; None before the first.
    at: Option<(i32, i32)>,
    octaves: Vec<ColumnOctave>,
}

/// How many heights `ColumnNoise::run` works out at a time.
const MANY: usize = 32;

/// One octave of a `ColumnNoise`. Corners are in the order of `lerp3`: along X first, then Y,
/// then Z.
#[derive(Clone)]
struct ColumnOctave {
    /// What the permutations say to the cube's lower X and to the higher one.
    across: [i32; 2],
    fz: i32,
    rx: f32,
    rz: f32,
    /// Smoothstep of the place in the cube.
    ax: f32,
    az: f32,
    /// The cube along Y the corners are of; None before the first.
    fy: Option<i32>,
    /// A corner's gradient times the distance to it along X, its part along Y, and that along
    /// Z times the distance.
    dx: [f32; 8],
    gy: [f32; 8],
    dz: [f32; 8],
}

impl ColumnNoise {
    pub fn get(&mut self, of: &NoiseStack, x: i32, y: i32, z: i32) -> f32 {
        if of.layers.iter().any(|(n, _, _)| n.fudge_y.is_some()) {
            return of.get(x as f64, y as f64, z as f64);
        }
        self.go_to(of, x, z);
        let mut v = 0f32;
        for ((n, f, a), o) in of.layers.iter().zip(&mut self.octaves) {
            v += *a * o.get(n, y as f64 * f);
        }
        v
    }

    /// `get` for all the blocks from `low` up that `out` has room for.
    pub fn run(&mut self, of: &NoiseStack, x: i32, low: i32, z: i32, out: &mut [f32]) {
        if of.layers.iter().any(|(n, _, _)| n.fudge_y.is_some()) {
            for (v, y) in out.iter_mut().zip(low..) {
                *v = of.get(x as f64, y as f64, z as f64);
            }
            return;
        }
        // (So few are quicker one by one.)
        if out.len() < 4 {
            for (v, y) in out.iter_mut().zip(low..) {
                *v = self.get(of, x, y, z);
            }
            return;
        }
        self.go_to(of, x, z);
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has it.
            return unsafe { self.add_wide(of, low, out) };
        }
        self.add(of, low, out);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn add_wide(&mut self, of: &NoiseStack, low: i32, out: &mut [f32]) {
        self.add(of, low, out);
    }

    #[inline(always)]
    fn add(&mut self, of: &NoiseStack, low: i32, out: &mut [f32]) {
        for (out, low) in out.chunks_mut(MANY).zip((low..).step_by(MANY)) {
            // (Of what is above the last one, nobody asks for the noise.)
            let mut sums = [0f32; MANY];
            for ((n, f, a), o) in of.layers.iter().zip(&mut self.octaves) {
                o.add_many(n, *f, *a, low, out.len(), &mut sums);
            }
            out.copy_from_slice(&sums[..out.len()]);
        }
    }

    fn go_to(&mut self, of: &NoiseStack, x: i32, z: i32) {
        if self.at != Some((x, z)) {
            self.at = Some((x, z));
            self.octaves.clear();
            self.octaves.extend(of.layers.iter().map(|(n, f, _)| {
                let (x, z) = (wrap(x as f64 * f) + n.ox, wrap(z as f64 * f) + n.oz);
                let (fx, fz) = (floor(x), floor(z));
                let (rx, rz) = ((x - fx as f64) as f32, (z - fz as f64) as f32);
                ColumnOctave { across: [n.p(fx), n.p(fx.wrapping_add(1))], fz, rx, rz, ax: smoothstep(rx), az: smoothstep(rz), fy: None, dx: [0.0; 8], gy: [0.0; 8], dz: [0.0; 8] }
            }));
        }
    }
}

impl ColumnOctave {
    fn get(&mut self, n: &Perlin, y: f64) -> f32 {
        let y = wrap(y) + n.oy;
        let fy = floor(y);
        self.enter(n, fy);
        self.at((y - fy as f64) as f32)
    }

    /// `amplitude` times the noise added to `sums`, for `many` blocks from `low` up, eight at a time.
    #[inline(always)]
    fn add_many(&mut self, n: &Perlin, scale: f64, amplitude: f32, low: i32, many: usize, sums: &mut [f32; MANY]) {
        // First the places of all: what was written in halves a moment ago is slow to read as a whole.
        let (mut cubes, mut within) = ([0i32; MANY], [0f32; MANY]);
        // No coordinate is one that has to be wrapped.
        let near = (low as f64 * scale).abs().max((low as f64 + MANY as f64) * scale.abs()) < FAR;
        if near {
            for i in 0..many.next_multiple_of(8).min(MANY) {
                let y = (low + i as i32) as f64 * scale + n.oy;
                // SAFETY: a number below `FAR` and one below 256 (`Perlin::with_offset`).
                let fy = unsafe { y.to_int_unchecked::<i32>() };
                let fy = fy - (y < fy as f64) as i32;
                (cubes[i], within[i]) = (fy, (y - fy as f64) as f32);
            }
        } else {
            for i in 0..many {
                let y = wrap((low + i as i32) as f64 * scale) + n.oy;
                let fy = floor(y);
                (cubes[i], within[i]) = (fy, (y - fy as f64) as f32);
            }
        }
        let mut i = 0;
        while i < many {
            // An eight for each cube that has some of it.
            let (cube, eight) = (cubes[i], i / 8);
            self.enter(n, cube);
            self.blend(&within.as_chunks::<8>().0[eight], &cubes.as_chunks::<8>().0[eight], cube, amplitude, &mut sums.as_chunks_mut::<8>().0[eight]);
            i += 1;
            while i % 8 != 0 && cubes[i] == cube {
                i += 1;
            }
        }
    }

    /// `amplitude` times the noise at eight heights, added to `sums` where these are in the cube it is in.
    #[inline(always)]
    fn blend(&self, heights: &[f32; 8], cubes: &[i32; 8], cube: i32, amplitude: f32, sums: &mut [f32; 8]) {
        let (dx, gy, dz, ax, az) = (self.dx, self.gy, self.dz, self.ax, self.az);
        // (One loop with all there is to do: see `mix`.)
        for i in 0..8 {
            let ry = heights[i];
            let below = ry - 1.0;
            // (Added in the order of `grad_dot`: another one rounds differently.)
            let corner = |c: usize, y: f32| dx[c] + gy[c] * y + dz[c];
            let v = lerp3(
                ax,
                smoothstep(ry),
                az,
                corner(0, ry),
                corner(1, ry),
                corner(2, below),
                corner(3, below),
                corner(4, ry),
                corner(5, ry),
                corner(6, below),
                corner(7, below),
            );
            sums[i] = if cubes[i] == cube { sums[i] + amplitude * v } else { sums[i] };
        }
    }

    /// Goes to the noise cube at a height.
    #[inline(always)]
    fn enter(&mut self, n: &Perlin, fy: i32) {
        if self.fy == Some(fy) {
            return;
        }
        // The corners at the bottom are those that were at the top of the cube below.
        if self.fy == Some(fy.wrapping_sub(1)) {
            for of in [&mut self.dx, &mut self.gy, &mut self.dz] {
                [of[0], of[1], of[4], of[5]] = [of[2], of[3], of[6], of[7]];
            }
        } else {
            self.corners(n, 0, fy);
        }
        self.corners(n, 2, fy.wrapping_add(1));
        self.fy = Some(fy);
    }

    /// Four corners of the cube: at the bottom (0) or at the top (2), which is at `y`.
    #[inline(always)]
    fn corners(&mut self, n: &Perlin, side: usize, y: i32) {
        for (cx, rx) in [self.rx, self.rx - 1.0].into_iter().enumerate() {
            let up = n.p(self.across[cx].wrapping_add(y)).wrapping_add(self.fz);
            for (cz, rz) in [self.rz, self.rz - 1.0].into_iter().enumerate() {
                let g = &GRADIENT_F[(n.p(up.wrapping_add(cz as i32)) & 15) as usize];
                let i = cx + side + cz * 4;
                (self.dx[i], self.gy[i], self.dz[i]) = (g[0] * rx, g[1], g[2] * rz);
            }
        }
    }

    /// The noise at a height in the cube.
    #[inline(always)]
    fn at(&self, ry: f32) -> f32 {
        let below = ry - 1.0;
        let dy = [ry, ry, below, below, ry, ry, below, below];
        let mut d = [0f32; 8];
        for i in 0..8 {
            // (Added in the order of `grad_dot`: another one rounds differently.)
            d[i] = self.dx[i] + self.gy[i] * dy[i] + self.dz[i];
        }
        lerp3(self.ax, smoothstep(ry), self.az, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7])
    }
}

// ---------------------------------------------------------------- NormalNoise

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Normalization {
    Disabled,
    Enabled,
    Legacy,
}

/// The parameters of a `NormalNoise` (the `worldgen/noise` registry).
#[derive(Clone, Debug)]
pub struct NormalNoise {
    pub base_amplitude: f64,
    pub base_octave: i32,
    pub octave_count: i32,
    pub normalize: Normalization,
    pub modifiers: Vec<f64>,
    /// (octave index, frequency, amplitude)
    octaves: Vec<(i32, f64, f64)>,
    normalization: f64,
    range: Interval,
}

/// Java's `DoubleStream.sum()` (compensated summation).
fn java_sum(values: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut comp, mut simple) = (0f64, 0f64, 0f64);
    for v in values {
        let tmp = v - comp;
        let velvel = sum + tmp;
        comp = (velvel - sum) - tmp;
        sum = velvel;
        simple += v;
    }
    let tmp = sum - comp;
    if tmp.is_nan() && simple.is_infinite() { simple } else { tmp }
}

impl NormalNoise {
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let base_amplitude = v.get("base_amplitude").and_then(|x| x.as_f64()).unwrap_or(1.0);
        let base_octave = v.get("base_octave")?.whole()? as i32;
        let octave_count = v.get("octave_count").and_then(|x| x.whole()).unwrap_or(1) as i32;
        let normalize = match v.get("normalize") {
            None => Normalization::Enabled,
            Some(serde_json::Value::Bool(b)) => {
                if *b {
                    Normalization::Enabled
                } else {
                    Normalization::Disabled
                }
            }
            Some(_) => Normalization::Legacy,
        };
        let modifiers: Vec<f64> = v
            .get("amplitude_modifiers")
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_f64()).collect())
            .unwrap_or_default();
        // (What data packs may ask for is less: `land_format`.)
        if !(0..=1000).contains(&octave_count) || !modifiers.is_empty() && modifiers.len() < octave_count as usize {
            return None;
        }
        Some(Self::new(base_amplitude, base_octave, octave_count, normalize, modifiers))
    }

    pub fn new(base_amplitude: f64, base_octave: i32, octave_count: i32, normalize: Normalization, modifiers: Vec<f64>) -> Self {
        let octaves = build_octaves(base_octave, base_amplitude, octave_count, normalize != Normalization::Disabled, &modifiers);
        let mut target = java_sum(octaves.iter().map(|o| o.2.abs()));
        let mut factor = normalization_factor(target, &octaves);
        if normalize == Normalization::Legacy && factor != 0.0 {
            let parity = parity_normalization_factor(base_amplitude, octave_count, &modifiers);
            target *= parity / factor;
            factor = parity;
        }
        let range = Interval::symmetric((target * 0.3333333333333333 * 6.0) as f32);
        Self { base_amplitude, base_octave, octave_count, normalize, modifiers, octaves, normalization: factor, range }
    }

    /// `NormalNoise.createParity`.
    pub fn parity(first_octave: i32, amps: &[f64]) -> Self {
        let n = amps.len() as i32;
        let octaves = build_octaves(first_octave, 1.0, n, true, amps);
        let target = java_sum(octaves.iter().map(|o| o.2.abs()));
        let new_factor = normalization_factor(target, &octaves);
        let base = if new_factor == 0.0 { 1.0 } else { parity_normalization_factor(1.0, n, amps) / new_factor };
        let modifiers = if amps.iter().any(|&a| a != 1.0) { amps.to_vec() } else { Vec::new() };
        Self::new(base, first_octave, n, Normalization::Enabled, modifiers)
    }

    pub fn range(&self) -> Interval {
        self.range
    }

    /// `NormalNoise.create`.
    pub fn create(&self, r: &mut Random) -> NoiseStack {
        let first = r.fork_positional();
        let second = r.fork_positional();
        let mut layers = Vec::with_capacity(self.octaves.len() * 2);
        for &(index, freq, amp) in &self.octaves {
            let seed = format!("octave_{index}");
            let a = Perlin::new(&mut first.from_hash(&seed));
            let b = Perlin::new(&mut second.from_hash(&seed));
            let value = (self.normalization * amp) as f32;
            layers.push((a, freq, value));
            layers.push((b, freq * 1.0181268882175227, value));
        }
        NoiseStack::new(layers)
    }

    /// `NormalNoise.createForLegacyNetherBiome`.
    pub fn create_legacy_nether(&self, r: &mut Random) -> NoiseStack {
        let amps: Vec<f64> = if self.modifiers.is_empty() { vec![1.0; self.octave_count as usize] } else { self.modifiers.clone() };
        let first = legacy_fbm(r, self.base_octave, &amps);
        let second = legacy_fbm(r, self.base_octave, &amps);
        let value = (self.normalization * self.base_amplitude) as f32;
        let mut layers = Vec::new();
        for (n, f, a) in first {
            layers.push((n, f, a * value));
        }
        for (n, f, a) in second {
            layers.push((n, f * 1.0181268882175227, a * value));
        }
        NoiseStack::new(layers)
    }
}

fn amp_mod(m: &[f64], i: i32) -> f64 {
    if m.is_empty() { 1.0 } else { m[i as usize] }
}

fn build_octaves(base_octave: i32, base_amplitude: f64, count: i32, normalize: bool, m: &[f64]) -> Vec<(i32, f64, f64)> {
    let mut freq = 2f64.powi(base_octave);
    let mut amp = base_amplitude;
    if normalize {
        amp *= 0.5f64.powi(-(count - 1)) / (0.5f64.powi(-count) - 1.0);
    }
    let mut out = Vec::new();
    for i in 0..count {
        let am = amp_mod(m, i);
        if am != 0.0 {
            out.push((base_octave + i, freq, amp * am));
        }
        freq *= 2.0;
        amp *= 0.5;
    }
    out
}

fn normalization_factor(target: f64, octaves: &[(i32, f64, f64)]) -> f64 {
    let mut variance = 0.0;
    for o in octaves {
        let d = 0.2702247831245211 * o.2.abs();
        variance += d * d;
    }
    let dev = variance.sqrt();
    if dev == 0.0 {
        return 0.0;
    }
    let input_sum_dev = dev * 2f64.sqrt();
    target * 0.3333333333333333 / input_sum_dev
}

fn parity_normalization_factor(base_amplitude: f64, count: i32, m: &[f64]) -> f64 {
    let (mut lo, mut hi) = (i32::MAX, i32::MIN);
    for i in 0..count {
        if amp_mod(m, i) != 0.0 {
            lo = lo.min(i);
            hi = hi.max(i);
        }
    }
    let span = hi.wrapping_sub(lo);
    base_amplitude * 0.5 * 0.3333333333333333 / (0.1 * (1.0 + 1.0 / (span + 1) as f64))
}

/// `LegacyFbmInitializer.createForLegacyNetherBiome`: layers as (noise, frequency, amplitude).
fn legacy_fbm(r: &mut Random, first_octave: i32, amps: &[f64]) -> Vec<(Perlin, f64, f32)> {
    let octaves = amps.len() as i32;
    let zero = -first_octave;
    let mut levels: Vec<Option<Perlin>> = vec![None; octaves as usize];
    let zero_octave = Perlin::new(r);
    if zero >= 0 && zero < octaves && amps[zero as usize] != 0.0 {
        levels[zero as usize] = Some(zero_octave);
    }
    let mut i = zero - 1;
    while i >= 0 {
        if i < octaves && amps[i as usize] != 0.0 {
            levels[i as usize] = Some(Perlin::new(r));
        } else {
            r.consume(262);
        }
        i -= 1;
    }
    let mut factor = 2f64.powi(-zero);
    let mut value = 2f64.powi(octaves - 1) / (2f64.powi(octaves) - 1.0);
    let mut out = Vec::new();
    for (ix, n) in levels.into_iter().enumerate() {
        if let Some(n) = n {
            out.push((n, factor, (value * amps[ix]) as f32));
        }
        factor *= 2.0;
        value /= 2.0;
    }
    out
}

/// `BlendedNoise.createFbm`.
pub fn blended_fbm(r: &mut Random, first_octave: i32, smear_y: f64, mut value: f64) -> NoiseStack {
    let octaves = -first_octave + 1;
    let mut factor = 1.0;
    value /= 2f64.powi(octaves) - 1.0;
    let mut layers = Vec::new();
    for _ in 0..octaves {
        layers.push((Perlin::smeared(r, smear_y * factor), factor, value as f32));
        factor /= 2.0;
        value *= 2.0;
    }
    NoiseStack::new(layers)
}

/// `BlendedNoise.computeFbmRange`.
pub fn blended_fbm_range(first_octave: i32, smear_y: f64, mut value: f64) -> Interval {
    let octaves = -first_octave + 1;
    let mut factor = 1.0;
    value /= 2f64.powi(octaves) - 1.0;
    let mut range = Interval::exact(0.0);
    for _ in 0..octaves {
        let layer = Interval::symmetric(((smear_y * factor).abs() + 2.0) as f32);
        range = Interval::add(range, Interval::mul(layer, Interval::exact(value as f32)));
        factor /= 2.0;
        value *= 2.0;
    }
    range
}

/// `Noises.instantiate`: a registry noise seeded from the world's positional random.
pub fn instantiate(params: &NormalNoise, random: &Positional, id: &str) -> NoiseStack {
    params.create(&mut random.from_hash(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Octaves asked side by side give what they give one by one, near and far, however many.
    #[test]
    fn eight_octaves_are_the_same_noise() {
        let mut r = Random::xoroshiro(11);
        for many in 1..=19 {
            let of = NoiseStack::new((0..many).map(|i| (Perlin::new(&mut r), 0.004 * f64::from(1 << (i / 2)), 1.3 / (i + 1) as f32)).collect());
            assert_eq!(of.eights.len(), (many + 2) / 8);
            for i in 0..3000 {
                let far = [1.0, 1.0, 1.0, 400.0, 1e7][i % 5];
                let mut any = |most: f64| (r.next_double() - 0.5) * most * far;
                let (x, y, z) = (any(9000.0), any(800.0).round(), any(9000.0));
                let mut one_by_one = 0f32;
                for (n, f, a) in &of.layers {
                    one_by_one += *a * n.get(x * f, y * f, z * f);
                }
                assert_eq!(of.get(x, y, z).to_bits(), one_by_one.to_bits(), "{many} octaves at {x} {y} {z}");
            }
        }
        // What is no number is none in either way.
        let of = NoiseStack::new((0..8).map(|_| (Perlin::new(&mut r), 1.0, 1.0)).collect());
        assert!(of.get(f64::NAN, 0.0, 0.0).is_nan());
        assert!(of.get(0.0, f64::INFINITY, 0.0).is_nan());
    }

    /// The noise of a grid worked out by layers is what its octaves add point by point, near and far, for grids of
    /// all shapes and cubes of all sizes.
    #[test]
    fn layers_are_the_same_noise() {
        let mut r = Random::xoroshiro(17);
        for i in 0..1500 {
            let of = NoiseStack::new((0..1 + i % 3).map(|k| (Perlin::new(&mut r), f64::from(1 << k), 1.3 / (k + 1) as f32)).collect());
            let far = [300, 40_000, 29_999_000][i as usize % 3];
            let mut any = |most: i32| r.next_int_bound(2 * most) - most;
            let (min_x, min_y, min_z) = (any(far), any(400), any(far));
            let mut some = |from: &[i32]| from[r.next_int_bound(from.len() as i32) as usize];
            let vol = Volume {
                size_x: some(&[1, 2, 4, 5, 9, 17]),
                size_y: some(&[1, 3, 8, 9, 11, 49]),
                size_z: some(&[1, 3, 4, 5, 8, 16, 17]),
                min_x,
                min_y,
                min_z,
                step_x: some(&[1, 4]),
                step_y: some(&[1, 4, 8]),
                step_z: some(&[1, 4]),
            };
            // (Scales of 1 and more bring far land out of the reach of `wrap`.)
            let scales = [0.0009, 0.004, 0.03, 0.2, 1.0, 3.7];
            let (xz, y) = (scales[i as usize % 6], [scales[i as usize / 6 % 6], 0.0][(i % 7 == 0) as usize]);
            let before: Vec<f32> = (0..vol.size()).map(|_| r.next_float() * (i % 2) as f32).collect();
            let (mut layers, mut points) = (before.clone(), before.clone());
            of.add_layers(&mut layers, &vol, xz, y, 0.7);
            let mut along = Along::default();
            for (n, f, a) in &of.layers {
                n.add_to_volume(&mut points, &vol, xz * f, y * f, 0.7 * a, &mut along);
            }
            let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits());
            assert!(same(&layers, &points), "{vol:?} at scales {xz} {y}");
            // Whichever way it goes on this machine.
            let mut asked = before;
            of.add_to_volume(&mut asked, &vol, xz, y, 0.7);
            assert!(same(&asked, &points), "{vol:?} at scales {xz} {y}, asked as usual");
        }
        // What is no number is none here either.
        let of = NoiseStack::new(vec![(Perlin::new(&mut r), 1.0, 1.0)]);
        let mut b = vec![0f32; 16];
        of.add_to_volume(&mut b, &Volume::blocks(4, 1, 4, 5, 5, 5), f64::INFINITY, 1.0, 1.0);
        assert!(b.iter().all(|v| v.is_nan()));
    }

    /// The old blended noise of a grid is what vanilla gets from all three of its noises, octave by octave,
    /// near and far; and where it has no say it leaves out no more than it may.
    #[test]
    fn blended_noise_is_the_same_point_by_point() {
        let n = Blended::new(&mut Random::xoroshiro(3), 0.25, 0.125, 80.0, 160.0, 8.0);
        let mut r = Random::xoroshiro(5);
        let (mut mixed, mut spared) = (0, 0);
        for i in 0..60 {
            let far = [300, 40_000, 29_999_000][i % 3];
            let mut any = |most: i32| r.next_int_bound(2 * most) - most;
            let vol = Volume { size_x: 5, size_y: 17, size_z: 3, min_x: any(far), min_y: any(200), min_z: any(far), step_x: 4, step_y: [1, 8][i % 2], step_z: 4 };
            let of = |(s, _): &(NoiseStack, Vec<Walks>), [xz, y]: [f64; 2]| {
                let mut b = vec![0f32; vol.size()];
                s.add_to_volume(&mut b, &vol, xz, y, 1.0);
                b
            };
            let (main, low, high) = (of(&n.main, n.main_scale), of(&n.low, n.scale), of(&n.high, n.scale));
            let land: Vec<f32> = (0..vol.size()).map(|_| r.next_float() * 9.0 - 3.0).collect();
            let (mut all, mut some) = (land.clone(), land.clone());
            n.add_to_volume(&mut all, &vol, None);
            n.add_to_volume(&mut some, &vol, Some(2.0));
            for i in 0..vol.size() {
                let share = jclamp(main[i] + 0.5, 0.0, 1.0);
                mixed += (share > 0.0 && share < 1.0) as i32;
                let v = if share == 0.0 {
                    low[i]
                } else if share == 1.0 {
                    high[i]
                } else {
                    lerp(share, low[i], high[i])
                };
                assert!(n.bound().contains(v));
                assert_eq!(all[i].to_bits(), (land[i] + v).to_bits(), "{vol:?} at {i}");
                if some[i].to_bits() != all[i].to_bits() {
                    assert!(some[i] >= 2.0 && all[i] >= 2.0, "{} for {}", some[i], all[i]);
                    spared += 1;
                }
            }
        }
        assert!(mixed > 1000 && spared > 1000, "{mixed} {spared}");
    }

    /// Down columns and up again, near and far: `ColumnNoise` gives what `get` does, bit for bit.
    #[test]
    fn a_column_is_the_same_noise() {
        let mut r = Random::xoroshiro(7);
        let plain = NoiseStack::new((0..4).map(|i| (Perlin::new(&mut r), 0.03 * f64::from(1 << i), 1.0 / (1 << i) as f32)).collect());
        let smeared = NoiseStack::new(vec![(Perlin::smeared(&mut r, 8.0), 0.5, 1.0)]);
        for of in [plain, smeared] {
            let mut column = ColumnNoise::default();
            for (x, z) in [(0, 0), (0, 1), (-17, 300), (29_999_000, -29_999_000), (0, 0)] {
                for y in (-64..320).rev().chain([5, 6, 200, -64]) {
                    assert_eq!(column.get(&of, x, y, z).to_bits(), of.get(x as f64, y as f64, z as f64).to_bits(), "{x} {y} {z}");
                }
                for (low, many) in [(-64, 384), (7, 1), (-3, 13), (100, 0), (-60, 8)] {
                    let mut out = vec![9f32; many];
                    column.run(&of, x, low, z, &mut out);
                    for (v, y) in out.iter().zip(low..) {
                        assert_eq!(v.to_bits(), of.get(x as f64, y as f64, z as f64).to_bits(), "{x} {y} {z}");
                    }
                }
            }
        }
    }

    /// `Perlin::bound`, over the whole cube: the corners' largest dot products, weighted.
    #[test]
    fn noise_stays_in_its_bound() {
        // A value for the place (rx, rz) and the weights' height `ay`, with corners seen from `ry`.
        let most = |rx: f32, ay: f32, ry: f32, rz: f32| {
            let mut sum = 0.0;
            for i in 0..8 {
                let far = [i & 1, i >> 1 & 1, i >> 2].map(|c| c as f32);
                let d = [(rx - far[0]).abs(), (ry - far[1]).abs(), (rz - far[2]).abs()];
                let dot = d[0] + d[1] + d[2] - d[0].min(d[1]).min(d[2]);
                let w = |at: f32, far: f32| if far == 1.0 { smoothstep(at) } else { 1.0 - smoothstep(at) };
                sum += w(rx, far[0]) * w(ay, far[1]) * w(rz, far[2]) * dot;
            }
            sum
        };
        let (mut plain, mut smeared) = (0f32, 0f32);
        let at = |i: i32| i as f32 / 40.0;
        for x in 0..=40 {
            for z in 0..=40 {
                for y in 0..=40 {
                    plain = plain.max(most(at(x), at(y), at(y), at(z)));
                    for ry in 0..=y {
                        smeared = smeared.max(most(at(x), at(y), at(ry), at(z)));
                    }
                }
            }
        }
        assert!((1.03..1.038).contains(&plain) && (1.53..1.54).contains(&smeared), "{plain} {smeared}");
        // And real noises keep to it.
        let mut r = Random::legacy(5);
        for (n, bound) in [(Perlin::new(&mut r), 1.04), (Perlin::smeared(&mut r, 2.0), 1.56), (Perlin::smeared(&mut r, 0.1), 1.56)] {
            assert_eq!(n.bound(), bound);
            for i in 0..100_000 {
                let v = n.get(i as f64 * 0.137, i as f64 * -0.0713, i as f64 * 0.0919);
                assert!(v.abs() <= bound);
            }
        }
    }

    use crate::world::worldgen::rand::tests::dump;

    fn points() -> Vec<[i32; 3]> {
        let mut s: i64 = 12345;
        (0..200)
            .map(|_| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let x = ((s >> 40) as i32) % 20000;
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let y = (((s as u64) >> 40) % 384) as i32 - 64;
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let z = ((s >> 40) as i32) % 20000;
                [x, y, z]
            })
            .collect()
    }

    #[test]
    fn normal_noise_matches_vanilla() {
        let Some(d) = dump("noise.txt") else { return };
        let pf = Random::xoroshiro(12345).fork_positional();
        let pts = points();
        let vol = Volume { size_x: 3, size_y: 5, size_z: 2, min_x: -17, min_y: -64, min_z: 40, step_x: 4, step_y: 8, step_z: 4 };
        let mut i = 0;
        let mut checked = 0;
        while i < d.len() {
            let id = d[i].0.split(' ').nth(1).unwrap().to_string();
            let path = format!("worldgen/noise/{}", id.strip_prefix("minecraft:").unwrap());
            let params = NormalNoise::from_json(&crate::data::items::datapack_json(&path).expect(&path)).unwrap();
            let n = instantiate(&params, &pf, &id);
            for p in &pts {
                let got = format!("{:x}", n.get(p[0] as f64 * 0.25, p[1] as f64 * 0.5, p[2] as f64 * 0.25).to_bits());
                assert_eq!(got, d[i].1, "{id} point {p:?}");
                i += 1;
            }
            let mut buf = vec![0f32; vol.size()];
            n.add_to_volume(&mut buf, &vol, 0.25, 0.125, 1.0);
            for v in buf {
                assert_eq!(format!("{:x}", v.to_bits()), d[i].1, "{id} volume");
                i += 1;
            }
            checked += 1;
        }
        assert!(checked > 60, "{checked} noises");
    }
}
