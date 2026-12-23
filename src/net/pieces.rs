//! Packets compressed once, of which every client can be sent another choice.
//!
//! In a crowd everyone is told of nearly everyone's moves, but never the same ones: nobody is
//! told of their own. Compressing each client's list by itself is the most expensive thing a
//! server with many players does, and it gains little, since moves are mostly digits that look
//! like chance.
//!
//! So one Huffman code is made for all of a tick's packets, and each packet is written in it
//! once, as a string of bits. A client's list is then one deflate block: the code, the bits of
//! the packets it gets, copied one behind the other, and the end mark. What a packet has in
//! common with the one before it (the same height, say) is written as a reference to that one.
//! Where a client is not sent the packet before, it gets the packet in a second form that
//! stands by itself.
//!
//! Whoever is sent all of them (a few players around the same animals) gets one block that zlib
//! made for everybody: it finds more that the packets have in common.

use super::deflate::{stored_block, with_deflater};
use std::ops::Range;
use std::sync::OnceLock;

/// The end mark in deflate's alphabet of literals and lengths.
const END: usize = 256;
const LITERALS: usize = 286;
const DISTANCES: usize = 30;
/// Shortest and longest references deflate knows.
const REF_MIN: usize = 3;
const REF_MAX: usize = 258;
/// First length of each of deflate's length symbols (from 257 on), and first distance of each
/// distance symbol.
const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const DIST_BASE: [u16; 30] =
    [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
/// The order in which the lengths of the code for code lengths are sent.
const LENGTHS_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// A list of packets of which anybody can be sent any choice.
#[derive(Debug, Default)]
pub struct Pieces {
    bytes: Vec<u8>,
    /// Where each packet ends.
    ends: Vec<u32>,
    coded: OnceLock<Coded>,
    /// All of them, compressed by zlib.
    whole: OnceLock<Vec<u8>>,
}

/// The packets in a Huffman code of their own.
#[derive(Debug)]
struct Coded {
    /// The start of a deflate block with the code in it.
    head: Bits,
    end: (u32, u8),
    /// Each packet as it follows the one before it, and where each one's bits end.
    after: Bits,
    after_ends: Vec<u32>,
    /// Each packet by itself.
    alone: Bits,
    alone_ends: Vec<u32>,
}

impl Pieces {
    /// Adds a packet and says its number.
    pub fn push(&mut self, write: impl FnOnce(&mut Vec<u8>)) -> u32 {
        write(&mut self.bytes);
        self.ends.push(self.bytes.len() as u32);
        self.ends.len() as u32 - 1
    }

    fn span(ends: &[u32], i: usize) -> Range<usize> {
        let start = if i == 0 { 0 } else { ends[i - 1] as usize };
        start..ends[i] as usize
    }

    /// The bytes of the packets `picks` (in rising order) as they are.
    pub fn copy(&self, picks: &[u32], out: &mut Vec<u8>) {
        for run in runs(picks) {
            out.extend_from_slice(&self.bytes[Self::span(&self.ends, run.start).start..Self::span(&self.ends, run.end - 1).end]);
        }
    }

    /// How many bytes `picks` are.
    pub fn len_of(&self, picks: &[u32]) -> usize {
        picks.iter().map(|&i| Self::span(&self.ends, i as usize).len()).sum()
    }

    /// The packets `picks` (in rising order) as a piece of a deflate stream that starts and
    /// ends at a whole byte, and that is not the stream's last. `level` is how hard zlib is to
    /// try the first time that somebody gets all of them.
    pub fn deflate(&self, picks: &[u32], level: u32, out: &mut Vec<u8>) {
        if picks.len() == self.ends.len() {
            let whole = self.whole.get_or_init(|| {
                let mut whole = Vec::new();
                match self.bytes.len() {
                    n if n <= 16 => stored_block(&self.bytes, &mut whole),
                    _ => with_deflater(level, |d| d.part(&self.bytes, &mut whole)),
                }
                whole
            });
            return out.extend_from_slice(whole);
        }
        let coded = self.coded.get_or_init(|| Coded::new(self));
        let raw = self.len_of(picks);
        let mut bits = coded.head.len() + coded.end.1 as usize + 3 + 7;
        for run in runs(picks) {
            bits += Self::span(&coded.alone_ends, run.start).len() + (coded.after_ends[run.end - 1] - coded.after_ends[run.start]) as usize;
        }
        // (The end is an empty stored block, which starts at a whole byte.)
        if bits / 8 + 4 >= raw + 5 && raw <= u16::MAX as usize {
            let mut plain = Vec::with_capacity(raw);
            self.copy(picks, &mut plain);
            return stored_block(&plain, out);
        }
        out.reserve(bits / 8 + 16);
        let mut w = Writer::new(out);
        w.copy(&coded.head, 0..coded.head.len());
        for run in runs(picks) {
            w.copy(&coded.alone, Self::span(&coded.alone_ends, run.start));
            w.copy(&coded.after, coded.after_ends[run.start] as usize..coded.after_ends[run.end - 1] as usize);
        }
        w.put(coded.end.0 as u64, coded.end.1);
        w.put(0, 3);
        w.finish();
        out.extend_from_slice(&[0, 0, 0xff, 0xff]);
    }
}

/// The stretches of numbers that follow each other.
fn runs(picks: &[u32]) -> impl Iterator<Item = Range<usize>> + '_ {
    picks.chunk_by(|a, b| a + 1 == *b).map(|run| run[0] as usize..run[0] as usize + run.len())
}

