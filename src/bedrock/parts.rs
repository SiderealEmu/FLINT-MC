//! The parts a Bedrock chunk is made of for clients that keep land: each sub-chunk, and the
//! biomes of the whole column, known by the hash of their bytes (`conn/keep.rs`).

use super::packets::CLIENT_CACHE_MISS_RESPONSE;
use super::raknet::ID_GAME;
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use crate::net::deflate::{SplicedTail, keep_buffer, take_buffer};
use crate::world::encode::BedrockChunk;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// What names a chunk: the same for all who get it, made for the first of them.
#[derive(Default)]
pub struct Parts {
    names: OnceLock<Box<Names>>,
    /// The batch with all of them, once a second client had to have it.
    all: OnceLock<Vec<u8>>,
    asked: AtomicBool,
}

pub struct Names {
    /// Of the sub-chunks from below, then of the biomes.
    pub hashes: Vec<u64>,
    /// How many different ones there are.
    different: usize,
    /// What the packet has besides: the border blocks, the block actors and the last field.
    pub rest: SplicedTail,
    /// The same as it is, if that is no more.
    pub short: Vec<u8>,
}

/// Bytes up to which there is nothing to be won by packing them.
const SHORT: usize = 64;

impl Names {
    pub fn rest_len(&self) -> usize {
        self.short.len() + self.rest.len
    }
}

impl BedrockChunk {
    fn unpacked(&self) -> Vec<u8> {
        let mut raw = take_buffer();
        let whole = self.spliced.unpack(&mut raw);
        debug_assert!(whole);
        raw
    }

    pub fn names(&self) -> &Names {
        self.parts.names.get_or_init(|| {
            let raw = self.unpacked();
            let ends = ends(&raw, self.sub_chunk_count).expect("a chunk of Flint's own");
            let mut from = 0;
            let hashes: Vec<u64> = ends.iter().map(|&to| xxh64(&raw[std::mem::replace(&mut from, to)..to])).collect();
            let mut different = hashes.clone();
            different.sort_unstable();
            different.dedup();
            let rest = &raw[from..];
            let short = if rest.len() <= SHORT { rest.to_vec() } else { Vec::new() };
            let names = Names { different: different.len(), hashes, rest: SplicedTail::new(if short.is_empty() { rest } else { &[] }, 4, false), short };
            keep_buffer(raw);
            Box::new(names)
        })
    }

    /// The batch with the parts `lacks` names (each once).
    pub fn parts(&self, lacks: &[u64], level: u32) -> Vec<u8> {
        if lacks.len() < self.names().different || !self.parts.asked.swap(true, Ordering::Relaxed) {
            return self.pack_parts(lacks, level, false);
        }
        self.parts.all.get_or_init(|| self.pack_parts(lacks, level, true)).clone()
    }

    /// `well`: for many clients, so make it small.
    fn pack_parts(&self, lacks: &[u64], level: u32, well: bool) -> Vec<u8> {
        let raw = self.unpacked();
        let ends = ends(&raw, self.sub_chunk_count).expect("a chunk of Flint's own");
        let mut packet = take_buffer();
        packet.uvar(CLIENT_CACHE_MISS_RESPONSE);
        packet.uvar(lacks.len() as u32);
        let (names, mut from) = (self.names(), 0);
        for (i, (&hash, &to)) in names.hashes.iter().zip(&ends).enumerate() {
            let part = &raw[std::mem::replace(&mut from, to)..to];
            if lacks.contains(&hash) && !names.hashes[..i].contains(&hash) {
                packet.u64_le(hash);
                packet.uvar(part.len() as u32);
                packet.bytes(part);
            }
        }
        let mut batch = take_buffer();
        batch.uvar(packet.len() as u32);
        batch.bytes(&packet);
        let mut out = vec![ID_GAME, 0x00];
        out.extend_from_slice(&SplicedTail::last(&batch, level, well).deflated);
        [raw, packet, batch].into_iter().for_each(keep_buffer);
        out
    }
}

