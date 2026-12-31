//! A deflate compressor made for land.
//!
//! Chunks are most of what a server sends, and each is compressed once for everybody who gets
//! it. zlib takes the longest repeat it finds at each place. Weighing every way to say a piece
//! of land against the others makes it 6% shorter, and the compressors that do so (libdeflate's
//! high levels, zopfli) take ten times as long and more. This one takes less than twice as long
//! as zlib:
//!
//! - They go over the data several times, as what a way costs depends on the code, and the code
//!   on the ways taken. Land looks like the land before it, so here the last chunk's code gives
//!   the prices, and once is enough.
//! - Repeats are looked for only at places the cheapest ways lead to, and priced on the spot.
//!   The last places that began with the same bytes stand side by side in one number, and what
//!   they have in common with this one is worked out without branches, which on land a processor
//!   guesses wrong all the time.
//!
//! What comes out is deflate as any client reads it. How well it does: `world/wire_bench.rs`.

/// More than this at once is left to zlib.
pub const LARGEST: usize = 512 * 1024;
/// Working memory for more than this many bytes is not kept.
const KEPT: usize = 128 * 1024;

/// The first length of each length symbol, and how many bits say which it is.
const LENGTH_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
/// The same of each distance symbol.
const DISTANCE_BASE: [u16; 30] =
    [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DISTANCE_BITS: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
/// The order the lengths of the code lengths' own code are written in.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

const LONGEST: usize = 258;
const FURTHEST: usize = 32768;

/// The symbol of each length.
static LENGTH_SYMBOL: [u8; LONGEST + 1] = {
    let mut t = [0; LONGEST + 1];
    let mut l = 3;
    while l <= LONGEST {
        let mut s = 28;
        while LENGTH_BASE[s] as usize > l {
            s -= 1;
        }
        t[l] = s as u8;
        l += 1;
    }
    t
};

#[inline(always)]
fn distance_symbol(d: usize) -> usize {
    let d = d as u32 - 1;
    if d < 2 {
        return d as usize;
    }
    let top = 31 - d.leading_zeros();
    (2 * top + (d >> (top - 1) & 1)) as usize
}

/// Both alphabets in one table: bytes, [`END`] and lengths, then distances.
pub(super) const SYMBOLS: usize = DISTANCES + 32;
const END: usize = 256;
const LENGTHS: usize = 257;
const DISTANCES: usize = 288;

/// How often each symbol is used.
pub(super) type Counts = [u32; SYMBOLS];

/// A step of a way: a byte, or a length (shifted by 16) and the distance of what it repeats.
pub(super) type Step = u32;

#[inline(always)]
pub(super) fn count(h: &mut Counts, s: Step) {
    let l = (s >> 16) as usize;
    if l == 0 {
        h[(s & 255) as usize] += 1;
    } else {
        h[LENGTHS + LENGTH_SYMBOL[l] as usize] += 1;
        h[DISTANCES + distance_symbol((s & 0xffff) as usize)] += 1;
    }
}

fn sum(a: &Counts, b: &Counts) -> Counts {
    std::array::from_fn(|i| a[i] + b[i])
}

/// Prices are in 32nds of a bit.
const BIT: u32 = 32;

/// log2 in 65536ths, rounded down. (Whole numbers throughout: every machine makes the same.)
const fn log2(n: u32) -> u32 {
    let top = 31 - n.leading_zeros();
    let mut log = top << 16;
    let mut x = ((n as u64) << 32) >> top;
    let mut bit = 1 << 15;
    while bit > 0 {
        x = ((x as u128 * x as u128) >> 32) as u64;
        if x >= 2 << 32 {
            x >>= 1;
            log |= bit;
        }
        bit >>= 1;
    }
    log
}

/// n * log2(n), as a price.
#[inline]
fn n_log_n(n: u32) -> u32 {
    static SMALL: [u32; 4096] = {
        let mut t = [0; 4096];
        let mut n = 2;
        while n < 4096 {
            t[n] = (n as u64 * log2(n as u32) as u64 >> 11) as u32;
            n += 1;
        }
        t
    };
    if n < 4096 {
        return SMALL[n as usize];
    }
    let shift = 20 - n.leading_zeros();
    (SMALL[(n >> shift) as usize] << shift) + n * shift * BIT
}

/// What a block's symbols take with a code of its own, about, and how many different ones there are.
fn symbols_price(h: &Counts) -> (u32, u32) {
    let (codes, distances) = h.split_at(DISTANCES);
    let sides = [codes, distances].map(|s| n_log_n(s.iter().sum()).saturating_sub(s.iter().map(|&n| n_log_n(n)).sum()));
    (sides[0] + sides[1], h.iter().filter(|&&n| n > 0).count() as u32)
}

/// About what a block takes with a code of its own, the code included.
fn block_price(h: &Counts) -> u32 {
    let (symbols, used) = symbols_price(h);
    symbols + (65 + 5 * used) * BIT
}

/// What each step costs, in the upper half of a number; the step itself is in the lower.
struct Prices {
    byte: [u64; 256],
    /// By length.
    length: [u64; LONGEST + 1],
    /// By distance (`Prices::slot`), without the distance itself.
    distance: [u64; 512],
}

impl Prices {
    fn new(symbol: impl Fn(usize) -> u32) -> Self {
        let up = |price: u32| (price as u64) << 32;
        let length = |l: usize| {
            let s = LENGTH_SYMBOL[l] as usize;
            up(symbol(LENGTHS + s) + LENGTH_BITS[s] as u32 * BIT) | (l as u64) << 16
        };
        let distance = |d: usize| {
            let s = distance_symbol(d);
            up(symbol(DISTANCES + s) + DISTANCE_BITS[s] as u32 * BIT)
        };
        Self {
            byte: std::array::from_fn(|b| up(symbol(b)) | b as u64),
            length: std::array::from_fn(|l| if l < 3 { 0 } else { length(l) }),
            distance: std::array::from_fn(|i| distance(if i < 256 { i + 1 } else { ((i - 256) * 128 + 1).max(257) })),
        }
    }

    /// The price of going back by `d`, with `d` as the step's lower half. (Past 256, distances
    /// that have all but their lowest seven bits in common have one symbol.)
    #[inline(always)]
    fn back(&self, d: usize) -> u64 {
        let i = d - 1;
        self.distance[if i < 256 { i } else { 256 + (i >> 7) } & 511] | d as u64
    }

    /// Before anything is known.
    fn guess() -> Self {
        Self::new(|s| match s {
            0..END => 6 * BIT,
            END..DISTANCES => 4 * BIT + (s - END) as u32 * 2,
            _ => 4 * BIT,
        })
    }

    /// Those of a code made for `h`.
    fn of(h: &Counts) -> Self {
        let log = |n: u32| log2(n) >> 11;
        let (codes, distances) = h.split_at(DISTANCES);
        let all = [log(codes.iter().sum::<u32>() + 1), log(distances.iter().sum::<u32>().max(1))];
        Self::new(|s| {
            let all = all[(s >= DISTANCES) as usize];
            (if h[s] == 0 { all + BIT } else { all - log(h[s]).min(all) }).clamp(BIT, 14 * BIT)
        })
    }
}

/// The last four places that began with the same four bytes, 16 bits each, the newest lowest.
type Four = [u64; 1 << FOUR];
/// The last place that began with the same three.
type Three = [u16; 1 << THREE];
const FOUR: usize = 11;
const THREE: usize = 11;

#[inline(always)]
pub(super) fn hash<const BITS: usize>(w: u32) -> usize {
    (w.wrapping_mul(0x9E37_79B1) >> (32 - BITS)) as usize
}

/// Notes place `i`, which begins with the bytes of `w`, and says which were there before.
#[inline(always)]
fn note(four: &mut Four, three: &mut Three, w: u32, i: usize) -> (u64, u16) {
    let (a, b) = (&mut four[hash::<FOUR>(w)], &mut three[hash::<THREE>(w << 8)]);
    let were = (*a, *b);
    *a = *a << 16 | i as u64 & 0xffff;
    *b = i as u16;
    were
}

#[inline(always)]
pub(super) fn eight(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// How many bytes from `i` on are as those from `j` on, the first eight of which are.
#[inline(always)]
pub(super) fn common(b: &[u8], i: usize, j: usize) -> usize {
    let mut n = 8;
    while n < LONGEST {
        let differ = eight(b, i + n) ^ eight(b, j + n);
        if differ != 0 {
            return (n + differ.trailing_zeros() as usize / 8).min(LONGEST);
        }
        n += 8;
    }
    LONGEST
}

/// The compressor, with its working memory.
pub struct Packer {
    four: Box<Four>,
    three: Box<Three>,
    /// The input, and zeros behind it to look at without asking where it ends.
    input: Vec<u8>,
    /// For each place from the one at hand on, as far as a step may lead: the price of the
    /// cheapest way to it, and that way's last step.
    ways: Box<[u64; WINDOW + AHEAD]>,
    /// The last step to each place that ways lead to.
    last_steps: Vec<Step>,
    steps: Vec<Step>,
    blocks: Vec<Counts>,
    prices: Box<Prices>,
}

/// What is looked at behind the end of the input, and more than the longest step.
pub(super) const AHEAD: usize = LONGEST + 14;
/// How far `ways` slides at once.
const WINDOW: usize = 2048;

/// Steps in the smallest block.
const BLOCK: usize = 800;

impl Default for Packer {
    fn default() -> Self {
        Self {
            four: Box::new([0; 1 << FOUR]),
            three: Box::new([0; 1 << THREE]),
            input: Vec::new(),
            ways: Box::new([0; WINDOW + AHEAD]),
            last_steps: Vec::new(),
            steps: Vec::new(),
            blocks: Vec::new(),
            prices: Box::new(Prices::guess()),
        }
    }
}

impl Packer {
    /// Appends deflate blocks that say `input`: a whole stream, or with `more` to come a part
    /// that ends on a whole byte. A repeat of `enough` bytes is taken without looking further.
    pub fn pack(&mut self, input: &[u8], enough: usize, more: bool, out: &mut Vec<u8>) {
        assert!(input.len() <= LARGEST);
        self.find_ways(input, enough);
        self.steps.clear();
        let mut at = input.len();
        while at > 0 {
            let step = self.last_steps[at];
            self.steps.push(step);
            at -= ((step >> 16) as usize).max(1);
        }
        self.steps.reverse();
        let ends = self.divide();

        let mut w = Bits::new(out);
        let mut from = 0;
        for (k, &to) in ends.iter().enumerate() {
            write_block(&mut w, &mut self.blocks[k], &self.steps[from..to], !more && k + 1 == ends.len());
            from = to;
        }
        match more {
            true => w.end_part(),
            false if input.is_empty() => w.put(3, 10),
            false => {}
        }
        w.align();
        if input.len() > KEPT {
            (self.input, self.last_steps, self.steps) = Default::default();
        }
    }

    /// Fills `last_steps`, up to the end of `input`.
    fn find_ways(&mut self, input: &[u8], enough: usize) {
        let n = input.len();
        let p = &*self.prices;
        self.input.clear();
        self.input.extend_from_slice(input);
        self.input.resize(n + AHEAD, 0);
        let b = &self.input[..];
        let (four, three) = (&mut *self.four, &mut *self.three);
        four.fill(0);
        three.fill(0);
        if self.last_steps.len() <= n {
            self.last_steps.resize(n + 1, 0);
        }
        let last_steps = &mut self.last_steps[..=n];
        // `ways` begins with the place `start`.
        let ways = &mut *self.ways;
        let mut start = 0;
        ways[0] = 0;
        // Ways are known (or known to be missing) up to here.
        let mut known = 0;
        // The longest repeat at the place before.
        let (mut last, mut last_from) = (0, 0);
        let mut i = 0;
        while i < n {
            if i - start > WINDOW {
                ways.copy_within(i - start.., 0);
                start = i;
            }
            let at = i - start;
            last_steps[i] = ways[at] as Step;
            let here = eight(b, i);
            let (mut like_four, like_three) = note(four, three, here as u32, i);
            // The cheapest distance with this many bytes in common (7: or more), and the
            // distances with eight or more.
            let mut by_length = [1 << 60; 8];
            let mut far = [0u16; 8];
            let mut n_far = 0;
            // A place is known by its lowest 16 bits. What an entry says needs no trust: any
            // place before this one, within reach, may be compared with.
            let mut look = |place: u64| {
                let d = (i as u64).wrapping_sub(place) as usize & 0xffff;
                if d.wrapping_sub(1) < i.min(FURTHEST) {
                    let differ = eight(b, i - d) ^ here;
                    let l = (differ | 1 << 63).trailing_zeros() as usize / 8 & 7;
                    by_length[l] = by_length[l].min(p.back(d));
                    far[n_far & 7] = d as u16;
                    n_far += (differ == 0) as usize;
                }
            };
            for _ in 0..4 {
                look(like_four);
                like_four >>= 16;
            }
            look(like_three as u64);
            let (mut long, mut from) = (0, 0);
            if n_far > 0 {
                // Inside a repeat the rest of it is one, too.
                if last > 8 {
                    (long, from) = (last - 1, last_from);
                }
                for &d in &far[..n_far & 7] {
                    let d = d as usize;
                    if d == from || long >= 8 && eight(b, i + long - 7) != eight(b, i - d + long - 7) {
                        continue;
                    }
                    let l = common(b, i, i - d);
                    if l > long {
                        (long, from) = (l, d);
                    }
                }
            }
            (last, last_from) = (long, from);
            long = long.min(n - i);
            let so_far = ways[at] & !0xffff_ffff;

            if long >= enough {
                let end = i + long;
                let way = so_far + p.back(from) + p.length[long];
                let end_way = &mut ways[at + long];
                *end_way = if known < end { way } else { way.min(*end_way) };
                known = known.max(end);
                for i in i + 1..end {
                    note(four, three, eight(b, i) as u32, i);
                }
                i = end;
                last = 0;
                continue;
            }
            let mut reach = |to: usize| {
                if known < to {
                    ways[known + 1 - start..=to - start].fill(u64::MAX);
                    known = to;
                }
            };
            reach(i + 8.max(long));
            let near: &mut [u64; 8] = (&mut ways[at..at + 8]).try_into().unwrap();
            near[1] = near[1].min(so_far + p.byte[here as usize & 255]);
            let mut cheapest = by_length[7];
            for l in (3..8).rev() {
                cheapest = cheapest.min(by_length[l]);
                near[l] = near[l].min(so_far + cheapest + p.length[l]);
            }
            if long >= 8 {
                let way = so_far + p.back(from);
                for (w, &length) in ways[at + 8..=at + long].iter_mut().zip(&p.length[8..]) {
                    *w = (*w).min(way + length);
                }
            }
            i += 1;
        }
        last_steps[n] = ways[n - start] as Step;
    }

    /// Divides the steps into blocks where codes of their own are worth it. Returns the blocks'
    /// ends, with what they use in `blocks`; the prices for next time are those of it all.
    fn divide(&mut self) -> Vec<usize> {
        let blocks = &mut self.blocks;
        blocks.clear();
        let mut all = [0; SYMBOLS];
        for steps in self.steps.chunks(BLOCK) {
            let mut h = [0; SYMBOLS];
            steps.iter().for_each(|&s| count(&mut h, s));
            all = sum(&all, &h);
            blocks.push(h);
        }
        if self.steps.len() >= BLOCK / 4 {
            *self.prices = Prices::of(&all);
        }
        let mut ends: Vec<usize> = (1..=blocks.len()).map(|k| (k * BLOCK).min(self.steps.len())).collect();
        let mut alone: Vec<u32> = blocks.iter().map(block_price).collect();
        let mut joined: Vec<u32> = blocks.windows(2).map(|w| block_price(&sum(&w[0], &w[1]))).collect();
        // Those two next to each other that save the most become one, as long as any do.
        while let Some((_, k)) = (0..joined.len()).map(|k| ((alone[k] + alone[k + 1]) as i64 - joined[k] as i64, k)).max().filter(|s| s.0 > 0) {
            blocks[k] = sum(&blocks[k], &blocks[k + 1]);
            blocks.remove(k + 1);
            ends.remove(k);
            alone.remove(k + 1);
            alone[k] = joined.remove(k);
            if k < joined.len() {
                joined[k] = block_price(&sum(&blocks[k], &blocks[k + 1]));
            }
            if k > 0 {
                joined[k - 1] = block_price(&sum(&blocks[k - 1], &blocks[k]));
            }
        }
        ends
    }
}

pub(super) struct Bits<'a> {
    out: &'a mut Vec<u8>,
    held: u64,
    n: u32,
}

impl<'a> Bits<'a> {
    pub(super) fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out, held: 0, n: 0 }
    }

    /// Appends the lowest `n` bits of `v` (32 at most), which has no others.
    #[inline(always)]
    fn put(&mut self, v: u32, n: u32) {
        self.held |= (v as u64) << self.n;
        self.n += n;
        if self.n >= 32 {
            self.out.extend_from_slice(&(self.held as u32).to_le_bytes());
            self.held >>= 32;
            self.n -= 32;
        }
    }

    /// Ends on a whole byte, with more blocks to come: an empty stored block, whose length is on one.
    pub(super) fn end_part(&mut self) {
        self.put(0, 3);
        self.align();
        self.out.extend_from_slice(&[0, 0, 0xff, 0xff]);
    }

    /// Fills up to a whole byte.
    pub(super) fn align(&mut self) {
        while self.n > 0 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.n = self.n.saturating_sub(8);
        }
    }
}