#[derive(Clone, Copy)]
enum Token {
    Byte(u8),
    /// As many bytes from so far back.
    Same(u16, u16),
}

/// The symbol of a length, with what the bits after it say and how many there are.
fn len_symbol(v: u16) -> (usize, u32, u8) {
    let s = LEN_BASE.partition_point(|&b| b <= v) - 1;
    (257 + s, (v - LEN_BASE[s]) as u32, if s < 8 || s == 28 { 0 } else { (s as u8 - 4) / 4 })
}

/// The same for a distance.
fn dist_symbol(v: u16) -> (usize, u32, u8) {
    let s = DIST_BASE.partition_point(|&b| b <= v) - 1;
    (s, (v - DIST_BASE[s]) as u32, if s < 4 { 0 } else { (s as u8 - 2) / 2 })
}

impl Coded {
    fn new(p: &Pieces) -> Coded {
        let mut tokens = Vec::with_capacity(p.bytes.len());
        let mut token_ends = Vec::with_capacity(p.ends.len());
        let (mut lit, mut dist) = ([0u32; LITERALS], [0u32; DISTANCES]);
        lit[END] = 1;
        // Everything has a code, whether as it follows or by itself. The first form is what is
        // sent nearly always.
        for b in &p.bytes {
            lit[*b as usize] = 1;
        }
        for i in 0..p.ends.len() {
            let at = Pieces::span(&p.ends, i);
            let before = if i == 0 { at.start } else { Pieces::span(&p.ends, i - 1).start };
            follow(&p.bytes, before, at, &mut tokens);
            token_ends.push(tokens.len());
        }
        for t in &tokens {
            match *t {
                Token::Byte(b) => lit[b as usize] += 16,
                Token::Same(n, back) => {
                    lit[len_symbol(n).0] += 16;
                    dist[dist_symbol(back).0] += 16;
                }
            }
        }
        let (lit, dist) = (code(&lit, 15), code(&dist, 15));
        let (mut after, mut alone) = (Bits::default(), Bits::default());
        let (mut after_ends, mut alone_ends) = (Vec::with_capacity(p.ends.len()), Vec::with_capacity(p.ends.len()));
        let mut from = 0;
        for (i, &to) in token_ends.iter().enumerate() {
            for t in &tokens[from..to] {
                match *t {
                    Token::Byte(b) => after.put(lit[b as usize]),
                    Token::Same(n, back) => {
                        let (s, rest, more) = len_symbol(n);
                        after.put(lit[s]);
                        after.put((rest, more));
                        let (s, rest, more) = dist_symbol(back);
                        after.put(dist[s]);
                        after.put((rest, more));
                    }
                }
            }
            from = to;
            for b in &p.bytes[Pieces::span(&p.ends, i)] {
                alone.put(lit[*b as usize]);
            }
            after_ends.push(after.len() as u32);
            alone_ends.push(alone.len() as u32);
        }
        Coded { head: head(&lit, &dist), end: lit[END], after, after_ends, alone, alone_ends }
    }
}

