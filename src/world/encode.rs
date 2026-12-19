//! Network encodings of a chunk column for both editions.
//!
//! Each edition's chunk packet is split into a per-chunk *head* (packet id + X/Z) and a
//! *tail* that only depends on the chunk contents. Tails are built and compressed once
//! and shared by every player; sending a chunk is then a handful of header bytes plus a
//! memcpy (see `net::deflate`).

use super::chunk::{Chunk, SECTIONS, Section, is_air};
use crate::data;
use crate::net::buf::Put;
use crate::net::deflate::SplicedTail;

/// Plains in the Java biome registry order sent by vanilla 26.4.1.
pub const JAVA_PLAINS: u32 = 42;
/// Plains in Bedrock's biome id space.
pub const BEDROCK_PLAINS: i32 = 1;

pub struct EncodedChunk {
    /// Java: everything after `id, x, z` in `level_chunk_with_light`.
    pub java_raw: Vec<u8>,
    pub java: SplicedTail,
    /// Bedrock: `level_chunk` fields that depend on content.
    pub bedrock_sub_chunk_count: u32,
    /// Bedrock: payload ByteArray contents + trailing `client_biome_update` byte.
    pub bedrock_raw: Vec<u8>,
    pub bedrock: SplicedTail,
}

impl EncodedChunk {
    pub fn build(c: &Chunk, level: u32) -> Self {
        let java_raw = java_tail(c);
        let (count, bedrock_raw) = bedrock_tail(c);
        Self {
            java: SplicedTail::new(&java_raw, level),
            java_raw,
            bedrock_sub_chunk_count: count,
            bedrock: SplicedTail::new(&bedrock_raw, level),
            bedrock_raw,
        }
    }
}

fn bits_for(n: usize) -> u32 {
    if n <= 1 { 0 } else { usize::BITS - (n - 1).leading_zeros() }
}

/// Pack values into big-endian longs, `64 / bits` entries per long (no spanning).
fn pack_longs(out: &mut Vec<u8>, values: impl Iterator<Item = u64>, bits: u32, count: usize) {
    let per = (64 / bits) as usize;
    let longs = count.div_ceil(per);
    let mut cur = 0u64;
    let mut n = 0usize;
    let mut written = 0usize;
    for v in values {
        cur |= v << (n as u32 * bits);
        n += 1;
        if n == per {
            out.i64_be(cur as i64);
            written += 1;
            cur = 0;
            n = 0;
        }
    }
    if n > 0 {
        out.i64_be(cur as i64);
        written += 1;
    }
    debug_assert_eq!(written, longs);
}

pub fn java_tail(c: &Chunk) -> Vec<u8> {
    let mut out = Vec::with_capacity(4096);
    // Heightmaps (same order vanilla uses): motion_blocking_no_leaves, world_surface, motion_blocking.
    let hm = c.heightmap();
    let mut hm_bytes = Vec::with_capacity(37 * 8);
    pack_longs(&mut hm_bytes, hm.iter().map(|&h| h as u64), 9, 256);
    out.var(3);
    for ty in [5, 1, 4] {
        out.var(ty);
        out.var(37);
        out.bytes(&hm_bytes);
    }
    // Sections.
    let mut sections = Vec::with_capacity(2048);
    for s in &c.sections {
        sections.i16_be(s.non_air() as i16);
        sections.i16_be(0); // fluid count
        let (pal, idx) = s.palette();
        if pal.len() == 1 {
            sections.u8(0);
            sections.var(pal[0] as i32);
        } else if pal.len() <= 256 {
            let bits = bits_for(pal.len()).max(4);
            sections.u8(bits as u8);
            sections.var(pal.len() as i32);
            for &p in &pal {
                sections.var(p as i32);
            }
            let idx = idx.unwrap();
            pack_longs(&mut sections, idx.iter().map(|&i| i as u64), bits, 4096);
        } else {
            let bits = bits_for(data::generated::JAVA_STATE_COUNT);
            sections.u8(bits as u8);
            let Section::Full(b) = s else { unreachable!() };
            pack_longs(&mut sections, b.iter().map(|&v| v as u64), bits, 4096);
        }
        // Biomes: single plains.
        sections.u8(0);
        sections.var(JAVA_PLAINS as i32);
    }
    out.var(sections.len() as i32);
    out.bytes(&sections);
    out.var(0); // block entities

    // Light: sky light derived from the heightmap for the sections that contain blocks
    // (plus the virtual section below the world and one lit section above), exactly like
    // vanilla does for open-sky terrain; nothing above that (the client assumes full sky).
    let top = c.highest_non_empty_section().map(|s| s as i32).unwrap_or(-1);
    let last_bit = (top + 2).min(SECTIONS as i32 + 1) as usize; // bits 0..=last_bit
    let mut sky_mask: u64 = 0;
    for b in 0..=last_bit {
        sky_mask |= 1 << b;
    }
    write_bitset(&mut out, sky_mask); // sky light mask
    write_bitset(&mut out, 0); // block light mask
    write_bitset(&mut out, 0); // empty sky light mask
    write_bitset(&mut out, sky_mask); // empty block light mask
    out.var((last_bit + 1) as i32);
    for b in 0..=last_bit {
        out.var(2048);
        if b == 0 {
            out.extend(std::iter::repeat_n(0u8, 2048));
            continue;
        }
        let sec = b as i32 - 1;
        let mut arr = [0u8; 2048];
        for ly in 0..16 {
            let y = sec * 16 + ly;
            for z in 0..16 {
                for x in 0..16 {
                    let lit = y >= hm[(z * 16 + x) as usize] as i32;
                    if lit {
                        let i = ((ly << 8) | (z << 4) | x) as usize;
                        arr[i >> 1] |= if i & 1 == 0 { 0x0f } else { 0xf0 };
                    }
                }
            }
        }
        out.bytes(&arr);
    }
    out.var(0); // block light arrays
    out
}

