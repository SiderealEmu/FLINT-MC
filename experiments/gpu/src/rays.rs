//! Another job for a GPU: which players can see which mobs, through the real land of
//! `gpu_export`. The same lines on one core and on the GPU, there and back within a tick.

use crate::gpu::Gpu;
use std::time::Instant;

struct Land {
    size: [i32; 3],
    bits: Vec<u32>,
}

impl Land {
    fn full(&self, p: [i32; 3]) -> bool {
        let i = (p[0] * self.size[2] + p[2]) * self.size[1] + p[1];
        self.bits[i as usize >> 5] >> (i & 31) & 1 != 0
    }

    /// The same steps as `clear` in rays.wgsl.
    fn clear(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        let (mut p, mut way, mut per, mut next, mut left) = ([0i32; 3], [0i32; 3], [0f32; 3], [0f32; 3], 0);
        for i in 0..3 {
            let d = b[i] - a[i];
            p[i] = a[i].floor() as i32;
            left += (b[i].floor() as i32 - p[i]).abs();
            way[i] = (d > 0.0) as i32 - (d < 0.0) as i32;
            per[i] = 1.0 / d.abs().max(1e-9);
            let into = a[i] - a[i].floor();
            next[i] = if d > 0.0 { 1.0 - into } else { into } * per[i];
        }
        while left > 0 {
            let i = if next[0] < next[1] && next[0] < next[2] { 0 } else if next[1] < next[2] { 1 } else { 2 };
            p[i] += way[i];
            next[i] += per[i];
            if p[i] < 0 || p[i] >= self.size[i] {
                return true;
            }
            if self.full(p) {
                return false;
            }
            left -= 1;
        }
        true
    }

    fn sees(&self, p: &[f32; 12]) -> bool {
        (0..8).any(|k| self.clear([p[0], p[1], p[2]], [p[4 + (k & 1) * 4], p[5 + (k >> 1 & 1) * 4], p[6 + (k >> 2) * 4]]))
    }
}

pub fn measure(gpu: &Gpu, n: i32, density: &[f32]) {
    let side = n * 16;
    let mut land = Land { size: [side, 384, side], bits: vec![0; (side * side * 12) as usize] };
    for (i, _) in density.iter().enumerate().filter(|(_, d)| **d > 0.0) {
        // (Chunk by chunk, each by x, z, then y.)
        let (c, r) = (i / (16 * 384 * 16), i % (16 * 384 * 16));
        let (y, z, x) = (r % 384, r / 384 % 16, r / 384 / 16);
        let at = ((c % n as usize * 16 + x) * side as usize + c / n as usize * 16 + z) * 384 + y;
        land.bits[at >> 5] |= 1 << (at & 31);
    }
    // Eyes stand on the land, mobs half on it and half in caves, up to 128 blocks away.
    let mut dice = 88172645463325252u64;
    let mut roll = |n: i32| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice >> 33) as i32 % n
    };
    let top = |x, z| (0..384).rev().find(|&y| land.full([x, y, z])).unwrap_or(0) + 1;
    let mut pairs: Vec<[f32; 12]> = Vec::new();
    while pairs.len() < 1 << 17 {
        let (x, z) = (roll(side), roll(side));
        let (u, w) = (x + roll(257) - 128, z + roll(257) - 128);
        if u < 1 || w < 1 || u >= side - 1 || w >= side - 1 {
            continue;
        }
        let up = top(u, w);
        let floor = match roll(2) {
            0 => up,
            _ => match (1..up - 4).filter(|&y| land.full([u, y - 1, w]) && !land.full([u, y, w]) && !land.full([u, y + 1, w])).last() {
                Some(y) => y,
                None => continue,
            },
        };
        let eye = [x as f32 + 0.5, top(x, z) as f32 + 1.62, z as f32 + 0.5];
        let (a, b, c) = (u as f32 + 0.5, floor as f32 + 0.05, w as f32 + 0.5);
        pairs.push([eye[0], eye[1], eye[2], 0.0, a - 0.3, b, c - 0.3, 0.0, a + 0.3, b + 1.8, c + 0.3, 0.0]);
    }
    let t = Instant::now();
    let want: Vec<bool> = pairs.iter().map(|p| land.sees(p)).collect();
    let cpu = t.elapsed().as_secs_f64() * 1e3;
    let seen = want.iter().filter(|s| **s).count();
    println!("who sees whom: {} pairs, {seen} see each other ({:.0}%); one core {cpu:.1} ms", pairs.len(), seen as f64 * 100.0 / pairs.len() as f64);
    let look = gpu.looker(&land.bits, pairs.len());
    for count in [1 << 10, 1 << 13, 1 << 15, 1 << 17] {
        let mut ms: Vec<f64> = Vec::new();
        let mut got = Vec::new();
        for _ in 0..15 {
            let t = Instant::now();
            got = look.run(gpu, [side, 384, side, count as i32], bytemuck::cast_slice(&pairs[..count]));
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        ms.sort_by(f64::total_cmp);
        let unlike = got.iter().zip(&want).filter(|(g, w)| (**g != 0) != **w).count();
        println!("  {count} pairs on the GPU, there and back: {:.2} ms (one core {:.2}), {unlike} answers differ", ms[7], cpu * count as f64 / pairs.len() as f64);
    }
}
