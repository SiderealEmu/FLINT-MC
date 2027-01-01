//! The flood fill under the light engine: it moves the light of 256 blocks at a time.
//!
//! The usual way (vanilla's, and this one's before) is a queue: take a block, look at its six
//! neighbours, put those that get brighter into the queue. Here the levels of a layer of 16 by
//! 16 blocks are four sets of bits, one for each bit of a level, and what stops light is a set
//! as well. The blocks of one level then give their light to a neighbour all at once: shift
//! the set by a block, take away what stops light and what is bright enough already, and what
//! is left has the next level. Levels go from the brightest down, so each block gets its light
//! once, however many sources there are; taking light away works the same way. Layers are
//! looked up when light first comes to them, and only those it changed are written back.
//!
//! Blocks that let light through some of their faces only (slabs, stairs, snow) are rare. They
//! are kept out of the sets' way and looked at one by one.

use super::chunk::{Blocks, Chunk, Indices, Inside, Light, Lit};
use super::light::{self, DOWN, LightView, UP};
use crate::data::blocks::registry;
use std::borrow::Cow;
use std::ops::{BitAnd, BitOr, BitOrAssign, Not, Range};

// ---------------------------------------------------------------- sets of blocks

/// Some of the 256 blocks of a layer: x, then z.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Bits([u64; 4]);

const NONE: Bits = Bits([0; 4]);
const ALL: Bits = Bits([!0; 4]);
/// The first of each row of sixteen.
const FIRST: u64 = 0x0001_0001_0001_0001;

impl BitAnd for Bits {
    type Output = Bits;
    #[inline(always)]
    fn bitand(self, o: Bits) -> Bits {
        Bits([self.0[0] & o.0[0], self.0[1] & o.0[1], self.0[2] & o.0[2], self.0[3] & o.0[3]])
    }
}
impl BitOr for Bits {
    type Output = Bits;
    #[inline(always)]
    fn bitor(self, o: Bits) -> Bits {
        Bits([self.0[0] | o.0[0], self.0[1] | o.0[1], self.0[2] | o.0[2], self.0[3] | o.0[3]])
    }
}
impl BitOrAssign for Bits {
    #[inline(always)]
    fn bitor_assign(&mut self, o: Bits) {
        *self = *self | o;
    }
}
impl Not for Bits {
    type Output = Bits;
    #[inline(always)]
    fn not(self) -> Bits {
        Bits([!self.0[0], !self.0[1], !self.0[2], !self.0[3]])
    }
}

impl Bits {
    #[inline(always)]
    fn any(self) -> bool {
        self.0[0] | self.0[1] | self.0[2] | self.0[3] != 0
    }
    #[inline(always)]
    fn one(i: u32) -> Bits {
        let mut b = NONE;
        b.0[(i >> 6) as usize & 3] = 1 << (i & 63);
        b
    }
    #[inline(always)]
    fn has(self, i: u32) -> bool {
        self.0[(i >> 6) as usize & 3] >> (i & 63) & 1 != 0
    }
    #[inline(always)]
    fn count(self) -> u32 {
        self.0[0].count_ones() + self.0[1].count_ones() + self.0[2].count_ones() + self.0[3].count_ones()
    }
    #[inline(always)]
    fn each(self, mut f: impl FnMut(u32)) {
        for (k, &w) in self.0.iter().enumerate() {
            let mut w = w;
            while w != 0 {
                f(k as u32 * 64 + w.trailing_zeros());
                w &= w - 1;
            }
        }
    }

    /// The neighbours of these blocks inside the layer, on the faces 5, 4, 3 and 2.
    #[inline(always)]
    fn inside(self) -> [Bits; 4] {
        let [a, b, c, d] = self.0;
        const E: u64 = !(FIRST << 15);
        const W: u64 = !FIRST;
        [
            Bits([(a & E) << 1, (b & E) << 1, (c & E) << 1, (d & E) << 1]),
            Bits([(a & W) >> 1, (b & W) >> 1, (c & W) >> 1, (d & W) >> 1]),
            Bits([a << 16, b << 16 | a >> 48, c << 16 | b >> 48, d << 16 | c >> 48]),
            Bits([a >> 16 | b << 48, b >> 16 | c << 48, c >> 16 | d << 48, d >> 16]),
        ]
    }
    /// The neighbours that are in the layers beside this one, on the same faces.
    #[inline(always)]
    fn across(self) -> [Bits; 4] {
        let [a, b, c, d] = self.0;
        const L: u64 = FIRST << 15;
        [
            Bits([(a & L) >> 15, (b & L) >> 15, (c & L) >> 15, (d & L) >> 15]),
            Bits([(a & FIRST) << 15, (b & FIRST) << 15, (c & FIRST) << 15, (d & FIRST) << 15]),
            Bits([d >> 48, 0, 0, 0]),
            Bits([0, 0, 0, a << 48]),
        ]
    }
}

/// The levels of a layer: a set for each bit of a level, the lowest first.
type Levels = [Bits; 4];

/// Those with this level.
#[inline(always)]
fn equal(l: &Levels, v: u32) -> Bits {
    let bit = |b: usize| if v >> b & 1 != 0 { l[b] } else { !l[b] };
    bit(0) & bit(1) & (bit(2) & bit(3))
}

/// Those with this level or a brighter one.
#[inline(always)]
fn from(l: &Levels, v: u32) -> Bits {
    // From the lowest bit up: with what is below it at least as large, or larger by itself.
    let mut ge = ALL;
    for (b, &l) in l.iter().enumerate() {
        ge = if v >> b & 1 != 0 { l & ge } else { l | ge };
    }
    ge
}

/// Those with one of these levels (a bit for each).
#[inline(always)]
fn any_of(l: &Levels, mut these: u16) -> Bits {
    let mut all = NONE;
    while these != 0 {
        all |= equal(l, these.trailing_zeros());
        these &= these - 1;
    }
    all
}

/// The brightest level among these. (There has to be one.)
#[inline(always)]
fn brightest(l: &Levels, of: Bits) -> u32 {
    let (mut of, mut v) = (of, 0);
    for b in (0..4).rev() {
        let with = of & l[b];
        if with.any() {
            (of, v) = (with, v | 1 << b);
        }
    }
    v
}

/// Gives these a level.
#[inline(always)]
fn put(l: &mut Levels, these: Bits, v: u32) {
    for (b, l) in l.iter_mut().enumerate() {
        *l = if v >> b & 1 != 0 { *l | these } else { *l & !these };
    }
}

#[inline(always)]
fn level(l: &Levels, i: u32) -> u8 {
    let (w, sh) = ((i >> 6) as usize & 3, i & 63);
    ((l[0].0[w] >> sh & 1) | (l[1].0[w] >> sh & 1) << 1 | (l[2].0[w] >> sh & 1) << 2 | (l[3].0[w] >> sh & 1) << 3) as u8
}

