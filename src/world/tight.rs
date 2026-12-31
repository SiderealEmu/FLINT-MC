//! The tightest form of a chunk: what `stow` writes down of it, by somebody who knows land.
//!
//! LZ4 and deflate look for stretches of bytes that were there before. In land there are few: a
//! hill or a vein of ore is a lump, and no two are alike. But whoever sees the blocks to the west,
//! to the north and below can nearly always say what the next one will be. So a section is told here
//! cube by cube (4 x 4 x 4 blocks): which kinds are in it, and then for each kind where, four
//! blocks at once. What is likely takes a small part of a bit, by rANS (Duda, "Asymmetric numeral
//! systems", 2013). Light is told the same way, level by level.
//!
//! How likely everything is was learnt from natural land once and for all (`learn`, below) and lies
//! in the program (`src/assets/likely.bin`). So nothing has to be learnt anew for each chunk, and
//! nothing written down with it. Four blocks at once and no learning also make it four times as fast
//! as it was with either: 0.3 ms a chunk, in half the room deflate needs. What people built is less
//! likely and takes more, but never more than by LZ4. The rest of a chunk goes through deflate.

use super::bricks::{Bricks, Yard};
use super::chunk::{Packed, light_sections};
use super::stow::{BRICKS, CELLS, VEILED};
use super::veil::Veil;
use crate::memory::Kept;
use crate::net::deflate::{inflate, keep_buffer, take_buffer, with_deflater};

// ---------------------------------------------------------------- what is how likely

/// Chances are in so many parts, as a power of two.
const PARTS: u32 = 12;
/// Situations in which one of sixteen things comes next, and where they begin.
const FIRST_OF_TWO: usize = 0;
const FIRST: usize = 512;
const LATER: usize = 1024;
const LEVEL: usize = 1536; // 1,024 for the sky's light and as many for lamps'
const LUMP: usize = LEVEL + 2048;
const SITUATIONS: usize = LUMP + 64;
/// The same where it is yes or no.
const AS_BEFORE: usize = 0;
const THERE_TOO: usize = 8;
const MORE: usize = THERE_TOO + 256;
const KIND: usize = MORE + 2;
const SINGLE: usize = KIND + 128;
const LUMPS: usize = SINGLE + 128;
const ROWS: usize = LUMPS + 128;
const QUESTIONS: usize = ROWS + 16;

/// Where one of sixteen begins among the parts, and how many it has.
#[derive(Clone, Copy)]
struct Share {
    start: u16,
    parts: u16,
}

/// What `src/assets/likely.bin` says: for each situation where each of the sixteen begins (the first at 0), for each
/// question how many parts are a yes. Two bytes each, the lower one first. The test `learn` makes it.
struct Likely {
    shares: [[Share; 16]; SITUATIONS],
    /// The likeliest one of each situation.
    most: [u8; SITUATIONS],
    yes: [u16; QUESTIONS],
}

static LIKELY: Likely = {
    let file = include_bytes!("../assets/likely.bin");
    assert!(file.len() == (SITUATIONS * 16 + QUESTIONS) * 2, "it was learnt for other situations");
    let mut all = Likely { shares: [[Share { start: 0, parts: 0 }; 16]; SITUATIONS], most: [0; SITUATIONS], yes: [0; QUESTIONS] };
    let mut i = file.len() / 2;
    let mut end = 0;
    while i > 0 {
        i -= 1;
        let v = u16::from_le_bytes([file[i * 2], file[i * 2 + 1]]);
        if i >= SITUATIONS * 16 {
            all.yes[i - SITUATIONS * 16] = v;
            continue;
        }
        if i % 16 == 15 {
            end = 1 << PARTS;
        }
        let shares = &mut all.shares[i / 16];
        shares[i % 16] = Share { start: v, parts: end - v };
        end = v;
        let most = &mut all.most[i / 16];
        if i % 16 == 15 || shares[i % 16].parts > shares[*most as usize].parts {
            *most = (i % 16) as u8;
        }
    }
    all
};

/// Writes or reads: each of these gives back what is there. Who reads does not look at what it is given.
trait Teller {
    fn one_of(&mut self, situation: usize, which: usize) -> usize;
    fn is(&mut self, question: usize, it: bool) -> bool;
    /// Comes before every `ENOUGH` of them at the latest.
    fn room(&mut self) {}
}
const ENOUGH: usize = 8 * 1024;

/// So many numbers are worked on in turns: the machine does them side by side.
const TURNS: usize = 4;

/// What was said, to be written down from its end.
#[derive(Default)]
struct Writer {
    said: Vec<Share>,
    n: usize,
}

impl Writer {
    #[inline(always)]
    fn say(&mut self, share: Share) {
        self.said[self.n] = share;
        self.n += 1;
    }

