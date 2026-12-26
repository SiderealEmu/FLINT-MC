//! Generation benchmark: stage times on one thread and a hash of everything generated, so
//! a speedup can be shown to leave the output unchanged (compare the hash before and after).
//!
//! `cargo test --release gen_bench -- --ignored --nocapture`
//! FLINT_BENCH_DIM=overworld|nether|end, FLINT_BENCH_AT=cx,cz (north-west corner of the
//! decorated area), FLINT_BENCH_N=side of the decorated square in chunks (default 8),
//! FLINT_BENCH_SEED (default 12345), FLINT_BENCH_WORLD=a world's folder, for the land its
//! data packs make (what plugins add to the land can be had as one).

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

/// Land that the example plugin `realms` makes itself: FLINT_BENCH_OWN is `wilds`, `islands` or `maze`.
fn own_land(land: &str, seed: i64) -> Generator {
    use crate::world::{dim::Dim, worldgen::own::Plan};
    let mut rt = crate::plugin::runtime_tests::load("bench-land", &["realms"]).expect("the example plugins are built");
    rt.enable_all(&mut crate::plugin::NoServer);
    // (It makes land as long as it is there.)
    Box::leak(rt);
    let biomes: &[&str] = match land {
        "wilds" => &["plains", "forest", "river", "savanna"],
        "islands" => &["plains", "forest", "cherry_grove", "meadow", "birch_forest"],
        _ => &["flower_forest"],
    };
    let mut plan = Plan::to_json("realms", land, &biomes.iter().map(|b| format!("minecraft:{b}")).collect::<Vec<_>>(), land != "maze");
    plan["caves"] = (land == "wilds").into();
    plan["structures"] = (land == "wilds").into();
    Plan::parse(&plan).unwrap().generator(seed, Dim::Overworld).unwrap()
}

/// The generator the benchmarks look at: FLINT_BENCH_DIM, FLINT_BENCH_SEED, FLINT_BENCH_WORLD or FLINT_BENCH_OWN.
pub(crate) fn generator_asked_for() -> Generator {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let seed: i64 = var("FLINT_BENCH_SEED", "12345").parse().unwrap();
    let (id, preset, min_y, height) = match var("FLINT_BENCH_DIM", "overworld").as_str() {
        "nether" => ("the_nether", "nether", 0, 256),
        "end" => ("the_end", "end", 0, 256),
        _ => ("overworld", "overworld", -64, 384),
    };
    if let Ok(land) = std::env::var("FLINT_BENCH_OWN") {
        return own_land(&land, seed);
    }
    if let Ok(world) = std::env::var("FLINT_BENCH_WORLD") {
        use crate::game::sim::commands::start_packs;
        start_packs::read(world.as_ref(), None);
        start_packs::check().unwrap();
        if let Some(Some(stem)) = crate::data::start_files::get(&format!("dimension/{id}")) {
            let Ok(crate::world::dimgen::Terrain::Noise(n)) = crate::world::dimgen::parse_stem(&stem) else { panic!("{id}: no land of noise") };
            return Generator::with_settings(&n.settings, n.source, seed, min_y, height).unwrap();
        }
    }
    let source = if id == "the_end" { Source::the_end() } else { Source::MultiNoise(biome::preset(preset).unwrap()) };
    Generator::new(preset, source, seed, min_y, height).unwrap()
}

