//! The blocks of a structure template with one of its palettes, in vanilla's order.
//!
//! Vanilla keeps each block by itself, and the towns of a few plugins together have millions. But a
//! template is sorted by place, and what stands beside each other in it is mostly the same: walls,
//! floors, air. So here a stretch of equal blocks along z is one entry of about three bytes, which says
//! where it begins by how far that is from the one before. Who lays a template reads it from front to
//! back anyway, and passes over whole stretches that lie in other chunks.

use super::template::BlockInfo;
use crate::nbt::Compound;
use crate::world::worldgen::feature::level::P;
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Debug, Default, PartialEq)]
#[derive(serde::Deserialize)]
#[serde(from = "Vec<BlockInfo>")]
pub struct Palette {
    len: usize,
    /// One entry after the other, as `Writer` writes them.
    runs: Box<[u8]>,
    /// The kinds of blocks there are, in the order in which they come.
    states: Box<[u16]>,
    /// The few with a block entity: which block, and what is in it.
    nbt: Box<[(u32, Arc<Compound>)]>,
}

/// Equal blocks beside each other, towards +z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub from: P,
    pub long: i32,
    pub state: u16,
    /// How many blocks of the palette come before it.
    before: usize,
}

impl Run {
    fn z(&self, i: i32) -> P {
        P::new(self.from.x, self.from.y, self.from.z + i)
    }
    pub fn last(&self) -> P {
        self.z(self.long - 1)
    }
}

// How the place of an entry is told (the lowest two bits of its first byte). The other six are its length
// less one, or `LONG` and the rest of it in a number of its own behind them.
/// So many blocks after the end of the one before, in the same row.
const SAME_ROW: u8 = 0;
/// In the next row, so far from where the one before begins.
const NEXT_ROW: u8 = 1;
/// So far from where the one before begins, in x, y and z.
const ANYWHERE: u8 = 2;
const LONG: u32 = 63;

fn put(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Small numbers of either sign as small ones without. (Differences wrap, so any two places will do.)
fn put_step(out: &mut Vec<u8>, from: i32, to: i32) {
    let v = to.wrapping_sub(from);
    put(out, ((v << 1) ^ (v >> 31)) as u32);
}

impl FromIterator<BlockInfo> for Palette {
    fn from_iter<I: IntoIterator<Item = BlockInfo>>(blocks: I) -> Palette {
        let (mut runs, mut states, mut nbt) = (Vec::new(), Vec::new(), Vec::new());
        let mut known: FxHashMap<u16, u32> = FxHashMap::default();
        let mut len = 0;
        let mut before = P::new(0, 0, 0);
        // (Where the one before ends; None: no block can come after it.)
        let mut end = Some(0);
        let mut write = |r: Run| {
            let more = r.long as u32 - 1;
            let gap = end.filter(|&e| (r.from.x, r.from.y) == (before.x, before.y) && r.from.z >= e).map(|e: i32| r.from.z.wrapping_sub(e) as u32);
            let next = (r.from.y, Some(r.from.x)) == (before.y, before.x.checked_add(1));
            let how = if gap.is_some() { SAME_ROW } else if next { NEXT_ROW } else { ANYWHERE };
            runs.push(how | (more.min(LONG) as u8) << 2);
            if more >= LONG {
                put(&mut runs, more - LONG);
            }
            if let Some(gap) = gap {
                put(&mut runs, gap);
            } else {
                if !next {
                    put_step(&mut runs, before.x, r.from.x);
                    put_step(&mut runs, before.y, r.from.y);
                }
                put_step(&mut runs, before.z, r.from.z);
            }
            let kind = *known.entry(r.state).or_insert_with(|| {
                states.push(r.state);
                states.len() as u32 - 1
            });
            put(&mut runs, kind);
            (before, end) = (r.from, r.last().z.checked_add(1));
        };
        let mut run: Option<Run> = None;
        for b in blocks {
            match &mut run {
                Some(r) if r.state == b.state && (r.from.x, r.from.y) == (b.pos.x, b.pos.y) && r.last().z.checked_add(1) == Some(b.pos.z) && r.long < i32::MAX => r.long += 1,
                _ => {
                    if let Some(r) = run.replace(Run { from: b.pos, long: 1, state: b.state, before: len }) {
                        write(r);
                    }
                }
            }
            nbt.extend(b.nbt.map(|n| (len as u32, n)));
            len += 1;
        }
        run.into_iter().for_each(write);
        Palette { len, runs: runs.into(), states: states.into(), nbt: nbt.into() }
    }
}

impl From<Vec<BlockInfo>> for Palette {
    fn from(blocks: Vec<BlockInfo>) -> Palette {
        blocks.into_iter().collect()
    }
}

impl serde::Serialize for Palette {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}

impl Palette {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn runs(&self) -> Runs<'_> {
        Runs { rest: &self.runs, states: &self.states, place: P::new(0, 0, 0), end: 0, before: 0 }
    }

    /// The blocks of a stretch.
    pub fn of(&self, run: Run) -> impl Iterator<Item = BlockInfo> + '_ {
        // (In vanilla's order those with a block entity are the last.)
        let some = self.nbt.first().is_some_and(|n| run.before + run.long as usize > n.0 as usize);
        (0..run.long).map(move |i| {
            let nbt = if some { self.nbt_of(run.before + i as usize) } else { None };
            BlockInfo { pos: run.z(i), state: run.state, nbt }
        })
    }

    fn nbt_of(&self, i: usize) -> Option<Arc<Compound>> {
        self.nbt.binary_search_by_key(&i, |n| n.0 as usize).ok().map(|n| self.nbt[n].1.clone())
    }

    pub fn iter(&self) -> impl Iterator<Item = BlockInfo> + '_ {
        self.runs().flat_map(|r| self.of(r))
    }

    #[cfg(test)]
    pub fn get(&self, i: usize) -> Option<BlockInfo> {
        self.iter().nth(i)
    }
}