    /// Writes all of it behind `out` and forgets it.
    fn finish(&mut self, out: &mut Vec<u8>) {
        let from = out.len();
        // (No one of them takes more than two bytes.)
        out.resize(from + self.n * 2 + TURNS * 4, 0);
        let (mut all, mut at) = ([1u32 << 16; TURNS], out.len());
        for (i, said) in self.said[..self.n].iter().enumerate().rev() {
            let (x, start, parts) = (&mut all[i % TURNS], said.start as u32, said.parts as u32);
            // Two bytes go if there would be no room for this. (Nobody can guess when, so there is no branch.)
            let full = *x as u64 >= (parts as u64) << (32 - PARTS);
            out[at - 2..at].copy_from_slice(&(*x as u16).to_le_bytes());
            at -= full as usize * 2;
            *x >>= full as u32 * 16;
            *x = *x / parts << PARTS | (*x % parts + start);
        }
        self.n = 0;
        for x in all.iter().rev() {
            at -= 4;
            out[at..at + 4].copy_from_slice(&x.to_le_bytes());
        }
        let n = out.len();
        out.copy_within(at..n, from);
        out.truncate(from + n - at);
    }
}

impl Teller for Writer {
    #[inline(always)]
    fn one_of(&mut self, situation: usize, which: usize) -> usize {
        self.say(LIKELY.shares[situation][which & 15]);
        which
    }
    #[inline(always)]
    fn is(&mut self, question: usize, it: bool) -> bool {
        let yes = LIKELY.yes[question];
        self.say(if it { Share { start: 0, parts: yes } } else { Share { start: yes, parts: (1 << PARTS) - yes } });
        it
    }
    #[inline(always)]
    fn room(&mut self) {
        if self.said.len() < self.n + ENOUGH {
            self.said.resize((self.n + ENOUGH) * 3 / 2, Share { start: 0, parts: 1 });
        }
    }
}

struct Reader<'a> {
    all: [u32; TURNS],
    turn: usize,
    left: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(body: &'a [u8]) -> Self {
        let (all, left) = body.as_chunks::<4>().0.split_at(TURNS);
        Reader { all: std::array::from_fn(|i| u32::from_le_bytes(all[i])), turn: 0, left: &body[body.len() - left.len() * 4 - body.len() % 4..] }
    }
    #[inline(always)]
    fn at(&self) -> u32 {
        self.all[self.turn % TURNS] & ((1 << PARTS) - 1)
    }
    #[inline(always)]
    fn next(&mut self, share: Share) {
        let x = &mut self.all[self.turn % TURNS];
        *x = share.parts as u32 * (*x >> PARTS) + (*x & ((1 << PARTS) - 1)) - share.start as u32;
        self.turn += 1;
        if *x < 1 << 16
            && let Some((two, left)) = self.left.split_first_chunk()
        {
            *x = *x << 16 | u16::from_le_bytes(*two) as u32;
            self.left = left;
        }
    }
}

impl Teller for Reader<'_> {
    #[inline(always)]
    fn one_of(&mut self, situation: usize, _: usize) -> usize {
        let at = self.at();
        let shares = &LIKELY.shares[situation];
        // Nearly always it is the likeliest one: the machine goes on with that before it has looked.
        let mut which = LIKELY.most[situation] as usize;
        let share = shares[which % 16];
        if at.wrapping_sub(share.start as u32) >= share.parts as u32 {
            // (The first one begins at 0.)
            which = shares.iter().fold(0, |n, v| n + (v.start as u32 <= at) as usize) - 1;
        }
        self.next(shares[which % 16]);
        which
    }
    #[inline(always)]
    fn is(&mut self, question: usize, _: bool) -> bool {
        let yes = LIKELY.yes[question];
        let it = self.at() < yes as u32;
        self.next(if it { Share { start: 0, parts: yes } } else { Share { start: yes, parts: (1 << PARTS) - yes } });
        it
    }
}

// ---------------------------------------------------------------- blocks

/// More kinds in one section than these are left to deflate.
const KINDS: usize = 64;

/// 4096 numbers below 64, one byte each.
pub type Values = [u8; 4096];

/// Where cube `n` begins, and block `i` of it from there.
#[inline(always)]
fn first(n: usize) -> usize {
    (n & 0x30) << 6 | (n & 0xc) << 4 | (n & 3) << 2
}
#[inline(always)]
fn row(r: usize) -> usize {
    (r & 0xc) << 6 | (r & 3) << 4
}

/// A byte for each of four bits, all ones where it is set.
const SPREAD: [u32; 16] = {
    let mut all = [0; 16];
    let mut i = 0;
    while i < 64 {
        all[i / 4] |= (0xff * (i / 4 >> (i % 4) & 1) as u32) << (i % 4 * 8);
        i += 1;
    }
    all
};

/// For each kind the blocks of it: a row of sixteen in a number, with one row more to the north and below.
struct Planes(Box<[[u16; 17 * 17]; KINDS]>);

/// In which cubes which kinds are, a bit each. (With one more on three sides, where nothing is.)
struct Sets([u64; 125]);

impl Sets {
    #[inline(always)]
    fn at(n: usize) -> usize {
        (n >> 4) * 25 + (n >> 2 & 3) * 5 + (n & 3) + 31
    }
}

const fn single(set: u64) -> bool {
    set.is_power_of_two()
}