/// Writes the packet `at` as it reads behind the one that starts at `before`. Packets of a kind
/// have the same fields, so what is compared is the bytes as far from their ends.
fn follow(bytes: &[u8], before: usize, at: Range<usize>, out: &mut Vec<Token>) {
    let back = at.len();
    let mut i = at.start;
    while i < at.end {
        let same = match i.checked_sub(back) {
            Some(from) if from >= before && before < at.start => {
                let most = (at.end - i).min(REF_MAX);
                bytes[i..i + most].iter().zip(&bytes[from..]).take_while(|(a, b)| a == b).count()
            }
            _ => 0,
        };
        if same >= REF_MIN && back <= 1 << 15 {
            out.push(Token::Same(same as u16, back as u16));
            i += same;
        } else {
            out.push(Token::Byte(bytes[i]));
            i += 1;
        }
    }
}

/// A Huffman code for symbols that come as often as `counts` says, none longer than `max` bits:
/// each symbol's bits, the first one lowest, and how many they are.
fn code(counts: &[u32], max: u8) -> Vec<(u32, u8)> {
    let mut counts = counts.to_vec();
    let lengths = loop {
        let lengths = lengths(&counts);
        if lengths.iter().all(|&l| l <= max) {
            break lengths;
        }
        for c in counts.iter_mut().filter(|c| **c > 0) {
            *c = *c / 2 + 1;
        }
    };
    // As the decoder numbers them: shorter ones first, then by symbol.
    let mut next = 0u32;
    let mut out = vec![(0, 0); lengths.len()];
    for len in 1..=max {
        next <<= 1;
        for (o, _) in out.iter_mut().zip(&lengths).filter(|(_, l)| **l == len) {
            *o = (next.reverse_bits() >> (32 - len), len);
            next += 1;
        }
    }
    out
}

/// How deep each symbol lies in its Huffman tree (0: it never comes).
fn lengths(counts: &[u32]) -> Vec<u8> {
    let mut order: Vec<usize> = (0..counts.len()).filter(|&s| counts[s] > 0).collect();
    let mut out = vec![0; counts.len()];
    if let [only] = order[..] {
        out[only] = 1;
        return out;
    }
    order.sort_by_key(|&s| (counts[s], s));
    let n = order.len();
    // The nodes: first the symbols by count, then the pairs as they are made (by count, too).
    let mut weight: Vec<u64> = order.iter().map(|&s| counts[s] as u64).collect();
    let mut parent = vec![0; n * 2];
    let (mut leaf, mut pair) = (0, n);
    while weight.len() + 1 < n * 2 {
        let mut sum = 0;
        for _ in 0..2 {
            let least = if leaf < n && (pair >= weight.len() || weight[leaf] <= weight[pair]) { &mut leaf } else { &mut pair };
            sum += weight[*least];
            parent[*least] = weight.len();
            *least += 1;
        }
        weight.push(sum);
    }
    let mut depth = vec![0u8; weight.len()];
    for i in (0..weight.len().saturating_sub(1)).rev() {
        depth[i] = depth[parent[i]].saturating_add(1);
        if i < n {
            out[order[i]] = depth[i];
        }
    }
    out
}

/// The start of a block (not the last one) that brings its own codes.
fn head(lit: &[(u32, u8)], dist: &[(u32, u8)]) -> Bits {
    let used = |c: &[(u32, u8)], least: usize| c.iter().rposition(|c| c.1 > 0).map_or(0, |i| i + 1).max(least);
    let (lits, dists) = (used(lit, 257), used(dist, 1));
    let all: Vec<u8> = lit[..lits].iter().chain(&dist[..dists]).map(|c| c.1).collect();
    // The lengths, with stretches of the same: symbol, what the bits after it say, how many.
    let mut said: Vec<(usize, (u32, u8))> = Vec::new();
    for run in all.chunk_by(|a, b| a == b) {
        let (len, mut n) = (run[0] as usize, run.len());
        if len > 0 {
            said.push((len, (0, 0)));
            n -= 1;
        }
        while n > 0 {
            let (s, least, most, more) = match (len, n) {
                (_, ..3) => (len, 1, 1, 0),
                (0, ..11) => (17, 3, 10, 3),
                (0, _) => (18, 11, 138, 7),
                _ => (16, 3, 6, 2),
            };
            let take = n.min(most);
            said.push((s, ((take - least) as u32, more)));
            n -= take;
        }
    }
    let mut counts = [0; 19];
    for (s, _) in &said {
        counts[*s] += 1;
    }
    // (This code has to be a whole one, so of two symbols at least.)
    for s in 0..2 {
        counts[s] = counts[s].max((counts.iter().filter(|c| **c > 0).count() < 2) as u32);
    }
    let lens = code(&counts, 7);
    let sent = LENGTHS_ORDER.iter().rposition(|&s| lens[s].1 > 0).map_or(4, |i| (i + 1).max(4));
    let mut b = Bits::default();
    b.put((0b100, 3));
    b.put((lits as u32 - 257, 5));
    b.put((dists as u32 - 1, 5));
    b.put((sent as u32 - 4, 4));
    for &s in &LENGTHS_ORDER[..sent] {
        b.put((lens[s].1 as u32, 3));
    }
    for (s, more) in said {
        b.put(lens[s]);
        b.put(more);
    }
    b
}

