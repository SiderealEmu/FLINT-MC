//! What it takes to save chunks and to read them back: a view of real terrain in each dimension
//! goes to a region file and back, on one thread.
//!
//! `cargo test --release chunk_save_bench -- --ignored --nocapture`
//! FLINT_SAVE_R: view radius (default 8), FLINT_SAVE_SEEDS (default "12345,777"),
//! FLINT_SAVE_DUMP: a folder to write the uncompressed NBT to.

use super::chunk::Chunk;
use super::dim::Dim;
use super::region::{Raw, RegionStore};
use super::wire_bench::view;
use crate::net::deflate::{keep_buffer, take_buffer};
use crate::nbt;
use std::time::{Duration, Instant};

#[test]
#[ignore]
fn chunk_save_bench() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let radius: i32 = var("FLINT_SAVE_R", "8").parse().unwrap();
    let dump = std::env::var("FLINT_SAVE_DUMP").ok();
    let dir = std::env::temp_dir().join(format!("flint_save_bench_{}", std::process::id()));
    for (name, dim) in [("overworld", Dim::Overworld), ("nether", Dim::Nether), ("end", Dim::End)] {
        for seed in var("FLINT_SAVE_SEEDS", "12345,777").split(',').map(|s| s.parse::<i64>().unwrap()) {
            let chunks = view(name, seed, radius);
            let n = chunks.len();
            // (Laid out as they are around players.)
            let chunks: Vec<_> = chunks.into_iter().map(|(p, mut c)| (p, { c.settle(None); c })).collect();
            let mut best = [Duration::MAX; 8];
            let (mut raw, mut stored) = (0, 0);
            for round in 0..5 {
                let _ = std::fs::remove_dir_all(&dir);
                let mut store = RegionStore::new(dir.clone());
                let mut took = [Duration::ZERO; 8];
                (raw, stored) = (0, 0);
                let mut time = |k: usize, t: Instant| took[k] += t.elapsed();
                for ((x, z), c) in &chunks {
                    let t = Instant::now();
                    let tags = c.frame_nbt(*x, *z);
                    time(0, t);
                    let t = Instant::now();
                    let mut buf = take_buffer();
                    c.write_nbt(&tags, &mut buf, |_| {});
                    time(1, t);
                    raw += buf.len();
                    let t = Instant::now();
                    let packed = Raw::pack(&buf).unwrap();
                    time(2, t);
                    stored += packed.len();
                    let t = Instant::now();
                    store.write_raw(*x, *z, packed).unwrap();
                    time(3, t);
                    
                    if let (0, Some(to)) = (round, &dump) {
                        std::fs::write(format!("{to}/{name}.{seed}.{x}.{z}.nbt"), &buf).unwrap();
                    }
                    keep_buffer(buf);
                }
                for ((x, z), c) in &chunks {
                    let t = Instant::now();
                    let packed = store.read_raw(*x, *z).unwrap().unwrap();
                    time(4, t);
                    let t = Instant::now();
                    let bytes = packed.unpack().unwrap();
                    time(5, t);
                    let t = Instant::now();
                    let (rest, sections) = super::read::chunk(&bytes).unwrap();
                    let mut back = Chunk::read(&rest, &sections, dim).unwrap();
                    back.take_extra(rest);
                    time(6, t);
                    let t = Instant::now();
                    let tags = nbt::read_root(&bytes).unwrap();
                    drop(Chunk::read_nbt(&tags, dim).unwrap());
                    drop(tags);
                    time(7, t);
                    if round == 0 {
                        for (a, b) in dim.section_range().map(|s| (&c.sections[s], &back.sections[s])) {
                            assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i) && a.biomes.get(i) == b.biomes.get(i)), "{name} {x} {z}");
                        }
                        for li in dim.light_range() {
                            assert!(c.sky[li].levels() == back.sky[li].levels() && c.block_light[li].levels() == back.block_light[li].levels(), "{name} {x} {z}: light of {li}");
                        }
                    }
                }
                best.iter_mut().zip(took).for_each(|(b, t)| *b = (*b).min(t));
            }
            let us = |k: usize| best[k].as_secs_f64() * 1e6 / n as f64;
            eprintln!(
                "{name} seed {seed}: {n} chunks, {} -> {} bytes; save: tags {:.0}, bytes {:.0}, compress {:.0}, file {:.0} = {:.0} us; load: file {:.0}, unpack {:.0}, chunk {:.0} = {:.0} us (chunk by way of tags: {:.0})",
                raw / n, stored / n, us(0), us(1), us(2), us(3), us(0) + us(1) + us(2) + us(3), us(4), us(5), us(6), us(4) + us(5) + us(6), us(7)
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
