//! The containers in memory by their block. A machine that rests beside one (tickers.rs) has it
//! watched, and hears of it whenever somebody may have changed it.
//!
//! A furnace or a campfire that only counts sleeps through that. Whoever gets it here to change it or to let it
//! work finds it counted up to now; who only looks at its numbers has to ask `machine_now`.

use super::areas::{Deal, Levels, here};
use crate::game::container::BlockInv;
use crate::game::machine::{Asleep, Campfire, Furnace, Machine};
use rustc_hash::FxHashMap;
use std::borrow::Cow;

/// How far the turns of the machines have come (`Tickers`).
#[derive(Clone, Copy)]
pub(super) struct Clock {
    pub round: u64,
    /// Up to this place in the order they had their turn in this round.
    pub turn: i64,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock { round: 0, turn: i64::MAX }
    }
}

impl Clock {
    /// The round in which the one at a place had its last turn.
    fn last_turn(&self, at: u32) -> u64 {
        if at as i64 <= self.turn { self.round } else { self.round.saturating_sub(1) }
    }

    fn count(&self, c: &mut BlockInv) {
        if let Some(m) = &mut c.machine {
            c.machine_dirty |= m.count_up_to(&c.items, |at| self.last_turn(at));
        }
    }
}

/// Where one is kept, or was.
struct Slot {
    pos: [i32; 3],
    c: Option<BlockInv>,
}

/// They lie in a row, in which each keeps its place for as long as it is here: whoever deals with
/// one again and again remembers that place (`at`), and all can be looked through bit by bit.
#[derive(Default)]
pub(super) struct Containers {
    pub clock: Clock,
    ids: FxHashMap<[i32; 3], u32>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    /// Watched ones that may have changed, and machines that were let go.
    news: Vec<[i32; 3]>,
}

impl Containers {
    /// Where the one of a block is in the row.
    #[inline]
    pub fn place(&self, pos: &[i32; 3]) -> Option<u32> {
        self.ids.get(pos).copied()
    }

    /// The one of a block, which was at this place in the row when it was last looked for.
    #[inline]
    pub fn at(&self, place: u32, pos: &[i32; 3]) -> Option<&BlockInv> {
        match self.slots.get(place as usize) {
            Some(Slot { pos: p, c: Some(c) }) if p == pos => Some(c),
            _ => self.get(pos),
        }
    }

    /// `get_mut` of `at`.
    #[inline]
    pub fn at_mut(&mut self, place: u32, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        let place = match self.slots.get(place as usize) {
            Some(Slot { pos: p, c: Some(_) }) if p == pos => place,
            _ => self.place(pos)?,
        };
        let c = self.slots[place as usize].c.as_mut()?;
        self.clock.count(c);
        if std::mem::take(&mut c.watched) {
            self.news.push(*pos);
        }
        Some(c)
    }

    #[inline]
    pub fn get(&self, pos: &[i32; 3]) -> Option<&BlockInv> {
        self.slots[self.place(pos)? as usize].c.as_ref()
    }

    /// (Whoever changes something this way has to know what `get_mut` is for.)
    #[inline]
    fn own(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        let place = self.place(pos)?;
        self.slots[place as usize].c.as_mut()
    }

    #[inline]
    pub fn contains_key(&self, pos: &[i32; 3]) -> bool {
        self.ids.contains_key(pos)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&[i32; 3], &BlockInv)> {
        self.slots.iter().filter_map(|s| Some((&s.pos, s.c.as_ref()?)))
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// To change what a container holds (whoever gets it is taken to do so).
    pub fn get_mut(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        self.at_mut(self.place(pos)?, pos)
    }

    /// To let a machine work. Who takes something out of it or puts something in has to call
    /// `touch`.
    pub fn machine(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        let place = self.place(pos)?;
        let c = self.slots[place as usize].c.as_mut()?;
        self.clock.count(c);
        Some(c)
    }

    /// The machine of one as it is now.
    pub fn machine_now(&self, pos: &[i32; 3]) -> Option<Cow<'_, Machine>> {
        let c = self.get(pos)?;
        let m = c.machine.as_ref()?;
        if let Machine::Furnace(Furnace { asleep: Some(_), .. }) | Machine::Campfire(Campfire { asleep: Some(_), .. }) = m {
            let mut m = m.clone();
            m.count_up_to(&c.items, |at| self.clock.last_turn(at));
            return Some(Cow::Owned(m));
        }
        Some(Cow::Borrowed(m))
    }