/// The lengths of the best code for symbols used this often, none over `max` bits. There are
/// two at least, as some readers want.
fn code_lengths(counts: &[u32], max: usize, lengths: &mut [u8]) {
    lengths.fill(0);
    // Sorted by use, with the symbol in the lowest nine bits.
    let mut used = [0u32; DISTANCES];
    let mut n = 0;
    for (s, &c) in counts.iter().enumerate().filter(|(_, c)| **c > 0) {
        used[n] = c << 9 | s as u32;
        n += 1;
    }
    let used = &mut used[..n];
    let symbol = |u: u32| u as usize & 511;
    if n < 2 {
        let s = used.first().map_or(0, |&u| symbol(u));
        lengths[s] = 1;
        lengths[(s == 0) as usize] = 1;
        return;
    }
    used.sort_unstable();
    // Huffman's tree: the two least used become one, until one is left. Leaves are 0..n, and
    // the joints after them come in order of use by themselves.
    let mut joints = [0u32; DISTANCES];
    let mut parent = [0u16; 2 * DISTANCES];
    let (mut leaf, mut joint) = (0, 0);
    for k in 0..n - 1 {
        for _ in 0..2 {
            let least = if leaf < n && (joint >= k || used[leaf] >> 9 <= joints[joint]) {
                joints[k] += used[leaf] >> 9;
                leaf += 1;
                leaf - 1
            } else {
                joints[k] += joints[joint];
                joint += 1;
                n + joint - 1
            };
            parent[least] = (n + k) as u16;
        }
    }
    let mut depth = [0u16; 2 * DISTANCES];
    let mut of_length = [0u32; 16];
    for i in (0..2 * n - 2).rev() {
        depth[i] = depth[parent[i] as usize] + 1;
        if i < n {
            of_length[(depth[i] as usize).min(max)] += 1;
        }
    }
    // Where the tree was too deep, room is made by making shorter codes longer.
    let mut room: u32 = (1..=max).map(|l| of_length[l] << (max - l)).sum();
    while room > 1 << max {
        of_length[max] -= 1;
        let l = (1..max).rev().find(|&l| of_length[l] > 0).unwrap();
        of_length[l] -= 1;
        of_length[l + 1] += 2;
        room -= 1;
    }
    let mut rarest = used.iter();
    for l in (1..=max).rev() {
        rarest.by_ref().take(of_length[l] as usize).for_each(|&u| lengths[symbol(u)] = l as u8);
    }
}

