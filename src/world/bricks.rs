//! 4096 small numbers (palette indices, light levels) in cubes of 4 x 4 x 4.
//!
//! The chunks around players are read all the time (mobs, random ticks, spawning), so they
//! can not be compressed away (`stow`), and there are a few hundred of them for each player.
//! Vanilla gives every block of a section as many bits as its rarest block needs. But land is
//! made of lumps: most cubes of four blocks are of one kind, and most of the others of two. So
//! each cube has a layout of its own here: a cube of one kind takes two bytes, one of two
//! kinds twelve. Cubes that are the same are kept once. Any single value is still read
//! directly, with two look-ups. Nothing is ever written in this form: what changes is
//! laid out plainly first (`chunk::Packed::set`, `chunk::Light::set`).

//!
//! All sections of a chunk lie in one block of memory (`Yard`), and each `Bricks` is a place in it:
//! some thirty blocks of all sizes for each chunk left a fifth of the memory between them unused,
//! and had to be copied one by one with the chunk. Now a copy only counts itself.

use super::lanes::{self, Made};
use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering, fence};

/// The cubes' heads and, behind them, what they hold. A head is a value (the cube is
/// nothing else), or a layout and where the cube starts.
///
/// It points to the first head. In front of that are how many numbers there are and how many lie
/// between the start of the block and here, four bytes each (`LABEL`).
#[repr(transparent)]
pub struct Bricks(NonNull<u16>);

/// What a block of memory begins with.
#[repr(C)]
struct Head {
    /// How many `Bricks` are in it.
    users: AtomicU32,
    /// How large it is, in numbers of two bytes, this one included.
    size: u32,
}
/// Both in numbers of two bytes. (Everything in a block starts at a multiple of four bytes.)
const HEAD: usize = size_of::<Head>() / 2;
const LABEL: usize = 4;

/// Nobody writes to a block once a `Bricks` is given out that reads that part of it, and the
/// count is changed by atomics.
unsafe impl Send for Bricks {}
unsafe impl Sync for Bricks {}

impl Bricks {
    #[inline(always)]
    fn label(&self, n: usize) -> usize {
        // SAFETY: `Yard::put` wrote both numbers there, and starts at a multiple of four bytes.
        unsafe { self.0.as_ptr().cast::<u32>().sub(n).read() as usize }
    }
    /// All of its numbers.
    #[inline(always)]
    fn all(&self) -> &[u16] {
        // SAFETY: `Yard::put` wrote as many, and the block lives as long as anything in it.
        unsafe { std::slice::from_raw_parts(self.0.as_ptr(), self.label(2)) }
    }
    fn head(&self) -> NonNull<Head> {
        // SAFETY: the block starts so many numbers before this place.
        unsafe { self.0.sub(self.label(1)).cast() }
    }
}

impl Clone for Bricks {
    fn clone(&self) -> Self {
        // SAFETY: the block is there, as `self` is.
        let was = unsafe { self.head().as_ref() }.users.fetch_add(1, Ordering::Relaxed);
        assert!(was < u32::MAX / 2, "too many copies of a chunk");
        Bricks(self.0)
    }
}

impl Drop for Bricks {
    fn drop(&mut self) {
        let head = self.head();
        // SAFETY: the block is there until the last one goes, and that is this one if the count was 1.
        unsafe {
            if head.as_ref().users.fetch_sub(1, Ordering::Release) == 1 {
                fence(Ordering::Acquire);
                let size = head.as_ref().size as usize;
                dealloc(head.as_ptr().cast(), Yard::layout(size));
            }
        }
    }
}

impl std::fmt::Debug for Bricks {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_tuple("Bricks").field(&self.all()).finish()
    }
}

impl PartialEq for Bricks {
    fn eq(&self, other: &Self) -> bool {
        self.all() == other.all()
    }
}

/// A block of memory for several `Bricks`, being filled.
pub struct Yard {
    /// (It counts as one of the users until all are in.)
    start: NonNull<Head>,
    used: usize,
}