    /// The furnace or campfire at a place in the order only counts from now on, for as long as nobody touches it.
    pub fn only_counts(&mut self, pos: &[i32; 3], at: usize, cooks: bool) {
        let round = self.clock.round;
        if let Some(c) = self.own(pos)
            && let Some(asleep) = c.machine.as_mut().and_then(|m| m.asleep())
        {
            *asleep = Some(Asleep { round, at: at as u32, cooks });
            c.watched = true;
        }
    }

    /// The machines have other places in the order (between two rounds).
    pub fn in_order(&mut self, order: &[[i32; 3]]) {
        for (at, pos) in order.iter().enumerate() {
            if let Some(Some(a)) = self.own(pos).and_then(|c| c.machine.as_mut()?.asleep()) {
                a.at = at as u32;
            }
        }
    }

    pub fn touch(&mut self, pos: &[i32; 3]) {
        self.get_mut(pos);
    }

    /// The part of all of them that has its turn when they are looked through in so many steps, to note
    /// something that does not count as a change.
    pub fn part(&mut self, step: u64, of: u64) -> impl Iterator<Item = (&[i32; 3], &mut BlockInv)> {
        let n = self.slots.len() as u64;
        let part = (n * step / of) as usize..(n * (step + 1) / of) as usize;
        self.slots[part].iter_mut().filter_map(|s| Some((&s.pos, s.c.as_mut()?)))
    }

    /// Something like a hopper reaches into it in this tick, after which it is let go some time later.
    /// Where it is in the row, and whether it is a plain one with nothing but what it holds.
    pub fn reach(&mut self, pos: &[i32; 3], tick: u64) -> Option<(u32, bool)> {
        let place = self.place(pos)?;
        let c = self.slots[place as usize].c.as_mut()?;
        c.used = tick.max(1);
        Some((place, c.rest.0.is_empty()))
    }

    /// It was reached into in this tick, and is let go some time after that.
    pub fn used(&mut self, pos: &[i32; 3], tick: u64) {
        if let Some(c) = self.own(pos) {
            c.used = tick.max(1);
        }
    }

    /// It is not let go for that.
    pub fn stays(&mut self, pos: &[i32; 3]) {
        if let Some(c) = self.own(pos) {
            c.used = 0;
        }
    }

    /// `news` tells of the next change of this one.
    pub fn watch(&mut self, pos: &[i32; 3]) {
        if let Some(c) = self.own(pos) {
            c.watched = true;
        }
    }