#[test]
#[ignore]
fn gen_bench() {
    super::sampler::keep_buffers(true); // as the threads do that make chunks
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let dim = var("FLINT_BENCH_DIM", "overworld");
    let seed: i64 = var("FLINT_BENCH_SEED", "12345").parse().unwrap();
    let n: i32 = var("FLINT_BENCH_N", "8").parse().unwrap();
    let at: Vec<i32> = var("FLINT_BENCH_AT", "2,-6").split(',').map(|v| v.parse().unwrap()).collect();
    let t = Instant::now();
    let g = generator_asked_for();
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

/// Threads that make chunks hand their buffers from one to the next, with what the last chunk
/// left in them: none of it may show.
#[test]
fn kept_buffers_leave_no_trace() {
    for (dim, source, min_y, height) in [("overworld", "overworld", -64, 384), ("nether", "nether", 0, 256)] {
        let g = Generator::new(dim, Source::MultiNoise(biome::preset(source).unwrap()), 12345, min_y, height).unwrap();
        let make = |cx, cz| {
            let mut p = g.generate(cx, cz);
            p.post.sort();
            (p.blocks, p.biomes, p.post)
        };
        super::sampler::keep_buffers(false);
        let fresh = [make(2, -6), make(300, 41)];
        super::sampler::keep_buffers(true);
        make(-90, 77);
        assert!(fresh == [make(2, -6), make(300, 41)], "{dim}");
        super::sampler::keep_buffers(false);
    }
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

/// Surface chunks (`Generator::generate_far`) against real chunks over a square of
/// FLINT_BENCH_N chunks (default 16) at FLINT_BENCH_AT: time per chunk, how many columns
/// have the same height and the same top block as the real terrain, and a picture of both
/// from above (FLINT_BENCH_OUT, a PPM file; real on the left, surface chunks on the right).
#[test]
#[ignore]
fn far_bench() {
    use super::feature::level::Hm;
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let seed: i64 = var("FLINT_BENCH_SEED", "12345").parse().unwrap();
    let n: i32 = var("FLINT_BENCH_N", "16").parse().unwrap();
    let at: Vec<i32> = var("FLINT_BENCH_AT", "-2,-10").split(',').map(|v| v.parse().unwrap()).collect();
    let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384).unwrap();
    // Noise biomes are shared by both kinds of chunk: compute them first so neither pays.
    for cz in at[1] - 2..=at[1] + n + 1 {
        for cx in at[0] - 2..=at[0] + n + 1 {
            g.noise_biomes(cx, cz);
        }
    }
    let area = |f: &dyn Fn(i32, i32) -> Proto| {
        let mut m: HashMap<(i32, i32), Proto> = HashMap::new();
        for cz in at[1] - 1..=at[1] + n {
            for cx in at[0] - 1..=at[0] + n {
                m.insert((cx, cz), f(cx, cz));
            }
        }
        m
    };
    let count = ((n + 2) * (n + 2)) as f64;
    let t = Instant::now();
    let far = area(&|cx, cz| g.generate_far(cx, cz));
    let far_ms = t.elapsed().as_secs_f64() * 1e3 / count;
    let t = Instant::now();
    let mut real = area(&|cx, cz| g.generate(cx, cz));
    let real_ms = t.elapsed().as_secs_f64() * 1e3 / count;
    eprintln!("surface chunk {far_ms:.2} ms, real terrain {real_ms:.2} ms per chunk ({:.1}x)", real_ms / far_ms);

    // Height and top block of every column, against the real terrain before features.
    let top = |p: &Proto, x: i32, z: i32| {
        let h = p.first_free(Hm::WorldSurface, x, z);
        (h, p.get(x, h - 1, z))
    };
    let (mut cols, mut same_h, mut within2, mut same_block, mut sum) = (0u32, 0u32, 0u32, 0u32, 0i64);
    for cz in at[1]..at[1] + n {
        for cx in at[0]..at[0] + n {
            for z in 0..16 {
                for x in 0..16 {
                    let (fh, fb) = top(&far[&(cx, cz)], x, z);
                    let (rh, rb) = top(&real[&(cx, cz)], x, z);
                    cols += 1;
                    same_h += (fh == rh) as u32;
                    within2 += ((fh - rh).abs() <= 2) as u32;
                    same_block += (fb == rb) as u32;
                    sum += (fh - rh).abs() as i64;
                }
            }
        }
    }
    // FLINT_BENCH_DBG=n prints the first n columns whose height differs, block by block.
    let mut dbg: i32 = var("FLINT_BENCH_DBG", "0").parse().unwrap();
    for cz in at[1]..at[1] + n {
        for cx in at[0]..at[0] + n {
            for i in 0..256 {
                let (x, z) = (i & 15, i >> 4);
                let (fh, rh) = (top(&far[&(cx, cz)], x, z).0, top(&real[&(cx, cz)], x, z).0);
                if fh != rh && dbg > 0 {
                    dbg -= 1;
                    let name = |p: &Proto, y: i32| crate::data::blocks::registry().block_of(p.get(x, y, z)).name;
                    eprintln!("chunk {cx},{cz} column {x},{z}: surface chunk height {fh}, real {rh}");
                    for y in (fh.min(rh) - 4..=fh.max(rh)).rev() {
                        eprintln!("  y {y}: real {:<24} surface chunk {}", name(&real[&(cx, cz)], y), name(&far[&(cx, cz)], y));
                    }
                }
            }
        }
    }
    let pc = |v: u32| v as f64 * 100.0 / cols as f64;
    eprintln!(
        "{cols} columns: same height {:.2}%, within 2 blocks {:.2}%, same top block {:.2}%, mean height difference {:.3}",
        pc(same_h),
        pc(within2),
        pc(same_block),
        sum as f64 / cols as f64
    );

    // Features on both, row by row, then the same comparison and the picture.
    let mut far = far;
    let decorate = |m: &mut HashMap<(i32, i32), Proto>, far: bool| {
        let t = Instant::now();
        for cz in at[1]..at[1] + n {
            for cx in at[0]..at[0] + n {
                let mut taken: Vec<Proto> = Vec::new();
                for oz in -1..=1 {
                    for ox in -1..=1 {
                        taken.push(m.remove(&(cx + ox, cz + oz)).unwrap());
                    }
                }
                if far {
                    g.decorate_far(taken.iter_mut().collect(), None);
                } else {
                    g.decorate(taken.iter_mut().collect(), None);
                }
                for p in taken {
                    m.insert((p.cx, p.cz), p);
                }
            }
        }
        t.elapsed().as_secs_f64() * 1e3 / (n * n) as f64
    };
    let far_feat = decorate(&mut far, true);
    let real_feat = decorate(&mut real, false);
    eprintln!("features: surface chunk {far_feat:.2} ms, real {real_feat:.2} ms per chunk");
    eprintln!("total: surface chunk {:.2} ms, real {:.2} ms per chunk ({:.1}x)", far_ms + far_feat, real_ms + real_feat, (real_ms + real_feat) / (far_ms + far_feat));
    // What a player sees from above: the top block that shows on a map, and its height.
    let seen = |p: &Proto, x: i32, z: i32| {
        let mut y = p.first_free(Hm::WorldSurface, x, z) - 1;
        while y > p.min_y && crate::game::map::color_of(p.get(x, y, z)) == 0 {
            y -= 1;
        }
        (y, crate::data::blocks::registry().block_index(p.get(x, y, z)))
    };
    let (mut same_h, mut same_block) = (0u32, 0u32);
    for cz in at[1]..at[1] + n {
        for cx in at[0]..at[0] + n {
            for z in 0..16 {
                for x in 0..16 {
                    let (f, r) = (seen(&far[&(cx, cz)], x, z), seen(&real[&(cx, cz)], x, z));
                    same_h += (f.0 == r.0) as u32;
                    same_block += (f.1 == r.1) as u32;
                }
            }
        }
    }
    eprintln!("with features, seen from above: same height {:.2}%, same block {:.2}%", pc(same_h), pc(same_block));
    let size = (n * 16) as usize;
    let shade = |m: &HashMap<(i32, i32), Proto>, px: i32, pz: i32| -> [u8; 3] {
        let at_col = |px: i32, pz: i32| {
            let p = &m[&(at[0] + px.clamp(0, n * 16 - 1) / 16, at[1] + pz.clamp(0, n * 16 - 1) / 16)];
            let (x, z) = (px.clamp(0, n * 16 - 1) & 15, pz.clamp(0, n * 16 - 1) & 15);
            let mut y = p.first_free(Hm::WorldSurface, x, z) - 1;
            while y > p.min_y && crate::game::map::color_of(p.get(x, y, z)) == 0 {
                y -= 1;
            }
            (y, crate::game::map::color_of(p.get(x, y, z)))
        };
        let (y, c) = at_col(px, pz);
        let north = at_col(px, pz - 1).0;
        let bright = if y > north { 2 } else if y < north { 0 } else { 1 };
        crate::game::map::rgb(c << 2 | bright).unwrap_or([0, 0, 0])
    };
    let gap = 8usize;
    let mut out = format!("P6\n{} {}\n255\n", size * 2 + gap, size).into_bytes();
    for pz in 0..size {
        for px in 0..size {
            out.extend(shade(&real, px as i32, pz as i32));
        }
        out.extend(std::iter::repeat_n(255u8, gap * 3));
        for px in 0..size {
            out.extend(shade(&far, px as i32, pz as i32));
        }
    }
    let path = var("FLINT_BENCH_OUT", "/tmp/far.ppm");
    std::fs::write(&path, out).unwrap();
    eprintln!("picture written to {path}");
}