impl Yard {
    fn layout(size: usize) -> Layout {
        Layout::array::<u16>(size).and_then(|l| l.align_to(align_of::<Head>())).expect("a few kilobytes")
    }

    /// How much room something of `len` numbers takes in it.
    pub fn room(len: usize) -> usize {
        LABEL + len.next_multiple_of(2)
    }

    /// `room`: the sum of `Yard::room` of all that will be put in.
    pub fn new(room: usize) -> Yard {
        let size = HEAD + room;
        let layout = Self::layout(size);
        // SAFETY: the size is not 0; the head is written before anybody reads it.
        unsafe {
            let Some(start) = NonNull::new(alloc(layout).cast::<Head>()) else { handle_alloc_error(layout) };
            start.write(Head { users: AtomicU32::new(1), size: u32::try_from(size).expect("a few kilobytes") });
            Yard { start, used: HEAD }
        }
    }

    /// Puts what `Bricks::raw` gave behind the last one.
    pub fn put(&mut self, raw: impl ExactSizeIterator<Item = u16>) -> Bricks {
        let len = raw.len();
        // SAFETY: only this looks at the part from `used` on, which is inside the block.
        unsafe {
            let head = self.start.as_ref();
            assert!(len >= CUBES && self.used + Self::room(len) <= head.size as usize, "there is room for all of them");
            let at = self.used + LABEL;
            let to = self.start.cast::<u16>().add(at);
            to.cast::<u32>().sub(2).write(len as u32);
            to.cast::<u32>().sub(1).write(at as u32);
            let mut n = 0;
            for v in raw.take(len) {
                to.add(n).write(v);
                n += 1;
            }
            assert!(n == len, "as many as it said");
            head.users.fetch_add(1, Ordering::Relaxed);
            self.used = at + len.next_multiple_of(2);
            Bricks(to)
        }
    }
}

impl Drop for Yard {
    fn drop(&mut self) {
        // SAFETY: as for `Bricks`.
        unsafe {
            if self.start.as_ref().users.fetch_sub(1, Ordering::Release) == 1 {
                fence(Ordering::Acquire);
                let size = self.start.as_ref().size as usize;
                dealloc(self.start.as_ptr().cast(), Self::layout(size));
            }
        }
    }
}

/// Values have to be below this.
const VALUES: u16 = 1 << AT;
/// Bits of a head for a value or a place.
const AT: u32 = 13;
const CUBES: usize = 64;

/// The layouts: 0 is a cube of one value.
/// Two values (a byte each), a bit for each block.
const TWO: u16 = 1;
/// Up to four values (a byte each), two bits.
const FOUR: u16 = 2;
/// The values themselves in four bits.
const NIBBLES: u16 = 3;
/// Up to sixteen values (a byte each), four bits.
const SIXTEEN: u16 = 4;
/// The values themselves in a byte.
const BYTES: u16 = 5;
/// The values themselves.
const WORDS: u16 = 6;
/// For each layout: how many bits a block takes (a power of two) and how many values, a byte
/// each, come before them.
const LAYOUTS: [(u8, u8); 8] = [(0, 0), (0, 2), (1, 4), (2, 0), (2, 16), (3, 0), (4, 0), (0, 0)];
const MASKS: [u16; 5] = [1, 3, 15, 0xff, 0xffff];

/// The cube a block (y << 8 | z << 4 | x) is in, and its place there.
#[inline(always)]
fn place(i: usize) -> (usize, usize) {
    ((i >> 6 & 0x30) | (i >> 4 & 0xc) | (i >> 2 & 3), (i >> 4 & 0x30) | (i >> 2 & 0xc) | (i & 3))
}

/// The first block of a cube.
#[inline(always)]
fn first(cube: usize) -> usize {
    (cube & 0x30) << 6 | (cube & 0xc) << 4 | (cube & 3) << 2
}

impl Bricks {
    /// A section by itself. None if that would take more than `most` bytes, or a value is too large.
    #[cfg(test)]
    pub fn new(values: &[u16; 4096], most: usize) -> Option<Bricks> {
        let mut out = Vec::new();
        Self::lay(values, most, &mut out).then(|| Yard::new(Yard::room(out.len())).put(out.iter().copied()))
    }

