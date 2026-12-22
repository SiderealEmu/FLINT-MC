//! Compression helpers, including "deflate splicing".
//!
//! Most chunk packets differ only in a few header bytes (the chunk X/Z). Instead of
//! re-compressing kilobytes of identical data for every chunk and every player, we
//! compress the shared tail once and, per packet, prepend a tiny *stored* deflate block
//! holding the header. A deflate stream may freely mix block types, and the tail was
//! compressed standalone (so it never back-references the header), which makes the
//! result a valid stream. For zlib (Java) the Adler-32 checksum of the whole payload is
//! derived from the two halves with `adler32_combine`, so no byte is ever re-scanned.
//!
//! Bedrock batches are spliced the same way out of parts that many players get
//! ([`Deflater::part`]): each was compressed by itself and ends on a whole byte, so it can
//! stand anywhere in a stream.

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use std::cell::RefCell;

const ADLER_BASE: u32 = 65521;

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // 5552 is the largest n such that 255n(n+1)/2 + (n+1)(BASE-1) fits in u32.
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= ADLER_BASE;
        b %= ADLER_BASE;
    }
    (b << 16) | a
}

/// Combine Adler-32 checksums of two concatenated buffers (port of zlib's algorithm).
pub fn adler32_combine(adler1: u32, adler2: u32, len2: usize) -> u32 {
    let rem = (len2 % ADLER_BASE as usize) as u32;
    let mut sum1 = adler1 & 0xffff;
    let mut sum2 = (rem * sum1) % ADLER_BASE;
    sum1 += (adler2 & 0xffff) + ADLER_BASE - 1;
    sum2 += (adler1 >> 16) + (adler2 >> 16) + ADLER_BASE - rem;
    if sum1 >= ADLER_BASE {
        sum1 -= ADLER_BASE;
    }
    if sum1 >= ADLER_BASE {
        sum1 -= ADLER_BASE;
    }
    if sum2 >= ADLER_BASE << 1 {
        sum2 -= ADLER_BASE << 1;
    }
    if sum2 >= ADLER_BASE {
        sum2 -= ADLER_BASE;
    }
    sum1 | (sum2 << 16)
}

/// A reusable deflate compressor (avoids re-allocating zlib state per packet).
pub struct Deflater {
    raw: Compress,
    zlib: Compress,
}

impl Deflater {
    pub fn new(level: u32) -> Self {
        Self {
            raw: Compress::new(Compression::new(level), false),
            zlib: Compress::new(Compression::new(level), true),
        }
    }

    fn run(c: &mut Compress, input: &[u8], out: &mut Vec<u8>) {
        c.reset();
        let start = out.len();
        out.reserve(input.len() / 2 + 64);
        loop {
            let consumed = c.total_in() as usize;
            let status = c
                .compress_vec(&input[consumed..], out, FlushCompress::Finish)
                .expect("deflate never fails on valid input");
            if status == Status::StreamEnd {
                break;
            }
            out.reserve(out.capacity().max(256));
        }
        debug_assert!(out.len() >= start);
    }

    /// Append a complete raw deflate stream (Bedrock batches).
    pub fn raw(&mut self, input: &[u8], out: &mut Vec<u8>) {
        Self::run(&mut self.raw, input, out)
    }

    /// Append raw deflate blocks that say `input` and end on a whole byte, with more to come.
    pub fn part(&mut self, input: &[u8], out: &mut Vec<u8>) {
        self.raw.reset();
        out.reserve(input.len() + 64);
        loop {
            let consumed = self.raw.total_in() as usize;
            self.raw.compress_vec(&input[consumed..], out, FlushCompress::Sync).expect("deflate never fails on valid input");
            // Done once everything is in and there was room left for what came out.
            if self.raw.total_in() as usize == input.len() && out.len() < out.capacity() {
                return;
            }
            out.reserve(out.capacity().max(256));
        }
    }

    /// Append a complete zlib stream (Java packets).
    pub fn zlib(&mut self, input: &[u8], out: &mut Vec<u8>) {
        Self::run(&mut self.zlib, input, out)
    }
}