/// Which kinds are in a cube. `own`: the truth, for who writes.
#[inline(always)]
fn set_of<T: Teller>(t: &mut T, [west, north, below]: [u64; 3], bits: u32, own: u64) -> u64 {
    // Mostly the same single one as around it.
    let before = if below != 0 { below } else if north != 0 { north } else { west };
    if single(before) {
        let alike = single(below) as usize | ((west == below) as usize) << 1 | ((north == below) as usize) << 2;
        if t.is(AS_BEFORE + alike, own == before) {
            return before;
        }
    }
    let (mut set, around) = (0, west | north | below);
    let mut left = around;
    while left != 0 {
        let i = left.trailing_zeros();
        left &= left - 1;
        let at = (west >> i & 1 | (north >> i & 1) << 1 | (below >> i & 1) << 2) as usize;
        let at = at | ((set != 0) as usize) << 3 | ((left == 0) as usize) << 4 | (single(around) as usize) << 5 | (i.min(3) as usize) << 6;
        set |= (t.is(THERE_TOO + at, own >> i & 1 != 0) as u64) << i;
    }
    while set == 0 || t.is(MORE + single(set) as usize, own & !set != 0) {
        let new = (own & !set).trailing_zeros();
        let mut so_far = 1;
        for k in (0..bits).rev() {
            so_far = so_far << 1 | t.is(KIND + (1 << bits) + so_far - 1, new >> k & 1 != 0) as usize;
        }
        set |= 1 << (so_far - (1 << bits));
    }
    set
}

/// Where in cube `n` this kind is. `free`: where no other is, `last`: how many come after it.
#[inline(always)]
fn places<T: Teller>(t: &mut T, plane: &mut [u16; 17 * 17], n: usize, nth: usize, last: usize, free: u64, own: u64) -> u64 {
    let (y, z, x) = (n >> 4, n >> 2 & 3, (n & 3) * 4);
    let mut found = 0;
    for r in 0..16 {
        let to_say = (free >> (r * 4)) as usize & 15;
        if to_say == 0 {
            continue;
        }
        let at = (y * 4 + (r >> 2) + 1) * 17 + z * 4 + (r & 3) + 1;
        let four = |at: usize| (plane[at] >> x) as usize & 15;
        // (At the edge of the section the other neighbour has to do.)
        let (mut north, mut below) = (four(at - 1), four(at - 17));
        if y == 0 && r < 4 {
            below = north;
        }
        if z == 0 && r & 3 == 0 {
            north = below;
        }
        let west = if x == 0 { below & 1 } else { (plane[at] >> (x - 1)) as usize & 1 };
        let own = (own >> (r * 4)) as usize & 15;
        let four = if to_say == 15 {
            let which = if nth > 0 { LATER } else if last == 1 { FIRST_OF_TWO } else { FIRST };
            t.one_of(which + (north | below << 4 | west << 8), own)
        } else {
            // Some are of another kind already.
            let corner = (plane[at - 18] >> x) as usize & 15;
            let (mut found, mut west) = (0, west);
            for i in 0..4 {
                if to_say >> i & 1 != 0 {
                    let around = west | (north >> i & 1) << 1 | (below >> i & 1) << 2 | (corner >> i & 1) << 3;
                    west = t.is(SINGLE + (around | nth.min(2) << 4 | ((last > 1) as usize) << 6), own >> i & 1 != 0) as usize;
                    found |= west << i;
                } else {
                    west = 0;
                }
            }
            found
        };
        plane[at] |= (four as u16) << x;
        found |= (four as u64) << (r * 4);
    }
    found
}

/// All blocks of a section of `kinds` kinds. `cube`: what is in it and where each kind is, for who writes; for who
/// reads it gets the same.
#[inline(always)]
fn section<T: Teller>(t: &mut T, planes: &mut Planes, kinds: usize, mut cube: impl FnMut(usize, &mut u64, &mut [u64; KINDS])) {
    let bits = usize::BITS - (kinds - 1).leading_zeros();
    planes.0[..kinds].iter_mut().for_each(|p| *p = [0; 17 * 17]);
    let (mut sets, mut masks) = (Sets([0; 125]), [0; KINDS]);
    for n in 0..64 {
        t.room();
        let mut own = 0;
        cube(n, &mut own, &mut masks);
        let at = Sets::at(n);
        let set = set_of(t, [sets.0[at - 1], sets.0[at - 5], sets.0[at - 25]], bits, own);
        sets.0[at] = set;
        let (mut left, mut free, mut nth) = (set, u64::MAX, 0);
        while left != 0 {
            let kind = left.trailing_zeros() as usize;
            left &= left - 1;
            let last = left.count_ones() as usize;
            if last == 0 {
                // All that is left.
                let (from, x) = (((n >> 4) * 4 + 1) * 17 + (n >> 2 & 3) * 4 + 1, (n & 3) * 4);
                for r in 0..16 {
                    planes.0[kind][from + (r >> 2) * 17 + (r & 3)] |= ((free >> (r * 4)) as u16 & 15) << x;
                }
                masks[kind] = free;
            } else {
                masks[kind] = places(t, &mut planes.0[kind], n, nth, last, free, masks[kind]);
                free &= !masks[kind];
                nth += 1;
            }
        }
        let mut own = set;
        cube(n | READ, &mut own, &mut masks);
    }
}
/// `cube` is called a second time with what was read.
const READ: usize = 64;

