//! The entities of a level by id, and a log of those lent out to be changed. Whoever keeps
//! something worked out about all of them (where they are, say) marks where the log stands:
//! nobody can change one without its id going in, so nothing has to tell of it, and only those
//! in the log have to be looked at again.

use super::Entity;
use crate::game::mob::Mob;
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, btree_map, hash_map};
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

/// A map by id that keeps such a log. Reading goes to the map itself.
macro_rules! logged {
    ($(#[$doc:meta])* $list:ident, $map:ty, $of:ty, $kind:ident) => {
        $(#[$doc])*
        #[derive(Default)]
        pub(super) struct $list {
            map: $map,
            pub touched: Touched,
        }

        impl Deref for $list {
            type Target = $map;
            #[inline]
            fn deref(&self) -> &$map {
                &self.map
            }
        }

        impl $list {
            #[inline]
            pub fn get_mut(&mut self, id: &i32) -> Option<&mut $of> {
                self.touched.one(*id);
                self.map.get_mut(id)
            }
            pub fn insert(&mut self, id: i32, e: $of) -> Option<$of> {
                self.touched.one(id);
                self.map.insert(id, e)
            }
            pub fn remove(&mut self, id: &i32) -> Option<$of> {
                self.touched.one(*id);
                self.map.remove(id)
            }
            pub fn clear(&mut self) {
                self.touched.all();
                self.map.clear();
            }
            #[allow(dead_code)]
            pub fn values_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.touched.all();
                self.map.values_mut()
            }
            pub fn iter_mut(&mut self) -> $kind::IterMut<'_, i32, $of> {
                self.touched.all();
                self.map.iter_mut()
            }
            #[allow(dead_code)]
            pub fn retain(&mut self, f: impl FnMut(&i32, &mut $of) -> bool) {
                self.touched.all();
                self.map.retain(f);
            }
        }

        impl<'a> IntoIterator for &'a $list {
            type Item = (&'a i32, &'a $of);
            type IntoIter = $kind::Iter<'a, i32, $of>;
            fn into_iter(self) -> Self::IntoIter {
                self.map.iter()
            }
        }

        impl<'a> IntoIterator for &'a mut $list {
            type Item = (&'a i32, &'a mut $of);
            type IntoIter = $kind::IterMut<'a, i32, $of>;
            fn into_iter(self) -> Self::IntoIter {
                self.iter_mut()
            }
        }
    };
}

logged!(
    /// The mobs by id; ids grow, so this is also the order they joined (vanilla ticks entities
    /// in the order they were added).
    MobList,
    BTreeMap<i32, Box<Mob>>,
    Box<Mob>,
    btree_map
);
logged!(
    /// Dropped items, experience orbs, falling blocks and lit TNT, in no order.
    LightList,
    FxHashMap<i32, Entity>,
    Entity,
    hash_map
);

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