    /// Writes what a section will be behind `out` (`Yard::put`). False, and nothing is written, if
    /// that would take more than `most` bytes, or a value is too large.
    pub fn lay(values: &[u16; 4096], most: usize, out: &mut Vec<u16>) -> bool {
        let all = values.iter().fold(0, |all, v| all | v);
        if all < 16 {
            let row = |v: &[u16; 16]| v.iter().rev().fold(0, |row, &v| row << 4 | v as u64);
            return Self::lay_rows(&std::array::from_fn(|r| row(values[r * 16..].first_chunk().expect("a row"))), most, out);
        }
        if all < 256 {
            return Self::lay_bytes(&values.map(|v| v as u8), most, out);
        }
        let from = out.len();
        let done = most >= CUBES * 2 && Self::lay_behind(values, most, from, out).is_some();
        if !done {
            out.truncate(from);
        }
        done
    }

    /// The same of values in four bits each, a row in a long.
    pub fn lay_rows(rows: &[u64; 256], most: usize, out: &mut Vec<u16>) -> bool {
        Self::lay_cubes::<4, 4>(most, out, |y, z| {
            let mut four = [[0; 4]; 4];
            for l in 0..4 {
                let rows: &[u64; 4] = rows[(y * 4 + l) << 4 | z * 4..].first_chunk().expect("four rows of a layer");
                for (x, cube) in four.iter_mut().enumerate() {
                    cube[l] = (0..4).fold(0, |all, z| all | (rows[z] >> (x * 16) & 0xffff) << (z * 16));
                }
            }
            four
        })
    }

    /// The same of values in a byte each.
    pub fn lay_bytes(all: &[u8; 4096], most: usize, out: &mut Vec<u16>) -> bool {
        Self::lay_cubes::<8, 8>(most, out, |y, z| {
            let mut four = [[0; 8]; 4];
            for l in 0..4 {
                let rows: &[u8; 64] = all[(y * 4 + l) << 8 | z << 6..].first_chunk().expect("four rows of a layer");
                let piece = |z: usize, x: usize| u32::from_le_bytes(rows.as_chunks::<4>().0[z * 4 + x]) as u64;
                for (x, cube) in four.iter_mut().enumerate() {
                    cube[l * 2] = piece(0, x) | piece(1, x) << 32;
                    cube[l * 2 + 1] = piece(2, x) | piece(3, x) << 32;
                }
            }
            four
        })
    }

