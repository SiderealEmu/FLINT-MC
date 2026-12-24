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

use std::cell::RefCell;

/// The cubes' heads and, behind them, what they hold. A head is a value (the cube is
/// nothing else), or a layout and where the cube starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Bricks(Box<[u16]>);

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
    /// None if that would take more than `most` bytes, or a value is too large.
    pub fn new(values: &[u16; 4096], most: usize) -> Option<Bricks> {
        if most < CUBES * 2 {
            return None;
        }
        thread_local!(static OUT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) });
        OUT.with_borrow_mut(|out| {
            out.clear();
            out.resize(CUBES, 0);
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
                    out[n] = v;
                    continue;
                }
                let start = out.len();
                let kind = lay_out(&cube, out)?;
                // The same cube may be there already: light and layers of rock repeat.
                let len = out.len() - start;
                let same = out[..n].iter().find_map(|&h| {
                    let at = (h & (VALUES - 1)) as usize;
                    (h >> AT == kind && out[at..at + len] == out[start..]).then_some(at)
                });
                if same.is_some() {
                    out.truncate(start);
                }
                out[n] = kind << AT | same.unwrap_or(start) as u16;
                if out.len() * 2 > most {
                    return None;
                }
            }
            Some(Bricks(out.as_slice().into()))
        })
    }

    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        let (cube, i) = place(i);
        let head = self.0[cube];
        let v = head & (VALUES - 1);
        if head < VALUES { v } else { self.within(head >> AT, v as usize, i) }
    }

    /// Value `i` of the cube of this layout that starts at `at`.
    #[inline]
    fn within(&self, kind: u16, at: usize, i: usize) -> u16 {
        // (All layouts are read the same way: a guess which it is would often be wrong.)
        let (bits, values) = LAYOUTS[(kind & 7) as usize];
        let (bits, at) = (bits as usize, at + values as usize / 2);
        let n = self.0[at + (i << bits >> 4)] >> ((i << bits) & 15) & MASKS[bits];
        if values == 0 {
            return n;
        }
        self.0[at - values as usize / 2 + (n >> 1) as usize] >> ((n & 1) * 8) & 0xff
    }

    /// Sixteen of them in a line from block `at` on, four bits each: from west to east, or from
    /// north to south.
    pub fn line(&self, at: usize, east: bool) -> u64 {
        let step = if east { 1 } else { 16 };
        let mut line = 0;
        for four in 0..4 {
            let (cube, first) = place(at + four * 4 * step);
            let head = self.0[cube];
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

    pub fn unpack(&self, out: &mut [u16; 4096]) {
        for n in 0..CUBES {
            let (at, head) = (first(n), self.0[n]);
            let v = head & (VALUES - 1);
            let mut cube = [v; 64];
            if head >= VALUES {
                let d = &self.0[v as usize..];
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
            }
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
        for (n, &head) in self.0[..CUBES].iter().enumerate() {
            let (z, x) = ((n & 0x30) << 2 | (n & 0xc), (n & 3) * 16);
            let at = (head & (VALUES - 1)) as usize;
            for y in 0..4 {
                // A layer of the cube, all sixteen.
                let layer = if head < VALUES {
                    at as u64 * ONES
                } else {
                    let d = &self.0[at..];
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

    /// The whole of it, to write down.
    pub fn raw(&self) -> &[u16] {
        &self.0
    }
    /// What `raw` gave.
    pub fn from_raw(raw: Box<[u16]>) -> Bricks {
        Bricks(raw)
    }

    /// Bytes it takes.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.0.len() * 2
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
            (0..CUBES).for_each(|c| seen[(b.0[c] >> AT) as usize] += 1);
            assert!((0..4096).all(|i| b.get(i) == v[i]), "round {round}");
            let mut out = [0; 4096];
            b.unpack(&mut out);
            assert!(out == v, "round {round}");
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