// Compressor/decompressor state is large (window + hash tables, hundreds of KB). Keeping
// one per connection would dominate per-player memory, so each worker thread owns one
// set and connections borrow it for the duration of a single (synchronous) call.
thread_local! {
    static DEFLATER: RefCell<Vec<(u32, Deflater)>> = const { RefCell::new(Vec::new()) };
    static INFLATE_ZLIB: RefCell<Option<Decompress>> = const { RefCell::new(None) };
    static INFLATE_RAW: RefCell<Option<Decompress>> = const { RefCell::new(None) };
}

/// Levels kept per thread. Players are tuned to a handful of levels (the configured one, a
/// faster one for local players, a stronger one for struggling connections); keeping each
/// avoids rebuilding a compressor whenever two players on one thread differ.
const KEPT_LEVELS: usize = 3;

/// Run `f` with this thread's compressor for `level`.
pub fn with_deflater<R>(level: u32, f: impl FnOnce(&mut Deflater) -> R) -> R {
    DEFLATER.with(|cell| {
        let mut list = cell.borrow_mut();
        let i = match list.iter().position(|(l, _)| *l == level) {
            Some(i) => i,
            None => {
                if list.len() >= KEPT_LEVELS {
                    list.remove(0);
                }
                list.push((level, Deflater::new(level)));
                list.len() - 1
            }
        };
        f(&mut list[i].1)
    })
}

/// Inflate a complete zlib (`zlib = true`) or raw deflate stream into `out`, refusing to
/// produce more than `max` bytes. Returns false on corrupt or oversized input.
pub fn inflate(zlib: bool, input: &[u8], out: &mut Vec<u8>, max: usize) -> bool {
    let cell = if zlib { &INFLATE_ZLIB } else { &INFLATE_RAW };
    cell.with(|c| {
        let mut slot = c.borrow_mut();
        let d = slot.get_or_insert_with(|| Decompress::new(zlib));
        d.reset(zlib);
        loop {
            out.reserve((input.len() * 4).clamp(256, 1 << 20));
            let consumed = d.total_in() as usize;
            let before = out.len();
            match d.decompress_vec(&input[consumed..], out, FlushDecompress::Finish) {
                Ok(Status::StreamEnd) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
            if out.len() > max {
                return false;
            }
            if d.total_in() as usize >= input.len() && out.len() == before {
                // Input exhausted without a stream end: accept what we have (sync-flushed
                // senders) only if something was produced.
                return !out.is_empty();
            }
        }
    })
}

/// A payload compressed once and shared, ready to be spliced behind a small header.
pub struct SplicedTail {
    /// Raw deflate blocks of the tail, sync-flushed (byte aligned, *not* final), so
    /// several spliced pieces can be chained in one stream before [`FINAL_BLOCK`].
    pub deflated: Vec<u8>,
    pub adler: u32,
    pub len: usize,
}

/// An empty, final stored block: terminates a spliced deflate stream.
pub const FINAL_BLOCK: [u8; 5] = [0x01, 0x00, 0x00, 0xff, 0xff];

impl SplicedTail {
    pub fn new(tail: &[u8], level: u32) -> Self {
        let mut c = Compress::new(Compression::new(level), false);
        // Worst case deflate expansion is tiny; this capacity makes one call sufficient,
        // but loop anyway in case the output buffer fills.
        let mut deflated = Vec::with_capacity(tail.len() + tail.len() / 8 + 128);
        loop {
            let consumed = c.total_in() as usize;
            c.compress_vec(&tail[consumed..], &mut deflated, FlushCompress::Sync).expect("deflate");
            if c.total_in() as usize == tail.len() && deflated.len() < deflated.capacity() {
                break;
            }
            deflated.reserve(deflated.capacity());
        }
        // Kept for as long as the chunk is loaded: give back the room the worst case needed.
        deflated.shrink_to_fit();
        Self { deflated, adler: adler32(tail), len: tail.len() }
    }
}

/// Write a non-final stored deflate block containing `head`.
#[inline]
pub fn stored_block(head: &[u8], out: &mut Vec<u8>) {
    debug_assert!(head.len() <= u16::MAX as usize);
    let n = head.len() as u16;
    out.push(0x00); // BFINAL=0, BTYPE=00 (stored), padded to the byte boundary
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&(!n).to_le_bytes());
    out.extend_from_slice(head);
}