fn write_section(t: &mut impl Teller, planes: &mut Planes, kinds: usize, v: &Values) {
    section(t, planes, kinds, |n, own, masks| {
        if n >= READ {
            return;
        }
        // Eight blocks in each number, by two rows.
        const EACH: u64 = 0x0101_0101_0101_0101;
        let four = |r: usize| u32::from_le_bytes(std::array::from_fn(|x| v[first(n) + row(r) + x])) as u64;
        let cube: [u64; 8] = std::array::from_fn(|i| four(i * 2) | four(i * 2 + 1) << 32);
        let mut set = 0u64;
        let mut left = u64::MAX;
        while left != 0 {
            let at = left.trailing_zeros() as usize;
            let kind = (cube[at / 8] >> (at % 8 * 8)) as usize % KINDS;
            // The highest bit of each byte that is this kind (all are below 0x80), and then those together.
            let such = |w: u64| ((EACH << 7) - (w ^ (EACH * kind as u64)) & EACH << 7) >> 7;
            let mask = cube.iter().rev().fold(0, |all, w| all << 8 | such(*w).wrapping_mul(0x0102_0408_1020_4080) >> 56);
            set |= 1 << kind;
            masks[kind] = mask;
            left &= !mask;
        }
        *own = set;
    });
}

fn read_section(t: &mut impl Teller, planes: &mut Planes, kinds: usize, v: &mut Values) {
    section(t, planes, kinds, |n, own, masks| {
        if n < READ {
            return;
        }
        let from = first(n % READ);
        let mut left = *own;
        let mut rows = [0u32; 16];
        while left != 0 {
            let kind = left.trailing_zeros();
            left &= left - 1;
            let mask = masks[kind as usize];
            rows.iter_mut().enumerate().for_each(|(r, to)| *to |= SPREAD[(mask >> (r * 4)) as usize & 15] & (kind * 0x0101_0101));
        }
        for (r, four) in rows.iter().enumerate() {
            v[from + row(r)..][..4].copy_from_slice(&four.to_le_bytes());
        }
    });
}

// ---------------------------------------------------------------- light