    /// `four`: the cubes from west to east at such a y and z, each in `N` longs of values of `B` bits.
    #[inline(always)]
    fn lay_cubes<const B: u32, const N: usize>(most: usize, out: &mut Vec<u16>, four: impl Fn(usize, usize) -> [[u64; N]; 4]) -> bool {
        let from = out.len();
        if most < CUBES * 2 {
            return false;
        }
        out.resize(from + CUBES, 0);
        let mut heads = [0u16; CUBES];
        // The cubes that were written down, by what is in them (and one more than their number).
        let mut written = [0u8; 2 * CUBES];
        for yz in 0..CUBES / 4 {
            for (x, cube) in four(yz >> 2, yz & 3).iter().enumerate() {
                let n = yz << 2 | x;
                let start = out.len();
                let kind = match lanes::cube::<B, N>(cube) {
                    Made::One(v) => {
                        heads[n] = v as u16;
                        continue;
                    }
                    Made::Two(two, w) => {
                        out.extend_from_slice(&[u16::from_le_bytes(two), w[0], w[1], w[2], w[3]]);
                        TWO
                    }
                    Made::Four([a, b, c, d], w) => {
                        out.extend_from_slice(&[u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]), w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]);
                        FOUR
                    }
                    Made::More if B == 4 => {
                        out.extend_from_slice(&std::array::from_fn::<u16, 16, _>(|i| (cube[i >> 2] >> ((i & 3) * 16)) as u16));
                        NIBBLES
                    }
                    Made::More => {
                        let cube: &[u64; 8] = cube.first_chunk().expect("eight of them for bytes");
                        if cube.iter().fold(0, |all, w| all | w) & 0xf0f0_f0f0_f0f0_f0f0 == 0 {
                            out.extend_from_slice(&lanes::nibbles(cube));
                            NIBBLES
                        } else if let Some((kinds, which)) = lanes::sixteen(cube) {
                            out.extend(kinds.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)));
                            out.extend_from_slice(&which);
                            SIXTEEN
                        } else {
                            out.extend((0..32).map(|i| (cube[i >> 2] >> ((i & 3) * 16)) as u16));
                            BYTES
                        }
                    }
                };
                // The same cube may be there already: light and layers of rock repeat.
                let hash = cube.iter().fold(0, |h: u64, w| (h.rotate_left(5) ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                let (mut slot, len) = ((hash >> 57) as usize, out.len() - start);
                let same = loop {
                    let Some(m) = (written[slot] as usize).checked_sub(1) else {
                        written[slot] = n as u8 + 1;
                        break None;
                    };
                    let at = (heads[m] & (VALUES - 1)) as usize;
                    if heads[m] >> AT == kind && out[from + at..from + at + len] == out[start..] {
                        break Some(at);
                    }
                    slot = (slot + 1) % (2 * CUBES);
                };
                if same.is_some() {
                    out.truncate(start);
                }
                heads[n] = kind << AT | same.unwrap_or(start - from) as u16;
                if (out.len() - from) * 2 > most {
                    out.truncate(from);
                    return false;
                }
            }
        }
        out[from..from + CUBES].copy_from_slice(&heads);
        true
    }

    /// The same of any values, one by one.
    fn lay_behind(values: &[u16; 4096], most: usize, from: usize, out: &mut Vec<u16>) -> Option<()> {
        out.resize(from + CUBES, 0);
        let mut cube = [0u16; 64];
        for n in 0..CUBES {
            let at = first(n);
            for (row, to) in cube.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let from = at + (row >> 2 << 8 | (row & 3) << 4);
                to.copy_from_slice(&values[from..from + 4]);
            }
            let v = cube[0];
            if v >= VALUES {
                return None;
            }
            if cube.as_chunks::<4>().0.iter().all(|row| *row == [v; 4]) {
                out[from + n] = v;
                continue;
            }
            let start = out.len();
            let kind = lay_out(&cube, out)?;
            // The same cube may be there already: light and layers of rock repeat.
            let len = out.len() - start;
            let same = out[from..from + n].iter().find_map(|&h| {
                let at = (h & (VALUES - 1)) as usize;
                (h >> AT == kind && out[from + at..from + at + len] == out[start..]).then_some(at)
            });
            if same.is_some() {
                out.truncate(start);
            }
            out[from + n] = kind << AT | same.unwrap_or(start - from) as u16;
            if (out.len() - from) * 2 > most {
                return None;
            }
        }
        Some(())
    }

    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        let (cube, i) = place(i);
        let head = self.all()[cube];
        let v = head & (VALUES - 1);
        if head < VALUES { v } else { self.within(head >> AT, v as usize, i) }
    }

    /// Value `i` of the cube of this layout that starts at `at`.
    #[inline]
    fn within(&self, kind: u16, at: usize, i: usize) -> u16 {
        // (All layouts are read the same way: a guess which it is would often be wrong.)
        let (bits, values) = LAYOUTS[(kind & 7) as usize];
        let (bits, at) = (bits as usize, at + values as usize / 2);
        let n = self.all()[at + (i << bits >> 4)] >> ((i << bits) & 15) & MASKS[bits];
        if values == 0 {
            return n;
        }
        self.all()[at - values as usize / 2 + (n >> 1) as usize] >> ((n & 1) * 8) & 0xff
    }

    /// Sixteen of them in a line from block `at` on, four bits each: from west to east, or from
    /// north to south.
    pub fn line(&self, at: usize, east: bool) -> u64 {
        let step = if east { 1 } else { 16 };
        let mut line = 0;
        for four in 0..4 {
            let (cube, first) = place(at + four * 4 * step);
            let head = self.all()[cube];
            let v = head & (VALUES - 1);
            let part = if head < VALUES {
                v as u64 * 0x1111
            } else {
                (0..4).rev().fold(0, |all, i| all << 4 | self.within(head >> AT, v as usize, first + if east { i } else { i * 4 }) as u64)
            };
            line |= part << (four * 16);
        }
        line
    }

    /// Which of the values are among `such` (a bit for each value below 64), a bit each: rows of
    /// sixteen, x lowest. Only the cubes in `of` are looked at, a bit for each: the lowest is that at
    /// 0, 0, 0, then those to the east, to the south and above. (Of the others nothing is said.)
    pub fn which(&self, such: u64, mut of: u64, out: &mut lanes::Rows) {
        let is = |v: u16| if v < 64 { such >> v & 1 } else { 0 };
        // Four rows in a long.
        let mut all = [0u64; 64];
        while of != 0 {
            let n = of.trailing_zeros() as usize;
            of &= of - 1;
            let head = self.all()[n];
            let v = head & (VALUES - 1);
            let bits = if head < VALUES {
                is(v).wrapping_neg()
            } else {
                let d = &self.all()[v as usize..];
                match head >> AT {
                    TWO => {
                        let d: &[u16; 5] = d.first_chunk().expect("a cube of two kinds");
                        let second = d[1] as u64 | (d[2] as u64) << 16 | (d[3] as u64) << 32 | (d[4] as u64) << 48;
                        is(d[0] >> 8).wrapping_neg() & second | is(d[0] & 0xff).wrapping_neg() & !second
                    }
                    FOUR => {
                        let d: &[u16; 10] = d.first_chunk().expect("a cube of four kinds");
                        let such = is(d[0] & 0xff) | is(d[0] >> 8) << 1 | is(d[1] & 0xff) << 2 | is(d[1] >> 8) << 3;
                        let half = |i: usize| lanes::such_pairs(d[i] as u64 | (d[i + 1] as u64) << 16 | (d[i + 2] as u64) << 32 | (d[i + 3] as u64) << 48, such) as u64;
                        half(2) | half(6) << 32
                    }
                    kind @ (NIBBLES | SIXTEEN) => {
                        let (such, d) = if kind == NIBBLES { (such, d) } else { ((0..16).fold(0, |all, i| all | is(d[i >> 1] >> ((i & 1) * 8) & 0xff) << i), &d[8..]) };
                        d[..16].iter().rev().fold(0, |all, &four| (0..4).rev().fold(all, |all, i| all << 1 | such >> (four >> (i * 4) & 15) & 1))
                    }
                    kind => (0..64).fold(0, |all, i| all | is(self.within(kind, v as usize, i)) << i),
                }
            };
            for y in 0..4 {
                let rows = bits >> (y * 16);
                let rows = rows & 0xf | (rows & 0xf0) << 12 | (rows & 0xf00) << 24 | (rows & 0xf000) << 36;
                all[(n >> 4 << 2 | y) << 2 | n >> 2 & 3] |= rows << ((n & 3) * 4);
            }
        }
        for (four, &w) in out.as_chunks_mut::<4>().0.iter_mut().zip(&all) {
            *four = [w as u16, (w >> 16) as u16, (w >> 32) as u16, (w >> 48) as u16];
        }
    }

    /// The cube that value `i` is in: x fastest, then z, then y. `Ok`: all of it is this.
    #[inline]
    pub fn cube(&self, i: usize) -> Result<u16, [u16; 64]> {
        self.nth_cube(place(i).0)
    }

    #[inline]
    fn nth_cube(&self, n: usize) -> Result<u16, [u16; 64]> {
        let head = self.all()[n];
        let v = head & (VALUES - 1);
        if head < VALUES {
            return Ok(v);
        }
        let mut cube = [0; 64];
        let d = &self.all()[v as usize..];
        let byte = |n: usize| d[n >> 1] >> ((n & 1) * 8) & 0xff;
        match head >> AT {
            TWO => {
                let two = [byte(0), byte(1)];
                cube.iter_mut().enumerate().for_each(|(i, c)| *c = two[(d[1 + (i >> 4)] >> (i & 15) & 1) as usize]);
            }
            FOUR => {
                let four = [byte(0), byte(1), byte(2), byte(3)];
                cube.iter_mut().enumerate().for_each(|(i, c)| *c = four[(d[2 + (i >> 3)] >> ((i & 7) * 2) & 3) as usize]);
            }
            NIBBLES => cube.iter_mut().enumerate().for_each(|(i, c)| *c = d[i >> 2] >> ((i & 3) * 4) & 15),
            BYTES => cube.iter_mut().enumerate().for_each(|(i, c)| *c = byte(i)),
            kind => cube.iter_mut().enumerate().for_each(|(i, c)| *c = self.within(kind, v as usize, i)),
        }
        Err(cube)
    }

    pub fn unpack(&self, out: &mut [u16; 4096]) {
        for n in 0..CUBES {
            let at = first(n);
            let cube = self.nth_cube(n).map_or_else(|all| all, |one| [one; 64]);
            for (row, from) in cube.as_chunks::<4>().0.iter().enumerate() {
                let to = at + (row >> 2 << 8 | (row & 3) << 4);
                out[to..to + 4].copy_from_slice(from);
            }
        }
    }

    /// All of them as four bits each, sixteen in a number, the first lowest: a row of blocks.
    /// (None may take more.) This is how clients and region files want light and most blocks.
    pub fn nibbles(&self) -> [u64; 256] {
        const ONES: u64 = 0x1111_1111_1111_1111;
        /// Each bit in four of its own.
        #[inline(always)]
        fn bits(v: u16) -> u64 {
            let mut v = v as u64;
            v = (v | v << 24) & 0x0000_00ff_0000_00ff;
            v = (v | v << 12) & 0x000f_000f_000f_000f;
            v = (v | v << 6) & 0x0303_0303_0303_0303;
            (v | v << 3) & ONES
        }
        /// Each two bits in four of their own.
        #[inline(always)]
        fn pairs(v: u16) -> u64 {
            let mut v = v as u64;
            v = (v | v << 8) & 0x00ff_00ff;
            v = (v | v << 4) & 0x0f0f_0f0f;
            (v | v << 2) & 0x3333_3333
        }
        let mut out = [0; 256];
        for (n, &head) in self.all()[..CUBES].iter().enumerate() {
            let (z, x) = ((n & 0x30) << 2 | (n & 0xc), (n & 3) * 16);
            let at = (head & (VALUES - 1)) as usize;
            for y in 0..4 {
                // A layer of the cube, all sixteen.
                let layer = if head < VALUES {
                    at as u64 * ONES
                } else {
                    let d = &self.all()[at..];
                    let times = |v: u16| v as u64 * ONES;
                    match head >> AT {
                        TWO => {
                            let b = bits(d[1 + y]) * 15;
                            times(d[0] & 0xff) & !b | times(d[0] >> 8) & b
                        }
                        FOUR => {
                            let which = pairs(d[2 + y * 2]) | pairs(d[3 + y * 2]) << 32;
                            let (b, c) = ((which & ONES) * 15, (which >> 1 & ONES) * 15);
                            let low = times(d[0] & 0xff) & !b | times(d[0] >> 8) & b;
                            let high = times(d[1] & 0xff) & !b | times(d[1] >> 8) & b;
                            low & !c | high & c
                        }
                        NIBBLES => d[y * 4..y * 4 + 4].iter().rev().fold(0, |all, &row| all << 16 | row as u64),
                        kind => (0..16).rev().fold(0, |all, i| all << 4 | self.within(kind, at, y << 4 | i) as u64),
                    }
                };
                for (row, to) in out[y << 4 | z..][..4].iter_mut().enumerate() {
                    *to |= (layer >> (row * 16) & 0xffff) << x;
                }
            }
        }
        out
    }

    /// Writes a palette behind cubes just laid (`lay`) whose numbers are places in it, and in how
    /// many bits those would be saved. The cubes do not notice, and it takes no block of its own.
    pub fn with_palette(palette: &[u16], bits: u8, out: &mut Vec<u16>) {
        out.extend_from_slice(palette);
        out.extend([palette.len() as u16, bits as u16]);
    }
    /// What `with_palette` wrote.
    #[inline(always)]
    pub fn palette(&self) -> (&[u16], u8) {
        let [front @ .., n, bits] = self.all() else { unreachable!("there are cubes") };
        (&front[front.len() - *n as usize..], *bits as u8)
    }

    /// The whole of it, to write down.
    pub fn raw(&self) -> &[u16] {
        self.all()
    }
    /// Whether they are one and the same place in memory.
    pub fn is(&self, other: &Bricks) -> bool {
        self.0 == other.0
    }

    /// Bytes it takes.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.all().len() * 2
    }
}