/// Length of the zlib stream produced by [`zlib_splice`] for a given head length.
#[inline]
pub fn zlib_splice_len(head_len: usize, tail: &SplicedTail) -> usize {
    2 + 5 + head_len + tail.deflated.len() + FINAL_BLOCK.len() + 4
}

/// zlib stream = header + stored(head) + precompressed tail + Adler-32(head ++ tail).
pub fn zlib_splice(head: &[u8], tail: &SplicedTail, out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x78, 0x01]);
    stored_block(head, out);
    out.extend_from_slice(&tail.deflated);
    out.extend_from_slice(&FINAL_BLOCK);
    let adler = adler32_combine(adler32(head), tail.adler, tail.len);
    out.extend_from_slice(&adler.to_be_bytes());
}

/// Append one spliced piece (stored head + precompressed tail) to a raw deflate stream.
/// Finish the stream with [`FINAL_BLOCK`].
pub fn raw_splice(head: &[u8], tail: &SplicedTail, out: &mut Vec<u8>) {
    stored_block(head, out);
    out.extend_from_slice(&tail.deflated);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn adler_combine_matches() {
        let a = b"hello world, this is the head";
        let b: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut all = a.to_vec();
        all.extend_from_slice(&b);
        assert_eq!(adler32_combine(adler32(a), adler32(&b), b.len()), adler32(&all));
    }

    #[test]
    fn zlib_splice_roundtrip() {
        let tail: Vec<u8> = (0..20_000u32).map(|i| (i % 13) as u8).collect();
        let t = SplicedTail::new(&tail, 6);
        let head = [1u8, 2, 3, 4, 5, 6, 7, 8, 9];
        let mut out = Vec::new();
        zlib_splice(&head, &t, &mut out);
        assert_eq!(out.len(), zlib_splice_len(head.len(), &t));
        let mut dec = Vec::new();
        flate2::read::ZlibDecoder::new(&out[..]).read_to_end(&mut dec).unwrap();
        let mut want = head.to_vec();
        want.extend_from_slice(&tail);
        assert_eq!(dec, want);
    }

    #[test]
    fn parts_stand_anywhere_in_a_stream() {
        let mut rng = fastrand::Rng::with_seed(3);
        for level in [1, 4, 6] {
            let mut d = Deflater::new(level);
            for _ in 0..200 {
                let (mut out, mut want) = (Vec::new(), Vec::new());
                for _ in 0..rng.usize(..6) {
                    let kinds = rng.u8(1..=255);
                    let bytes: Vec<u8> = (0..rng.usize(..5000)).map(|_| rng.u8(..kinds)).collect();
                    match rng.bool() {
                        true => stored_block(&bytes, &mut out),
                        false => d.part(&bytes, &mut out),
                    }
                    want.extend(bytes);
                }
                out.extend_from_slice(&FINAL_BLOCK);
                let mut got = Vec::new();
                flate2::read::DeflateDecoder::new(&out[..]).read_to_end(&mut got).unwrap();
                assert!(got == want);
            }
        }
    }

    #[test]
    fn raw_splice_roundtrip() {
        let tail: Vec<u8> = (0..5000u32).map(|i| (i % 3) as u8).collect();
        let t = SplicedTail::new(&tail, 1);
        let mut out = Vec::new();
        raw_splice(b"abc", &t, &mut out);
        raw_splice(b"de", &t, &mut out);
        out.extend_from_slice(&FINAL_BLOCK);
        let mut dec = Vec::new();
        flate2::read::DeflateDecoder::new(&out[..]).read_to_end(&mut dec).unwrap();
        assert_eq!(&dec[..3], b"abc");
        assert_eq!(&dec[3..3 + tail.len()], &tail[..]);
        assert_eq!(&dec[3 + tail.len()..5 + tail.len()], b"de");
        assert_eq!(dec.len(), 5 + 2 * tail.len());
    }
}