/// Sixteen rows of sixteen numbers of four bits, as a set for each bit of theirs.
#[inline(always)]
fn sets_of(rows: &[u64; 16]) -> Levels {
    let mut out = [NONE; 4];
    #[cfg(target_arch = "x86_64")]
    for (k, rows) in rows.as_chunks::<4>().0.iter().enumerate() {
        use std::arch::x86_64::*;
        // SAFETY: every x86-64 has SSE2; the loads stay in `rows`.
        unsafe {
            // A byte for each number, a row in each of the four.
            let low = _mm_set1_epi8(15);
            let two = |at: *const u64| {
                let v = _mm_loadu_si128(at.cast());
                let (even, odd) = (_mm_and_si128(v, low), _mm_and_si128(_mm_srli_epi16(v, 4), low));
                (_mm_unpacklo_epi8(even, odd), _mm_unpackhi_epi8(even, odd))
            };
            let ((a, b), (c, d)) = (two(rows.as_ptr()), two(rows.as_ptr().add(2)));
            // The highest bit of each byte, for the bit asked for shifted up there.
            let tops = |a, b, c, d| {
                let two = |a, b| (_mm_movemask_epi8(a) | _mm_movemask_epi8(b) << 16) as u32 as u64;
                two(a, b) | two(c, d) << 32
            };
            macro_rules! bit {
                ($n:literal) => {
                    out[$n].0[k] = tops(_mm_slli_epi16::<{ 7 - $n }>(a), _mm_slli_epi16::<{ 7 - $n }>(b), _mm_slli_epi16::<{ 7 - $n }>(c), _mm_slli_epi16::<{ 7 - $n }>(d));
                };
            }
            bit!(0);
            bit!(1);
            bit!(2);
            bit!(3);
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    for (bit, out) in out.iter_mut().enumerate() {
        for (r, &w) in rows.iter().enumerate() {
            let w = w >> bit & 0x1111_1111_1111_1111;
            let w = (w | w >> 3) & 0x0303_0303_0303_0303;
            let w = (w | w >> 6) & 0x000f_000f_000f_000f;
            let w = (w | w >> 12) & 0x0000_00ff_0000_00ff;
            out.0[r >> 2] |= ((w | w >> 24) & 0xffff) << ((r & 3) * 16);
        }
    }
    out
}

/// One of the rows again.
#[inline(always)]
fn row_of(l: &Levels, r: usize) -> u64 {
    let mut row = 0;
    for (bit, l) in l.iter().enumerate() {
        let v = l.0[r >> 2] >> ((r & 3) * 16) & 0xffff;
        let v = (v | v << 24) & 0x0000_00ff_0000_00ff;
        let v = (v | v << 12) & 0x000f_000f_000f_000f;
        let v = (v | v << 6) & 0x0303_0303_0303_0303;
        row |= ((v | v << 3) & 0x1111_1111_1111_1111) << bit;
    }
    row
}

// ---------------------------------------------------------------- what blocks do to light

/// What a state takes from light that goes into it.
const TAKES: u8 = 15;
/// Its shape covers a face or a part of one, or it takes more than one level but not all.
const ODD: u8 = 16;
/// It shines.
const SHINES: u8 = 32;
/// Its shape covers a face, or a part of one.
const SHAPED: u8 = 64;

/// These of every state.
fn marks() -> &'static [u8] {
    static M: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let mark = |s: u16| {
            let (takes, shaped) = (light::opacity(s).min(15), light::shaped(s));
            takes | if shaped { SHAPED } else { 0 } | if shaped || (2..15).contains(&takes) { ODD } else { 0 } | if light::emission(s) > 0 { SHINES } else { 0 }
        };
        (0..registry().state_count()).map(|s| mark(s as u16)).collect()
    })
}

/// The blocks of a layer that stop all light, the odd ones and those that shine.
type Kinds = [Bits; 3];

#[inline(always)]
fn kinds_of(mark: u8) -> [bool; 3] {
    [mark & TAKES == TAKES, mark & ODD != 0, mark & SHINES != 0]
}

/// Three bits for the kinds of a state, and a fourth if it takes nothing from light.
#[inline(always)]
fn kind_bits(mark: u8) -> u8 {
    let [stops, odd, shines] = kinds_of(mark);
    stops as u8 | (odd as u8) << 1 | (shines as u8) << 2 | ((mark & TAKES == 0) as u8) << 3
}

/// The same of layer `y` of a section, by the kinds (`kind_bits`, from bit `first` on) of each number of the palette.
#[inline(always)]
fn kinds_in<const N: usize>(numbers: Indices, y: usize, of: &[u8], first: usize) -> [Bits; N] {
    let mut room = [0; 320];
    let mut kinds = [NONE; N];
    for (n, eight) in numbers.layer(y, &mut room).as_chunks::<8>().0.iter().enumerate() {
        let mut bytes = [0; 8];
        for (b, &n) in bytes.iter_mut().zip(eight) {
            *b = of[n as usize];
        }
        let bytes = u64::from_le_bytes(bytes);
        for (k, kind) in kinds.iter_mut().enumerate() {
            // (The first byte's bit comes to be the lowest of the highest byte, and so on.)
            let bits = (bytes >> (k + first) & 0x0101_0101_0101_0101).wrapping_mul(0x0102_0408_1020_4080) >> 56;
            kind.0[n / 8] |= bits << (n % 8 * 8);
        }
    }
    kinds
}

/// The kinds of a section's blocks.
#[derive(Clone, Copy)]
enum What {
    /// They are the same in the whole section.
    One(Kinds),
    /// By the numbers of the palette (a bit for each) and rows of those numbers.
    Palette([u16; 3]),
    /// By the numbers of a larger palette: `kind_bits` of each are in `Buffers::many` from here on.
    Many(u32),
}

enum Rows<'a> {
    There(&'a [u64; 256]),
    /// Two in a byte.
    Bytes(&'a [u8; 2048]),
    /// In `Buffers::rows`.
    Own(u32),
}

struct Sec<'a> {
    blocks: &'a Blocks,
    what: What,
    /// Which of them take nothing from light: a bit for each number of the palette, or all bits
    /// or none if they are the same in the whole section. (For `What::Many` it is in the kinds.)
    free: u16,
    /// Where four bits at most tell them apart, once somebody wants to know.
    numbers: Option<Rows<'a>>,
    /// Or the one level it has.
    levels: Result<Rows<'a>, u8>,
}

static AIR: Blocks = Blocks::one(crate::data::generated::AIR);

// ---------------------------------------------------------------- the flood

/// One layer of a chunk.
#[derive(Clone)]
struct Layer {
    levels: Levels,
    /// As the chunk has them.
    were: Levels,
    /// Worked out once it has mattered for more than a `FEW` of its blocks what they are.
    kinds: Option<Kinds>,
    asked: u32,
    /// Blocks whose light goes on to their neighbours when it is their level's turn.
    spread: Bits,
    /// Blocks put out. Until the end of `follow` they have the level they had.
    gone: Bits,
    /// Some went out, if only for a moment.
    went: bool,
    /// Those of them whose neighbours are still to be looked at.
    out: Bits,
    /// Blocks that light may come to now, from wherever it is around them.
    open: Bits,
    /// The levels it waits for its turn at, for each of the two (0 is what comes first).
    waits: [u16; 2],
    /// Where it is (`Flood::look`).
    at: u32,
    sec: u32,
    /// Which one of its section.
    y: u32,
}

