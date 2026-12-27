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
use std::ops::Deref;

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

#[derive(Default)]
pub(super) struct Containers {
    pub clock: Clock,
    map: FxHashMap<[i32; 3], BlockInv>,
    /// Watched ones that may have changed, and machines that were let go.
    news: Vec<[i32; 3]>,
    /// Those that wait to be written to the world's copy (`Sim::store_containers`).
    pub to_store: Vec<[i32; 3]>,
}

impl Containers {
    /// To change what a container holds (whoever gets it is taken to do so).
    pub fn get_mut(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        let c = self.map.get_mut(pos)?;
        self.clock.count(c);
        if std::mem::take(&mut c.watched) {
            self.news.push(*pos);
        }
        Some(c)
    }

    /// To let a machine work. Who takes something out of it or puts something in has to call
    /// `touch`.
    pub fn machine(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        let c = self.map.get_mut(pos)?;
        self.clock.count(c);
        Some(c)
    }

    /// The machine of one as it is now.
    pub fn machine_now(&self, pos: &[i32; 3]) -> Option<Cow<'_, Machine>> {
        let c = self.map.get(pos)?;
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
        if let Some(c) = self.map.get_mut(pos)
            && let Some(asleep) = c.machine.as_mut().and_then(|m| m.asleep())
        {
            *asleep = Some(Asleep { round: self.clock.round, at: at as u32, cooks });
            c.watched = true;
        }
    }

    /// The machines have other places in the order (between two rounds).
    pub fn in_order(&mut self, order: &[[i32; 3]]) {
        for (at, pos) in order.iter().enumerate() {
            if let Some(Some(a)) = self.map.get_mut(pos).and_then(|c| c.machine.as_mut()?.asleep()) {
                a.at = at as u32;
            }
        }
    }

    pub fn touch(&mut self, pos: &[i32; 3]) {
        self.get_mut(pos);
    }

    /// All of them, to note something that does not count as a change.
    pub fn each(&mut self) -> impl Iterator<Item = (&[i32; 3], &mut BlockInv)> {
        self.map.iter_mut()
    }

    /// `news` tells of the next change of this one.
    pub fn watch(&mut self, pos: &[i32; 3]) {
        if let Some(c) = self.map.get_mut(pos) {
            c.watched = true;
        }
    }

    /// What stands on land that others have now goes to them.
    pub fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        // (The rounds of the others may have other numbers.)
        for (pos, c) in &mut self.map {
            let Some(a) = deal.at(*pos) else { continue };
            self.clock.count(c);
            let to = here(to, a).tickers.round();
            match &mut c.machine {
                Some(Machine::Furnace(f)) => f.asleep = None,
                Some(Machine::Campfire(f)) => (f.asleep, f.crackles) = (None, 0),
                Some(Machine::Hopper(h)) => h.ticked = to.saturating_sub(self.clock.round.saturating_sub(h.ticked)),
                _ => {}
            }
        }
        deal.map(&mut self.map, to, |l| &mut l.containers.map);
        deal.list(&mut self.news, |p| *p, to, |l| &mut l.containers.news);
        deal.list(&mut self.to_store, |p| *p, to, |l| &mut l.containers.to_store);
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

    pub fn insert(&mut self, pos: [i32; 3], c: BlockInv) -> Option<BlockInv> {
        let old = self.map.insert(pos, c);
        if old.as_ref().is_some_and(|c| c.watched || c.machine.is_some()) {
            self.news.push(pos);
        }
        old
    }

    pub fn remove(&mut self, pos: &[i32; 3]) -> Option<BlockInv> {
        let mut c = self.map.remove(pos)?;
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
        self.map.clear();
    }
}

impl Deref for Containers {
    type Target = FxHashMap<[i32; 3], BlockInv>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}
