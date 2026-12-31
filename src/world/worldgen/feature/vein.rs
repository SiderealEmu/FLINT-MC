//! The shape of an ore vein: from where to where it goes in each column.
//!
//! Vanilla strings as many balls of random thickness along a short line as the vein's size says, and asks
//! of every block near each ball whether it is in it. Here a ball is looked at four columns at a time: how
//! high and how low it goes in each comes of one root, and only the lowest and the highest place of all
//! balls are kept. The numbers are vanilla's to the last bit: every step is done as it does it, only side
//! by side.

use super::super::mth;

/// Columns looked at together.
const WIDE: usize = 4;

/// What all veins of one size have in common.
pub struct Balls {
    /// Where on the line each ball is, from 0 to 1.
    along: Vec<f64>,
    /// How thick it may get there: a vein is thin at both ends.
    thick: Vec<f64>,
}

impl Balls {
    pub fn of(size: i32) -> Self {
        let step = |i: i32| i as f32 / size as f32;
        let thick = |i: i32| (mth::sin((std::f32::consts::PI * step(i)) as f64) + 1.0) as f64;
        Self { along: (0..size).map(|i| step(i) as f64).collect(), thick: (0..size).map(thick).collect() }
    }
}

/// The line a vein's balls are on: from where to where, along x, y and z.
#[derive(Clone, Copy)]
pub struct Line {
    pub x: [f64; 2],
    pub y: [f64; 2],
    pub z: [f64; 2],
}

/// The vein somebody looks at. (One for many veins, one after the other: its room is used again.)
#[derive(Default)]
pub struct Vein {
    /// How thick each ball is. Less than nothing: it is in another one.
    radius: Vec<f64>,
    max_radius: f64,
    /// Those that are not: how thick, and where on the line.
    left: Vec<(f64, f64)>,
    /// Of each column, along z first: the lowest and the highest block. Lowest above highest: there is none.
    low: Vec<f64>,
    high: Vec<f64>,
    /// The first column, and how many there are along x and z.
    from: [i32; 2],
    size: [usize; 2],
}

/// `f64::floor`. `HAS`: the processor can do it at once; else it would be a call for each number, so it is worked out
/// here, which is right for all that can be a place in a world.
#[inline(always)]
fn floor<const HAS: bool>(v: f64) -> f64 {
    if HAS {
        return v.floor();
    }
    // (So large that nothing behind the point is left.)
    const LARGE: f64 = 6755399441055744.0;
    let near = v + LARGE - LARGE;
    near - if near > v { 1.0 } else { 0.0 }
}

fn below(v: f64) -> i32 {
    crate::game::physics::Whole::below(v)
}

impl Vein {
    /// Rolls how thick the balls are.
    pub fn roll(&mut self, balls: &Balls, mut chance: impl FnMut() -> f64) {
        let size = balls.thick.len() as f64;
        self.max_radius = 0.0;
        self.radius.clear();
        for &thick in &balls.thick {
            let radius = (thick * (chance() * size / 16.0) + 1.0) / 2.0;
            self.max_radius = self.max_radius.max(radius);
            self.radius.push(radius);
        }
    }

    /// No block of it is outside of these, both included.
    pub fn reach(&self, [a, b]: [f64; 2]) -> [i32; 2] {
        // (A little more, for what is lost in rounding.)
        let far = self.max_radius + 1e-3;
        [below(a.min(b) - far), below(a.max(b) + far)]
    }

    /// Works out its columns, within the heights `lo` and `hi`.
    pub fn shape(&mut self, balls: &Balls, line: Line, lo: i32, hi: i32) {
        self.leave_out(line);
        self.left.resize(balls.along.len(), (0.0, 0.0));
        let mut n = 0;
        // (Without a jump, which no processor could foresee.)
        for (&radius, &t) in self.radius.iter().zip(&balls.along) {
            self.left[n] = (radius, t);
            n += (radius >= 0.0) as usize;
        }
        self.left.truncate(n);
        let (x, z) = (self.reach(line.x), self.reach(line.z));
        self.from = [x[0], z[0]];
        // (Four at a time go beyond its edge.)
        self.size = [(x[1] - x[0] + 1) as usize, (z[1] - z[0] + 1) as usize + WIDE];
        let n = self.size[0] * self.size[1];
        self.low.clear();
        self.low.resize(n, f64::INFINITY);
        self.high.clear();
        self.high.resize(n, f64::NEG_INFINITY);
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has it.
            return unsafe { self.lay_wide(line, lo, hi) };
        }
        self.lay::<{ !cfg!(target_arch = "x86_64") }>(line, lo, hi);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn lay_wide(&mut self, line: Line, lo: i32, hi: i32) {
        self.lay::<true>(line, lo, hi);
    }