    /// What stands on land that others have now goes to them.
    pub fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        // (The rounds of the others may have other numbers.)
        for i in 0..self.slots.len() {
            let pos = self.slots[i].pos;
            let Some(a) = deal.at(pos) else { continue };
            let Some(mut c) = self.take(&pos) else { continue };
            self.clock.count(&mut c);
            let there = &mut here(to, a);
            let round = there.tickers.round();
            match &mut c.machine {
                Some(Machine::Furnace(f)) => f.asleep = None,
                Some(Machine::Campfire(f)) => (f.asleep, f.crackles) = (None, 0),
                Some(Machine::Hopper(h)) => h.ticked = round.saturating_sub(self.clock.round.saturating_sub(h.ticked)),
                _ => {}
            }
            there.containers.put(pos, c);
        }
        deal.list(&mut self.news, |p| *p, to, |l| &mut l.containers.news);
    }

    /// Whether there are any `news`.
    #[inline]
    pub fn have_news(&self) -> bool {
        !self.news.is_empty()
    }

    /// The containers that may have changed since they were watched.
    pub fn news(&mut self) -> Vec<[i32; 3]> {
        std::mem::take(&mut self.news)
    }

    fn put(&mut self, pos: [i32; 3], c: BlockInv) -> Option<BlockInv> {
        if let Some(there) = self.own(&pos) {
            return Some(std::mem::replace(there, c));
        }
        let slot = Slot { pos, c: Some(c) };
        let place = match self.free.pop() {
            Some(i) => {
                self.slots[i as usize] = slot;
                i
            }
            None => {
                self.slots.push(slot);
                self.slots.len() as u32 - 1
            }
        };
        self.ids.insert(pos, place);
        None
    }

    fn take(&mut self, pos: &[i32; 3]) -> Option<BlockInv> {
        let place = self.ids.remove(pos)?;
        self.free.push(place);
        self.slots[place as usize].c.take()
    }

    pub fn insert(&mut self, pos: [i32; 3], c: BlockInv) -> Option<BlockInv> {
        let old = self.put(pos, c);
        if old.as_ref().is_some_and(|c| c.watched || c.machine.is_some()) {
            self.news.push(pos);
        }
        old
    }

    pub fn remove(&mut self, pos: &[i32; 3]) -> Option<BlockInv> {
        let mut c = self.take(pos)?;
        if self.ids.is_empty() {
            (self.slots, self.free) = Default::default();
        }
        self.clock.count(&mut c);
        if let Some(asleep) = c.machine.as_mut().and_then(|m| m.asleep()) {
            *asleep = None;
        }
        if c.watched || c.machine.is_some() {
            self.news.push(*pos);
        }
        Some(c)
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        (self.ids, self.slots, self.free) = Default::default();
    }
}

#[cfg(test)]
impl std::ops::Index<&[i32; 3]> for Containers {
    type Output = BlockInv;

    fn index(&self, pos: &[i32; 3]) -> &BlockInv {
        self.get(pos).expect("a container is there")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Containers come and go, and each is found by its block and by any place it was ever told to be at, and
    /// all have their turn when they are looked through part by part.
    #[test]
    fn containers_are_found_wherever_they_lie_in_the_row() {
        let mut rng = fastrand::Rng::with_seed(9);
        let (mut all, mut plain): (Containers, BTreeMap<[i32; 3], u64>) = Default::default();
        let mut told: Vec<([i32; 3], u32)> = Vec::new();
        for step in 1..4000u64 {
            let p = [rng.i32(0..8), 0, rng.i32(0..8)];
            if rng.u8(..5) < if step / 500 % 2 == 0 { 3 } else { 1 } {
                let mut c = BlockInv::load(None, "barrel");
                c.used = step;
                assert_eq!(all.insert(p, c).map(|c| c.used), plain.insert(p, step));
            } else {
                assert_eq!(all.remove(&p).map(|c| c.used), plain.remove(&p));
            }
            if let Some((place, _)) = all.reach(&p, step) {
                plain.insert(p, step);
                told.push((p, place));
            }
            let (p, place) = if told.is_empty() || rng.bool() { (p, rng.u32(0..80)) } else { told[rng.usize(..told.len())] };
            assert_eq!(all.at(place, &p).map(|c| c.used), plain.get(&p).copied());
            assert_eq!(all.at_mut(place, &p).map(|c| c.used), plain.get(&p).copied());
            assert_eq!((all.get(&p).is_some(), all.contains_key(&p), all.is_empty()), (plain.contains_key(&p), plain.contains_key(&p), plain.is_empty()));
            if step % 50 == 0 {
                let mut seen: Vec<_> = (0..20).flat_map(|i| all.part(i, 20).map(|(p, c)| (*p, c.used)).collect::<Vec<_>>()).collect();
                seen.sort_unstable();
                assert_eq!(seen, plain.iter().map(|(p, u)| (*p, *u)).collect::<Vec<_>>());
            }
        }
    }
}