/// Write a cube of several values in its smallest layout; returns which that is.
fn lay_out(cube: &[u16; 64], out: &mut Vec<u16>) -> Option<u16> {
    // Most are of two values.
    let (a, mut b, mut other) = (cube[0], cube[0], 0u64);
    for (i, &v) in cube.iter().enumerate() {
        other |= ((v != a) as u64) << i;
    }
    if other != 0 {
        b = cube[other.trailing_zeros() as usize];
    }
    if a | b <= 0xff && cube.iter().fold(true, |two, &v| two & ((v == a) | (v == b))) {
        out.extend([a | b << 8, other as u16, (other >> 16) as u16, (other >> 32) as u16, (other >> 48) as u16]);
        return Some(TWO);
    }
    // Its values in the order they come, and each block's place among them.
    let (mut kinds, mut n, mut most) = ([0u16; 16], 0, 0);
    let mut which = [0u16; 64];
    for (w, &v) in which.iter_mut().zip(cube) {
        most = most.max(v);
        if n <= 16 {
            *w = match kinds[..n.min(16)].iter().position(|&k| k == v) {
                Some(p) => p as u16,
                None => {
                    if n < 16 {
                        kinds[n] = v;
                    }
                    n += 1;
                    n as u16 - 1
                }
            };
        }
    }
    let bytes = |out: &mut Vec<u16>, v: &[u16]| out.extend(v.as_chunks::<2>().0.iter().map(|b| b[0] | b[1] << 8));
    let nibbles = |out: &mut Vec<u16>, v: &[u16; 64]| out.extend(v.as_chunks::<4>().0.iter().map(|b| b[0] | b[1] << 4 | b[2] << 8 | b[3] << 12));
    Some(if most >= VALUES {
        return None;
    } else if most > 0xff {
        out.extend(cube);
        WORDS
    } else if n <= 4 {
        bytes(out, &kinds[..4]);
        out.extend(which.as_chunks::<8>().0.iter().map(|b| b.iter().rev().fold(0, |a, v| a << 2 | v)));
        FOUR
    } else if most < 16 {
        nibbles(out, cube);
        NIBBLES
    } else if n <= 16 {
        bytes(out, &kinds);
        nibbles(out, &which);
        SIXTEEN
    } else {
        bytes(out, cube);
        BYTES
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sections of a block are read by many threads and let go of in any order; the block stays
    /// as long as one of them.
    #[test]
    fn a_block_stays_as_long_as_anything_in_it() {
        let mut rng = fastrand::Rng::with_seed(5);
        for _ in 0..200 {
            let raws: Vec<Vec<u16>> = (0..rng.usize(1..40)).map(|_| (0..rng.usize(CUBES..900)).map(|_| rng.u16(..)).collect()).collect();
            let mut yard = Yard::new(raws.iter().map(|r| Yard::room(r.len())).sum());
            let all: Vec<Bricks> = raws.iter().map(|r| yard.put(r.iter().copied())).collect();
            assert!(all.iter().zip(&all[1..]).all(|(a, b)| !a.is(b)) && all[0].is(&all[0].clone()));
            if rng.bool() {
                drop(yard);
            }
            std::thread::scope(|s| {
                for seed in 0..3 {
                    let (mut own, raws) = (all.iter().cloned().enumerate().collect::<Vec<_>>(), &raws);
                    s.spawn(move || {
                        let mut rng = fastrand::Rng::with_seed(seed);
                        while !own.is_empty() {
                            let (i, b) = own.swap_remove(rng.usize(..own.len()));
                            let copy = b.clone();
                            drop(b);
                            assert!(copy.raw() == raws[i]);
                        }
                    });
                }
                drop(all);
            });
        }
    }

    /// Whatever is put in is read again, one by one and all at once, in every layout.
    #[test]
    fn holds_what_it_was_made_of() {
        let mut rng = fastrand::Rng::with_seed(3);
        let mut seen = [0; 7];
        for round in 0..600 {
            let kinds = [1, 2, 3, 5, 12, 16, 40, 200, 700, 4096][round % 10];
            let lump = [1, 2, 4, 16][rng.usize(..4)];
            let some: Vec<u16> = (0..64).map(|_| rng.u16(..kinds)).collect();
            let v: [u16; 4096] = std::array::from_fn(|i| {
                let (x, y, z) = (i & 15, i >> 8, i >> 4 & 15);
                if rng.u8(..60) == 0 { rng.u16(..kinds) } else { some[(x / lump * 7 + y / lump * 13 + z / lump * 29) % 64] }
            });
            let b = Bricks::new(&v, usize::MAX).unwrap();
            (0..CUBES).for_each(|c| seen[(b.raw()[c] >> AT) as usize] += 1);
            assert!((0..4096).all(|i| b.get(i) == v[i]), "round {round}");
            let mut out = [0; 4096];
            b.unpack(&mut out);
            assert!(out == v, "round {round}");
            let such = rng.u64(..);
            for of in [u64::MAX, rng.u64(..)] {
                let mut rows = [0; 256];
                b.which(such, of, &mut rows);
                let is = |i: usize| v[i] < 64 && such >> v[i] & 1 != 0;
                assert!((0..4096).all(|i| of >> place(i).0 & 1 == 0 || (rows[i >> 4] >> (i & 15) & 1 != 0) == is(i)), "round {round}");
            }
            // One by one it is the same cubes in the same places.
            if v.iter().all(|v| *v < 256) {
                let mut slowly = Vec::new();
                Bricks::lay_behind(&v, usize::MAX, 0, &mut slowly).unwrap();
                assert!(slowly == b.raw(), "round {round}");
            }
            let i = rng.usize(..4096);
            let cube = b.cube(i).map_or_else(|all| all, |one| [one; 64]);
            assert!((0..64).all(|n| cube[n] == v[i & !0x333 | (n >> 4) << 8 | (n >> 2 & 3) << 4 | n & 3]), "round {round}");
            if kinds <= 16 {
                let rows = b.nibbles();
                assert!((0..4096).all(|i| (rows[i >> 4] >> ((i & 15) * 4) & 15) as u16 == v[i]), "round {round}");
            }
            assert_eq!(Bricks::new(&v, b.size()).as_ref(), Some(&b));
            assert_eq!(Bricks::new(&v, b.size() - 1), None);
        }
        assert!(seen.iter().all(|&n| n > 100), "{seen:?}");
        // Too large a value; and the most a section can take fits its heads.
        let mut v = [0; 4096];
        v[77] = VALUES;
        assert_eq!(Bricks::new(&v, usize::MAX), None);
        let v: [u16; 4096] = std::array::from_fn(|i| i as u16);
        assert_eq!(Bricks::new(&v, usize::MAX).unwrap().size(), 128 + 8192);
        // One layer of something in a whole section is a few cubes, and the same ones.
        let v: [u16; 4096] = std::array::from_fn(|i| (i >> 8 == 6) as u16);
        assert_eq!(Bricks::new(&v, usize::MAX).unwrap().size(), 128 + 10);
    }
}
