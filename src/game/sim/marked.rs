//! A set of places that mostly lie close together, such as the blocks that changed in a tick: a
//! bit for each block of the chunk sections they are in.

use super::update::P;

#[derive(Default)]
pub struct Marked {
    sections: Vec<(P, Box<[u64; 64]>)>,
    index: rustc_hash::FxHashMap<P, u32>,
    /// The section asked for last: mostly it is the next one's as well.
    last: std::cell::Cell<u32>,
    /// Emptied ones, to be used again.
    spare: Vec<Box<[u64; 64]>>,
}

/// So many empty sections are kept at most.
const SPARE: usize = 64;

#[inline]
fn split([x, y, z]: P) -> (P, usize, u64) {
    ([x >> 4, y >> 4, z >> 4], ((y & 15) << 2 | (z & 15) >> 2) as usize, 1 << ((z & 3) << 4 | x & 15))
}

impl Marked {
    #[inline]
    fn find(&self, section: P) -> Option<usize> {
        let last = self.last.get();
        if self.sections.get(last as usize).is_some_and(|s| s.0 == section) {
            return Some(last as usize);
        }
        let i = *self.index.get(&section)?;
        self.last.set(i);
        Some(i as usize)
    }

    /// False if it was in there.
    #[inline]
    pub fn insert(&mut self, p: P) -> bool {
        let (section, word, bit) = split(p);
        let i = match self.find(section) {
            Some(i) => i,
            None => {
                let i = self.sections.len();
                self.sections.push((section, self.spare.pop().unwrap_or_else(|| Box::new([0; 64]))));
                self.index.insert(section, i as u32);
                self.last.set(i as u32);
                i
            }
        };
        let w = &mut self.sections[i].1[word];
        let new = *w & bit == 0;
        *w |= bit;
        new
    }

    #[cfg(test)]
    #[inline]
    pub fn contains(&self, p: &P) -> bool {
        let (section, word, bit) = split(*p);
        self.find(section).is_some_and(|i| self.sections[i].1[word] & bit != 0)
    }

    pub fn clear(&mut self) {
        self.index.clear();
        for (_, mut bits) in self.sections.drain(..) {
            if self.spare.len() < SPARE {
                *bits = [0; 64];
                self.spare.push(bits);
            }
        }
    }

    /// Only those stay for which `f` holds.
    pub fn retain(&mut self, mut f: impl FnMut(&P) -> bool) {
        for ([x, y, z], bits) in &mut self.sections {
            for (i, w) in bits.iter_mut().enumerate() {
                let mut left = *w;
                while left != 0 {
                    let b = left.trailing_zeros() as i32;
                    left &= left - 1;
                    if !f(&[*x * 16 + (b & 15), *y * 16 + (i as i32 >> 2), *z * 16 + ((i as i32 & 3) << 2 | b >> 4)]) {
                        *w &= !(1 << b);
                    }
                }
            }
        }
    }
}

impl Extend<P> for Marked {
    fn extend<T: IntoIterator<Item = P>>(&mut self, places: T) {
        for p in places {
            self.insert(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_set() {
        let mut rng = fastrand::Rng::with_seed(3);
        let mut m = Marked::default();
        for round in 0..200 {
            let mut set = std::collections::BTreeSet::new();
            let wide = [3, 20, 500][round % 3];
            let p = |rng: &mut fastrand::Rng| [0; 3].map(|_| rng.i32(-wide..wide));
            for _ in 0..rng.usize(0..400) {
                let p = p(&mut rng);
                assert_eq!(m.insert(p), set.insert(p));
            }
            let keep = |p: &P| (p[0] ^ p[1] ^ p[2]) & 3 != 0;
            if round % 2 == 0 {
                let mut seen = Vec::new();
                m.retain(|p| {
                    seen.push(*p);
                    keep(p)
                });
                seen.sort_unstable();
                assert_eq!(seen, set.iter().copied().collect::<Vec<_>>());
                set.retain(keep);
            }
            assert!(set.iter().all(|p| m.contains(p)));
            for _ in 0..200 {
                let p = p(&mut rng);
                assert_eq!(m.contains(&p), set.contains(&p));
            }
            m.clear();
            assert!(set.iter().all(|p| !m.contains(p)));
        }
    }
}
