//! What chunks weigh on the network: generates a player's view of real terrain in each
//! dimension, encodes it for both editions and adds up the bytes a client is sent.
//!
//! `cargo test --release chunk_wire_bench -- --ignored --nocapture`
//! FLINT_WIRE_R: view radius (default 8), FLINT_WIRE_SEEDS (default "12345,777"),
//! FLINT_WIRE_LEVEL: compression level (default 4), FLINT_WIRE_QUICK: compress with zlib, as
//! land is that goes to a player or two, FLINT_WIRE_DUMP: a folder to write the
//! uncompressed packets to, FLINT_WIRE_BURY: 1 leaves hidden rock out (buried.rs) and 0 does not, both
//! without the outermost chunks, FLINT_WIRE_AIR: high in the air Java is sent one biome in place of several
//! (high_air.rs).

use super::ChunkPos;
use super::chunk::Chunk;
use super::dim::Dim;
use super::encode::{BedrockChunk, JavaChunk, bedrock_tail, java_tail};
use super::pipeline::{Host, Pipeline};
use super::worldgen::biome::{self, Source};
use super::worldgen::terrain::Generator;
use crate::net::deflate::inflate;
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Sink(Mutex<BTreeMap<(i32, i32), Chunk>>);

impl Host for Sink {
    fn existing(&self, pos: ChunkPos) -> Option<super::pipeline::Found> {
        self.0.lock().get(&(pos.x, pos.z)).cloned().map(super::pipeline::Found::Full)
    }
    fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
        self.0.lock().insert((pos.x, pos.z), chunk);
    }
}

pub(super) fn view(dim: &str, seed: i64, radius: i32) -> BTreeMap<(i32, i32), Chunk> {
    let (g, dim) = match dim {
        "nether" => (Generator::new("nether", Source::MultiNoise(biome::preset("nether").unwrap()), seed, 0, 256), Dim::Nether),
        "end" => (Generator::new("end", Source::the_end(), seed, 0, 256), Dim::End),
        _ => (Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384), Dim::Overworld),
    };
    let p = Pipeline::for_dim(g.unwrap(), 4, true, dim);
    let sink = Arc::new(Sink(Mutex::new(BTreeMap::new())));
    let host: Arc<dyn Host> = sink.clone();
    p.set_host(Arc::downgrade(&host));
    let all: Vec<ChunkPos> = (-radius..=radius).flat_map(|z| (-radius..=radius).map(move |x| ChunkPos { x, z })).collect();
    all.iter().for_each(|&c| p.request(c));
    while all.iter().any(|c| !sink.0.lock().contains_key(&(c.x, c.z))) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = sink.0.lock().clone();
    out.retain(|k, _| k.0.abs() <= radius && k.1.abs() <= radius);
    out
}

#[test]
#[ignore]
fn chunk_wire_bench() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let radius: i32 = var("FLINT_WIRE_R", "8").parse().unwrap();
    let level: u32 = var("FLINT_WIRE_LEVEL", "4").parse().unwrap();
    let well = std::env::var("FLINT_WIRE_QUICK").is_err();
    let air = std::env::var("FLINT_WIRE_AIR").is_ok();
    let dump = std::env::var("FLINT_WIRE_DUMP").ok();
    for dim in ["overworld", "nether", "end"] {
        for seed in var("FLINT_WIRE_SEEDS", "12345,777").split(',').map(|s| s.parse::<i64>().unwrap()) {
            let mut chunks = view(dim, seed, radius);
            // (Without the outermost ones, which have no neighbours here.)
            if let Ok(bury) = std::env::var("FLINT_WIRE_BURY") {
                let t = Instant::now();
                let one = |(&(x, z), c): (&(i32, i32), &Chunk)| {
                    let out = super::buried::leave_out(c, |dx, dz| chunks.get(&(x + dx, z + dz))).filter(|_| bury == "1");
                    ((x, z), out.map_or_else(|| c.clone(), |(c, _)| c))
                };
                let sent: BTreeMap<_, _> = chunks.iter().filter(|((x, z), _)| x.abs() < radius && z.abs() < radius).map(one).collect();
                eprintln!("{dim} seed {seed}: hidden rock found in {:.0} us a chunk", t.elapsed().as_secs_f64() * 1e6 / sent.len() as f64);
                // (What is sent is what looking at every block would give, laid out in cubes or not.)
                for (&(x, z), out) in sent.iter().filter(|_| bury == "1") {
                    let near = |dx, dz| chunks.get(&(x + dx, z + dz));
                    let plainly = |c: &Chunk| {
                        let mut c = c.clone();
                        for s in c.sections.iter_mut() {
                            let (palette, idx) = s.blocks.compact();
                            s.blocks = super::chunk::Blocks::from_compact(palette, idx, super::chunk::BLOCK_MIN_BITS);
                        }
                        c
                    };
                    let c = &chunks[&(x, z)];
                    let slowly = |c: &Chunk| super::buried::leave_out_slowly(c, near).map_or_else(|| java_tail(c), |(c, _)| java_tail(&c));
                    let plain = plainly(c);
                    assert!(java_tail(out) == slowly(c), "{x} {z}");
                    assert!(super::buried::leave_out(&plain, |dx, dz| near(dx, dz)).map_or_else(|| java_tail(&plain), |(c, _)| java_tail(&c)) == slowly(&plain), "{x} {z}, not in cubes");
                }
                chunks = sent;
            }
            let n = chunks.len();
            for (&(x, z), c) in &chunks {
                let (java, bedrock) = (JavaChunk::build(c, level, well, 0).spliced, BedrockChunk::build(c, level, well, ChunkPos { x, z }).spliced);
                for (made, tail) in [(java, java_tail(c)), (bedrock, bedrock_tail(c, ChunkPos { x, z }).1)] {
                    let mut read = Vec::new();
                    assert!(inflate(false, &made.deflated, &mut read, usize::MAX) && read == tail, "{x} {z}");
                }
            }
            for java in [true, false] {
                let (mut raw, mut wire) = (0, 0);
                let mut best = Duration::MAX;
                for _ in 0..3 {
                    let t = Instant::now();
                    (raw, wire) = chunks.iter().fold((0, 0), |(raw, wire), (&(x, z), c)| {
                        let (r, s) = match java {
                            true => {
                                let plain = if air { super::high_air::leave_out(c, None).0 } else { None };
                                let j = JavaChunk::build(plain.as_ref().unwrap_or(c), level, well, 0);
                                (j.spliced.len, j.spliced.deflated.len())
                            }
                            false => {
                                let b = BedrockChunk::build(c, level, well, ChunkPos { x, z });
                                (b.raw_len, b.spliced.deflated.len())
                            }
                        };
                        (raw + r, wire + s)
                    });
                    best = best.min(t.elapsed());
                }
                let edition = if java { "java" } else { "bedrock" };
                eprintln!("{dim} seed {seed} {edition}: {n} chunks, {} bytes each, {} raw, {:.0} us to make", wire / n, raw / n, best.as_secs_f64() * 1e6 / n as f64);
            }
            if let Some(dir) = &dump {
                for (&(x, z), c) in &chunks {
                    std::fs::write(format!("{dir}/{dim}.{seed}.{x}.{z}.java"), java_tail(c)).unwrap();
                    std::fs::write(format!("{dir}/{dim}.{seed}.{x}.{z}.bedrock"), bedrock_tail(c, ChunkPos { x, z }).1).unwrap();
                }
            }
        }
    }
}