/// Where the sub-chunks end in what `encode::bedrock_tail` wrote, and where the biomes do.
fn ends(raw: &[u8], sub_chunks: u32) -> DResult<Vec<usize>> {
    let mut r = Reader { buf: raw };
    let mut ends = Vec::with_capacity(sub_chunks as usize + 1);
    for _ in 0..sub_chunks {
        let (_version, layers, _y) = (r.u8()?, r.u8()?, r.u8()?);
        for _ in 0..layers {
            storage(&mut r)?;
        }
        ends.push(raw.len() - r.buf.len());
    }
    // One for each sub-chunk the dimension has room for. Which that is they do not say, but a
    // storage starts with an odd number and the border blocks (none) with 0.
    while r.buf.first().is_some_and(|b| b & 1 == 1) {
        storage(&mut r)?;
    }
    ends.push(raw.len() - r.buf.len());
    Ok(ends)
}

/// Read over what `encode::bedrock_storage` wrote.
fn storage(r: &mut Reader) -> DResult<()> {
    let bits = r.u8()? >> 1;
    let entries = match bits {
        // The same as the one before.
        0x7f => 0,
        0 => 1,
        1..=16 => {
            r.skip(4096usize.div_ceil(32 / bits as usize) * 4)?;
            r.zz32()?
        }
        _ => return Err(DecodeError("no such storage")),
    };
    for _ in 0..entries {
        r.zz32()?;
    }
    Ok(())
}

