//! The blocks or biomes of a chunk being made, section by section.
//!
//! Vanilla keeps a proto chunk's sections packed all the time. Making a chunk reads and writes
//! single blocks millions of times, so here a section is a plain array while there is something
//! in it, and one value while it is the same throughout: the sky above the ground, which is more
//! than half of a chunk of the overworld, and most biomes. A plain array for all of a chunk was
//! 300 KB, for hundreds of chunks at once when many players set out for new land.

use crate::world::chunk::Blocks;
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

/// A section of up to four values, a bit or two for each block. What is written to is laid out
/// plainly first.
#[derive(Clone)]
pub struct Few<T> {
    /// In the order they come; the rest are the first again.
    values: [T; 4],
    n: usize,
    two_bits: bool,
    which: Box<[u64]>,
}

impl<T: Copy + PartialEq> Few<T> {
    /// None if there are more.
    fn of(section: &[T; PART]) -> Option<Few<T>> {
        let (mut values, mut n) = ([section[0]; 4], 1);
        for run in section.chunk_by(|a, b| a == b) {
            if !values[..n].contains(&run[0]) {
                *values.get_mut(n)? = run[0];
                n += 1;
            }
        }
        let two_bits = n > 2;
        let shift = two_bits as usize;
        let word = |vals: &[T]| vals.iter().enumerate().fold(0, |w, (i, v)| w | (values.iter().position(|x| x == v).unwrap_or(0) as u64) << (i << shift));
        Some(Few { values, n, two_bits, which: section.chunks(64 >> shift).map(word).collect() })
    }

    /// Its values, in the order they come.
    pub fn values(&self) -> &[T] {
        &self.values[..self.n]
    }

    pub fn plain(&self) -> [T; PART] {
        std::array::from_fn(|i| *self.get(i))
    }
}

impl<T> Few<T> {
    #[inline]
    fn get(&self, i: usize) -> &T {
        let at = i << self.two_bits as usize;
        &self.values[(self.which[at / 64] >> (at % 64)) as usize & if self.two_bits { 3 } else { 1 }]
    }
}

/// One value for each block of a chunk, index `(layer * 16 + z) * 16 + x`.
#[derive(Clone)]
pub struct Layers<T> {
    parts: Vec<Part<T>>,
    /// The arrays, in one block with room for all sections. Room nothing was written to takes
    /// no memory, and one large block goes back to the system whole when the chunk is done
    /// (`memory::Alloc`); an array each left the allocator with many pages used in part.
    each: Vec<[T; PART]>,
    few: Vec<Few<T>>,
}

/// What a section holds.
pub enum Values<'a, T> {
    All(T),
    Each(&'a [T; PART]),
    Few(&'a Few<T>),
}

impl<T: Copy + PartialEq> Layers<T> {
    /// `height` layers of the same value.
    pub fn new(height: i32, v: T) -> Self {
        debug_assert!(height % 16 == 0, "whole sections");
        Self { parts: vec![Part::All(v); height as usize / 16], each: Vec::new(), few: Vec::new() }
    }

    /// For what is read from now on, not written: sections of few values are small.
    pub fn from_slice(vals: &[T]) -> Self {
        debug_assert!(vals.len() % PART == 0, "whole sections");
        let sections = vals.as_chunks::<PART>().0;
        let mut to = Self { parts: Vec::with_capacity(sections.len()), each: Vec::new(), few: Vec::new() };
        for s in sections {
            if s.iter().all(|v| *v == s[0]) {
                to.parts.push(Part::All(s[0]));
            } else if let Some(few) = Few::of(s) {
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
        let mut to = Self { parts: Vec::with_capacity(n), each: Vec::new(), few: Vec::new() };
        for s in sections {
            match s.borrow() {
                Blocks::Single(v) => to.parts.push(Part::All(f(*v))),
                Blocks::Paletted { palette, idx } => {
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
            self.each.reserve_exact(sections);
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
                self.each[at] = self.few[few].plain();
                self.parts[i / PART] = Part::Each(at);
                at
            }
        };
        self.each[at][i % PART] = v;
    }

    pub fn fill(&mut self, v: T) {
        self.parts.fill(Part::All(v));
        self.each.clear();
        self.few.clear();
    }

    /// All of one layer.
    pub fn fill_layer(&mut self, layer: usize, v: T) {
        (layer * 256..(layer + 1) * 256).for_each(|i| self.set(i, v));
    }

    /// The sections, lowest first.
    pub fn sections(&self) -> impl DoubleEndedIterator<Item = Values<'_, T>> + ExactSizeIterator {
        self.parts.iter().map(|p| match p {
            Part::All(v) => Values::All(*v),
            Part::Each(at) => Values::Each(&self.each[*at]),
            Part::Few(at) => Values::Few(&self.few[*at]),
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        (0..self.len()).map(|i| &self[i])
    }
}

impl<T> Index<usize> for Layers<T> {
    type Output = T;
    #[inline]
    fn index(&self, i: usize) -> &T {
        match &self.parts[i / PART] {
            Part::Each(at) => &self.each[*at][i % PART],
            Part::All(v) => v,
            Part::Few(at) => self.few[*at].get(i % PART),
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
        assert!(a == b && b.parts.iter().skip(20).all(|p| matches!(p, Part::All(0))));
        a.set(5, 77);
        assert!(a != b);
        a.fill(4);
        assert!(a.iter().all(|&v| v == 4) && a == Layers::new(384, 4));
    }
}