/// A string of bits, the first one lowest.
#[derive(Debug, Default)]
struct Bits {
    words: Vec<u64>,
    len: usize,
}

impl Bits {
    fn len(&self) -> usize {
        self.len
    }

    fn put(&mut self, (v, n): (u32, u8)) {
        if n == 0 {
            return;
        }
        let at = self.len % 64;
        if at == 0 {
            self.words.push(0);
        }
        *self.words.last_mut().unwrap() |= (v as u64) << at;
        if at + n as usize > 64 {
            self.words.push(v as u64 >> (64 - at));
        }
        self.len += n as usize;
    }

    /// The `n` (1 to 56) bits from `at` on.
    fn get(&self, at: usize, n: usize) -> u64 {
        let (word, bit) = (at / 64, at % 64);
        let mut v = self.words[word] >> bit;
        if bit + n > 64 {
            v |= self.words[word + 1] << (64 - bit);
        }
        v & ((1 << n) - 1)
    }
}

/// Puts bits into bytes, from a whole byte on.
struct Writer<'a> {
    out: &'a mut Vec<u8>,
    /// What does not make a whole byte yet (less than 8 bits between calls).
    kept: u64,
    n: u8,
}

impl<'a> Writer<'a> {
    fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out, kept: 0, n: 0 }
    }

    /// At most 56 bits.
    fn put(&mut self, v: u64, n: u8) {
        self.kept |= v << self.n;
        self.n += n;
        let whole = self.n as usize / 8;
        self.out.extend_from_slice(&self.kept.to_le_bytes()[..whole]);
        self.kept = if whole == 8 { 0 } else { self.kept >> (whole * 8) };
        self.n %= 8;
    }

    fn copy(&mut self, from: &Bits, mut at: Range<usize>) {
        while !at.is_empty() {
            let n = at.len().min(56);
            self.put(from.get(at.start, n), n as u8);
            at.start += n;
        }
    }

    /// Fills up the last byte.
    fn finish(self) {
        if self.n > 0 {
            self.out.push(self.kept as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::deflate::FINAL_BLOCK;
    use std::io::Read;

    fn inflate(piece: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(&[piece, &FINAL_BLOCK].concat()[..]).read_to_end(&mut out).unwrap();
        out
    }

    /// Moves of a crowd as Bedrock packets.
    fn moves(rng: &mut fastrand::Rng, n: usize, flat: bool) -> Pieces {
        let mut p = Pieces::default();
        for i in 0..n {
            let y = if flat { -58.38f32 } else { rng.i32(64..80) as f32 + 1.62 };
            let mut b = vec![18, (i * 3) as u8 | 0x80, (i * 3 / 128) as u8 + 1, 1];
            for v in [rng.f32() * 80.0 - 40.0, y, rng.f32() * 80.0 - 40.0] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            let yaw = rng.u8(..);
            b.extend([rng.u8(..20), yaw, yaw]);
            p.push(|out| {
                out.push(b.len() as u8);
                out.extend(b);
            });
        }
        p
    }

    fn picks(rng: &mut fastrand::Rng, n: usize, out_of: u32) -> Vec<u32> {
        (0..n as u32).filter(|_| rng.u32(..out_of) > 0).collect()
    }

    /// Whatever the packets are and whichever are picked, they come out again.
    #[test]
    fn any_choice_reads_back() {
        let mut rng = fastrand::Rng::with_seed(3);
        for round in 0..3000 {
            let n = rng.usize(1..60);
            let mut p = Pieces::default();
            // Few different bytes and long stretches, or any bytes: codes of every shape.
            let kinds = [1, 2, 3, 20, 256][round % 5];
            let most = [4, 30, 700][round % 3];
            let mut last: Vec<u8> = Vec::new();
            for _ in 0..n {
                let mut b: Vec<u8> = (0..rng.usize(1..most)).map(|_| rng.u32(..kinds).pow(2) as u8).collect();
                // Often much like the one before.
                if rng.bool() {
                    b = last.clone();
                    for _ in 0..rng.usize(..4) {
                        let i = rng.usize(..b.len().max(1));
                        if let Some(b) = b.get_mut(i) {
                            *b = rng.u8(..);
                        }
                    }
                    if rng.u8(..4) == 0 {
                        b.push(1);
                    }
                }
                p.push(|out| out.extend_from_slice(&b));
                last = b;
            }
            for out_of in [2, 20, 10_000] {
                let picks = picks(&mut rng, n, out_of);
                let (mut plain, mut packed) = (Vec::new(), vec![0xaa]);
                p.copy(&picks, &mut plain);
                p.deflate(&picks, 4, &mut packed);
                assert_eq!(inflate(&packed[1..]), plain);
                assert_eq!(plain.len(), p.len_of(&picks));
                assert!(packed.len() <= plain.len() + 16);
            }
        }
    }

    /// Every length and distance of deflate, and pieces one after the other.
    #[test]
    fn long_references_read_back() {
        let mut rng = fastrand::Rng::with_seed(4);
        for len in (1..700).chain([1000, 3000, 9000, 20_000, 32_768, 32_769, 40_000]) {
            let b: Vec<u8> = (0..len).map(|_| rng.u8(..)).collect();
            let mut p = Pieces::default();
            for cut in [0, 0, len / 3, len - 1] {
                p.push(|out| out.extend_from_slice(&b[cut..]));
                p.push(|out| out.extend_from_slice(&b));
            }
            let (mut plain, mut packed) = (Vec::new(), Vec::new());
            for picks in [&[0, 1, 2, 3, 4, 5, 6, 7][..], &[1, 3, 4], &[]] {
                p.copy(picks, &mut plain);
                p.deflate(picks, 4, &mut packed);
            }
            assert_eq!(inflate(&packed), plain, "{len}");
        }
    }

    /// Nearly as small as zlib makes a crowd's moves at the server's own setting.
    #[test]
    fn as_small_as_deflate() {
        let mut rng = fastrand::Rng::with_seed(5);
        for (n, flat) in [(20, true), (20, false), (60, true), (60, false), (150, true), (150, false)] {
            let (mut ours, mut zlib, mut raw) = (0, 0, 0);
            for _ in 0..50 {
                let p = moves(&mut rng, n, flat);
                let own = rng.u32(..n as u32);
                let picks: Vec<u32> = (0..n as u32).filter(|i| *i != own).collect();
                let (mut plain, mut a, mut b) = (Vec::new(), Vec::new(), Vec::new());
                p.copy(&picks, &mut plain);
                p.deflate(&picks, 4, &mut a);
                with_deflater(4, |d| d.part(&plain, &mut b));
                (ours, zlib, raw) = (ours + a.len(), zlib + b.len(), raw + plain.len());
            }
            eprintln!("{n} moves, flat {flat}: {} bytes, zlib {}, as they are {}", ours / 50, zlib / 50, raw / 50);
            assert!(ours * 100 <= zlib * 107, "{ours} {zlib}");
        }
    }

    /// Run with `--ignored --nocapture`: what one client's list costs, and what a tick does.
    #[test]
    #[ignore]
    fn speed() {
        let mut rng = fastrand::Rng::with_seed(5);
        for n in [20usize, 60, 150] {
            let p = moves(&mut rng, n, false);
            let picks: Vec<u32> = (0..n as u32).filter(|i| *i != 7).collect();
            let time = |what: &str, f: &mut dyn FnMut()| {
                let best = (0..20).map(|_| {
                    let t = std::time::Instant::now();
                    (0..500).for_each(|_| f());
                    t.elapsed().as_nanos() / 500
                });
                eprintln!("{n} moves, {what}: {} ns", best.min().unwrap());
            };
            let mut out = Vec::new();
            time("zlib for one client", &mut || {
                out.clear();
                let mut plain = Vec::new();
                p.copy(&picks, &mut plain);
                with_deflater(4, |d| d.part(&plain, &mut out));
            });
            time("pieces for one client", &mut || {
                out.clear();
                p.deflate(&picks, 4, &mut out);
            });
            time("the code of a tick", &mut || {
                std::hint::black_box(Coded::new(&p));
            });
        }
    }
}