/// XXH64 with the seed 0.
pub fn xxh64(data: &[u8]) -> u64 {
    const P: [u64; 5] = [0x9E3779B185EBCA87, 0xC2B2AE3D27D4EB4F, 0x165667B19E3779F9, 0x85EBCA77C2B2AE63, 0x27D4EB2F165667C5];
    let round = |acc: u64, v: u64| acc.wrapping_add(v.wrapping_mul(P[1])).rotate_left(31).wrapping_mul(P[0]);
    let word = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
    let mut stripes = data.chunks_exact(32);
    let mut h = if data.len() >= 32 {
        let mut v = [P[0].wrapping_add(P[1]), P[1], 0, 0u64.wrapping_sub(P[0])];
        for s in &mut stripes {
            for (v, b) in v.iter_mut().zip(s.chunks_exact(8)) {
                *v = round(*v, word(b));
            }
        }
        let h = v[0].rotate_left(1).wrapping_add(v[1].rotate_left(7)).wrapping_add(v[2].rotate_left(12)).wrapping_add(v[3].rotate_left(18));
        v.iter().fold(h, |h, &v| (h ^ round(0, v)).wrapping_mul(P[0]).wrapping_add(P[3]))
    } else {
        P[4]
    };
    h = h.wrapping_add(data.len() as u64);
    let mut words = stripes.remainder().chunks_exact(8);
    for b in &mut words {
        h = (h ^ round(0, word(b))).rotate_left(27).wrapping_mul(P[0]).wrapping_add(P[3]);
    }
    let mut left = words.remainder();
    if let Some((b, more)) = left.split_first_chunk::<4>() {
        h = (h ^ (u32::from_le_bytes(*b) as u64).wrapping_mul(P[0])).rotate_left(23).wrapping_mul(P[1]).wrapping_add(P[2]);
        left = more;
    }
    for &b in left {
        h = (h ^ (b as u64).wrapping_mul(P[4])).rotate_left(11).wrapping_mul(P[0]);
    }
    h = (h ^ (h >> 33)).wrapping_mul(P[1]);
    h = (h ^ (h >> 29)).wrapping_mul(P[2]);
    h ^ (h >> 32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::deflate::inflate;
    use crate::world::ChunkPos;
    use crate::world::chunk::Chunk;

    const XXH64_VECTORS: [(u32, u64); 12] = [
        (1, 0x1F25C8D0BC1F4BB6),
        (4, 0x9BB64B7D66EE9FDA),
        (7, 0x9A7B149959CE60D8),
        (8, 0xDAB99D95C6F90092),
        (13, 0xF78B031308F5BFC8),
        (31, 0xA2AA5F33CC4A6119),
        (32, 0x23C3C17EF790FD97),
        (33, 0x50A7CFC7BA588784),
        (63, 0x5E3E54B431C7493C),
        (64, 0x0EB64B3EF6EEB01F),
        (100, 0xA61F8D4C170FE531),
        (1000, 0x5F235FA033F1A3FB),
    ];

    /// Against the numbers the reference implementation gives.
    #[test]
    fn hashes_are_xxh64() {
        XXH64_VECTORS.iter().for_each(|(n, want)| {
            let data: Vec<u8> = (0..*n).map(|i| (i * 7 + 3) as u8).collect();
            assert_eq!(xxh64(&data), *want, "{n} bytes");
        });
        assert_eq!(xxh64(b""), 0xEF46DB3751D8E999);
        assert_eq!(xxh64(b"abc"), 0x44BC2CF5AD770999);
    }

    /// The parts by name and what is left over make up the chunk as others are sent it.
    #[test]
    fn parts_make_up_the_chunk() {
        let mut c = Chunk::empty(0);
        let palette = [1u16, 9, 10, 14, 33, 80, 86, 100, 118, 130, 200, 300];
        for i in 0..70_000usize {
            let (x, y, z) = (i & 15, (i >> 8) as i32, (i >> 4) & 15);
            c.set(x as i32, y, z as i32, palette[(i * i / 97) % (1 + i / 6000)]);
        }
        // (Three that come with a block actor.)
        for (x, name) in [(1, "chest"), (2, "bell"), (3, "sticky_piston")] {
            c.set(x, 290, 5, crate::data::blocks::registry().block(name).unwrap().default);
        }
        for sub in 0..2 {
            let e = BedrockChunk::build(&c, 4, sub == 0, ChunkPos { x: 3, z: -4 });
            let raw = e.unpacked();
            let names = e.names();
            assert_eq!(names.hashes.len() as u32, e.sub_chunk_count + 1);
            let mut lacks = names.hashes.clone();
            lacks.sort_unstable();
            lacks.dedup();
            let read = |batch: &[u8]| {
                let mut all = Vec::new();
                assert!(inflate(false, &batch[2..], &mut all, 1 << 22));
                let mut r = Reader { buf: &all };
                assert_eq!(r.uvar().unwrap() as usize, r.buf.len());
                assert_eq!(r.uvar().unwrap(), CLIENT_CACHE_MISS_RESPONSE);
                let parts: std::collections::HashMap<u64, Vec<u8>> = (0..r.uvar().unwrap())
                    .map(|_| {
                        let (h, n) = (r.u64_le().unwrap(), r.uvar().unwrap() as usize);
                        (h, r.take(n).unwrap().to_vec())
                    })
                    .collect();
                assert!(r.buf.is_empty());
                parts
            };
            // (For the first who lacks all, for the second, and as it is kept for the others.)
            for _ in 0..3 {
                let parts = read(&e.parts(&lacks, 4));
                assert!(parts.len() == lacks.len() && parts.iter().all(|(h, b)| xxh64(b) == *h));
                let mut whole: Vec<u8> = names.hashes.iter().flat_map(|h| parts[h].clone()).collect();
                whole.extend_from_slice(&names.short);
                assert!(names.rest.unpack(&mut whole));
                assert!(whole == raw);
            }
            let some = [names.hashes[2], *names.hashes.last().unwrap()];
            let parts = read(&e.parts(&some, 4));
            assert!(parts.len() == 2 && some.iter().all(|h| xxh64(&parts[h]) == *h));
        }
    }
}
