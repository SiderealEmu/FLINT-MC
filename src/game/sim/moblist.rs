//! The mobs of a level by id, and a log of those lent out to be changed. Whoever keeps
//! something worked out about all of them (where they are, say) marks where the log stands:
//! nobody can change a mob without its id going in, so nothing has to tell of it, and only
//! those in the log have to be looked at again.

use crate::game::mob::Mob;
use std::collections::BTreeMap;
use std::ops::Deref;

/// A log this long is not worth keeping: better to look at everything again.
const LONGEST: usize = 1 << 16;

/// The ids lent out to be changed, in order. Nothing is written while nobody has a mark.
#[derive(Default)]
pub struct Touched {
    on: bool,
    /// Goes up when any of them may have changed; marks from before are worth nothing then.
    era: u64,
    ids: Vec<i32>,
    /// How long the log was at the last mark.
    marked: usize,
}

/// A place in the log.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    era: u64,
    at: usize,
}

impl Touched {
    #[inline]
    pub fn one(&mut self, id: i32) {
        if self.on {
            self.note(id);
        }
    }

    fn note(&mut self, id: i32) {
        if self.ids.len() > self.marked && self.ids.last() == Some(&id) {
            return;
        }
        if self.ids.len() == LONGEST {
            return self.all();
        }
        self.ids.push(id);
    }

    /// Any of them may have changed.
    #[inline]
    pub fn all(&mut self) {
        if self.on {
            *self = Touched { on: false, era: self.era + 1, ids: std::mem::take(&mut self.ids), marked: 0 };
            self.ids.clear();
        }
    }

    pub fn mark(&mut self) -> Mark {
        self.on = true;
        self.marked = self.ids.len();
        Mark { era: self.era, at: self.marked }
    }

    /// Those lent out since a mark, some more than once; `None` if it could be any of them.
    pub fn since(&self, m: Mark) -> Option<&[i32]> {
        (m.era == self.era).then(|| &self.ids[m.at..])
    }
}

/// By id; ids grow, so this is also the order mobs joined (vanilla ticks entities in the order
/// they were added). Reading goes to the map itself.
#[derive(Default)]
pub struct MobList {
    map: BTreeMap<i32, Box<Mob>>,
    pub touched: Touched,
}

impl Deref for MobList {
    type Target = BTreeMap<i32, Box<Mob>>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl MobList {
    #[inline]
    pub fn get_mut(&mut self, id: &i32) -> Option<&mut Box<Mob>> {
        self.touched.one(*id);
        self.map.get_mut(id)
    }
    pub fn insert(&mut self, id: i32, m: Box<Mob>) -> Option<Box<Mob>> {
        self.touched.one(id);
        self.map.insert(id, m)
    }
    /// Back in the list after a turn outside it, in which nothing changed that has to be in the
    /// log.
    pub fn put_back(&mut self, id: i32, m: Box<Mob>) {
        self.map.insert(id, m);
    }
    /// One that is gone is not in the log: whoever looks for it no longer finds it.
    pub fn remove(&mut self, id: &i32) -> Option<Box<Mob>> {
        self.map.remove(id)
    }
    pub fn clear(&mut self) {
        self.map.clear();
    }
    pub fn values_mut(&mut self) -> std::collections::btree_map::ValuesMut<'_, i32, Box<Mob>> {
        self.touched.all();
        self.map.values_mut()
    }
    pub fn iter_mut(&mut self) -> std::collections::btree_map::IterMut<'_, i32, Box<Mob>> {
        self.touched.all();
        self.map.iter_mut()
    }
    pub fn retain(&mut self, f: impl FnMut(&i32, &mut Box<Mob>) -> bool) {
        self.touched.all();
        self.map.retain(f);
    }
}

impl<'a> IntoIterator for &'a MobList {
    type Item = (&'a i32, &'a Box<Mob>);
    type IntoIter = std::collections::btree_map::Iter<'a, i32, Box<Mob>>;
    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}

impl<'a> IntoIterator for &'a mut MobList {
    type Item = (&'a i32, &'a mut Box<Mob>);
    type IntoIter = std::collections::btree_map::IterMut<'a, i32, Box<Mob>>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_tells_each_mark_what_came_after_it() {
        let mut t = Touched::default();
        t.one(1);
        let a = t.mark();
        assert_eq!(t.since(a), Some(&[][..]));
        [2, 2, 3].iter().for_each(|&id| t.one(id));
        let b = t.mark();
        // The same one again, after a mark: that mark has to hear of it.
        [3, 3, 4].iter().for_each(|&id| t.one(id));
        assert_eq!(t.since(a), Some(&[2, 3, 3, 4][..]));
        assert_eq!(t.since(b), Some(&[3, 4][..]));
        t.all();
        assert_eq!((t.since(a), t.since(b)), (None, None));
        let c = t.mark();
        (0..LONGEST as i32).for_each(|id| t.one(id));
        assert_eq!(t.since(c).map(<[i32]>::len), Some(LONGEST));
        t.one(-1);
        assert_eq!(t.since(c), None);
    }
}
