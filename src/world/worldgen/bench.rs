//! Generation benchmark: stage times on one thread and a hash of everything generated, so
//! a speedup can be shown to leave the output unchanged (compare the hash before and after).
//!
//! `cargo test --release gen_bench -- --ignored --nocapture`
//! FLINT_BENCH_DIM=overworld|nether|end, FLINT_BENCH_AT=cx,cz (north-west corner of the
//! decorated area), FLINT_BENCH_N=side of the decorated square in chunks (default 8),
//! FLINT_BENCH_SEED (default 12345).

use super::biome::{self, Source};
use super::terrain::{Generator, Proto};
use std::collections::HashMap;
use std::time::Instant;

fn fnv(h: &mut u64, bytes: impl Iterator<Item = u8>) {
    for b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

#[test]
#[ignore]
fn gen_bench() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let dim = var("FLINT_BENCH_DIM", "overworld");
    let seed: i64 = var("FLINT_BENCH_SEED", "12345").parse().unwrap();
    let n: i32 = var("FLINT_BENCH_N", "8").parse().unwrap();
    let at: Vec<i32> = var("FLINT_BENCH_AT", "2,-6").split(',').map(|v| v.parse().unwrap()).collect();
    let t = Instant::now();
    let g = match dim.as_str() {
        "nether" => Generator::new("nether", Source::MultiNoise(biome::preset("nether").unwrap()), seed, 0, 256),
        "end" => Generator::new("end", Source::the_end(), seed, 0, 256),
        _ => Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384),
    }
    .unwrap();
    eprintln!("{dim} seed {seed}: generator ready in {:?}", t.elapsed());

    // Terrain for the square and one chunk around it, row by row.
    let mut protos: HashMap<(i32, i32), Proto> = HashMap::new();
    let t = Instant::now();
    for cz in at[1] - 1..=at[1] + n {
        for cx in at[0] - 1..=at[0] + n {
            protos.insert((cx, cz), g.generate(cx, cz));
        }
    }
    let terrain = t.elapsed();
    let count = protos.len() as u32;
    eprintln!("terrain: {count} chunks in {terrain:?} ({:.2} ms each)", terrain.as_secs_f64() * 1e3 / count as f64);
    let mut keys: Vec<(i32, i32)> = protos.keys().copied().collect();
    keys.sort();
    let mut h = 0xcbf29ce484222325u64;
    for k in &keys {
        let p = &protos[k];
        fnv(&mut h, p.blocks.iter().flat_map(|b| b.to_le_bytes()));
        fnv(&mut h, p.biomes.iter().flat_map(|b| (*b as u32).to_le_bytes()));
        let mut post = p.post.clone();
        post.sort();
        fnv(&mut h, post.iter().flat_map(|b| b.to_le_bytes()));
    }
    eprintln!("terrain hash {h:016x}");

    // Features for the square, row by row (the order decides shared-random results).
    let t = Instant::now();
    for cz in at[1]..at[1] + n {
        for cx in at[0]..at[0] + n {
            let mut taken: Vec<Proto> = Vec::new();
            for oz in -1..=1 {
                for ox in -1..=1 {
                    taken.push(protos.remove(&(cx + ox, cz + oz)).unwrap());
                }
            }
            g.decorate(taken.iter_mut().collect(), None);
            for p in taken {
                protos.insert((p.cx, p.cz), p);
            }
        }
    }
    let features = t.elapsed();
    eprintln!("features: {} chunks in {features:?} ({:.2} ms each)", n * n, features.as_secs_f64() * 1e3 / (n * n) as f64);
    let mut h = 0xcbf29ce484222325u64;
    for k in &keys {
        fnv(&mut h, protos[k].blocks.iter().flat_map(|b| b.to_le_bytes()));
    }
    eprintln!("features hash {h:016x}");
}

/// How fast far terrain could be sketched straight from the seed (the idea behind seed-based
/// LOD mods): the final density only at noise cell corners (every 4 blocks across, 8 up),
/// the surface height of each of those columns, and its biome. No caves-vs-surface logic,
/// aquifers, surface rules or features. Prints time per chunk-sized area.
/// FLINT_BENCH_STEP=4|8|16 picks the horizontal spacing.
#[test]
#[ignore]
fn lod_probe() {
    use super::router;
    use super::sampler::Ctx;
    use super::volume::Volume;
    let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
    let step: i32 = std::env::var("FLINT_BENCH_STEP").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let n = 16; // chunks per side
    let t = Instant::now();
    let (mut columns, mut sum) = (0u64, 0i64);
    // one tile = 4x4 chunks (64 blocks), sampled as one volume
    for tz in 0..n / 4 {
        for tx in 0..n / 4 {
            let side = 64 / step;
            let vol = Volume::stepped(side, 384 / 8, side, tx * 64, -64, tz * 64, step, 8, step);
            let mut ctx = Ctx::cached();
            let mut density = vec![0f32; vol.size()];
            g.rs.router[router::FINAL_DENSITY].sample_volume(&mut ctx, &mut density, &vol);
            for x in 0..side {
                for z in 0..side {
                    let mut top = -64;
                    for y in (0..vol.size_y).rev() {
                        if density[vol.index(x, y, z)] > 0.0 {
                            top = vol.block_y(y);
                            break;
                        }
                    }
                    let b = g.source.noise_biome(&g.rs, &mut ctx, vol.block_x(x) >> 2, top >> 2, vol.block_z(z) >> 2);
                    sum += top as i64 + b as i64;
                    columns += 1;
                }
            }
        }
    }
    let took = t.elapsed();
    eprintln!(
        "lod probe step {step}: {} chunks of area, {columns} columns in {took:?} ({:.3} ms per chunk, {:.0} chunks/s on one thread), checksum {sum}",
        n * n,
        took.as_secs_f64() * 1e3 / (n * n) as f64,
        (n * n) as f64 / took.as_secs_f64()
    );
}
