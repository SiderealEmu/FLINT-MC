//! The containers in memory by their block, with a number on each that grows whenever somebody
//! may have changed it. A hopper at rest compares those numbers instead of looking through the
//! containers again (hopper.rs).

use crate::game::container::BlockInv;
use rustc_hash::FxHashMap;
use std::ops::Deref;

#[derive(Default)]
pub(super) struct Containers {
    map: FxHashMap<[i32; 3], BlockInv>,
    /// The last number given out. No two changes get the same one, also when a container is
    /// let go and read again.
    last: u64,
}

impl Containers {
    /// To change what a container holds (whoever gets it is taken to do so).
    pub fn get_mut(&mut self, pos: &[i32; 3]) -> Option<&mut BlockInv> {
        let c = self.map.get_mut(pos)?;
        self.last += 1;
        c.touched = self.last;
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

    pub fn insert(&mut self, pos: [i32; 3], mut c: BlockInv) -> Option<BlockInv> {
        self.last += 1;
        c.touched = self.last;
        self.map.insert(pos, c)
    }

    pub fn remove(&mut self, pos: &[i32; 3]) -> Option<BlockInv> {
        self.map.remove(pos)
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