/// The codes that go with the lengths, ready to be written; the length is above bit 16.
const fn codes(lengths: &[u8], codes: &mut [u32]) {
    let mut next = [0u16; 17];
    let mut i = 0;
    while i < lengths.len() {
        next[lengths[i] as usize + 1] += (lengths[i] > 0) as u16;
        i += 1;
    }
    let mut l = 1;
    while l < 17 {
        next[l] = (next[l - 1] + next[l]) << 1;
        l += 1;
    }
    i = 0;
    while i < lengths.len() {
        let l = lengths[i] as usize;
        if l > 0 {
            codes[i] = (next[l].reverse_bits() >> (16 - l)) as u32 | (l as u32) << 16;
            next[l] += 1;
        }
        i += 1;
    }
}

/// The lengths of the code that every reader knows, and the code.
static FIXED: ([u8; SYMBOLS], [u32; SYMBOLS]) = {
    let mut lengths = [8; SYMBOLS];
    let mut s = 144;
    while s < SYMBOLS {
        lengths[s] = if s < 256 { 9 } else if s < 280 { 7 } else if s < DISTANCES { 8 } else { 5 };
        s += 1;
    }
    let mut code = [0; SYMBOLS];
    let (codes_of, distances) = code.split_at_mut(DISTANCES);
    let (l, d) = lengths.split_at(DISTANCES);
    codes(l, codes_of);
    codes(d, distances);
    (lengths, code)
};

