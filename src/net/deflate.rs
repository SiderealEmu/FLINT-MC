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

use super::pack::{self, Packer};
use super::quick::{self, Quick};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use crate::memory::Kept;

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

/// A reusable deflate compressor (avoids re-allocating zlib state per packet). The state of
/// each format takes some 300 KB, so it is made when it is first needed.
pub struct Deflater {
    level: u32,
    raw: Option<Compress>,
    zlib: Option<Compress>,
}

impl Deflater {
    pub fn new(level: u32) -> Self {
        Self { level, raw: None, zlib: None }
    }

    /// The state for one format, ready for a new stream.
    fn fresh(state: &mut Option<Compress>, level: u32, zlib: bool) -> &mut Compress {
        let c = state.get_or_insert_with(|| Compress::new(Compression::new(level), zlib));
        c.reset();
        c
    }

    fn run(c: &mut Compress, input: &[u8], out: &mut Vec<u8>) {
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
        Self::run(Self::fresh(&mut self.raw, self.level, false), input, out)
    }

    /// Append raw deflate blocks that say `input` and end on a whole byte, with more to come.
    pub fn part(&mut self, input: &[u8], out: &mut Vec<u8>) {
        let c = Self::fresh(&mut self.raw, self.level, false);
        out.reserve(input.len() + 64);
        loop {
            let consumed = c.total_in() as usize;
            c.compress_vec(&input[consumed..], out, FlushCompress::Sync).expect("deflate never fails on valid input");
            // Done once everything is in and there was room left for what came out.
            if c.total_in() as usize == input.len() && out.len() < out.capacity() {
                return;
            }
            out.reserve(out.capacity().max(256));
        }
    }

    /// Append a complete zlib stream (Java packets).
    pub fn zlib(&mut self, input: &[u8], out: &mut Vec<u8>) {
        Self::run(Self::fresh(&mut self.zlib, self.level, true), input, out)
    }
}

// Compressor/decompressor state is large (window + hash tables, hundreds of KB). Keeping
// one per connection would dominate per-player memory, so the server has a few, and connections
// borrow one for the duration of a single (synchronous) call.
static PACKERS: Kept<Packer> = Kept::new();
static SMALL_PACKERS: Kept<Packer> = Kept::new();
static QUICK: Kept<Quick> = Kept::new();
/// By their levels. Players are tuned to a handful (the configured one, a faster one for local
/// players, a stronger one for struggling connections), and chunks have their own
/// (`SplicedTail`).
static DEFLATERS: [Kept<Deflater>; 10] = [const { Kept::new() }; 10];
/// For raw deflate streams, and for those of zlib.
static INFLATERS: [Kept<Decompress>; 2] = [const { Kept::new() }; 2];

/// Appends `input` as a zlib stream made by Flint's own compressor: smaller than zlib's, for
/// packets that many clients get. What it learns from them it keeps apart from what it knows of
/// chunks.
pub fn zlib_packed(input: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x78, 0x01]);
    let from = out.len();
    SMALL_PACKERS.with(Packer::default, |p| p.pack(input, 64, false, out));
    if out.len() - from > input.len() + 5 && input.len() <= u16::MAX as usize {
        out.truncate(from);
        stored_block(input, out);
        // (The last one.)
        out[from] = 1;
    }
    out.extend_from_slice(&adler32(input).to_be_bytes());
}

/// The largest buffer that is kept.
const KEPT_BUFFER: usize = 256 * 1024;

static BUFFERS: Kept<Vec<u8>> = Kept::new();

/// An empty buffer for bytes that are only passed on, such as a chunk on its way into the
/// compressor. It has grown to its size before; give it to [`keep_buffer`].
pub fn take_buffer() -> Vec<u8> {
    BUFFERS.take().unwrap_or_default()
}

pub fn keep_buffer(mut b: Vec<u8>) {
    if b.capacity() <= KEPT_BUFFER {
        b.clear();
        BUFFERS.put(b);
    }
}

/// Run `f` with a compressor for `level`.
pub fn with_deflater<R>(level: u32, f: impl FnOnce(&mut Deflater) -> R) -> R {
    DEFLATERS[level.min(9) as usize].with(|| Deflater::new(level), f)
}

/// What [`press`] makes.
#[derive(Clone, Copy)]
pub enum Stream {
    /// A complete zlib stream (Java packets).
    Zlib,
    /// A complete raw deflate stream (Bedrock batches).
    Raw,
    /// Raw deflate blocks with more to come ([`Deflater::part`]).
    Part,
}

/// Appends `packet`, compressed at `level`: for what one connection sends and others may, too. If
/// one of them has just done so, its work is used again.
pub fn press(stream: Stream, level: u32, packet: &[u8], out: &mut Vec<u8>) {
    let level = level.min(9);
    super::lately::pressed(stream as u8 * 10 + level as u8, packet, out, |out| {
        // (Level 1 is for players on the same machine or network, where size hardly matters: zlib
        // then does with a lot less. Above 5 it looks harder than `Quick`, for bad lines.)
        if (2..=5).contains(&level) && packet.len() <= quick::LARGEST {
            return press_quick(stream, packet, out);
        }
        with_deflater(level, |d| match stream {
            Stream::Zlib => d.zlib(packet, out),
            Stream::Raw => d.raw(packet, out),
            Stream::Part => d.part(packet, out),
        })
    })
}

fn press_quick(stream: Stream, packet: &[u8], out: &mut Vec<u8>) {
    if let Stream::Zlib = stream {
        out.extend_from_slice(&[0x78, 0x5e]);
    }
    let from = out.len();
    let more = matches!(stream, Stream::Part);
    QUICK.with(Quick::default, |q| q.pack(packet, more, out));
    if out.len() - from > packet.len() + 5 {
        out.truncate(from);
        stored_block(packet, out);
        // (The last one, or not.)
        out[from] = !more as u8;
    }
    if let Stream::Zlib = stream {
        out.extend_from_slice(&adler32(packet).to_be_bytes());
    }
}