/// A place: the layer (its number in `Buffers::layers`), and the block in it.
#[derive(Clone, Copy, PartialEq)]
pub struct At {
    layer: u32,
    i: u32,
}

/// So many blocks of a layer are looked at one by one before all of them are at once.
const FEW: u32 = 16;

/// Light has not come to this layer yet.
const NOT_YET: u32 = 0;
/// There is no chunk, or no light so high up or deep down.
const WALL: u32 = 1;

pub struct Flood<'a, V: ?Sized> {
    v: &'a V,
    sky: bool,
    /// The lowest layer light may come to, and how many there are.
    low: i32,
    high: usize,
    /// Chunks from west to east and from north to south, with a wall around them.
    wide: usize,
    deep: usize,
    /// Layers of chunks, with a wall below and above them: `NOT_YET`, `WALL` or 2 and the
    /// number of the layer.
    look: Vec<u32>,
    /// The sections light came to, and for each there is where it is in that list (from 1 on).
    secs: Vec<Sec<'a>>,
    sec_at: Vec<u32>,
    marks: &'static [u8],
    of: Buffers,
}

/// What a flood fills, kept from one to the next.
#[derive(Default)]
pub struct Buffers {
    look: Vec<u32>,
    sec_at: Vec<u32>,
    layers: Vec<Layer>,
    rows: Vec<[u64; 256]>,
    many: Vec<u8>,
    /// The layers that wait for the turn of a level: with light that spreads, and with light
    /// that was put out. (The first list of each: where that began.)
    turns: [[Vec<u32>; 16]; 2],
}

const SPREAD: usize = 0;
const OUT: usize = 1;

impl Buffers {
    fn keep<'a>(&mut self, r: Cow<'a, [u64; 256]>) -> Rows<'a> {
        match r {
            Cow::Borrowed(r) => Rows::There(r),
            Cow::Owned(r) => {
                self.rows.push(r);
                Rows::Own(self.rows.len() as u32 - 1)
            }
        }
    }
}

/// The layers a flood changed: of which chunk (its slot), how high, and where they are.
pub struct Changed {
    these: Vec<(usize, i32, usize)>,
    /// Those in which light went out, and is as it was.
    back: Vec<(usize, i32)>,
    of: Buffers,
}

impl<'a, V: LightView + ?Sized> Flood<'a, V> {
    /// For sky light or block light between two heights (`ly`).
    pub fn new(v: &'a V, sky: bool, lys: Range<i32>, mut of: Buffers) -> Self {
        let all = v.lys();
        let (low, end) = (lys.start.max(all.start), lys.end.min(all.end));
        let high = (end - low).max(0) as usize;
        let (w, d) = v.size();
        let (wide, deep) = (w + 2, d + 2);
        let mut look = std::mem::take(&mut of.look);
        look.clear();
        look.resize(wide * deep * (high + 2), WALL);
        let one = wide * deep;
        for z in 0..d {
            for x in 0..w {
                if v.chunk(z * w + x).is_some() {
                    look[one + (z + 1) * wide + x + 1] = NOT_YET;
                }
            }
        }
        for h in 1..high {
            look.copy_within(one..one * 2, one * (h + 1));
        }
        if high == 0 {
            look.fill(WALL);
        }
        let mut sec_at = std::mem::take(&mut of.sec_at);
        sec_at.clear();
        sec_at.resize((high.div_ceil(16) + 1) * w * d, 0);
        Flood { v, sky, low, high, wide, deep, look, secs: Vec::new(), sec_at, marks: marks(), of }
    }

    /// The place of a block, if it is in reach.
    #[inline]
    pub fn at(&mut self, x: i32, ly: i32, z: i32) -> Option<At> {
        let (x0, z0) = self.v.origin();
        let (dx, dz, h) = (x - x0, z - z0, ly - self.low);
        if dx < 0 || dz < 0 || dx >> 4 >= self.wide as i32 - 2 || dz >> 4 >= self.deep as i32 - 2 || h < 0 || h >= self.high as i32 {
            return None;
        }
        let at = ((h as usize + 1) * self.deep + (dz as usize >> 4) + 1) * self.wide + (dx as usize >> 4) + 1;
        Some(At { layer: self.enter(at)?, i: ((dz & 15) << 4 | dx & 15) as u32 })
    }

    /// Looks a layer up the first time. None: there is none.
    #[inline(always)]
    fn enter(&mut self, at: usize) -> Option<u32> {
        match self.look[at] {
            WALL => None,
            NOT_YET => Some(self.look_up(at)),
            n => Some(n - 2),
        }
    }

    #[inline(never)]
    fn look_up(&mut self, at: usize) -> u32 {
        let one = self.wide * self.deep;
        let (h, column) = (at / one - 1, at % one);
        let (cx, cz) = (column % self.wide - 1, column / self.wide - 1);
        let chunks = (self.wide - 2) * (self.deep - 2);
        let slot = cz * (self.wide - 2) + cx;
        let ly = self.low + h as i32;
        let sec_at = ((ly >> 4) - (self.low >> 4)) as usize * chunks + slot;
        if self.sec_at[sec_at] == 0 {
            let s = self.section(slot, (ly >> 4) as usize);
            self.secs.push(s);
            self.sec_at[sec_at] = self.secs.len() as u32;
        }
        let sec = self.sec_at[sec_at] - 1;
        let levels = match &self.secs[sec as usize].levels {
            Ok(r) => self.rows(r, (ly & 15) as usize),
            &Err(v) => std::array::from_fn(|b| if v >> b & 1 != 0 { ALL } else { NONE }),
        };
        let kinds = if let What::One(k) = self.secs[sec as usize].what { Some(k) } else { None };
        let n = self.of.layers.len() as u32;
        self.of.layers.push(Layer { levels, were: levels, kinds, asked: 0, spread: NONE, gone: NONE, went: false, out: NONE, open: NONE, waits: [0; 2], at: at as u32, sec, y: ly as u32 & 15 });
        self.look[at] = n + 2;
        n
    }

    /// Layer `y` of a section's numbers, as sets.
    #[inline]
    fn rows(&self, r: &Rows<'a>, y: usize) -> Levels {
        let all = match r {
            Rows::There(r) => *r,
            Rows::Bytes(r) => {
                let mut rows = [0; 16];
                for (row, b) in rows.iter_mut().zip(r[y * 128..][..128].as_chunks::<8>().0) {
                    *row = u64::from_le_bytes(*b);
                }
                return sets_of(&rows);
            }
            Rows::Own(n) => &self.of.rows[*n as usize],
        };
        sets_of(all[y * 16..][..16].try_into().expect("sixteen rows"))
    }

    /// The kinds of a layer's blocks. None: working that out is not worth it yet, for these few.
    #[inline(always)]
    fn kinds_for(&mut self, n: u32, these: Bits) -> Option<Kinds> {
        let l = &mut self.of.layers[n as usize];
        if l.kinds.is_none() {
            l.asked += these.count();
            if l.asked > FEW {
                return Some(self.look_at_blocks(n));
            }
        }
        l.kinds
    }