pub struct Runs<'a> {
    rest: &'a [u8],
    states: &'a [u16],
    /// Where the last one begins, and the z after its end.
    place: P,
    end: i32,
    before: usize,
}

impl Runs<'_> {
    #[inline]
    fn number(&mut self) -> u32 {
        let (mut v, mut shift) = (0, 0);
        loop {
            let b = self.rest[0];
            self.rest = &self.rest[1..];
            v |= ((b & 0x7f) as u32) << shift;
            if b < 0x80 {
                return v;
            }
            shift += 7;
        }
    }

    #[inline]
    fn step(&mut self, from: i32) -> i32 {
        let v = self.number();
        from.wrapping_add((v >> 1) as i32 ^ -((v & 1) as i32))
    }
}

impl Iterator for Runs<'_> {
    type Item = Run;

    #[inline]
    fn next(&mut self) -> Option<Run> {
        let (&head, rest) = self.rest.split_first()?;
        self.rest = rest;
        let mut more = (head >> 2) as u32;
        if more == LONG {
            more += self.number();
        }
        let P { mut x, mut y, mut z } = self.place;
        match head & 3 {
            SAME_ROW => z = self.end.wrapping_add(self.number() as i32),
            NEXT_ROW => {
                x += 1;
                z = self.step(z);
            }
            _ => {
                x = self.step(x);
                y = self.step(y);
                z = self.step(z);
            }
        }
        let state = self.states[self.number() as usize];
        let run = Run { from: P::new(x, y, z), long: more as i32 + 1, state, before: self.before };
        self.before += run.long as usize;
        (self.place, self.end) = (run.from, z.wrapping_add(run.long));
        Some(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::rand::Random;

    fn back(blocks: Vec<BlockInfo>) -> Palette {
        let p: Palette = blocks.iter().cloned().collect();
        assert_eq!(p.len(), blocks.len());
        assert_eq!(p.iter().collect::<Vec<_>>(), blocks);
        p
    }

    /// Whatever a file says comes out again as it went in, sorted or not.
    #[test]
    fn blocks_come_back_as_they_were() {
        back(Vec::new());
        let at = |x, y, z, state| BlockInfo { pos: P::new(x, y, z), state, nbt: None };
        // The ends of what a number can be, a place twice, backwards, and a stretch of many.
        let (a, b) = (i32::MIN, i32::MAX);
        back(vec![at(a, a, a, 1), at(b, b, b, 1), at(a, a, b, 1), at(a, a, a, 1), at(a, a, a + 1, 1), at(b, a, 0, 9), at(a, a, 0, 9)]);
        back(vec![at(0, 0, 0, 7), at(0, 0, 0, 7), at(0, 0, -1, 7), at(0, 0, 0, 7), at(1, 0, 1, 7), at(0, 0, 2, 7)]);
        for long in [62, 63, 64, 65, 190, 191, 192, 20_000] {
            let p = back((0..long).map(|z| at(3, -2, z - 70, 5)).collect());
            assert_eq!(p.runs().count(), 1);
        }
        let mut r = Random::legacy(28);
        for round in 0..300 {
            let (size, kinds) = ([2, 9, 40, 100_000][round % 4], [1, 3, 300][round % 3]);
            let mut blocks: Vec<BlockInfo> = (0..r.next_int_bound(900))
                .map(|i| {
                    let mut n = |of| r.next_int_bound(of);
                    let mut b = at(n(size) - size / 2, n(size), n(size), n(kinds) as u16 * 100);
                    if n(9) == 0 {
                        let mut c = Compound::new();
                        c.insert("n", crate::nbt::Tag::Int(i));
                        b.nbt = Some(Arc::new(c));
                    }
                    b
                })
                .collect();
            if round % 5 != 0 {
                blocks.sort_by_key(|b| (b.nbt.is_some(), b.pos.y, b.pos.x, b.pos.z));
            }
            let p = back(blocks);
            let runs: Vec<Run> = p.runs().collect();
            assert_eq!(runs.iter().flat_map(|r| p.of(*r)).count(), p.len());
        }
    }
}
