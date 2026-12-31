//! The blocks or biomes of a chunk being made, section by section.
//!
//! Vanilla keeps a proto chunk's sections packed all the time. Making a chunk reads and writes
//! single blocks millions of times, so here a section is a plain array while there is something
//! in it, and one value while it is the same throughout: the sky above the ground, which is more
//! than half of a chunk of the overworld, and most biomes. A plain array for all of a chunk was
//! 300 KB, for hundreds of chunks at once when many players set out for new land.

use crate::world::chunk::{Blocks, Inside, Rows, tops};
use std::ops::Index;

/// Values of a section (16 x 16 x 16).
const PART: usize = 4096;

#[derive(Clone, Copy)]
enum Part<T> {
    All(T),
    /// The array of that number in `each`.
    Each(usize),
    /// That number in `few`.
    Few(usize),
}

/// How many values a section may have that is kept as `Few`.
const FEW: usize = 16;

/// A section of up to sixteen values: one, two or four bits for each block, by how many there
/// are. What is written to is laid out plainly first.
#[derive(Clone)]
struct Head<T> {
    /// In the order they come; the rest are the first again.
    values: [T; FEW],
    n: u8,
    /// Each block has `1 << shift` bits.
    shift: u8,
    /// Where in `Layers::words` they start.
    at: u32,
}

impl<T> Head<T> {
    #[inline]
    fn get(&self, words: &[u64], i: usize) -> &T {
        let bit = i << self.shift;
        &self.values[(words[self.at as usize + bit / 64] >> (bit % 64)) as usize & ((1 << (1 << self.shift)) - 1)]
    }
    fn words(&self) -> std::ops::Range<usize> {
        self.at as usize..self.at as usize + (PART / 64 << self.shift)
    }
}

impl<T: Copy + PartialEq> Head<T> {
    /// Puts the section behind `words`. None, and nothing is put there, if it has more values.
    fn of(section: &[T; PART], words: &mut Vec<u64>) -> Option<Head<T>> {
        let (mut values, mut n, at) = ([section[0]; FEW], 1, words.len());
        // The value before, and its place. Land is made of runs: most rows are one value.
        let (mut last, mut place) = (section[0], 0);
        for row in section.as_chunks::<16>().0 {
            if *row == [last; 16] {
                words.push(place * 0x1111_1111_1111_1111);
                continue;
            }
            let mut word = 0;
            for (x, &v) in row.iter().enumerate() {
                if v != last {
                    let known = values[..n].iter().position(|k| *k == v);
                    if known.is_none() {
                        if n == FEW {
                            words.truncate(at);
                            return None;
                        }
                        values[n] = v;
                        n += 1;
                    }
                    (last, place) = (v, known.unwrap_or(n - 1) as u64);
                }
                word |= place << (x * 4);
            }
            words.push(word);
        }
        // Four bits each so far: put two words into one while half of them would do.
        let shift = if n <= 2 { 0 } else if n <= 4 { 1 } else { 2 };
        let (mut bits, mut len) = (4, PART / 16);
        while bits > 1 << shift {
            bits /= 2;
            len /= 2;
            for i in at..at + len {
                let two = [words[at + (i - at) * 2], words[at + (i - at) * 2 + 1]].map(|w| halve(w, bits));
                words[i] = two[0] | two[1] << 32;
            }
        }
        words.truncate(at + len);
        Some(Head { values, n: n as u8, shift, at: at as u32 })
    }

    fn plain(&self, words: &[u64]) -> [T; PART] {
        let mut out = [self.values[0]; PART];
        let bits = 1 << self.shift;
        let (one, all) = ((1u64 << bits) - 1, u64::MAX / ((1 << bits) - 1));
        for (to, &word) in out.chunks_exact_mut(64 >> self.shift).zip(&words[self.words()]) {
            if word == (word & one) * all {
                to.fill(self.values[(word & one) as usize]);
            } else {
                to.iter_mut().enumerate().for_each(|(i, v)| *v = self.values[(word >> (i << self.shift) & one) as usize]);
            }
        }
        out
    }
}

