//! Distant terrain on a GPU: an experiment, not part of the server.
//!
//! Takes the folder `gpu_export` (src/world/worldgen/gpu.rs) wrote: the compiled density
//! functions of a seed and the CPU's own values for a square of chunks. Turns the functions
//! into compute shaders, runs them, and says how many values are the CPU's to the bit and
//! how long it all took.
//!
//! flint-gpu-experiment FOLDER [exact|plain] [chunks a tile side]

mod formula;
mod gpu;
mod rays;

use formula::{Grid, Layer, Program, f32_of, f64_of, read};
use std::collections::HashMap;
use std::time::Instant;

fn floats(path: std::path::PathBuf) -> Vec<f32> {
    std::fs::read(path).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// How far apart two results are.
fn compare(name: &str, pairs: impl Iterator<Item = (f32, f32)>) {
    let (mut n, mut same, mut side, mut worst) = (0u64, 0u64, 0u64, 0f32);
    for (got, want) in pairs {
        n += 1;
        same += (got.to_bits() == want.to_bits() || got == want) as u64;
        side += ((got > 0.0) != (want > 0.0)) as u64;
        worst = if got.is_nan() { f32::NAN } else { worst.max((got - want).abs()) };
    }
    println!("{name}: {n} values, {} not the CPU's to the bit ({:.5}%), {side} on the other side of 0, furthest off {worst:e}", n - same, (n - same) as f64 * 100.0 / n as f64);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(&args[1]);
    let exact = args.get(2).is_none_or(|a| a == "exact");
    let side: i32 = args.get(3).map_or(8, |a| a.parse().unwrap());
    let all: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("functions.json")).unwrap()).unwrap();
    let noises = || -> Vec<Vec<Layer>> {
        let layer = |l: &serde_json::Value| Layer {
            perms: l["p"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect(),
            off: std::array::from_fn(|i| f64_of(&l["o"][i])),
            fudge: l["fudge"].as_str().map(|_| f64_of(&l["fudge"])),
            freq: f64_of(&l["f"]),
            amp: f32_of(&l["a"]),
        };
        all["noises"].as_array().unwrap().iter().map(|n| n.as_array().unwrap().iter().map(layer).collect()).collect()
    };
    let n = all["n"].as_i64().unwrap() as i32;
    let at = [all["at"][0].as_i64().unwrap() as i32, all["at"][1].as_i64().unwrap() as i32];
    let gpu = gpu::Gpu::new();
    println!("GPU: {} ({:?}, {:?}); rounding: {}; tiles of {side}x{side} chunks", gpu.info.name, gpu.info.backend, gpu.info.device_type, if exact { "exact" } else { "as the driver likes" });

    // 1. Is it right? One tile, every value held against the CPU's.
    let density = read(&all["density"], &mut HashMap::new());
    let surface = read(&all["surface"], &mut HashMap::new());
    let mut caches = HashMap::new();
    let climate: Vec<_> = all["climate"].as_array().unwrap().iter().map(|v| read(v, &mut caches)).collect();
    let check = side.min(n);
    let blocks = Grid { from: [0, -64, 0], step: [1; 3], size: [check * 16, 384, check * 16] };
    let quarts = Grid { from: [0, 0, 0], step: [4, 1, 4], size: [check * 4 + 1, 1, check * 4 + 1] };
    let cells = Grid { from: [0, -64, 0], step: [4; 3], size: [check * 4, 96, check * 4] };
    let chunk_at = |cx: i32, cz: i32, per: usize| ((cz * n + cx) as usize) * per;
    {
        let mut p = Program { noises: noises(), ..Default::default() };
        let d = p.pass(&density, blocks).0;
        let ready = gpu.build(&p, exact);
        let got = ready.run(&gpu, &p, at, d..d + blocks.points()).0;
        let want = floats(dir.join("density.bin"));
        let per = 16 * 384 * 16;
        compare("density of every block", (0..blocks.points()).map(|i| {
            let (y, r) = (i % 384, i / 384);
            let (z, x) = (r % (check as usize * 16), r / (check as usize * 16));
            let c = chunk_at(x as i32 / 16, z as i32 / 16, per);
            (got[i], want[c + y + (z % 16 + x % 16 * 16) * 384])
        }));
    }
    {
        let mut p = Program { noises: noises(), ..Default::default() };
        let d = p.pass(&surface, quarts).0;
        let ready = gpu.build(&p, exact);
        let got = ready.run(&gpu, &p, at, d..d + quarts.points()).0;
        let want = floats(dir.join("est.bin"));
        let row = check as usize * 4 + 1;
        compare("rough surface height", (0..(check * check) as usize * 25).map(|i| {
            let (c, k) = (i / 25, i % 25);
            let (cx, cz) = (c % check as usize, c / check as usize);
            let (x, z) = (k / 5, k % 5);
            (got[cz * 4 + z + (cx * 4 + x) * row], want[chunk_at(cx as i32, cz as i32, 25) + k])
        }));
    }
    {
        let mut p = Program { noises: noises(), ..Default::default() };
        let ats: Vec<usize> = climate.iter().map(|f| p.pass(f, cells).0).collect();
        let ready = gpu.build(&p, exact);
        let got = ready.run(&gpu, &p, at, 0..p.vals).0;
        let want = floats(dir.join("climate.bin"));
        let per = 4 * 96 * 4;
        compare("climate (what biomes come from)", ats.iter().enumerate().flat_map(|(k, a)| (0..cells.points()).map(move |i| (k, a + i, i))).map(|(k, at, i)| {
            let (y, r) = (i % 96, i / 96);
            let (z, x) = (r % (check as usize * 4), r / (check as usize * 4));
            let c = chunk_at(x as i32 / 4, z as i32 / 4, per * 6);
            (got[at], want[c + k * per + y + (z % 4 + x % 4 * 4) * 96])
        }));
    }

    let mut tops = Program { noises: noises(), ..Default::default() };
    let columns = Grid { size: [check * 16, 384, check * 16], ..blocks };
    {
        let at_top = tops.tops(&density, columns);
        let ready = gpu.build(&tops, exact);
        let got = ready.run(&gpu, &tops, at, at_top..tops.vals).0;
        let want = floats(dir.join("density.bin"));
        let row = check as usize * 16;
        compare("heights", (0..row * row).map(|i| {
            let (x, z) = (i / row, i % row);
            let c = chunk_at(x as i32 / 16, z as i32 / 16, 16 * 384 * 16) + (z % 16 + x % 16 * 16) * 384;
            (got[i], want[c..c + 384].iter().rposition(|d| *d > 0.0).map_or(-1.0, |y| y as f32))
        }));
    }

    // Not of the land, but on it: lines of sight (needs a good stretch of land).
    if n >= 16 {
        rays::measure(&gpu, n, &floats(dir.join("density.bin")));
    }

    // 2. How fast is it? Many tiles, several under way at once, what the server needs read back.
    let secs = std::env::var("GPU_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(4.0);
    let areas = [(side, "")];
    for (side, _) in areas {
        let blocks = Grid { size: [side * 16, 384, side * 16], ..blocks };
        let cells = Grid { size: [side * 4, 1, side * 4], ..cells };
        for what in ["heights", "heights and cell corners", "every block's density", "climate, one height"] {
            let mut p = Program { noises: noises(), ..Default::default() };
            let back = match what {
                "heights" => p.tops(&density, blocks)..p.vals,
                "heights and cell corners" => {
                    p.tops(&density, blocks);
                    p.corners().start..p.vals
                }
                "every block's density" => p.pass(&density, blocks).0..p.vals,
                _ => {
                    let ats: Vec<usize> = climate.iter().map(|f| p.pass(f, cells).0).collect();
                    // (The six do not lie side by side: from the first to the last.)
                    *ats.iter().min().unwrap()..p.vals
                }
            };
            let back = back.start..p.vals.max(back.end);
            let started = Instant::now();
            let ready = gpu.build(&p, exact);
            let built = started.elapsed();
            let tile = |i: i32| [at[0] + (i % 64) * side, at[1] + (i / 64) * side];
            let one = ready.latency(&gpu, &p, &(0..9).map(tile).collect::<Vec<_>>(), back.clone());
            let kb = back.len() as f64 * 4.0 / 1024.0 / (side * side) as f64;
            let (chunks, secs, cpu) = ready.stream(&gpu, &p, tile, back, side * side, secs);
            println!(
                "{side}x{side} tiles, {what}: {:.0} chunks/s ({:.4} ms a chunk, {:.4} ms of it CPU, {kb:.1} KB back); a tile alone {one:.1} ms; shaders built in {:.2} s, {} steps, {} MB",
                chunks as f64 / secs,
                secs * 1e3 / chunks as f64,
                cpu * 1e3 / chunks as f64,
                built.as_secs_f64(),
                p.steps().len(),
                p.vals * 4 >> 20
            );
        }
    }
}
