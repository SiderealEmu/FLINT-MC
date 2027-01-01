//! 4096 small numbers (palette indices, light levels) in cubes of 4 x 4 x 4.
//!
//! The chunks around players are read all the time (mobs, random ticks, spawning), so they
//! can not be compressed away (`stow`), and there are a few hundred of them for each player.
//! Vanilla gives every block of a section as many bits as its rarest block needs. But land is
//! made of lumps: most cubes of four blocks are of one kind, and most of the others of two. So
//! each cube has a layout of its own here: a cube of one kind takes two bytes or none, one of two
//! kinds twelve. Where most of a cube is of one kind, only the others are told apart. Cubes that are
//! the same are kept once. Any single value is still read directly, with two or three look-ups.
//! Nothing is ever written in this form: what changes is laid out plainly first
//! (`chunk::Packed::set`, `chunk::Light::set`).
//!
//! All sections of a chunk lie in one block of memory (`Yard`), and each `Bricks` is a place in it:
//! some thirty blocks of all sizes for each chunk left a fifth of the memory between them unused,
//! and had to be copied one by one with the chunk. Now a copy only counts itself.

use super::lanes::{self, Made};
use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering, fence};

/// The cubes' heads and, behind them, what they hold. A head is a value (the cube is
/// nothing else), or a layout and where the cube starts. If nearly all are the same (air, rock, no
/// light) that is there only once: `ONCE`, this head, a bit for each cube that has another (64 of
/// them, in four numbers), then the others in order.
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
    /// Whether its block of memory had better lie elsewhere (`memory::lies_loosely`).
    pub fn lies_loosely(&self) -> bool {
        let head = self.head();
        // SAFETY: the block is there, as `self` is.
        let size = unsafe { head.as_ref() }.size as usize;
        crate::memory::lies_loosely(head.as_ptr().cast(), Yard::layout(size))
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
        // SAFETY: `with` asks for more than 0 bytes.
        Self::with(room, |l| crate::memory::untouched(|| unsafe { alloc(l) }))
    }

    /// The same for what lies in a yard already and will stay (`memory::close_by`).
    pub fn close_by(room: usize) -> Yard {
        // SAFETY: as in `new`.
        Self::with(room, |l| unsafe { crate::memory::close_by(l) })
    }

    fn with(room: usize, alloc: impl FnOnce(Layout) -> *mut u8) -> Yard {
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
            assert!(self.used + Self::room(len) <= head.size as usize, "there is room for all of them");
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
/// In place of the first head. (No cube of several values starts among the heads.)
const ONCE: u16 = 1 << AT;
/// Where the others begin then.
const FRONT: usize = 6;
/// The most there may be of them: it takes longer to find one, and is not worth it for a few bytes.
const OTHERS: usize = 24;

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
/// Mostly one value: that (a byte), and how many others there are (a byte). Then a bit for each
/// block, whether it is of another; the others, a byte each; and which one it is for each block
/// with a bit, in one bit, two or four.
const PICKED: u16 = 7;
/// For each layout: how many bits a block takes (a power of two) and how many values, a byte
/// each, come before them.
const LAYOUTS: [(u8, u8); 8] = [(0, 0), (0, 2), (1, 4), (2, 0), (2, 16), (3, 0), (4, 0), (0, 0)];
const MASKS: [u16; 5] = [1, 3, 15, 0xff, 0xffff];

/// Four numbers as one, the first lowest.
#[inline(always)]
fn four(d: &[u16]) -> u64 {
    let d = d.first_chunk::<4>().expect("they are there");
    d[0] as u64 | (d[1] as u64) << 16 | (d[2] as u64) << 32 | (d[3] as u64) << 48
}

/// In how many bits, as a power of two, `PICKED` says which of so many values.
#[inline(always)]
fn width(values: usize) -> usize {
    (values > 2) as usize + (values > 4) as usize
}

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
        let done = Self::lay_behind(values, most, from, out).is_some();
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

    /// `four_at`: the cubes from west to east at such a y and z, each in `N` longs of values of `B` bits.
    #[inline(always)]
    fn lay_cubes<const B: u32, const N: usize>(most: usize, out: &mut Vec<u16>, four_at: impl Fn(usize, usize) -> [[u64; N]; 4]) -> bool {
        let from = out.len();
        out.resize(from + CUBES, 0);
        let mut heads = [0u16; CUBES];
        // The cubes that were written down, by what is in them (one more than the number of each).
        let mut written = [0u8; 2 * CUBES];
        for yz in 0..CUBES / 4 {
            for (x, cube) in four_at(yz >> 2, yz & 3).iter().enumerate() {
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
                    Made::More => lay_more::<B, N>(cube, out),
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
                    if heads[m] >> AT == kind && out[from + at..start].get(..len) == Some(&out[start..]) {
                        break Some(at);
                    }
                    slot = (slot + 1) % (2 * CUBES);
                };
                if same.is_some() {
                    out.truncate(start);
                }
                heads[n] = kind << AT | same.unwrap_or(start - from) as u16;
                if (out.len() - from - CUBES) * 2 > most {
                    out.truncate(from);
                    return false;
                }
            }
        }
        let done = Self::lay_heads(&heads, most, from, out).is_some();
        if !done {
            out.truncate(from);
        }
        done
    }

    /// The same of any values, one by one.
    fn lay_behind(values: &[u16; 4096], most: usize, from: usize, out: &mut Vec<u16>) -> Option<()> {
        out.resize(from + CUBES, 0);
        let (mut cube, mut heads) = ([0u16; 64], [0u16; CUBES]);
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
                heads[n] = v;
                continue;
            }
            let start = out.len();
            let kind = lay_out(&cube, out)?;
            // The same cube may be there already: light and layers of rock repeat.
            let len = out.len() - start;
            let same = heads[..n].iter().find_map(|&h| {
                let at = (h & (VALUES - 1)) as usize;
                (h >> AT == kind && out[from + at..].get(..len).is_some_and(|o| *o == out[start..]) && from + at < start).then_some(at)
            });
            if same.is_some() {
                out.truncate(start);
            }
            heads[n] = kind << AT | same.unwrap_or(start - from) as u16;
            if (out.len() - from - CUBES) * 2 > most {
                return None;
            }
        }
        Self::lay_heads(&heads, most, from, out)
    }

    /// Puts the heads before what the cubes hold, for which there are 64 places at `from`.
    fn lay_heads(heads: &[u16; CUBES], most: usize, from: usize, out: &mut Vec<u16>) -> Option<()> {
        // The most frequent head.
        let mut sorted = *heads;
        sorted.sort_unstable();
        let often = sorted.chunk_by(|a, b| a == b).max_by_key(|same| same.len()).expect("there are 64")[0];
        let others = heads.iter().enumerate().fold(0u64, |bits, (n, &h)| bits | ((h != often) as u64) << n);
        let n = others.count_ones() as usize;
        if n > OTHERS {
            out[from..from + CUBES].copy_from_slice(heads);
        } else {
            // What the cubes hold moves up to the last of them.
            let unused = CUBES - FRONT - n;
            let placed = |h: u16| if h < VALUES { h } else { h - unused as u16 };
            out[from] = ONCE;
            out[from + 1] = placed(often);
            (0..4).for_each(|k| out[from + 2 + k] = (others >> (k * 16)) as u16);
            let others = heads.iter().enumerate().filter(|(n, _)| others >> n & 1 != 0);
            out[from + FRONT..].iter_mut().zip(others).for_each(|(to, (_, &h))| *to = placed(h));
            out.copy_within(from + CUBES.., from + FRONT + n);
            out.truncate(out.len() - unused);
        }
        ((out.len() - from) * 2 <= most).then_some(())
    }

    #[inline(always)]
    fn head_of(&self, cube: usize) -> u16 {
        let all = self.all();
        if all[0] != ONCE {
            return all[cube];
        }
        let others = four(&all[2..]);
        if others >> cube & 1 == 0 {
            return all[1];
        }
        all[FRONT + (others & ((1 << cube) - 1)).count_ones() as usize]
    }

    /// The heads of all cubes.
    fn heads(&self) -> [u16; CUBES] {
        let all = self.all();
        if all[0] != ONCE {
            return *all.first_chunk().expect("they are there");
        }
        let (mut heads, mut others) = ([all[1]; CUBES], four(&all[2..]));
        let mut at = FRONT;
        while others != 0 {
            heads[others.trailing_zeros() as usize] = all[at];
            at += 1;
            others &= others - 1;
        }
        heads
    }

    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        let (cube, i) = place(i);
        let head = self.head_of(cube);
        let v = head & (VALUES - 1);
        if head < VALUES { v } else { self.within(head >> AT, v as usize, i) }
    }

    /// Value `i` of the cube of this layout that starts at `at`.
    #[inline]
    fn within(&self, kind: u16, at: usize, i: usize) -> u16 {
        if kind == PICKED {
            return self.picked(at, i);
        }
        // (All others are read the same way: a guess which it is would often be wrong.)
        let (bits, values) = LAYOUTS[(kind & 7) as usize];
        let (bits, at) = (bits as usize, at + values as usize / 2);
        let n = self.all()[at + (i << bits >> 4)] >> ((i << bits) & 15) & MASKS[bits];
        if values == 0 {
            return n;
        }
        self.all()[at - values as usize / 2 + (n >> 1) as usize] >> ((n & 1) * 8) & 0xff
    }

    /// `within` for a cube that is `PICKED`.
    #[inline]
    fn picked(&self, at: usize, i: usize) -> u16 {
        let d = &self.all()[at..];
        let others = four(&d[1..]);
        if others >> i & 1 == 0 {
            return d[0] & 0xff;
        }
        let values = (d[0] >> 8) as usize;
        let bits = width(values);
        let n = ((others & ((1 << i) - 1)).count_ones() as usize) << bits;
        let which = d[5 + values.div_ceil(2) + (n >> 4)] >> (n & 15) & MASKS[bits];
        d[5 + (which >> 1) as usize] >> ((which & 1) * 8) & 0xff
    }

    /// All others of a cube that is `PICKED`, each with its place.
    #[inline]
    fn picks(&self, at: usize, mut f: impl FnMut(usize, u16)) {
        let d = &self.all()[at..];
        let values = (d[0] >> 8) as usize;
        let (bits, which) = (width(values), &d[5 + values.div_ceil(2)..]);
        let (mut others, mut n) = (four(&d[1..]), 0);
        while others != 0 {
            let which = which[n >> 4] >> (n & 15) & MASKS[bits];
            f(others.trailing_zeros() as usize, d[5 + (which >> 1) as usize] >> ((which & 1) * 8) & 0xff);
            others &= others - 1;
            n += 1 << bits;
        }
    }

    /// Those along a side of a section, four bits each: for each layer a row from north to south at the first or
    /// `last` x (`of_x`), or from west to east at such a z.
    pub fn side(&self, of_x: bool, last: bool) -> [u64; 16] {
        let (heads, mut out) = (self.heads(), [0; 16]);
        // (From one cube of a row to the next, and from one block in a cube to the next.)
        let (step, aside) = if of_x { (4, 1) } else { (1, 4) };
        let first = last as usize * 3 * aside;
        for (layers, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for four in 0..4 {
                let head = heads[layers * 16 + first + four * step];
                let v = head & (VALUES - 1);
                for (y, out) in out.iter_mut().enumerate() {
                    let part = if head < VALUES {
                        v as u64 * 0x1111
                    } else {
                        (0..4).rev().fold(0, |all, i| all << 4 | self.within(head >> AT, v as usize, y * 16 + first + i * step) as u64)
                    };
                    *out |= part << (four * 16);
                }
            }
        }
        out
    }

    /// Which of the values are among `such` (a bit for each value below 64), a bit each: rows of
    /// sixteen, x lowest. Only the cubes in `of` are looked at, a bit for each: the lowest is that at
    /// 0, 0, 0, then those to the east, to the south and above. (Of the others nothing is said.)
    pub fn which(&self, such: u64, mut of: u64, out: &mut lanes::Rows) {
        let is = |v: u16| if v < 64 { such >> v & 1 } else { 0 };
        let heads = self.heads();
        // Four rows in a long.
        let mut all = [0u64; 64];
        while of != 0 {
            let n = of.trailing_zeros() as usize;
            of &= of - 1;
            let head = heads[n];
            let v = head & (VALUES - 1);
            let bits = if head < VALUES {
                is(v).wrapping_neg()
            } else {
                let d = &self.all()[v as usize..];
                match head >> AT {
                    TWO => {
                        let second = four(&d[1..]);
                        is(d[0] >> 8).wrapping_neg() & second | is(d[0] & 0xff).wrapping_neg() & !second
                    }
                    FOUR => {
                        let such = is(d[0] & 0xff) | is(d[0] >> 8) << 1 | is(d[1] & 0xff) << 2 | is(d[1] >> 8) << 3;
                        lanes::such_pairs(four(&d[2..]), such) as u64 | (lanes::such_pairs(four(&d[6..]), such) as u64) << 32
                    }
                    kind @ (NIBBLES | SIXTEEN) => {
                        let (such, d) = if kind == NIBBLES { (such, d) } else { ((0..16).fold(0, |all, i| all | is(d[i >> 1] >> ((i & 1) * 8) & 0xff) << i), &d[8..]) };
                        d[..16].iter().rev().fold(0, |all, &four| (0..4).rev().fold(all, |all, i| all << 1 | such >> (four >> (i * 4) & 15) & 1))
                    }
                    PICKED => {
                        let mut bits = 0;
                        self.picks(v as usize, |i, v| bits |= is(v) << i);
                        bits | is(d[0] & 0xff).wrapping_neg() & !four(&d[1..])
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
        self.cube_of(self.head_of(place(i).0))
    }

    /// The cube with this head.
    #[inline]
    fn cube_of(&self, head: u16) -> Result<u16, [u16; 64]> {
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
            PICKED => {
                cube = [d[0] & 0xff; 64];
                self.picks(v as usize, |i, v| cube[i] = v);
            }
            kind => cube.iter_mut().enumerate().for_each(|(i, c)| *c = self.within(kind, v as usize, i)),
        }
        Err(cube)
    }

    pub fn unpack(&self, out: &mut [u16; 4096]) {
        for (n, head) in self.heads().into_iter().enumerate() {
            let at = first(n);
            let cube = self.cube_of(head).map_or_else(|all| all, |one| [one; 64]);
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
        for (n, head) in self.heads().into_iter().enumerate() {
            let (z, x) = ((n & 0x30) << 2 | (n & 0xc), (n & 3) * 16);
            let at = (head & (VALUES - 1)) as usize;
            let mut picked = [0; 4];
            if head >> AT == PICKED {
                // (Each differs from the rest by some of its four bits.)
                let rest = self.all()[at] & 15;
                self.picks(at, |i, v| picked[i >> 4] |= ((v ^ rest) as u64) << ((i & 15) * 4));
                picked.iter_mut().for_each(|layer| *layer ^= rest as u64 * ONES);
            }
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
                        PICKED => picked[y],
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

/// `PICKED`: all is `rest` but these places, and there it is the `which`-th of these values.
fn pick(rest: u16, values: &[u16], mut places: u64, which: impl Fn(usize) -> u16, out: &mut Vec<u16>) {
    out.push(rest | (values.len() as u16) << 8);
    out.extend((0..4).map(|k| (places >> (k * 16)) as u16));
    out.extend(values.chunks(2).map(|v| v[0] | v.get(1).map_or(0, |v| v << 8)));
    let (bits, from) = (width(values.len()), out.len());
    out.resize(from + ((places.count_ones() as usize) << bits).div_ceil(16), 0);
    let mut n = 0;
    while places != 0 {
        out[from + (n >> 4)] |= which(places.trailing_zeros() as usize) << (n & 15);
        n += 1 << bits;
        places &= places - 1;
    }
}

/// Whether a cube of `n` values up to `most`, of all but `left` blocks one, is smaller `PICKED`.
fn mostly_one(n: usize, most: u16, left: u32) -> bool {
    let values = n - 1;
    let plain = if n <= 4 { 20 } else if most < 16 { 32 } else { 48 };
    let picked = 10 + values.next_multiple_of(2) + ((left as usize) << width(values)).div_ceil(16) * 2;
    picked + 4 <= plain
}

/// `lay_out` for a cube of more than two values of four bits or a byte (`lanes::cube`).
fn lay_more<const B: u32, const N: usize>(cube: &[u64; N], out: &mut Vec<u16>) -> u16 {
    let Some(mut k) = lanes::kinds::<B, N>(cube) else {
        out.extend(cube.iter().flat_map(|w| (0..4).map(move |i| (w >> (i * 16)) as u16)));
        return BYTES;
    };
    let most = k.kinds[..k.n].iter().copied().max().expect("there are some") as u16;
    // Is it mostly one of them?
    let main = (0..k.n).max_by_key(|&i| k.count[i]).expect("there are some");
    if mostly_one(k.n, most, 64 - k.count[main]) {
        let rest = k.kinds[main] as u16;
        let places = !k.those(main);
        let which = k.which;
        k.kinds.copy_within(main + 1..k.n, main);
        let values: [u16; 16] = k.kinds.map(|v| v as u16);
        let place = |i: usize| (which[i / (64 / B as usize)] >> (i as u32 % (64 / B) * B) & 15) as u16;
        pick(rest, &values[..k.n - 1], places, |i| place(i) - (place(i) as usize > main) as u16, out);
        return PICKED;
    }
    let pairs = |out: &mut Vec<u16>, v: &[u8]| out.extend(v.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)));
    if k.n <= 4 {
        pairs(out, &k.kinds[..4]);
        out.extend_from_slice(&lanes::two_bits::<B, N>(&k.which));
        FOUR
    } else if most < 16 {
        out.extend_from_slice(&lanes::four_bits::<B, N>(cube));
        NIBBLES
    } else {
        pairs(out, &k.kinds);
        out.extend_from_slice(&lanes::four_bits::<B, N>(&k.which));
        SIXTEEN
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
    if n <= 16 && most <= 0xff {
        // Is it mostly one of them?
        let mut count = [0u8; 16];
        which.iter().for_each(|&w| count[w as usize] += 1);
        let main = (0..n).max_by_key(|&k| count[k]).expect("there are some");
        if mostly_one(n, most, 64 - count[main] as u32) {
            let values = n - 1;
            let rest = kinds[main];
            kinds.copy_within(main + 1..n, main);
            let places = which.iter().enumerate().fold(0u64, |bits, (i, &w)| bits | ((w as usize != main) as u64) << i);
            let which = |i: usize| which[i] - (which[i] as usize > main) as u16;
            pick(rest, &kinds[..values], places, which, out);
            return Some(PICKED);
        }
    }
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
            let raws: Vec<Vec<u16>> = (0..rng.usize(1..40)).map(|_| (0..rng.usize(FRONT..900)).map(|_| rng.u16(..)).collect()).collect();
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
        let mut seen = [0; 8];
        for round in 0..600 {
            let kinds = [1, 2, 3, 5, 12, 16, 40, 200, 700, 4096][round % 10];
            let lump = [1, 2, 4, 16][rng.usize(..4)];
            let some: Vec<u16> = (0..64).map(|_| rng.u16(..kinds)).collect();
            let v: [u16; 4096] = std::array::from_fn(|i| {
                let (x, y, z) = (i & 15, i >> 8, i >> 4 & 15);
                if rng.u8(..60) == 0 || rng.u8(..6) == 0 && x / 4 == round % 4 { rng.u16(..kinds) } else { some[(x / lump * 7 + y / lump * 13 + z / lump * 29) % 64] }
            });
            let b = Bricks::new(&v, usize::MAX).unwrap();
            for head in b.heads() {
                seen[(head >> AT) as usize] += 1;
            }
            assert!((0..CUBES).all(|c| b.head_of(c) == b.heads()[c]), "round {round}");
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
            let mut slowly = Vec::new();
            Bricks::lay_behind(&v, usize::MAX, 0, &mut slowly).unwrap();
            assert!(slowly == b.raw(), "round {round}");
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
        assert_eq!(Bricks::new(&v, usize::MAX).unwrap().size(), 12 + 32 + 10);
    }
}