/// The lower `bits` of every `2 * bits`, side by side in the lower half.
fn halve(mut w: u64, bits: usize) -> u64 {
    const EVERY: [u64; 6] = [0x5555_5555_5555_5555, 0x3333_3333_3333_3333, 0x0f0f_0f0f_0f0f_0f0f, 0x00ff_00ff_00ff_00ff, 0x0000_ffff_0000_ffff, 0xffff_ffff];
    let from = bits.trailing_zeros() as usize;
    w &= EVERY[from];
    for k in from..5 {
        w = (w | w >> (1 << k)) & EVERY[k + 1];
    }
    w
}

/// A section as `Head` has it.
pub struct Few<'a, T> {
    head: &'a Head<T>,
    words: &'a [u64],
}

impl<'a, T: Copy + PartialEq> Few<'a, T> {
    /// Its values, in the order they come.
    pub fn values(&self) -> &'a [T] {
        &self.head.values[..self.head.n as usize]
    }

    pub fn plain(&self) -> [T; PART] {
        self.head.plain(self.words)
    }
}

/// One value for each block of a chunk, index `(layer * 16 + z) * 16 + x`.
#[derive(Clone)]
pub struct Layers<T> {
    parts: Vec<Part<T>>,
    /// The arrays, in one block with room for all sections. Room nothing was written to takes
    /// no memory (`memory::untouched`), and one large block goes back to the system whole when the chunk is done
    /// (`memory::Alloc`); an array each left the allocator with many pages used in part.
    each: Vec<[T; PART]>,
    few: Vec<Head<T>>,
    /// What the sections of few values are, one behind the other.
    words: Vec<u64>,
}