/// All levels of a section: first which cubes are of one level, then the others block by block.
#[inline(always)]
fn levels<T: Teller>(t: &mut T, lamps: bool, v: &mut Values) {
    const NONE: u8 = 0xff;
    let mut lumps = [NONE; 125];
    let mut others = 0u64;
    t.room();
    for n in 0..64 {
        let (at, from) = (Sets::at(n), first(n));
        let around = [lumps[at - 25], lumps[at - 5], lumps[at - 1]];
        let likely = around.into_iter().find(|&l| l != NONE);
        let as_many = around.iter().filter(|&&l| Some(l) == likely).count();
        let ragged = [n >> 4, n >> 2 & 3, n & 3].iter().zip(around).filter(|(at, l)| **at > 0 && *l == NONE).count();
        let which = match likely {
            None => 0,
            Some(0) => 1,
            Some(15) => 2,
            Some(_) => 3,
        };
        let question = LUMPS + (as_many | ragged << 2 | which << 4 | (lamps as usize) << 6);
        let level = v[from];
        if t.is(question, (0..16).all(|r| v[from + row(r)..][..4] == [level; 4])) {
            let level = t.one_of(LUMP + likely.map_or(16, |l| l as usize) * 3 + as_many.min(2), level as usize) as u8;
            (0..16).for_each(|r| v[from + row(r)..][..4].fill(level));
            lumps[at] = level;
        } else {
            others |= 1 << n;
        }
    }
    // (What comes later is not looked at: whoever reads does not know it yet.)
    let from = LEVEL + (lamps as usize) * 1024;
    while others != 0 {
        let n = others.trailing_zeros() as usize;
        others &= others - 1;
        let mut steady = 0;
        for r in 0..16 {
            let at = first(n) + row(r);
            // Light grows or fades by the same from block to block, so a row mostly follows from three others.
            let four = |v: &Values, at: usize| -> [u8; 4] { std::array::from_fn(|i| v[at + i]) };
            let guess: [u8; 4] = match (at & 0xf0 != 0, at >> 8 != 0) {
                (true, true) => {
                    let (north, below, both) = (four(v, at - 16), four(v, at - 256), four(v, at - 272));
                    std::array::from_fn(|i| (north[i] + below[i]).saturating_sub(both[i]).min(15))
                }
                (true, false) => four(v, at - 16),
                (false, true) => four(v, at - 256),
                _ => [0; 4],
            };
            let question = ROWS + (steady | (guess == [guess[0]; 4]) as usize * 4 | (lamps as usize) << 3);
            let as_guessed = t.is(question, four(v, at) == guess);
            steady = steady << 1 & 3 | as_guessed as usize;
            if as_guessed {
                v[at..at + 4].copy_from_slice(&guess);
                continue;
            }
            for i in at..at + 4 {
                let (west, north, below) = (i & 15 != 0, i & 0xf0 != 0, i >> 8 != 0);
                let some = if below { v[i - 256] } else if north { v[i - 16] } else if west { v[i - 1] } else { 0 };
                let west = if west { v[i - 1] } else { some };
                let north = if north { v[i - 16] } else { some };
                let below = if below { v[i - 256] } else { some };
                let most = west.max(north).max(below);
                let less = |v: u8| (most - v).min(3) as usize;
                let situation = from + (most as usize | less(west) << 4 | less(north) << 6 | less(below) << 8);
                v[i] = t.one_of(situation, v[i] as usize) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------- a whole chunk

/// In place of how many numbers a section in cubes has: it is told here, and only its palette follows.
const TOLD: u16 = u16::MAX;
/// Added to the bits of one that is not in cubes: the same.
const PLAIN: u8 = 0x40;
/// In place of 1 and 2 before the light of a section (`stow`): the same.
const LIGHT: u8 = 3;
const LIGHT_CUBES: u8 = 4;

/// What is needed on the way: kept for the next one.
struct Tools {
    said: Writer,
    planes: Planes,
    values: Box<[u16; 4096]>,
    cubes: Vec<u16>,
}
static TOOLS: Kept<Box<Tools>> = Kept::new();

fn tools() -> Box<Tools> {
    TOOLS.take().unwrap_or_else(|| Box::new(Tools { said: Writer::default(), planes: Planes(Box::new([[0; 17 * 17]; KINDS])), values: Box::new([0; 4096]), cubes: Vec::new() }))
}

/// The parts of what `stow` wrote, one after the other.
struct Parts<'a> {
    left: &'a [u8],
}

impl<'a> Parts<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, b) = self.left.split_at(n);
        self.left = b;
        a
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> u16 {
        let b = self.take(2);
        u16::from_le_bytes([b[0], b[1]])
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(*self.take(4).first_chunk().expect("four"))
    }
    fn numbers(&mut self, n: usize) -> Vec<u16> {
        self.take(n * 2).as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect()
    }
}

/// In place of how long the rest is: nothing was told, all of it went through deflate.
const ALL: u32 = u32::MAX;

/// What `stow` wrote of a chunk of `sections` sections, in a third of the room. If it takes more than
/// `most` this way it is like no land there is, and left to deflate.
pub fn pack(raw: &[u8], sections: usize, most: usize) -> Box<[u8]> {
    let mut tools = tools();
    let (mut said, mut rest, mut out) = (std::mem::take(&mut tools.said), take_buffer(), take_buffer());
    split(raw, sections, &mut said, &mut tools, &mut rest);
    out.extend([0; 4]);
    with_deflater(HARD, |d| d.raw(&rest, &mut out));
    let n = (out.len() - 4) as u32;
    out[..4].copy_from_slice(&n.to_le_bytes());
    said.finish(&mut out);
    if out.len() > most {
        out.clear();
        out.extend(ALL.to_le_bytes());
        with_deflater(HARD, |d| d.raw(raw, &mut out));
    }
    let body = out.as_slice().into();
    keep_buffer(out);
    keep_buffer(rest);
    tools.said = said;
    TOOLS.put(tools);
    body
}

/// One section by itself: numbers below `kinds` (`Veil`).
pub fn pack_rocks(rocks: &Values, kinds: usize) -> Vec<u8> {
    let mut tools = tools();
    let (mut said, mut out) = (std::mem::take(&mut tools.said), Vec::new());
    write_section(&mut said, &mut tools.planes, kinds, rocks);
    said.finish(&mut out);
    tools.said = said;
    TOOLS.put(tools);
    out
}

/// What `pack_rocks` was given.
pub fn unpack_rocks(body: &[u8], kinds: usize) -> Values {
    let (mut tools, mut rocks) = (tools(), [0; 4096]);
    read_section(&mut Reader::new(body), &mut tools.planes, kinds, &mut rocks);
    TOOLS.put(tools);
    rocks
}

/// The level of deflate for the rest: the next ones take up to twice the time for another twentieth.
const HARD: u32 = 3;

/// What `pack` was given, or the same chunk in cubes laid another way.
pub fn unpack(body: &[u8], sections: usize) -> Vec<u8> {
    let mut r = Parts { left: body };
    let n = r.u32();
    if n == ALL {
        let mut raw = Vec::new();
        assert!(inflate(false, r.left, &mut raw, usize::MAX), "it was packed by us");
        return raw;
    }
    let mut rest = take_buffer();
    assert!(inflate(false, r.take(n as usize), &mut rest, usize::MAX), "it was packed by us");
    let mut tools = tools();
    let raw = join(&rest, sections, &mut Reader::new(r.left), &mut tools);
    keep_buffer(rest);
    TOOLS.put(tools);
    raw
}

/// Tells what can be told, and writes the rest down.
fn split(raw: &[u8], sections: usize, t: &mut impl Teller, tools: &mut Tools, rest: &mut Vec<u8>) {
    let Tools { planes, values, .. } = tools;
    let mut r = Parts { left: raw };
    // Here is how much room the cubes need that are not told.
    let mut room = r.u32();
    let start = rest.len();
    rest.extend([0; 4]);
    let mut section = |t: &mut _, values: &[u16; 4096], kinds| write_section(t, planes, kinds, &values.map(|v| v as u8));
    for _ in 0..sections {
        for _ in 0..2 {
            let kind = r.u8();
            match kind {
                0 => {
                    rest.push(kind);
                    rest.extend(r.take(2));
                }
                VEILED => {
                    // (That is told in less this way, and comes out as it was.)
                    let kinds = r.take(8);
                    let mut piece = || {
                        let n = r.u16() as usize;
                        room -= Yard::room(n) as u32;
                        one(r.take(n * 2))
                    };
                    let pieces = [piece(), piece()];
                    let bricks = Veil::from_parts(u64::from_le_bytes(*kinds.as_array().expect("eight")), pieces).glance();
                    let (palette, bits) = bricks.palette();
                    rest.push(kind);
                    rest.extend(kinds);
                    rest.extend([palette.len() as u8, bits]);
                    palette.iter().for_each(|v| rest.extend(v.to_le_bytes()));
                    bricks.unpack(values);
                    section(t, values, palette.len());
                }
                BRICKS | CELLS => {
                    let (there, n) = (r.left, r.u16());
                    let cubes = r.take(if n == 0 { 1 } else { n as usize * 2 });
                    rest.push(kind);
                    if kind == BRICKS && n != 0 {
                        let bricks = one(cubes);
                        let (palette, bits) = bricks.palette();
                        if (2..=KINDS).contains(&palette.len()) {
                            rest.extend(TOLD.to_le_bytes());
                            rest.extend([palette.len() as u8, bits]);
                            palette.iter().for_each(|v| rest.extend(v.to_le_bytes()));
                            bricks.unpack(values);
                            section(t, values, palette.len());
                            room -= Yard::room(n as usize) as u32;
                            continue;
                        }
                    }
                    rest.extend(&there[..2 + cubes.len()]);
                }
                bits => {
                    let n = r.u16();
                    let palette = r.take(n as usize * 2);
                    let longs = r.take(Packed::words(bits, 4096) * 8);
                    let data = Packed::from_words(bits, longs.as_chunks().0.iter().map(|b| u64::from_le_bytes(*b)).collect());
                    data.unpack(&mut values[..]);
                    // (A file may have more there than the values.)
                    let told = (2..=KINDS as u16).contains(&n) && values.iter().all(|v| *v < n) && Packed::pack(bits, &values[..]).longs() == data.longs();
                    rest.push(if told { bits | PLAIN } else { bits });
                    rest.extend(n.to_le_bytes());
                    rest.extend(palette);
                    if told { section(t, values, n as usize) } else { rest.extend(longs) }
                }
            }
        }
        rest.extend(r.take(6));
    }
    for i in 0..light_sections() * 2 {
        let kind = r.u8();
        let there = r.left;
        let mut all = match kind {
            0 => {
                rest.push(kind);
                rest.push(r.u8());
                continue;
            }
            1 => {
                rest.push(LIGHT);
                let two = r.take(2048);
                std::array::from_fn(|i| two[i / 2] >> (i % 2 * 4) & 15)
            }
            _ => {
                let n = r.u16();
                let cubes = r.take(if n == 0 { 1 } else { n as usize * 2 });
                if n == 0 {
                    rest.push(kind);
                    rest.extend(&there[..3]);
                    continue;
                }
                rest.push(LIGHT_CUBES);
                room -= Yard::room(n as usize) as u32;
                let rows = one(cubes).nibbles();
                std::array::from_fn(|i| (rows[i / 16] >> (i % 16 * 4)) as u8 & 15)
            }
        };
        levels(t, i >= light_sections(), &mut all);
    }
    rest.extend(r.left);
    rest[start..start + 4].copy_from_slice(&room.to_le_bytes());
}

/// The cubes that somebody wrote down, by themselves.
fn one(raw: &[u8]) -> Bricks {
    let raw = raw.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b));
    Yard::new(Yard::room(raw.len())).put(raw)
}

