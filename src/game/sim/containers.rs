//! The containers in memory by their block. A machine that rests beside one (tickers.rs) has it
//! watched, and hears of it whenever somebody may have changed it.

use super::areas::{Deal, Levels};
use crate::game::container::BlockInv;
use rustc_hash::FxHashMap;
use std::ops::Deref;

#[derive(Default)]
pub(super) struct Containers {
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
        if std::mem::take(&mut c.watched) {
            self.news.push(*pos);
        }
        Some(c)
    }

    /// To let a machine work. Who takes something out of it or puts something in has to call
    /// `touch`.
    pub fn machine(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        self.map.get_mut(pos)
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
        let c = self.map.remove(pos)?;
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