    #[inline(never)]
    fn look_at_blocks(&mut self, n: u32) -> Kinds {
        let l = &self.of.layers[n as usize];
        let (sec, y) = if let What::Palette(_) = self.secs[l.sec as usize].what { self.numbers_for(n) } else { (l.sec as usize, l.y as usize) };
        let s = &self.secs[sec];
        let kinds = match s.what {
            What::One(k) => k,
            What::Many(n) => {
                let Inside::Many(_, idx) = s.blocks.look() else { unreachable!("it has a palette") };
                kinds_in(idx, y, &self.of.many[n as usize..], 0)
            }
            What::Palette(of) => {
                let numbers = self.rows(s.numbers.as_ref().expect("just looked up"), y);
                of.map(|of| any_of(&numbers, of))
            }
        };
        self.of.layers[n as usize].kinds = Some(kinds);
        kinds
    }

    /// The section of a layer and which of its layers that is, with the numbers of its blocks at hand if they
    /// have a small palette.
    #[inline(always)]
    fn numbers_for(&mut self, n: u32) -> (usize, usize) {
        let l = &self.of.layers[n as usize];
        let (sec, y) = (l.sec as usize, l.y as usize);
        if let (None, Inside::Many(_, idx)) = (&self.secs[sec].numbers, self.secs[sec].blocks.look())
            && let Some(rows) = idx.rows()
        {
            self.secs[sec].numbers = Some(self.of.keep(rows));
        }
        (sec, y)
    }

    /// The blocks of a layer that take nothing from light.
    fn free(&mut self, n: u32) -> Bits {
        let l = &self.of.layers[n as usize];
        let (s, y) = (&self.secs[l.sec as usize], l.y as usize);
        if let (What::Many(n), Inside::Many(_, idx)) = (s.what, s.blocks.look()) {
            let [free] = kinds_in(idx, y, &self.of.many[n as usize..], 3);
            return free;
        }
        match s.free {
            0 => NONE,
            0xffff => ALL,
            of => {
                let (sec, y) = self.numbers_for(n);
                any_of(&self.rows(self.secs[sec].numbers.as_ref().expect("just looked up"), y), of)
            }
        }
    }