/// Undoes `split`.
fn join(rest: &[u8], sections: usize, t: &mut impl Teller, tools: &mut Tools) -> Vec<u8> {
    let Tools { planes, cubes, .. } = tools;
    let mut r = Parts { left: rest };
    let mut room = r.u32();
    let mut raw = Vec::with_capacity(16 * 1024);
    raw.extend([0; 4]);
    let mut v = [0u8; 4096];
    // Writes how many numbers the cubes are, and the numbers.
    let mut put = |cubes: &mut Vec<u16>, raw: &mut Vec<u8>| {
        room += Yard::room(cubes.len()) as u32;
        raw.extend((cubes.len() as u16).to_le_bytes());
        cubes.drain(..).for_each(|v| raw.extend(v.to_le_bytes()));
    };
    let four_bits = |v: &[u8; 4096]| -> [u64; 256] {
        let rows = v.as_chunks::<16>().0;
        std::array::from_fn(|i| rows[i].iter().rev().fold(0, |row, &v| row << 4 | v as u64))
    };
    for _ in 0..sections {
        for _ in 0..2 {
            let kind = r.u8();
            match kind {
                0 => {
                    raw.push(kind);
                    raw.extend(r.take(2));
                }
                VEILED => {
                    raw.push(kind);
                    let rock = r.take(8);
                    raw.extend(rock);
                    let (kinds, bits) = (r.u8() as usize, r.u8());
                    let palette = r.numbers(kinds);
                    read_section(t, planes, kinds, &mut v);
                    let laid = if bits > 4 { Bricks::lay_bytes(&v, usize::MAX, cubes) } else { Bricks::lay_rows(&four_bits(&v), usize::MAX, cubes) };
                    assert!(laid, "they were in cubes");
                    Bricks::with_palette(&palette, bits, cubes);
                    let bricks = Yard::new(Yard::room(cubes.len())).put(cubes.drain(..));
                    let veil = Veil::of(&bricks, u64::from_le_bytes(*rock.as_array().expect("eight"))).expect("it was worth it before");
                    for piece in veil.parts().1 {
                        cubes.extend(piece.raw());
                        put(cubes, &mut raw);
                    }
                }
                BRICKS | CELLS => {
                    raw.push(kind);
                    let n = r.u16();
                    if n != TOLD {
                        raw.extend(n.to_le_bytes());
                        raw.extend(r.take(if n == 0 { 1 } else { n as usize * 2 }));
                        continue;
                    }
                    let (kinds, bits) = (r.u8() as usize, r.u8());
                    let palette = r.numbers(kinds);
                    read_section(t, planes, kinds, &mut v);
                    let laid = if bits > 4 { Bricks::lay_bytes(&v, usize::MAX, cubes) } else { Bricks::lay_rows(&four_bits(&v), usize::MAX, cubes) };
                    assert!(laid, "they were in cubes");
                    Bricks::with_palette(&palette, bits, cubes);
                    put(cubes, &mut raw);
                }
                bits => {
                    let told = bits & PLAIN != 0;
                    let bits = bits & !PLAIN;
                    let n = r.u16();
                    raw.push(bits);
                    raw.extend(n.to_le_bytes());
                    raw.extend(r.take(n as usize * 2));
                    if told {
                        read_section(t, planes, n as usize, &mut v);
                        Packed::pack(bits, &v.map(|v| v as u16)).longs().iter().for_each(|v| raw.extend(v.to_le_bytes()));
                    } else {
                        raw.extend(r.take(Packed::words(bits, 4096) * 8));
                    }
                }
            }
        }
        raw.extend(r.take(6));
    }
    for i in 0..light_sections() * 2 {
        let kind = r.u8();
        match kind {
            0 => {
                raw.push(kind);
                raw.push(r.u8());
            }
            LIGHT | LIGHT_CUBES => {
                levels(t, i >= light_sections(), &mut v);
                if kind == LIGHT {
                    raw.push(1);
                    raw.extend(v.as_chunks::<2>().0.iter().map(|v| v[0] | v[1] << 4));
                } else {
                    raw.push(2);
                    assert!(Bricks::lay_rows(&four_bits(&v), usize::MAX, cubes), "they were in cubes");
                    put(cubes, &mut raw);
                }
            }
            _ => {
                raw.push(kind);
                raw.extend(r.take(3));
            }
        }
    }
    raw.extend(r.left);
    raw[..4].copy_from_slice(&room.to_le_bytes());
    raw
}

