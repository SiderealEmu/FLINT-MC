//! The blocks of a chunk section that changed together, as one packet. It is made and packed
//! once, by the first connection that needs it, and copied by the others.
//!
//! The client sets the blocks one after the other, and vanilla sends them in whatever order its
//! hash set has them. So the order is free, and Flint takes the one that packs best: by state,
//! then by place.

use super::codec::FrameWriter;
use crate::data::java_blocks::shown;
use crate::game::SectionChange;
use crate::game::mirage::Mirages;
use crate::java::packets::cb;
use crate::net::buf::Put;
use crate::net::deflate::zlib_packed;

/// The packet of a [`SectionChange`], framed as it goes on the wire.
#[derive(Debug)]
pub struct Framed {
    /// The compression threshold it is framed for.
    threshold: Option<usize>,
    bytes: Vec<u8>,
}

impl Framed {
    fn new(s: &SectionChange, threshold: Option<usize>) -> Framed {
        let mut body = Vec::with_capacity(16 + 4 * s.blocks.len());
        write(s, |_, state| state, &mut body);
        let mut bytes = Vec::new();
        match threshold {
            Some(t) if body.len() >= t => {
                let mut packed = Vec::with_capacity(body.len() / 2 + 16);
                zlib_packed(&body, &mut packed);
                bytes.reserve_exact(packed.len() + 6);
                bytes.uvar((crate::net::buf::varint_len(body.len() as u32) + packed.len()) as u32);
                bytes.uvar(body.len() as u32);
                bytes.extend_from_slice(&packed);
            }
            _ => {
                bytes.reserve_exact(body.len() + 4);
                bytes.uvar(body.len() as u32 + threshold.is_some() as u32);
                if threshold.is_some() {
                    bytes.push(0);
                }
                bytes.extend_from_slice(&body);
            }
        }
        Framed { threshold, bytes }
    }
}

/// The packet's id and payload, with each block as `state` says it is to be shown.
fn write(s: &SectionChange, state: impl Fn([i32; 3], u16) -> u16, b: &mut Vec<u8>) {
    let [x, y, z] = s.section;
    b.var(cb::SECTION_BLOCKS_UPDATE);
    b.i64_be((x as i64 & 0x3f_ffff) << 42 | (z as i64 & 0x3f_ffff) << 20 | (y as i64 & 0xf_ffff));
    b.var(s.blocks.len() as i32);
    let mut blocks: Vec<u64> = s.blocks.iter().map(|&(at, real, _)| (shown(state(s.pos(at), real)) as u64) << 12 | at as u64).collect();
    blocks.sort_unstable();
    for v in blocks {
        b.uvar64(v);
    }
}

/// Tell a client that has the chunk of these blocks.
pub fn send(s: &SectionChange, mirages: &Mirages, w: &mut FrameWriter) {
    let as_it_is = mirages.is_empty() || s.blocks.iter().all(|&(at, state, _)| mirages.shown(s.pos(at), state) == state);
    if as_it_is && w.takes_shared() {
        let f = s.java.get_or_init(|| Framed::new(s, w.threshold()));
        if f.threshold == w.threshold() {
            w.out.extend_from_slice(&f.bytes);
            return;
        }
    }
    let mut body = Vec::with_capacity(16 + 4 * s.blocks.len());
    write(s, |pos, state| mirages.shown(pos, state), &mut body);
    w.frame(&body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java::codec::FrameReader;
    use crate::net::buf::Reader;
    use std::collections::BTreeMap;

    /// What a client makes of the packets in `out`: the blocks it sets, by place.
    fn heard(out: &[u8], threshold: Option<usize>) -> BTreeMap<[i32; 3], u16> {
        let mut rd = FrameReader::new();
        rd.logged_in();
        if threshold.is_some() {
            rd.enable_compression();
        }
        rd.buf.extend_from_slice(out);
        let mut set = BTreeMap::new();
        while let Some(p) = rd.next().unwrap() {
            let mut r = Reader::new(p.as_slice());
            assert_eq!(r.var().unwrap(), cb::SECTION_BLOCKS_UPDATE);
            // `SectionPos.of(long)` and `ClientboundSectionBlocksUpdatePacket`.
            let at = r.i64_be().unwrap();
            let [x, y, z] = [at >> 42, at << 44 >> 44, at << 22 >> 42].map(|v| v as i32);
            for _ in 0..r.var().unwrap() {
                let (mut v, mut shift) = (0u64, 0);
                loop {
                    let b = r.u8().unwrap();
                    v |= (b as u64 & 127) << shift;
                    shift += 7;
                    if b < 128 {
                        break;
                    }
                }
                let pos = [x * 16 + (v >> 8 & 15) as i32, y * 16 + (v & 15) as i32, z * 16 + (v >> 4 & 15) as i32];
                assert_eq!(set.insert(pos, (v >> 12) as u16), None, "told twice of {pos:?}");
            }
            assert_eq!(r.remaining(), 0);
        }
        set
    }

    #[test]
    fn every_client_hears_of_every_block() {
        let mut rng = fastrand::Rng::with_seed(7);
        for round in 0..600 {
            let section = [rng.i32(-1_875_000..1_875_000), rng.i32(-4..20), rng.i32(-1_875_000..1_875_000)];
            let mut places: Vec<u16> = (0..4096).collect();
            rng.shuffle(&mut places);
            let states = [1, 3, 40, 30_000][rng.usize(..4)];
            let many = [2, 20, 90, 300, 4096][rng.usize(..5)];
            let blocks = places[..many].iter().map(|&at| (at, rng.u16(..states), false)).collect();
            let s = SectionChange::new(section, blocks);
            let made_for = [None, Some(0), Some(64), Some(256)][rng.usize(..4)];
            for viewer in 0..3 {
                let threshold = if round % 3 == 0 && viewer > 0 { [None, Some(64), Some(256)][rng.usize(..3)] } else { made_for };
                // Some are shown another block somewhere.
                let mut mirages = Mirages::default();
                if rng.bool() {
                    for _ in 0..rng.usize(..4) {
                        mirages.set(s.pos(rng.u16(..4096)), Some(rng.u16(..2000)));
                    }
                }
                let mut w = FrameWriter::new(rng.u32(0..6));
                if let Some(t) = threshold {
                    w.set_threshold(t);
                }
                send(&s, &mirages, &mut w);
                let want = s.blocks.iter().map(|&(at, state, _)| (s.pos(at), shown(mirages.shown(s.pos(at), state)))).collect();
                assert_eq!(heard(&w.out, threshold), want, "round {round}, viewer {viewer}");
            }
        }
    }

    /// Blocks in no order at all, which nothing makes smaller, go out hardly larger than they are.
    #[test]
    fn noise_does_not_grow() {
        let mut rng = fastrand::Rng::with_seed(8);
        let noise: Vec<u8> = (0..3000).map(|_| rng.u8(..)).collect();
        let mut out = Vec::new();
        zlib_packed(&noise, &mut out);
        assert!(out.len() <= noise.len() + 11, "{}", out.len());
        let mut back = Vec::new();
        assert!(crate::net::deflate::inflate(true, &out, &mut back, 4000));
        assert_eq!(back, noise);
    }
}