/// Run `f` with what unpacks a zlib (`zlib = true`) or raw deflate stream, ready for a new one.
pub fn with_inflater<R>(zlib: bool, f: impl FnOnce(&mut Decompress) -> R) -> R {
    INFLATERS[zlib as usize].with(
        || Decompress::new(zlib),
        |d| {
            d.reset(zlib);
            f(d)
        },
    )
}

/// Inflate a complete zlib (`zlib = true`) or raw deflate stream into `out`, refusing to
/// produce more than `max` bytes. Returns false on corrupt or oversized input.
pub fn inflate(zlib: bool, input: &[u8], out: &mut Vec<u8>, max: usize) -> bool {
    with_inflater(zlib, |d| {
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
    /// Raw deflate blocks of the tail. From [`SplicedTail::new`] they are sync-flushed (byte
    /// aligned, *not* final), so several spliced pieces can be chained in one stream before
    /// [`FINAL_BLOCK`]; from [`SplicedTail::last`] they end the stream.
    pub deflated: Vec<u8>,
    pub adler: u32,
    pub len: usize,
}

/// An empty, final block (of the fixed code, the shortest there is): terminates a spliced
/// deflate stream.
pub const FINAL_BLOCK: [u8; 2] = [0x03, 0x00];

impl SplicedTail {
    /// A tail that more can follow. `well`: it will go to many, so make it small.
    pub fn new(tail: &[u8], level: u32, well: bool) -> Self {
        Self::made(tail, level, well, true)
    }

    /// A tail that nothing follows: shorter than [`SplicedTail::new`] with its [`FINAL_BLOCK`]
    /// by the bytes that mark a part's end, which count in a superflat chunk's 130.
    pub fn last(tail: &[u8], level: u32, well: bool) -> Self {
        Self::made(tail, level, well, false)
    }

    /// The tail again, put behind what `out` holds.
    pub fn unpack(&self, out: &mut Vec<u8>) -> bool {
        let mut tail = Vec::with_capacity(self.len);
        let whole = inflate(false, &self.deflated, &mut tail, self.len) && tail.len() == self.len;
        out.extend_from_slice(&tail);
        whole
    }

    /// Compressed once for all who get it, so harder than `level`, the server's: a step up with
    /// zlib, or, from the default 4 on, by [`Packer`]. That takes less than twice as long and
    /// beats all of zlib's levels.
    fn made(tail: &[u8], level: u32, well: bool, more: bool) -> Self {
        // Worst case deflate expansion is tiny; this capacity makes one call sufficient.
        let mut out = take_buffer();
        out.reserve(tail.len() + tail.len() / 8 + 128);
        let packed = well && level >= 4 && tail.len() <= pack::LARGEST;
        if packed {
            let enough = if level < 6 { 24 } else { 64 };
            PACKERS.with(Packer::default, |p| p.pack(tail, enough, more, &mut out));
        }
        // It learns from what it packs, and little land says little: there zlib may do better.
        let made = out.len();
        if !packed || made < SMALL {
            let level = if level == 0 { 0 } else { (level + 1).min(9) };
            with_deflater(level, |d| if more { d.part(tail, &mut out) } else { d.raw(tail, &mut out) });
        }
        let second = &out[made..];
        // Kept for as long as the chunk is loaded: no larger than it has to be.
        let deflated = if made == 0 || !second.is_empty() && second.len() < made { second } else { &out[..made] }.to_vec();
        keep_buffer(out);
        Self { deflated, adler: adler32(tail), len: tail.len() }
    }
}

/// Bytes below which a tail is packed both ways.
const SMALL: usize = 600;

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
    2 + 5 + head_len + tail.deflated.len() + 4
}

/// zlib stream = header + stored(head) + precompressed tail + Adler-32(head ++ tail). The tail
/// ends the stream ([`SplicedTail::last`]).
pub fn zlib_splice(head: &[u8], tail: &SplicedTail, out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x78, 0x01]);
    stored_block(head, out);
    out.extend_from_slice(&tail.deflated);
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

    /// Tails made one after the other on a thread share a compressor and a buffer: zlib's come
    /// out as from new ones, and those of the packer, which learns, read back all the same.
    #[test]
    fn tails_do_not_know_of_each_other() {
        let tails: Vec<Vec<u8>> = [90_000u32, 10, 300_000, 5_000, 0].iter().map(|n| (0..*n).map(|i| (i.wrapping_mul(i) / 97 % (n % 251 + 5)) as u8).collect()).collect();
        for level in [1, 4, 6] {
            for t in &tails {
                let made = SplicedTail::new(t, level, true);
                let mut alone = Vec::new();
                Deflater::new(level + 1).part(t, &mut alone);
                assert!(made.deflated == alone || level > 1, "{} at {level}", t.len());
                let mut read = Vec::new();
                flate2::read::DeflateDecoder::new(&[&made.deflated[..], &FINAL_BLOCK].concat()[..]).read_to_end(&mut read).unwrap();
                assert!(read == *t && made.len == t.len() && made.adler == adler32(t), "{} at {level}", t.len());
            }
        }
    }

    #[test]
    fn zlib_splice_roundtrip() {
        let tail: Vec<u8> = (0..20_000u32).map(|i| (i % 13) as u8).collect();
        let t = SplicedTail::last(&tail, 6, true);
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
        let t = SplicedTail::new(&tail, 1, true);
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