/// How many bits a block's symbols take.
fn size(h: &Counts, lengths: &[u8; SYMBOLS]) -> u32 {
    h.iter().zip(lengths).map(|(&n, &l)| n * l as u32).sum()
}

pub(super) fn write_block(w: &mut Bits, h: &mut Counts, steps: &[Step], last: bool) {
    h[END] = 1;
    // Most small blocks are shorter with the code every reader knows, which needs no description,
    // and it shows before another is made. (A description takes hardly ever less than this.)
    let fixed = size(h, &FIXED.0);
    let (symbols, used) = symbols_price(h);
    if fixed * BIT <= symbols + (60 + 4 * used) * BIT {
        w.put(2 | last as u32, 3);
        return write_steps(w, &FIXED.1, steps);
    }
    let mut lengths = [0u8; SYMBOLS];
    code_lengths(&h[..286], 15, &mut lengths[..286]);
    code_lengths(&h[DISTANCES..DISTANCES + 30], 15, &mut lengths[DISTANCES..DISTANCES + 30]);

    // The code's own description: its lengths, runs of the same said as one.
    let used = |s: &[u8]| s.iter().rposition(|&l| l > 0).map_or(0, |i| i + 1);
    let (n_codes, n_distances) = (used(&lengths[..286]), used(&lengths[DISTANCES..]));
    let mut said = Vec::with_capacity(SYMBOLS);
    said.extend_from_slice(&lengths[..n_codes]);
    said.extend_from_slice(&lengths[DISTANCES..DISTANCES + n_distances]);
    // (Symbol, what follows it, in how many bits.)
    let mut runs: Vec<(u8, u32, u32)> = Vec::with_capacity(SYMBOLS);
    for run in said.chunk_by(|a, b| a == b) {
        let (l, mut n) = (run[0], run.len());
        if l > 0 {
            runs.push((l, 0, 0));
            n -= 1;
        }
        while n >= 3 {
            let (symbol, least, most, bits) = match l {
                0 if n > 10 => (18, 11, 138, 7),
                0 => (17, 3, 10, 3),
                _ => (16, 3, 6, 2),
            };
            runs.push((symbol, (n.min(most) - least) as u32, bits));
            n -= n.min(most);
        }
        runs.extend((0..n).map(|_| (l, 0, 0)));
    }
    let mut run_counts = [0; 19];
    runs.iter().for_each(|r| run_counts[r.0 as usize] += 1);
    let mut run_lengths = [0; 19];
    code_lengths(&run_counts, 7, &mut run_lengths);
    let n_orders = ORDER.iter().rposition(|&o| run_lengths[o] > 0).map_or(4, |i| (i + 1).max(4));

    // The code that every reader knows is worse, but needs no description.
    let description = 14 + 3 * n_orders as u32 + runs.iter().map(|r| run_lengths[r.0 as usize] as u32 + r.2).sum::<u32>();
    if fixed <= description + size(h, &lengths) {
        w.put(2 | last as u32, 3);
        return write_steps(w, &FIXED.1, steps);
    }
    w.put(4 | last as u32, 3);
    w.put(n_codes as u32 - 257, 5);
    w.put(n_distances as u32 - 1, 5);
    w.put(n_orders as u32 - 4, 4);
    ORDER[..n_orders].iter().for_each(|&o| w.put(run_lengths[o] as u32, 3));
    let mut run_codes = [0; 19];
    codes(&run_lengths, &mut run_codes);
    for (symbol, extra, bits) in runs {
        let c = run_codes[symbol as usize];
        w.put(c & 0xffff, c >> 16);
        w.put(extra, bits);
    }

    let mut code = [0; SYMBOLS];
    codes(&lengths[..DISTANCES], &mut code[..DISTANCES]);
    codes(&lengths[DISTANCES..], &mut code[DISTANCES..]);
    write_steps(w, &code, steps);
}