/// What a section holds.
pub enum Values<'a, T> {
    All(T),
    Each(&'a [T; PART]),
    Few(Few<'a, T>),
}

impl<T: Copy + PartialEq> Layers<T> {
    /// `height` layers of the same value.
    pub fn new(height: i32, v: T) -> Self {
        debug_assert!(height % 16 == 0, "whole sections");
        Self { parts: vec![Part::All(v); height as usize / 16], each: Vec::new(), few: Vec::new(), words: Vec::new() }
    }

    /// For what is read from now on, not written: sections of few values are small.
    pub fn from_slice(vals: &[T]) -> Self {
        debug_assert!(vals.len() % PART == 0, "whole sections");
        let sections = vals.as_chunks::<PART>().0;
        let mut to = Self { parts: Vec::with_capacity(sections.len()), each: Vec::new(), few: Vec::new(), words: Vec::new() };
        for s in sections {
            if s[1..] == s[..PART - 1] {
                to.parts.push(Part::All(s[0]));
            } else if let Some(few) = Head::of(s, &mut to.words) {
                to.parts.push(Part::Few(to.few.len()));
                to.few.push(few);
            } else {
                let at = to.array(sections.len(), s[0]);
                to.each[at] = *s;
                to.parts.push(Part::Each(at));
            }
        }
        to
    }

    /// `height` layers from world chunk sections, lowest first.
    pub fn from_packed(height: i32, sections: impl Iterator<Item = impl std::borrow::Borrow<Blocks>>, f: impl Fn(u16) -> T) -> Self {
        let n = height as usize / 16;
        let mut to = Self { parts: Vec::with_capacity(n), each: Vec::new(), few: Vec::new(), words: Vec::new() };
        for s in sections {
            match s.borrow().look() {
                Inside::One(v) => to.parts.push(Part::All(f(v))),
                Inside::Many(palette, idx) => {
                    let palette: Vec<T> = palette.iter().map(|&s| f(s)).collect();
                    let mut which = [0; PART];
                    idx.unpack(&mut which);
                    let at = to.array(n, palette[0]);
                    to.each[at].iter_mut().zip(&which).for_each(|(v, &i)| *v = palette[i as usize]);
                    to.parts.push(Part::Each(at));
                }
            }
        }
        to
    }

    /// One more array, full of `v`, in a chunk of `sections` sections.
    fn array(&mut self, sections: usize, v: T) -> usize {
        if self.each.capacity() == 0 {
            crate::memory::untouched(|| self.each.reserve_exact(sections));
        }
        self.each.push([v; PART]);
        self.each.len() - 1
    }

    pub fn len(&self) -> usize {
        self.parts.len() * PART
    }

    #[inline]
    pub fn set(&mut self, i: usize, v: T) {
        let at = match self.parts[i / PART] {
            Part::Each(at) => at,
            Part::All(all) if all == v => return,
            Part::All(all) => {
                let at = self.array(self.parts.len(), all);
                self.parts[i / PART] = Part::Each(at);
                at
            }
            Part::Few(few) => {
                let at = self.array(self.parts.len(), v);
                self.each[at] = self.few[few].plain(&self.words);
                self.parts[i / PART] = Part::Each(at);
                at
            }
        };
        self.each[at][i % PART] = v;
    }

    /// `set` for `n` values above each other, a layer apart, from the lowest.
    pub fn set_up(&mut self, from: usize, n: usize, v: T) {
        let mut done = 0;
        while done < n {
            let i = from + done * 256;
            let here = (n - done).min((PART - i % PART).div_ceil(256));
            // The first makes a plain array of the section, unless all of it is `v`.
            self.set(i, v);
            if let Part::Each(at) = self.parts[i / PART] {
                let section = &mut self.each[at];
                for k in 1..here {
                    section[(i + k * 256) % PART] = v;
                }
            }
            done += here;
        }
    }

    /// Take as little room as can still be read, for a chunk that has to wait: a quarter to a
    /// twentieth. What is written to later is laid out plainly again, section by section.
    pub fn slim(&mut self) {
        thread_local!(static WORDS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) });
        if self.each.is_empty() {
            return;
        }
        WORDS.with_borrow_mut(|words| {
            words.clear();
            let (mut few, mut kept) = (Vec::with_capacity(self.parts.len()), Vec::new());
            for part in &mut self.parts {
                *part = match *part {
                    Part::All(v) => Part::All(v),
                    Part::Few(i) => {
                        let at = words.len() as u32;
                        words.extend_from_slice(&self.words[self.few[i].words()]);
                        few.push(Head { at, ..self.few[i].clone() });
                        Part::Few(few.len() - 1)
                    }
                    Part::Each(i) => match Head::of(&self.each[i], words) {
                        Some(h) if h.n == 1 => {
                            words.truncate(h.at as usize);
                            Part::All(h.values[0])
                        }
                        Some(h) => {
                            few.push(h);
                            Part::Few(few.len() - 1)
                        }
                        None => {
                            kept.push(self.each[i]);
                            Part::Each(kept.len() - 1)
                        }
                    },
                };
            }
            few.shrink_to_fit();
            (self.few, self.each, self.words) = (few, kept, words.as_slice().into());
        });
    }

    pub fn fill(&mut self, v: T) {
        self.parts.fill(Part::All(v));
        self.each.clear();
        self.few.clear();
        self.words.clear();
    }

    /// All of one layer.
    pub fn fill_layer(&mut self, layer: usize, v: T) {
        // (The first makes a plain array of the section, unless all of it is `v`.)
        self.set(layer * 256, v);
        if let Part::Each(at) = self.parts[layer / 16] {
            self.each[at].as_chunks_mut::<256>().0[layer % 16].fill(v);
        }
    }

    /// One layer, to be written to.
    pub fn layer(&mut self, layer: usize) -> &mut [T; 256] {
        let at = match self.parts[layer / 16] {
            Part::Each(at) => at,
            Part::All(v) => self.array(self.parts.len(), v),
            Part::Few(few) => {
                let plain = self.few[few].plain(&self.words);
                let at = self.array(self.parts.len(), plain[0]);
                self.each[at] = plain;
                at
            }
        };
        self.parts[layer / 16] = Part::Each(at);
        &mut self.each[at].as_chunks_mut::<256>().0[layer % 16]
    }

    /// The section with that number as an array, if it is one.
    #[inline]
    pub fn plain(&mut self, section: usize) -> Option<&mut [T; PART]> {
        match self.parts[section] {
            Part::Each(at) => Some(&mut self.each[at]),
            _ => None,
        }
    }

    /// The section with that number as an array, which it is made if it isn't one.
    pub fn array_of(&mut self, section: usize) -> &mut [T; PART] {
        self.layer(section * 16);
        self.plain(section).unwrap()
    }

    /// One layer, if its section is an array.
    #[inline]
    pub fn plain_layer(&self, layer: usize) -> Option<&[T; 256]> {
        match self.parts[layer / 16] {
            Part::Each(at) => Some(&self.each[at].as_chunks::<256>().0[layer % 16]),
            _ => None,
        }
    }

    /// All of the section with that number.
    pub fn fill_section(&mut self, i: usize, v: T) {
        match self.parts[i] {
            Part::Each(at) => self.each[at].fill(v),
            _ => self.parts[i] = Part::All(v),
        }
    }

    /// The sections, lowest first.
    pub fn sections(&self) -> impl DoubleEndedIterator<Item = Values<'_, T>> + ExactSizeIterator {
        (0..self.parts.len()).map(|i| self.section(i))
    }

    /// The section with that number, the lowest being 0.
    pub fn section(&self, i: usize) -> Values<'_, T> {
        match self.parts[i] {
            Part::All(v) => Values::All(v),
            Part::Each(at) => Values::Each(&self.each[at]),
            Part::Few(at) => Values::Few(Few { head: &self.few[at], words: &self.words }),
        }
    }

    /// How many of the `n` values below a place, a layer apart, are the same as the one there, up to the
    /// first that is not.
    pub fn same_below(&self, i: usize, n: usize) -> usize {
        let v = self[i];
        let mut same = 0;
        while same < n {
            let next = i - (same + 1) * 256;
            let (part, at) = (next / PART, next % PART);
            let here = (at / 256 + 1).min(n - same);
            let alike = match &self.parts[part] {
                Part::All(w) => if *w == v { here } else { 0 },
                Part::Each(e) => (0..here).take_while(|k| self.each[*e][at - k * 256] == v).count(),
                Part::Few(f) => (0..here).take_while(|k| *self.few[*f].get(&self.words, at - k * 256) == v).count(),
            };
            same += alike;
            if alike < here {
                break;
            }
        }
        same
    }

    /// All values as a plain array.
    pub fn to_vec(&self) -> Vec<T> {
        let mut to = Vec::with_capacity(self.len());
        for s in self.sections() {
            match s {
                Values::All(v) => to.resize(to.len() + PART, v),
                Values::Each(s) => to.extend_from_slice(s),
                Values::Few(s) => to.extend_from_slice(&s.plain()),
            }
        }
        to
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        (0..self.len()).map(|i| &self[i])
    }
}