    /// Its columns in the square from `from`, `side` blocks wide: where in it along x and z, the lowest and the highest
    /// block.
    pub fn columns_within(&self, from: [i32; 2], side: i32, mut each: impl FnMut(i32, i32, i32, i32)) {
        let within = |i: usize| {
            let first = (from[i] - self.from[i]).max(0);
            first..(from[i] + side - self.from[i]).min(self.size[i] as i32)
        };
        for x in within(0) {
            for z in within(1) {
                let i = x as usize * self.size[1] + z as usize;
                if self.low[i] <= self.high[i] {
                    each(self.from[0] + x - from[0], self.from[1] + z - from[1], self.low[i] as i32, self.high[i] as i32);
                }
            }
        }
    }

    /// The columns along x, each with those along z in it that have a block: where, the lowest, the highest.
    pub fn columns(&self) -> impl Iterator<Item = (i32, impl Iterator<Item = (i32, i32, i32)>)> {
        let [from_x, from_z] = self.from;
        let rows = self.low.chunks_exact(self.size[1]).zip(self.high.chunks_exact(self.size[1]));
        rows.enumerate().map(move |(x, (low, high))| {
            let there = low.iter().zip(high).enumerate().filter(|(_, (low, high))| low <= high);
            (from_x + x as i32, there.map(move |(z, (low, high))| (from_z + z as i32, *low as i32, *high as i32)))
        })
    }

    /// Leaves out the balls that are in others, in vanilla's order.
    fn leave_out(&mut self, Line { x, y, z }: Line) {
        let radius = &mut self.radius[..];
        let step = ((x[1] - x[0]).powi(2) + (y[1] - y[0]).powi(2) + (z[1] - z[0]).powi(2)).sqrt() / radius.len() as f64;
        // How far (squared) the next ones are, up to where even the thinnest is not in the thickest.
        let thinnest = radius.iter().fold(self.max_radius, |a, &r| a.min(r));
        let most = (self.max_radius - thinnest).powi(2) * (1.0 + 1e-9);
        let (mut far, mut n) = ([0f64; 64], 0);
        while n < far.len() {
            let d = (n + 1) as f64 * step;
            far[n] = d * d;
            if far[n] > most {
                break;
            }
            n += 1;
        }
        for i in 0..radius.len() {
            let (own, next) = radius[i..].split_first_mut().unwrap();
            if *own < 0.0 {
                continue;
            }
            for (other, far) in next.iter_mut().zip(&far[..n]) {
                let more = *own - *other;
                if *other > 0.0 && more * more > *far {
                    if more <= 0.0 {
                        *own = -1.0;
                        break;
                    }
                    *other = -1.0;
                }
            }
        }
    }