fn write_steps(w: &mut Bits, code: &[u32; SYMBOLS], steps: &[Step]) {
    // A symbol, and which of its lengths or distances.
    let mut with = |symbol: usize, extra: u32, bits: u8| {
        let c = code[symbol];
        w.put(c & 0xffff | extra << (c >> 16), (c >> 16) + bits as u32);
    };
    for &step in steps {
        let l = (step >> 16) as usize;
        if l == 0 {
            with((step & 255) as usize, 0, 0);
            continue;
        }
        let s = LENGTH_SYMBOL[l] as usize;
        with(LENGTHS + s, l as u32 - LENGTH_BASE[s] as u32, LENGTH_BITS[s]);
        let d = step & 0xffff;
        let s = distance_symbol(d as usize);
        with(DISTANCES + s, d - DISTANCE_BASE[s] as u32, DISTANCE_BITS[s]);
    }
    with(END, 0, 0);
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn read(stream: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(stream), &mut out).unwrap();
        out
    }

    /// Bytes of every kind: noise, few values, runs, and repeats of what came before.
    pub fn bytes(rng: &mut fastrand::Rng, len: usize) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::with_capacity(len);
        while out.len() < len {
            let size = rng.u32(0..12);
            let n = rng.usize(1..=1 << size).min(len - out.len());
            let kinds = rng.u8(1..=255);
            match rng.u8(0..4) {
                0 => out.extend((0..n).map(|_| rng.u8(..))),
                1 => out.extend((0..n).map(|_| rng.u8(..kinds))),
                2 => out.extend(std::iter::repeat_n(kinds, n)),
                _ => {
                    for d in std::iter::repeat_n(rng.usize(0..=out.len().min(70_000)), n) {
                        out.push(if d == 0 { 0 } else { out[out.len() - d] });
                    }
                }
            }
        }
        out
    }

    #[test]
    fn everything_reads_back() {
        let mut rng = fastrand::Rng::with_seed(7);
        let mut p = Packer::default();
        for round in 0..600 {
            let len = match round % 6 {
                0 => rng.usize(0..20),
                1 | 2 => rng.usize(0..400),
                5 if round % 60 == 5 => rng.usize(..LARGEST),
                _ => rng.usize(..60_000),
            };
            let input = bytes(&mut rng, len);
            let enough = [3, 8, 24, 64, 258][rng.usize(..5)];
            let mut out = vec![1, 2, 3];
            p.pack(&input, enough, false, &mut out);
            assert!(read(&out[3..]) == input, "round {round}, {len} bytes");
        }
    }

    /// Parts stand anywhere in a stream, between others and stored blocks.
    #[test]
    fn parts_read_back() {
        let mut rng = fastrand::Rng::with_seed(8);
        let mut p = Packer::default();
        for _ in 0..100 {
            let (mut out, mut want) = (Vec::new(), Vec::new());
            for _ in 0..rng.usize(..6) {
                let len = rng.usize(..3000);
                let part = bytes(&mut rng, len);
                match rng.bool() {
                    true => crate::net::deflate::stored_block(&part, &mut out),
                    false => p.pack(&part, 24, true, &mut out),
                }
                want.extend(part);
            }
            out.extend_from_slice(&crate::net::deflate::FINAL_BLOCK);
            assert!(read(&out) == want);
        }
    }

    /// Codes stay within what the format allows, however uneven the use.
    #[test]
    fn codes_are_never_too_long() {
        for max in [7, 15] {
            let n = if max == 7 { 19 } else { 30 };
            let (mut a, mut b) = (1, 1);
            let counts: Vec<u32> = (0..n).map(|_| (a, (a, b) = (b, a + b)).0).collect();
            let mut lengths = vec![0; n];
            code_lengths(&counts, max, &mut lengths);
            assert!(lengths.iter().all(|&l| (1..=max as u8).contains(&l)), "{lengths:?}");
            assert_eq!(lengths.iter().map(|&l| 1u32 << (max as u8 - l)).sum::<u32>(), 1 << max, "a full code");
        }
    }
}
