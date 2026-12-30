//! What blocks have asked to happen to them after the ticks of a level's blocks (pistons that go in and
//! out, note blocks, chest lids), in the order in which they asked. The same thing is only to happen once
//! (vanilla keeps a linked hash set): a thousand pistons that move at once must not look through what
//! all the others asked for.

use super::update::P;
use rustc_hash::FxHashSet;
use std::collections::VecDeque;
use std::ops::Deref;

/// Position, block, two parameters.
pub type BlockEvent = (P, u16, i32, i32);

/// So few are looked through one by one.
const FEW: usize = 16;

#[derive(Default)]
pub struct BlockEvents {
    list: VecDeque<BlockEvent>,
    /// The same ones, or nothing as long as there have only been a few.
    known: FxHashSet<BlockEvent>,
}

impl BlockEvents {
    /// The last in line, unless it is there already.
    pub fn add(&mut self, e: BlockEvent) {
        if self.known.is_empty() && self.list.len() >= FEW {
            self.known.extend(&self.list);
        }
        let there = if self.known.is_empty() { self.list.contains(&e) } else { !self.known.insert(e) };
        if !there {
            self.list.push_back(e);
        }
    }

    /// Takes the first out.
    pub fn first(&mut self) -> Option<BlockEvent> {
        let e = self.list.pop_front()?;
        if !self.known.is_empty() {
            self.known.remove(&e);
        }
        Some(e)
    }

    #[cfg(test)]
    pub fn contains(&self, e: &BlockEvent) -> bool {
        if self.known.is_empty() { self.list.contains(e) } else { self.known.contains(e) }
    }

    pub fn retain(&mut self, f: impl FnMut(&BlockEvent) -> bool) {
        self.known.clear();
        self.list.retain(f);
    }

    /// Takes all out.
    pub fn drain(&mut self) -> impl Iterator<Item = BlockEvent> {
        self.known.clear();
        self.list.drain(..)
    }

    pub fn clear(&mut self) {
        self.known.clear();
        self.list.clear();
    }
}

impl Deref for BlockEvents {
    type Target = VecDeque<BlockEvent>;

    fn deref(&self) -> &VecDeque<BlockEvent> {
        &self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::Rng;

    /// The same as a list that is always looked through.
    #[test]
    fn each_is_there_once_and_in_order() {
        let mut r = Rng::seeded(5);
        let (mut a, mut plain) = (BlockEvents::default(), VecDeque::new());
        for i in 0..40_000 {
            // (Now and then there are many, and then hardly any.)
            match r.int(if i / 500 % 2 == 0 { 40 } else { 90 }) {
                0 => {
                    let x = r.int(9);
                    a.retain(|e| e.0[0] != x);
                    plain.retain(|e: &BlockEvent| e.0[0] != x);
                }
                1 if r.int(20) == 0 => assert_eq!(a.drain().collect::<Vec<_>>(), plain.drain(..).collect::<Vec<_>>()),
                n if n < 25 && i / 500 % 2 == 0 || n < 10 => assert_eq!(a.first(), plain.pop_front()),
                _ => {
                    let e = ([r.int(9), 0, r.int(5)], r.int(2) as u16, r.int(2), 0);
                    assert_eq!(a.contains(&e), plain.contains(&e));
                    a.add(e);
                    if !plain.contains(&e) {
                        plain.push_back(e);
                    }
                }
            }
            assert_eq!(*a, plain);
        }
    }
}