    /// (Many short loops instead of one: each becomes one or two instructions for all four. A loop that writes to
    /// both `low` and `high` goes one by one again, which takes half as long once more: measure what is changed here.)
    #[inline(always)]
    fn lay<const HAS: bool>(&mut self, Line { x, y, z }: Line, lo: i32, hi: i32) {
        let (lo, hi) = (lo as f64, hi as f64);
        let across = self.size[1];
        for &(radius, t) in &self.left {
            let (cx, cy, cz) = (mth::lerp(t, x[0], x[1]), mth::lerp(t, y[0], y[1]) - 0.5, mth::lerp(t, z[0], z[1]));
            let square = radius * radius;
            let (x0, x1) = (floor::<HAS>(cx - radius), floor::<HAS>(cx + radius));
            let (z0, z1) = (floor::<HAS>(cz - radius), floor::<HAS>(cz + radius));
            // (Those behind the ball's edge are too far from its middle.)
            let fours = (z1 - z0) as i32 as usize / WIDE + 1;
            let mut far_z = [[0f64; WIDE]; 4];
            for (n, far) in far_z[..fours].iter_mut().enumerate() {
                for i in 0..WIDE {
                    let d = z0 + (n * WIDE + i) as f64 + 0.5 - cz;
                    far[i] = d * d;
                }
            }
            let mut at = (x0 as i32 - self.from[0]) as usize * across + (z0 as i32 - self.from[1]) as usize;
            for row in 0..=(x1 - x0) as i32 {
                let d = x0 + row as f64 + 0.5 - cx;
                let left = square - d * d;
                let (low, high) = (&mut self.low[at..][..fours * WIDE], &mut self.high[at..][..fours * WIDE]);
                at += across;
                for ((low, high), far) in low.as_chunks_mut::<WIDE>().0.iter_mut().zip(high.as_chunks_mut::<WIDE>().0).zip(&far_z) {
                    let (mut a, mut b, mut some) = ([0f64; WIDE], [0f64; WIDE], [0u64; WIDE]);
                    for i in 0..WIDE {
                        // (No number where the ball does not reach. Nothing is less or more than that.)
                        let half = (left - far[i]).sqrt();
                        a[i] = floor::<HAS>(cy - half) + 1.0;
                        b[i] = -floor::<HAS>(-(cy + half)) - 1.0;
                    }
                    for i in 0..WIDE {
                        a[i] = if a[i] < lo { lo } else { a[i] };
                        b[i] = if b[i] > hi { hi } else { b[i] };
                    }
                    for i in 0..WIDE {
                        some[i] = if a[i] <= b[i] { u64::MAX } else { 0 };
                    }
                    for i in 0..WIDE {
                        a[i] = f64::from_bits(a[i].to_bits() | !some[i]);
                        b[i] = f64::from_bits(b[i].to_bits() | !some[i]);
                    }
                    for i in 0..WIDE {
                        low[i] = if a[i] < low[i] { a[i] } else { low[i] };
                    }
                    for i in 0..WIDE {
                        high[i] = if b[i] > high[i] { b[i] } else { high[i] };
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OreFeature.doPlace` up to the blocks, ball by ball and column by column.
    fn vanilla(size: usize, chance: &mut fastrand::Rng, Line { x, y, z }: Line, lo: i32, hi: i32) -> Vec<(i32, i32, i32, i32)> {
        let mut data = vec![[0f64; 4]; size];
        for (i, d) in data.iter_mut().enumerate() {
            let step = i as f32 / size as f32;
            let thick = chance.f64() * size as f64 / 16.0;
            let at = |v: [f64; 2]| mth::lerp(step as f64, v[0], v[1]);
            *d = [at(x), at(y), at(z), ((mth::sin((std::f32::consts::PI * step) as f64) + 1.0) as f64 * thick + 1.0) / 2.0];
        }
        for i in 0..size.saturating_sub(1) {
            for j in i + 1..size {
                if data[i][3] <= 0.0 || data[j][3] <= 0.0 {
                    continue;
                }
                let step = ((x[1] - x[0]).powi(2) + (y[1] - y[0]).powi(2) + (z[1] - z[0]).powi(2)).sqrt() / size as f64;
                let (far, more) = ((j - i) as f64 * step, data[i][3] - data[j][3]);
                if more * more > far * far {
                    data[if more > 0.0 { j } else { i }][3] = -1.0;
                }
            }
        }
        let mut all = std::collections::BTreeMap::new();
        for [cx, cy, cz, r] in data.into_iter().filter(|d| d[3] >= 0.0) {
            for bx in (cx - r).floor() as i32..=(cx + r).floor() as i32 {
                for bz in (cz - r).floor() as i32..=(cz + r).floor() as i32 {
                    let (dx, dz) = (bx as f64 + 0.5 - cx, bz as f64 + 0.5 - cz);
                    let left = r * r - dx * dx - dz * dz;
                    if left <= 0.0 {
                        continue;
                    }
                    let low = ((cy - 0.5 - left.sqrt()).floor() as i32 + 1).max(lo);
                    let high = ((cy - 0.5 + left.sqrt()).ceil() as i32 - 1).min(hi);
                    if low <= high {
                        let c = all.entry((bx, bz)).or_insert((low, high));
                        *c = (c.0.min(low), c.1.max(high));
                    }
                }
            }
        }
        all.into_iter().map(|((x, z), (low, high))| (x, z, low, high)).collect()
    }

    #[test]
    fn veins_have_vanillas_shape() {
        let mut rng = fastrand::Rng::with_seed(7);
        let mut vein = Vein::default();
        for n in 0..6000 {
            let size = n % 65;
            let half = size as f64 / 8.0;
            let (sin, cos) = (rng.f64() * std::f64::consts::PI).sin_cos();
            let mut middle = |far: i32| rng.i32(-far..far) as f64;
            let ([ox, oz], oy) = ([middle(60_000), middle(60_000)], middle(100));
            let line = Line { x: [ox + sin * half, ox - sin * half], y: [oy + rng.i32(-2..1) as f64, oy + rng.i32(-2..1) as f64], z: [oz + cos * half, oz - cos * half] };
            let mut again = rng.clone();
            let want = vanilla(size, &mut rng, line, -64, 80);
            let balls = Balls::of(size as i32);
            let all = |v: &Vein| v.columns().flat_map(|(x, row)| row.map(move |(z, low, high)| (x, z, low, high))).collect::<Vec<_>>();
            vein.roll(&balls, || again.f64());
            assert_eq!(again.get_seed(), rng.get_seed());
            vein.shape(&balls, line, -64, 80);
            assert_eq!(all(&vein), want, "vein {n}");
            // The same for a processor that can do less at once.
            (vein.low.fill(f64::INFINITY), vein.high.fill(f64::NEG_INFINITY));
            vein.lay::<false>(line, -64, 80);
            assert_eq!(all(&vein), want, "vein {n}, plain");
            let mut within = Vec::new();
            for (x, z) in (0..100).map(|i| (i % 10 - 5, i / 10 - 5)) {
                let from = [(ox as i32 >> 4) + x << 4, (oz as i32 >> 4) + z << 4];
                vein.columns_within(from, 16, |x, z, low, high| within.push((from[0] + x, from[1] + z, low, high)));
            }
            within.sort();
            assert_eq!(within, want, "vein {n}, by chunk");
            let (x, y, z) = (vein.reach(line.x), vein.reach(line.y), vein.reach(line.z));
            let within = |v: i32, [a, b]: [i32; 2]| (a..=b).contains(&v);
            assert!(want.iter().all(|&(bx, bz, low, high)| within(bx, x) && within(bz, z) && within(low, y) && within(high, y)), "vein {n}");
        }
    }
}