#[cfg(test)]
mod tests {
    use super::super::chunk::Chunk;
    use super::super::stow::Stowed;
    use super::super::wire_bench::view;
    use super::*;

    /// Counts how often what is said.
    struct Learner {
        ones: Vec<[u64; 16]>,
        answers: Vec<[u64; 2]>,
    }

    impl Teller for Learner {
        fn one_of(&mut self, situation: usize, which: usize) -> usize {
            self.ones[situation][which] += 1;
            which
        }
        fn is(&mut self, question: usize, it: bool) -> bool {
            self.answers[question][it as usize] += 1;
            it
        }
    }

    impl Learner {
        /// `src/assets/likely.bin`: everything has a chance, however small.
        fn file(&self) -> Vec<u8> {
            let mut file = Vec::new();
            for ones in &self.ones {
                let all = ones.iter().sum::<u64>();
                let mut parts = ones.map(|n| (n * ((1 << PARTS) - 16) + all / 2).checked_div(all).map_or(1 << PARTS >> 4, |v| v.max(1)));
                let most = (0..16).max_by_key(|&i| parts[i]).unwrap();
                parts[most] = parts[most] + (1 << PARTS) - parts.iter().sum::<u64>();
                let mut start = 0;
                for n in parts {
                    file.extend((start as u16).to_le_bytes());
                    start += n;
                }
            }
            for [no, yes] in &self.answers {
                file.extend((((yes * 2 + 1 << PARTS) / ((no + yes) * 2 + 2)).clamp(16, (1 << PARTS) - 16) as u16).to_le_bytes());
            }
            file
        }
    }