    /// What a section of a chunk (`li`: as light counts them) is made of and how bright it is.
    #[cold]
    fn section(&mut self, slot: usize, li: usize) -> Sec<'a> {
        let c = self.v.chunk(slot).expect("there is a chunk");
        let of = &mut self.of;
        let levels = match levels_of(c, self.sky, li).look() {
            Lit::One(v) => Err(v),
            Lit::Bricks(b) => Ok(of.keep(Cow::Owned(b.nibbles()))),
            Lit::Array(a) => Ok(Rows::Bytes(a)),
        };
        let blocks = li.checked_sub(1).and_then(|i| c.sections.get(i)).map_or(&AIR, |s| &s.blocks);
        let one = |mark: u8| What::One(kinds_of(mark).map(|k| if k { ALL } else { NONE }));
        let free = |s: u16| self.marks[s as usize] & TAKES == 0;
        let mut free_ones = 0;
        let what = match blocks.look() {
            Inside::One(s) => {
                free_ones = (free(s) as u16).wrapping_neg();
                one(self.marks[s as usize])
            }
            Inside::Many(palette, idx)
                if palette.iter().all(|&s| self.marks[s as usize] & !1 == 0) && (matches!(idx.bits, 1 | 2 | 4) || palette.iter().all(|&s| free(s))) =>
            {
                let all = palette.iter().all(|&s| free(s));
                free_ones = if all { !0 } else { palette.iter().enumerate().take(16).fold(0, |of, (n, &s)| of | (free(s) as u16) << n) };
                one(0)
            }
            Inside::Many(palette, idx) if matches!(idx.bits, 1 | 2 | 4) => {
                let mut of = [0u16; 3];
                for (n, &s) in palette.iter().enumerate().take(16) {
                    free_ones |= (free(s) as u16) << n;
                    for (of, k) in of.iter_mut().zip(kinds_of(self.marks[s as usize])) {
                        *of |= (k as u16) << n;
                    }
                }
                What::Palette(of)
            }
            Inside::Many(palette, _) => {
                let at = of.many.len() as u32;
                of.many.extend(palette.iter().map(|&s| kind_bits(self.marks[s as usize])));
                What::Many(at)
            }
        };
        Sec { blocks, what, free: free_ones, numbers: None, levels }
    }

    #[inline(always)]
    fn layer(&mut self, n: u32) -> &mut Layer {
        &mut self.of.layers[n as usize]
    }

    #[inline]
    pub fn level(&self, at: At) -> u8 {
        let l = &self.of.layers[at.layer as usize];
        if l.gone.has(at.i) { 0 } else { level(&l.levels, at.i) }
    }

    pub fn state(&self, at: At) -> u16 {
        let l = &self.of.layers[at.layer as usize];
        self.secs[l.sec as usize].blocks.get((l.y << 8 | at.i) as usize)
    }

    #[inline]
    pub fn set(&mut self, at: At, v: u8) {
        put(&mut self.layer(at.layer).levels, Bits::one(at.i), v as u32);
    }

    /// Puts a layer on the list of a level.
    #[inline(always)]
    fn wait(&mut self, n: u32, which: usize, lvl: u32) {
        let l = &mut self.of.layers[n as usize];
        if l.waits[which] >> lvl & 1 == 0 {
            l.waits[which] |= 1 << lvl;
            self.of.turns[which][lvl as usize].push(n);
        }
    }

    /// The light of a place goes on from there (`go`).
    #[inline]
    pub fn spread_from(&mut self, at: At) {
        let lvl = self.level(at);
        if lvl > 1 {
            self.layer(at.layer).spread |= Bits::one(at.i);
            self.wait(at.layer, SPREAD, lvl as u32);
        }
    }

    /// Takes the light away at a place, if there is any. What came from there goes with it
    /// (`follow`, until which nothing may be asked about the place).
    #[inline]
    pub fn put_out(&mut self, at: At) {
        let l = self.layer(at.layer);
        l.gone |= Bits::one(at.i);
        l.went |= level(&l.levels, at.i) > 0;
        l.out |= Bits::one(at.i);
        self.wait(at.layer, OUT, 0);
    }

    /// What stands at a place has changed: light may come there from its neighbours, and go to
    /// them from there (`go`).
    #[inline]
    pub fn open(&mut self, at: At) {
        self.layer(at.layer).open |= Bits::one(at.i);
        self.wait(at.layer, SPREAD, 0);
    }

    /// The layer on a face of another (up, down, or beside it).
    #[inline(always)]
    fn beside(&self, at: usize, d: usize) -> usize {
        match d {
            5 => at + 1,
            4 => at - 1,
            3 => at + self.wide,
            2 => at - self.wide,
            UP => at + self.wide * self.deep,
            _ => at - self.wide * self.deep,
        }
    }

    /// The light of these blocks of a layer goes on from them, if they have any.
    #[inline(always)]
    fn light_from(&mut self, n: u32, these: Bits) {
        let l = &mut self.of.layers[n as usize];
        // (Of level 1 nothing goes on.)
        let these = these & (l.levels[1] | l.levels[2] | l.levels[3]);
        if these.any() {
            l.spread |= these;
            let lvl = brightest(&l.levels, these);
            self.wait(n, SPREAD, lvl);
        }
    }

    /// Of a chunk alone without any sky light: lets the open sky in, to go on from there (`go`). Above layer `top`
    /// there is only air. Returns from where on there is nothing but open sky: of the sections that lie there
    /// whole it says nothing, they are all bright.
    pub fn open_sky(&mut self, top: i32) -> i32 {
        let end = self.low + self.high as i32;
        let c = self.v.chunk(0).expect("there is a chunk");
        let place = |ly: i32, f: &Self| ((ly - f.low + 1) as usize * f.deep + 1) * f.wide + 1;
        let mut clear = top.min(end);
        // The columns it is still open over, and those whose last block covers a face or a part of one.
        let (mut open, mut covered) = (ALL, NONE);
        let mut above = None;
        let mut ly = clear;
        while ly > self.low && open.any() {
            if open == ALL && ly <= self.low + 16 {
                // (Nothing at all stands there.)
                return self.low;
            }
            if open == ALL && !covered.any() && ly & 15 == 0 {
                let blocks = usize::try_from((ly >> 4) - 2).ok().and_then(|i| c.sections.get(i)).map_or(&AIR, |s| &s.blocks);
                if let Inside::One(s) = blocks.look()
                    && self.marks[s as usize] & (TAKES | SHAPED) == 0
                {
                    (ly, above) = (ly - 16, None);
                    clear = ly;
                    continue;
                }
            }
            ly -= 1;
            let Some(n) = self.enter(place(ly, self)) else { break };
            let (now, covers) = if ly < self.low + 16 {
                // What the light falls into at the bottom of the world lets it out below, whatever its
                // lower side is like (`findLowestSourceY` looks at pairs of blocks). Only what is
                // placed there later is looked at with the void below it (`sky_source`).
                (open, NONE)
            } else {
                let (free, [_, odd, _]) = (self.free(n), self.look_at_blocks(n));
                let mut now = open & free & !(odd | covered);
                (open & free & (odd | covered)).each(|i| {
                    let over = above.map_or(crate::data::generated::AIR, |layer| self.state(At { layer, i }));
                    if !light::shape_occludes(over, self.state(At { layer: n, i }), DOWN) {
                        now |= Bits::one(i);
                    }
                });
                (now, now & odd)
            };
            if now == ALL {
                clear = ly;
            }
            // It goes on down where a column ends, and to the sides where the next one has ended.
            let ends = open & !now;
            if ends.any() {
                if above.is_none() && ly + 1 < end {
                    above = self.enter(place(ly + 1, self));
                    if let Some(n) = above {
                        (self.layer(n).levels, self.layer(n).were) = ([ALL; 4], [ALL; 4]);
                    }
                }
                if let Some(n) = above {
                    self.layer(n).spread |= ends;
                    self.wait(n, SPREAD, 15);
                }
            }
            let [a, b, c, d] = (!now).inside();
            let beside = now & (a | b | c | d);
            let l = self.layer(n);
            l.levels = [now; 4];
            if beside.any() {
                l.spread |= beside;
                self.wait(n, SPREAD, 15);
            }
            (open, covered, above) = (now, covers, Some(n));
        }
        clear
    }

    /// Of a chunk alone without any block light: lets all shine in it that does, to go on from there (`go`).
    pub fn shine(&mut self) {
        let c = self.v.chunk(0).expect("there is a chunk");
        for (si, s) in c.sections.iter().enumerate() {
            if !s.blocks.may_have(|s| light::emission(s) > 0) {
                continue;
            }
            for y in 0..16 {
                let h = (si as i32 + 1) * 16 + y - self.low;
                if h < 0 || h >= self.high as i32 {
                    continue;
                }
                let Some(n) = self.enter(((h as usize + 1) * self.deep + 1) * self.wide + 1) else { continue };
                self.look_at_blocks(n)[2].each(|i| {
                    let at = At { layer: n, i };
                    self.set(at, light::emission(self.state(at)));
                    self.spread_from(at);
                });
            }
        }
    }

    /// Lets all light spread that is to.
    pub fn go(&mut self) {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("popcnt") {
            /// The same with a set in one register.
            #[target_feature(enable = "avx2,bmi1,popcnt")]
            fn wide<V: LightView + ?Sized>(f: &mut Flood<'_, V>) {
                f.go_all();
            }
            // SAFETY: the processor can do it.
            return unsafe { wide(self) };
        }
        self.go_all();
    }

    #[inline(always)]
    fn go_all(&mut self) {
        let mut first = std::mem::take(&mut self.of.turns[SPREAD][0]);
        for n in first.drain(..) {
            let l = &mut self.of.layers[n as usize];
            l.waits[SPREAD] &= !1;
            let mut these = std::mem::take(&mut l.open);
            let (at, dark) = (l.at as usize, these & !(l.levels[0] | l.levels[1] | l.levels[2] | l.levels[3]));
            if dark.any() {
                // (No light goes into stone, so what is around it need not try. Whole walls are of it.)
                let shut = match self.kinds_for(n, dark) {
                    Some(k) => k[0],
                    None => {
                        let mut shut = NONE;
                        dark.each(|i| {
                            if self.marks[self.state(At { layer: n, i }) as usize] & TAKES == TAKES {
                                shut |= Bits::one(i);
                            }
                        });
                        shut
                    }
                };
                these = these & !(dark & shut);
                if !these.any() {
                    continue;
                }
            }
            let inside = these.inside();
            self.light_from(n, these | inside[0] | inside[1] | inside[2] | inside[3]);
            for (these, d) in these.across().into_iter().zip([5, 4, 3, 2]) {
                if these.any() && let Some(n) = self.enter(self.beside(at, d)) {
                    self.light_from(n, these);
                }
            }
            for d in [UP, DOWN] {
                if let Some(n) = self.enter(self.beside(at, d)) {
                    self.light_from(n, these);
                }
            }
        }
        self.of.turns[SPREAD][0] = first;
        for lvl in (2..16).rev() {
            let mut turn = std::mem::take(&mut self.of.turns[SPREAD][lvl as usize]);
            for n in turn.drain(..) {
                self.go_on(n, lvl);
            }
            self.of.turns[SPREAD][lvl as usize] = turn;
        }
    }

    /// The light of a layer's blocks with this level goes on from them.
    #[inline(always)]
    fn go_on(&mut self, n: u32, lvl: u32) {
        let l = &mut self.of.layers[n as usize];
        l.waits[SPREAD] &= !(1 << lvl);
        let these = l.spread & equal(&l.levels, lvl);
        l.spread = l.spread & !these;
        let (rest, at) = (l.spread, l.at as usize);
        if rest.any() {
            let next = brightest(&l.levels, rest);
            if next > 1 {
                self.wait(n, SPREAD, next);
            }
        }
        if !these.any() {
            return;
        }
        let odd = match self.kinds_for(n, these) {
            Some(k) => k[1],
            None => {
                let mut odd = NONE;
                these.each(|i| {
                    if self.marks[self.state(At { layer: n, i }) as usize] & ODD != 0 {
                        odd |= Bits::one(i);
                    }
                });
                odd
            }
        };
        let plain = these & !odd;
        if plain.any() {
            let inside = plain.inside();
            let near = inside[0] | inside[1] | inside[2] | inside[3];
            let left = self.take(n, near, lvl);
            if left.any() {
                for (these, d) in inside.into_iter().zip([5, 4, 3, 2]) {
                    self.take_odd(n, these & left, d, lvl);
                }
            }
            for (these, d) in plain.across().into_iter().zip([5, 4, 3, 2]) {
                if these.any() {
                    self.offer(self.beside(at, d), these, d, lvl);
                }
            }
            self.offer(self.beside(at, UP), plain, UP, lvl);
            self.offer(self.beside(at, DOWN), plain, DOWN, lvl);
        }
        let odd = these & odd;
        if odd.any() {
            // (One by one only to neighbours that are not bright enough yet.)
            for ((these, over), d) in odd.inside().into_iter().zip(odd.across()).zip([5, 4, 3, 2]) {
                self.step_from(n, these, n, d, lvl);
                if over.any() && let Some(to) = self.enter(self.beside(at, d)) {
                    self.step_from(n, over, to, d, lvl);
                }
            }
            for d in [UP, DOWN] {
                if let Some(to) = self.enter(self.beside(at, d)) {
                    self.step_from(n, odd, to, d, lvl);
                }
            }
        }
    }

    /// Light of a level goes to these blocks of layer `to`, each from its neighbour in layer `n` on the other side of
    /// face `d`, whatever these are.
    #[inline(always)]
    fn step_from(&mut self, n: u32, these: Bits, to: u32, d: usize, lvl: u32) {
        let dark = these & !from(&self.of.layers[to as usize].levels, lvl - 1);
        dark.each(|i| {
            let back = match d {
                5 => i & 0xf0 | i.wrapping_sub(1) & 15,
                4 => i & 0xf0 | (i + 1) & 15,
                3 => i.wrapping_sub(16) & 0xff,
                2 => (i + 16) & 0xff,
                _ => i,
            };
            let state = self.state(At { layer: n, i: back });
            self.step(state, At { layer: to, i }, d, lvl);
        });
    }

    /// Light of a level comes to blocks of a layer through face `d` of plain blocks.
    #[inline(always)]
    fn offer(&mut self, at: usize, these: Bits, d: usize, lvl: u32) {
        if let Some(n) = self.enter(at) {
            let left = self.take(n, these, lvl);
            if left.any() {
                self.take_odd(n, left, d, lvl);
            }
        }
    }

    /// Those among these that are not bright enough yet get the next level. The odd ones among
    /// them are left, and returned. (If they are few, all may be.)
    #[inline(always)]
    fn take(&mut self, n: u32, these: Bits, lvl: u32) -> Bits {
        let new = these & !from(&self.of.layers[n as usize].levels, lvl - 1);
        // (Mostly all are, whatever stands there.)
        if !new.any() {
            return NONE;
        }
        let Some(kinds) = self.kinds_for(n, new) else { return new };
        let (odd, new) = (new & kinds[1], new & !(kinds[0] | kinds[1]));
        if new.any() {
            let l = &mut self.of.layers[n as usize];
            put(&mut l.levels, new, lvl - 1);
            if lvl > 2 {
                l.spread |= new;
                self.wait(n, SPREAD, lvl - 1);
            }
        }
        odd
    }

    /// Light comes to blocks of any kind from plain ones, through their face `d`.
    fn take_odd(&mut self, n: u32, these: Bits, d: usize, lvl: u32) {
        // (A plain block is as open on all sides as air.)
        these.each(|i| self.step(crate::data::generated::AIR, At { layer: n, i }, d, lvl));
    }

    /// Light of a level goes from a block of a state to the place on its face `d`.
    fn step(&mut self, from: u16, to: At, d: usize, lvl: u32) {
        let there = self.level(to) as u32;
        // (Most neighbours are as bright already, whatever stands there.)
        if there + 1 >= lvl {
            return;
        }
        let state = self.state(to);
        let mark = self.marks[state as usize];
        let new = lvl.saturating_sub(((mark & TAKES) as u32).max(1));
        if new <= there || (mark | self.marks[from as usize]) & SHAPED != 0 && light::shape_occludes(from, state, d) {
            return;
        }
        self.set(to, new as u8);
        self.spread_from(to);
    }

    /// Puts out everything that may have had its light from what was put out. What lights the
    /// hole again from around it spreads with the next `go`.
    pub fn follow(&mut self) {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("popcnt") {
            /// The same with a set in one register.
            #[target_feature(enable = "avx2,bmi1,popcnt")]
            fn wide<V: LightView + ?Sized>(f: &mut Flood<'_, V>) {
                f.follow_all();
            }
            // SAFETY: the processor can do it.
            return unsafe { wide(self) };
        }
        self.follow_all();
    }

    #[inline(always)]
    fn follow_all(&mut self) {
        let mut first = std::mem::take(&mut self.of.turns[OUT][0]);
        for n in first.drain(..) {
            let l = &mut self.of.layers[n as usize];
            l.waits[OUT] &= !1;
            let lit = l.levels[0] | l.levels[1] | l.levels[2] | l.levels[3];
            (l.gone, l.out) = (l.gone & lit, l.out & lit);
            let out = l.out;
            if out.any() {
                let lvl = brightest(&l.levels, out);
                self.wait(n, OUT, lvl);
            }
        }
        self.of.turns[OUT][0] = first;
        for lvl in (1..16).rev() {
            let mut turn = std::mem::take(&mut self.of.turns[OUT][lvl as usize]);
            for n in turn.drain(..) {
                self.follow_on(n, lvl);
            }
            self.of.turns[OUT][lvl as usize] = turn;
        }
        for n in 0..self.of.layers.len() as u32 {
            let l = &mut self.of.layers[n as usize];
            if !l.gone.any() {
                continue;
            }
            let gone = std::mem::take(&mut l.gone);
            put(&mut l.levels, gone, 0);
            l.spread = l.spread & !gone;
            let of = &self.secs[l.sec as usize].what;
            if !self.sky && !matches!(of, What::Palette([_, _, 0]) | What::One([_, _, NONE])) {
                // (What shines by itself goes on doing so.)
                let shining = self.kinds_for(n, gone).map_or(gone, |k| gone & k[2]);
                shining.each(|i| {
                    let at = At { layer: n, i };
                    let own = light::emission(self.state(at));
                    if own > 0 {
                        self.set(at, own);
                        self.spread_from(at);
                    }
                });
            }
        }
    }

    #[inline(always)]
    fn follow_on(&mut self, n: u32, lvl: u32) {
        let l = &mut self.of.layers[n as usize];
        l.waits[OUT] &= !(1 << lvl);
        let these = l.out & equal(&l.levels, lvl);
        l.out = l.out & !these;
        let (rest, at) = (l.out, l.at as usize);
        if rest.any() {
            let next = brightest(&l.levels, rest);
            self.wait(n, OUT, next);
        }
        if !these.any() {
            return;
        }
        let inside = these.inside();
        self.lose(n, inside[0] | inside[1] | inside[2] | inside[3], lvl);
        for (these, d) in these.across().into_iter().zip([5, 4, 3, 2]) {
            if these.any() && let Some(n) = self.enter(self.beside(at, d)) {
                self.lose(n, these, lvl);
            }
        }
        for d in [UP, DOWN] {
            if let Some(n) = self.enter(self.beside(at, d)) {
                self.lose(n, these, lvl);
            }
        }
    }

    /// Blocks next to some of this level that were put out: the darker ones may have had their
    /// light from there, the others can light the hole.
    #[inline(always)]
    fn lose(&mut self, n: u32, these: Bits, lvl: u32) {
        let l = &mut self.of.layers[n as usize];
        let these = these & !l.gone & (l.levels[0] | l.levels[1] | l.levels[2] | l.levels[3]);
        if !these.any() {
            return;
        }
        let bright = these & from(&l.levels, lvl);
        let dark = these & !bright;
        l.gone |= dark;
        l.out |= dark;
        if dark.any() {
            l.went = true;
            let next = brightest(&l.levels, dark);
            self.wait(n, OUT, next);
        }
        self.light_from(n, bright);
    }

    pub fn changed(mut self) -> Changed {
        let one = self.wide * self.deep;
        let (mut these, mut back) = (Vec::new(), Vec::new());
        for (n, l) in self.of.layers.iter().enumerate() {
            let place = || {
                let (h, column) = (l.at as usize / one, l.at as usize % one);
                ((column / self.wide - 1) * (self.wide - 2) + column % self.wide - 1, self.low + h as i32 - 1)
            };
            if l.levels != l.were {
                let (slot, ly) = place();
                these.push((slot, ly, n));
            } else if l.went {
                back.push(place());
            }
        }
        self.of.look = std::mem::take(&mut self.look);
        self.of.sec_at = std::mem::take(&mut self.sec_at);
        Changed { these, back, of: self.of }
    }
}