impl Layers<u16> {
    /// The height maps of these blocks (`chunk::tops`).
    pub fn tops(&self) -> [[u16; 256]; 4] {
        tops(self.parts.len(), |s, room| match self.parts[s] {
            Part::All(b) => Rows::All(b),
            Part::Each(at) => Rows::Each(&self.each[at]),
            Part::Few(at) => {
                *room = self.few[at].plain(&self.words);
                Rows::Room
            }
        })
    }
}

impl<T> Index<usize> for Layers<T> {
    type Output = T;
    #[inline]
    fn index(&self, i: usize) -> &T {
        match &self.parts[i / PART] {
            Part::Each(at) => &self.each[*at][i % PART],
            Part::All(v) => v,
            Part::Few(at) => self.few[*at].get(&self.words, i % PART),
        }
    }
}

impl<T: Copy + PartialEq> PartialEq for Layers<T> {
    fn eq(&self, other: &Self) -> bool {
        self.parts.len() == other.parts.len() && self.iter().eq(other.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::generated as ids;
    use crate::world::chunk::hm_test;

    /// The height maps are what a walk down each column finds.
    #[test]
    fn tops_are_the_highest_blocks() {
        let mut rng = fastrand::Rng::with_seed(4);
        let leaves = super::super::feature::level::default_state("oak_leaves");
        for _ in 0..20 {
            let mut a = Layers::new(128, ids::AIR);
            // Columns of one block or another, with holes in them, and some of nothing.
            for _ in 0..rng.usize(..500) {
                let block = [ids::WATER, ids::STONE, leaves, ids::LAVA, ids::AIR][rng.usize(..5)];
                let y = rng.usize(..100);
                a.set_up(y << 8 | rng.usize(..256), rng.usize(1..28), block);
            }
            if rng.bool() {
                (32..48).for_each(|y| a.fill_layer(y, ids::WATER));
            }
            for a in [a.clone(), Layers::from_slice(&a.iter().copied().collect::<Vec<_>>())] {
                for (kind, tops) in a.tops().iter().enumerate() {
                    for (c, &top) in tops.iter().enumerate() {
                        assert_eq!(top as usize, (0..128).rev().find(|y| hm_test(kind, a[y << 8 | c])).map_or(0, |y| y + 1), "map {kind}, column {c}");
                    }
                }
            }
        }
    }

    /// Whatever is written, it reads like a plain array; and what is the same throughout takes
    /// no array.
    #[test]
    fn reads_like_an_array() {
        let mut rng = fastrand::Rng::with_seed(8);
        let (mut a, mut plain) = (Layers::new(384, 0u16), vec![0u16; 384 * 256]);
        assert_eq!(a.len(), plain.len());
        for _ in 0..3000 {
            // (The highest sections are only written with what they hold.)
            let i = rng.usize(..plain.len());
            let v = if i >= 20 * PART { 0 } else { rng.u16(..3) };
            a.set(i, v);
            plain[i] = v;
        }
        a.fill_layer(70, 9);
        plain[70 * 256..71 * 256].fill(9);
        (0..256).for_each(|k| a.layer(71)[k] = k as u16 % 5);
        (0..256).for_each(|k| plain[71 * 256 + k] = k as u16 % 5);
        a.fill_section(5, 3);
        plain[5 * PART..6 * PART].fill(3);
        for (from, n, v) in [(5, 1, 7), (256 * 3 + 255, 40, 8), (256 * 15 + 17, 2, 6), (256 * 16, 16, 5), (256 * 330, 54, 0), (77, 0, 9)] {
            a.set_up(from, n, v);
            (0..n).for_each(|k| plain[from + k * 256] = v);
        }
        assert!(a.iter().eq(plain.iter()) && (0..plain.len()).all(|i| a[i] == plain[i]));
        assert_eq!(a.sections().filter(|s| matches!(s, Values::All(0))).count(), 4);
        let b = Layers::from_slice(&plain);
        assert!(b.sections().filter(|s| matches!(s, Values::Few(_))).count() >= 19);
        let mut c = b.clone();
        for _ in 0..200 {
            let (i, v) = (rng.usize(..plain.len()), rng.u16(..9));
            c.set(i, v);
            plain[i] = v;
            assert!(c[i] == v);
        }
        assert!(c.iter().eq(plain.iter()) && Layers::from_slice(&plain) == c);
        for layers in [&a, &b, &c] {
            let plain = layers.to_vec();
            assert!(layers.iter().eq(plain.iter()));
            for _ in 0..500 {
                let i = rng.usize(..plain.len());
                let n = rng.usize(..=i / 256);
                let same = (1..=n).take_while(|k| plain[i - k * 256] == plain[i]).count();
                assert_eq!(layers.same_below(i, n), same, "{n} below {i}");
            }
        }
        // (Four bits a block, and one section of more values than that.)
        for (i, v) in (0..40).map(|k| (k * 97, 100 + k as u16)).chain((0..6).map(|k| (3 * PART + k * 31, 50 + k as u16))) {
            c.set(i, v);
            plain[i] = v;
        }
        for round in 0..2 {
            c.slim();
            assert!(c.iter().eq(plain.iter()) && c.each.len() == 1 && c == Layers::from_slice(&plain));
            assert!(c.sections().zip(plain.chunks(PART)).all(|(s, p)| match s {
                Values::All(v) => p.iter().all(|x| *x == v),
                Values::Each(s) => s[..] == *p,
                Values::Few(s) => s.plain()[..] == *p && p.iter().all(|v| s.values().contains(v)),
            }));
            for i in (0..plain.len() / 2).step_by(if round == 0 { 5000 } else { 90000 }) {
                c.set(i, 5);
                plain[i] = 5;
            }
            assert!(c.iter().eq(plain.iter()));
        }
        assert!(a == b && b.parts.iter().skip(20).all(|p| matches!(p, Part::All(0))));
        a.set(5, 77);
        assert!(a != b);
        a.fill(4);
        assert!(a.iter().all(|&v| v == 4) && a == Layers::new(384, 4));
    }
}