    fn raw(c: &Chunk) -> Vec<u8> {
        let mut out = Vec::new();
        Stowed::write(c, &mut out).unwrap();
        out
    }

    /// Chunks as they are around players.
    fn land(dim: &str, seed: i64, radius: i32) -> Vec<Chunk> {
        let settled = |mut c: Chunk| {
            c.settle(None);
            c
        };
        view(dim, seed, radius).into_values().map(settled).collect()
    }

    /// Learns from land what is how likely and writes `src/assets/likely.bin`:
    /// `cargo test --release world::tight::tests::learn -- --ignored --nocapture`.
    /// (Whoever changes a situation or a question above has to run it again.)
    #[test]
    #[ignore]
    fn learn() {
        let mut l = Learner { ones: vec![[0; 16]; SITUATIONS], answers: vec![[0; 2]; QUESTIONS] };
        let lands = [("overworld", 1..=40), ("nether", 1..=12), ("end", 1..=2)];
        for (dim, seeds) in lands {
            for c in seeds.flat_map(|seed| land(dim, seed, 9)) {
                split(&raw(&c), c.sections.len(), &mut l, &mut tools(), &mut Vec::new());
            }
        }
        let to = concat!(env!("CARGO_MANIFEST_DIR"), "/src/assets/likely.bin");
        std::fs::write(to, l.file()).unwrap();
        eprintln!("written: {to}");
    }

    /// How small it gets and how long it takes, on land that nothing was learnt from:
    /// `cargo test --release tight_bench -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn tight_bench() {
        for (dim, seed) in [("overworld", 12345), ("overworld", 777), ("nether", 12345), ("end", 12345)] {
            let chunks = land(dim, seed, 8);
            let raws: Vec<(Vec<u8>, usize)> = chunks.iter().map(|c| (raw(c), c.sections.len())).collect();
            let n = raws.len();
            let quick = raws.iter().map(|(r, _)| lz4_flex::block::compress(r).len()).sum::<usize>() / n;
            let mut best = [f64::MAX; 2];
            let mut size = 0;
            for _ in 0..5 {
                let t = std::time::Instant::now();
                let packed: Vec<_> = raws.iter().map(|(r, sections)| pack(r, *sections, usize::MAX)).collect();
                best[0] = best[0].min(t.elapsed().as_secs_f64());
                let t = std::time::Instant::now();
                packed.iter().zip(&raws).for_each(|(p, (_, sections))| drop(std::hint::black_box(unpack(p, *sections))));
                best[1] = best[1].min(t.elapsed().as_secs_f64());
                size = packed.iter().map(|p| p.len()).sum::<usize>() / n;
            }
            let us = |k: usize| best[k] * 1e6 / n as f64;
            eprintln!("{dim} seed {seed}: {n} chunks, LZ4 {quick} bytes, tight {size}; {:.0} us to pack, {:.0} to unpack", us(0), us(1));
        }
    }

    /// Land comes out byte by byte as it was written down, and far smaller than by LZ4.
    #[test]
    fn land_is_tight() {
        for dim in ["overworld", "nether", "end"] {
            let (mut quick, mut tight) = (0, 0);
            for c in land(dim, 4711, 2) {
                let raw = raw(&c);
                let packed = pack(&raw, c.sections.len(), usize::MAX);
                assert!(unpack(&packed, c.sections.len()) == raw);
                quick += lz4_flex::block::compress(&raw).len();
                tight += packed.len();
            }
            assert!(tight * 2 < quick, "{dim}: {tight} of {quick}");
        }
    }

    /// Whatever may come, also what no land is like.
    #[test]
    fn everything_comes_out_the_same() {
        let mut rng = fastrand::Rng::with_seed(5);
        let mut tools = tools();
        let mut values = Box::new([0u8; 4096]);
        for round in 0..300 {
            let kinds = rng.usize(2..=KINDS);
            let few = rng.usize(1..=kinds);
            let still = rng.u32(1..400);
            let mut v = 0;
            values.iter_mut().for_each(|to| *to = {
                if rng.u32(..still) == 0 {
                    v = rng.usize(..few) as u8;
                }
                v
            });
            let mut said = Writer::default();
            write_section(&mut said, &mut tools.planes, kinds, &values);
            let mut light = values.map(|v| v % 16);
            levels(&mut said, round % 2 == 0, &mut light);
            let mut body = Vec::new();
            said.finish(&mut body);
            let mut r = Reader::new(&body);
            let mut back = [0xaa; 4096];
            read_section(&mut r, &mut tools.planes, kinds, &mut back);
            assert!(back == *values);
            levels(&mut r, round % 2 == 0, &mut back);
            assert!(back == light);
            assert!(r.left.is_empty() && r.all == [1 << 16; TURNS]);
        }
    }
}