/// 26.3+ BitSet encoding: VarInt byte count, little-endian bytes, trailing zeros trimmed.
fn write_bitset(out: &mut Vec<u8>, bits: u64) {
    let bytes = bits.to_le_bytes();
    let n = 8 - (bits.leading_zeros() / 8) as usize;
    out.var(n as i32);
    out.bytes(&bytes[..n]);
}

pub fn bedrock_tail(c: &Chunk) -> (u32, Vec<u8>) {
    let j2b = data::java_to_bedrock();
    let count = c.highest_non_empty_section().map(|s| s as u32 + 1).unwrap_or(0);
    let mut out = Vec::with_capacity(2048);
    for si in 0..count as usize {
        let s = &c.sections[si];
        out.u8(9); // sub-chunk version
        out.u8(1); // one storage layer
        out.u8((si as i32 - 4) as i8 as u8); // absolute sub-chunk Y index
        let (pal, idx) = s.palette();
        let pal_b: Vec<u32> = pal.iter().map(|&j| j2b[j as usize]).collect();
        if pal.len() == 1 {
            out.u8(1); // 0 bits, network flag
            out.zz32(pal_b[0] as i32);
            continue;
        }
        let bits = match bits_for(pal.len()) {
            0..=1 => 1,
            2 => 2,
            3 => 3,
            4 => 4,
            5 => 5,
            6 => 6,
            7 | 8 => 8,
            _ => 16,
        };
        out.u8(((bits << 1) | 1) as u8);
        let per = 32 / bits;
        let words = 4096usize.div_ceil(per as usize);
        let idx = idx.unwrap();
        let mut packed = vec![0u32; words];
        // Bedrock storage order is x, z, y (index = x<<8 | z<<4 | y).
        for x in 0..16usize {
            for z in 0..16usize {
                for y in 0..16usize {
                    let bi = (x << 8) | (z << 4) | y;
                    let v = idx[(y << 8) | (z << 4) | x] as u32;
                    let w = bi / per as usize;
                    let off = (bi % per as usize) as u32 * bits;
                    packed[w] |= v << off;
                }
            }
        }
        for w in packed {
            out.u32_le(w);
        }
        out.zz32(pal_b.len() as i32);
        for h in pal_b {
            out.zz32(h as i32);
        }
    }
    // 24 biome storages: the first is single plains, the rest "same as previous".
    out.u8(1);
    out.zz32(BEDROCK_PLAINS);
    for _ in 1..SECTIONS {
        out.u8(0xff);
    }
    out.u8(0); // border blocks
    out.u8(0); // client_biome_update (trailing packet field)
    let _ = is_air;
    (count, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::flat_template;

    /// Flint's flat chunk tail must be byte-identical to what vanilla 26.4.1 sends
    /// (captured from a real vanilla server: x, z as two i32 then the tail).
    #[test]
    fn java_flat_chunk_matches_vanilla() {
        let vanilla = include_bytes!("../../tests/fixtures/vanilla_flat_chunk.bin");
        let ours = java_tail(&flat_template());
        assert_eq!(&vanilla[8..], &ours[..], "length vanilla {} ours {}", vanilla.len() - 8, ours.len());
    }
}