impl Changed {
    /// Writes them back, and gives back what the next flood can use.
    pub fn write<V: LightView + ?Sized>(self, v: &mut V, sky: bool) -> Buffers {
        let Changed { these, back, mut of } = self;
        for (slot, ly) in back {
            v.relit(slot, sky, (ly >> 4) as usize);
        }
        for (slot, ly, n) in these {
            let c = v.chunk_mut(slot);
            let li = (ly >> 4) as usize;
            let levels = if sky { &mut c.sky[li] } else { &mut c.block_light[li] }.array_mut();
            let l = &of.layers[n];
            for (z, to) in levels[(ly & 15) as usize * 128..][..128].as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let same = |b: usize| (l.levels[b].0[z >> 2] ^ l.were[b].0[z >> 2]) >> ((z & 3) * 16) & 0xffff == 0;
                if !(same(0) && same(1) && same(2) && same(3)) {
                    *to = row_of(&l.levels, z).to_le_bytes();
                }
            }
            v.relit(slot, sky, li);
        }
        of.layers.clear();
        of.rows.clear();
        of.many.clear();
        of
    }
}

pub fn levels_of(c: &Chunk, sky: bool, li: usize) -> &Light {
    if sky { &c.sky[li] } else { &c.block_light[li] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::generated as ids;
    use crate::world::chunk::flat_template;
    use crate::world::light::{Queues, blocks_changed, emission, opacity, relight_borders, relight_chunk_standalone, shape_occludes, sky_source};

    /// Three by three chunks (perhaps not all there) around the origin.
    #[derive(Clone)]
    struct Nine(Vec<Option<Chunk>>);

    impl LightView for Nine {
        fn chunk(&self, slot: usize) -> Option<&Chunk> {
            self.0[slot].as_ref()
        }
        fn chunk_mut(&mut self, slot: usize) -> &mut Chunk {
            self.0[slot].as_mut().unwrap()
        }
        fn origin(&self) -> (i32, i32) {
            (-16, -16)
        }
        fn dim(&self) -> crate::world::dim::Dim {
            self.0[4].as_ref().unwrap().dim
        }
        fn column_top(&self, x: i32, z: i32) -> i32 {
            self.chunk(self.slot(x, z).unwrap()).map_or(0, |c| c.column_top(x & 15, z & 15))
        }
    }

    impl Nine {
        fn set(&mut self, x: i32, ly: i32, z: i32, s: u16) {
            let slot = self.slot(x, z).unwrap();
            if let Some(c) = &mut self.0[slot] {
                c.set(x & 15, ly - 16, z & 15, s);
            }
        }

        /// What the light ought to be, by its rules alone: every place as bright as itself or
        /// its brightest neighbour makes it.
        fn plain(&self, sky: bool) -> Vec<u8> {
            let lys = self.lys();
            let at = |x: i32, y: i32, z: i32| (((y - lys.start) * 48 + z + 16) * 48 + x + 16) as usize;
            let mut l = vec![0u8; lys.len() * 48 * 48];
            let mut q = std::collections::VecDeque::new();
            for z in -16..32 {
                for x in -16..32 {
                    if self.chunk(self.slot(x, z).unwrap()).is_none() {
                        continue;
                    }
                    let from = sky_source(self, x, z);
                    for y in lys.clone() {
                        let v = if sky { if y >= from { 15 } else { 0 } } else { emission(self.block(x, y, z).unwrap()) };
                        if v > 0 {
                            l[at(x, y, z)] = v;
                            q.push_back((x, y, z));
                        }
                    }
                }
            }
            while let Some((x, y, z)) = q.pop_front() {
                let v = l[at(x, y, z)];
                for (dx, dy, dz, d) in [(1, 0, 0, 5), (-1, 0, 0, 4), (0, 1, 0, UP), (0, -1, 0, DOWN), (0, 0, 1, 3), (0, 0, -1, 2)] {
                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                    let Some(s) = lys.contains(&ny).then(|| self.block(nx, ny, nz)).flatten() else { continue };
                    let nl = v.saturating_sub(opacity(s).max(1));
                    if nl > l[at(nx, ny, nz)] && !shape_occludes(self.block(x, y, z).unwrap(), s, d) {
                        l[at(nx, ny, nz)] = nl;
                        q.push_back((nx, ny, nz));
                    }
                }
            }
            l
        }

        /// Checks the light of these chunks.
        fn check(&self, slots: &[usize], when: &str) {
            for sky in [true, false] {
                let want = self.plain(sky);
                let lys = self.lys();
                for &slot in slots {
                    let Some(c) = self.chunk(slot) else { continue };
                    for y in lys.clone() {
                        for i in 0..256usize {
                            let (x, z) = (slot % 3 * 16 + (i & 15), slot / 3 * 16 + (i >> 4));
                            let is = levels_of(c, sky, y as usize >> 4).get((y as usize & 15) << 8 | i);
                            assert_eq!(is, want[((y - lys.start) as usize * 48 + z) * 48 + x], "{when}: sky {sky}, {x} {y} {z}");
                        }
                    }
                }
            }
        }
    }

    fn dice(seed: u64) -> impl FnMut(i32) -> i32 {
        let mut s = seed;
        move |n| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) % n as u64) as i32
        }
    }

    fn blocks() -> Vec<u16> {
        let st = |name: &str, props: &[(&str, &str)]| registry().state(name, |p| props.iter().find(|(k, _)| *k == p).map(|(_, v)| *v)).unwrap();
        vec![
            ids::AIR,
            ids::AIR,
            ids::AIR,
            st("stone", &[]),
            st("glass", &[]),
            st("torch", &[]),
            st("glowstone", &[]),
            st("redstone_lamp", &[("lit", "true")]),
            st("redstone_lamp", &[("lit", "false")]),
            st("oak_leaves", &[]),
            st("water", &[]),
            st("stone_slab", &[("type", "top")]),
            st("stone_slab", &[("type", "bottom")]),
            st("oak_stairs", &[("half", "bottom"), ("facing", "east")]),
            st("oak_stairs", &[("half", "top"), ("facing", "north")]),
            st("lava", &[]),
            // (More kinds than sixteen in a section.)
            st("granite", &[]),
            st("oak_fence", &[]),
            st("snow", &[("layers", "3")]),
            st("sea_lantern", &[]),
            st("oak_log", &[]),
        ]
    }

    /// Land with holes, roofs and lamps from ly 16 to 58, over the flat ground.
    fn land(seed: u64, missing: Option<usize>) -> Nine {
        let mut roll = dice(seed);
        let kinds = blocks();
        let mut n = Nine((0..9).map(|i| (Some(i) != missing).then(flat_template)).collect());
        for _ in 0..60 {
            let (x, y, z) = (roll(48) - 16, 16 + roll(31), roll(48) - 16);
            let (w, h, d) = [(1 + roll(14), 1, 1 + roll(14)), (1, 1 + roll(12), 1 + roll(9)), (1 + roll(3), 1 + roll(3), 1 + roll(3))][roll(3) as usize];
            let s = kinds[roll(kinds.len() as i32) as usize];
            for x in x..(x + w).min(32) {
                for z in z..(z + d).min(32) {
                    for y in y..y + h {
                        n.set(x, y, z, s);
                    }
                }
            }
        }
        n
    }

    #[test]
    fn a_layers_numbers_are_those_of_its_blocks() {
        let mut roll = dice(5);
        for bits in 1..=15u8 {
            // (Lumps, so that it can be laid out in cubes.)
            let all: Vec<u16> = (0..4096).map(|i| if i / 700 % 2 == 0 { 1 } else { roll(1 << bits.min(12)) as u16 }).collect();
            let mut all4 = [0; 4096];
            all4.copy_from_slice(&all);
            let cubes = crate::world::bricks::Bricks::new(&all4, 1 << 14);
            let packed = super::super::chunk::Packed::pack(bits, &all);
            for p in [Some(packed.indices()), cubes.as_ref().map(|b| Indices::cubes(bits, b))].into_iter().flatten() {
                for y in 0..16 {
                    assert!(p.layer(y, &mut [0; 320])[..] == all[y * 256..][..256], "{bits} bits, layer {y}");
                }
            }
        }
    }

    #[test]
    fn edges_are_the_levels_there() {
        let mut roll = dice(8);
        for lumps in [1, 3, 40, 700] {
            let all: [u16; 4096] = std::array::from_fn(|i| if i % lumps == 0 { roll(16) as u16 } else { (i / 512) as u16 });
            let mut bytes = [0; 2048];
            bytes.iter_mut().zip(all.as_chunks::<2>().0).for_each(|(b, two)| *b = (two[0] | two[1] << 4) as u8);
            let cubes = crate::world::bricks::Bricks::new(&all, 1 << 14).map(Light::cubes);
            for l in [Some(Light::array(bytes)), cubes, Some(Light::one(9))].into_iter().flatten() {
                for (y, side) in (0..16).flat_map(|y| (2..6).map(move |side| (y, side))) {
                    let edge = l.side(side)[y];
                    for t in 0..16 {
                        let at = [t, 0xf0 | t, t << 4, t << 4 | 15][side - 2];
                        assert_eq!((edge >> (t * 4) & 15) as u8, l.get(y << 8 | at), "side {side}, layer {y}, {t}");
                    }
                }
            }
        }
    }

    #[test]
    fn sets_are_rows_of_levels() {
        let mut roll = dice(6);
        for _ in 0..200 {
            let rows: [u64; 16] = std::array::from_fn(|_| (0..16).fold(0, |row, _| row << 4 | roll(16) as u64));
            let sets = sets_of(&rows);
            for i in 0..256u32 {
                let v = (rows[i as usize / 16] >> (i % 16 * 4) & 15) as u32;
                assert_eq!(level(&sets, i) as u32, v);
                for l in 0..16 {
                    assert_eq!((equal(&sets, l).has(i), from(&sets, l).has(i)), (v == l, v >= l), "{v} and {l}");
                }
            }
            (0..16).for_each(|r| assert_eq!(row_of(&sets, r), rows[r]));
        }
    }

    #[test]
    fn new_land_is_lit_by_the_rules() {
        for (seed, missing) in (1..13).map(|s| (s, None)) {
            let mut n = land(seed, missing);
            for c in n.0.iter_mut().flatten() {
                relight_chunk_standalone(c);
            }
            relight_borders(&mut n);
            n.check(&(0..9).collect::<Vec<_>>(), &format!("land {seed}"));
        }
    }

    #[test]
    fn changed_blocks_are_lit_by_the_rules() {
        let kinds = blocks();
        for (seed, missing) in [(11, None), (12, None), (13, Some(5)), (14, Some(0))] {
            let mut n = land(seed, missing);
            for c in n.0.iter_mut().flatten() {
                relight_chunk_standalone(c);
            }
            relight_borders(&mut n);
            let mut roll = dice(seed);
            let (mut changed, mut q) = (Vec::new(), Queues::default());
            for step in 0..360 {
                // Now and then far above everything, and often at a border of the chunk.
                let mut side = || [roll(16), 0, 15][roll(3) as usize];
                let (x, z) = (side(), side());
                let y = if roll(12) == 0 { 60 + roll(80) } else { 16 + roll(32) };
                n.set(x, y, z, kinds[roll(kinds.len() as i32) as usize]);
                changed.push((x, y, z));
                // One by one at first, then more and more together.
                if roll(1 + step / 30) == 0 || step % 30 == 29 {
                    changed.sort_by_key(|&(x, y, z)| (z, x, y));
                    changed.dedup();
                    blocks_changed(&mut n, &changed, &mut q);
                    changed.clear();
                }
                if step % 30 == 29 {
                    n.check(&(0..9).collect::<Vec<_>>(), &format!("land {seed}, step {step}"));
                }
            }
        }
    }
}
