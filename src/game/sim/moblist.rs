//! The entities of a level by id, and a log of those lent out to be changed. Whoever keeps
//! something worked out about all of them (where they are, say) marks where the log stands:
//! nobody can change one without its id going in, so nothing has to tell of it, and only those
//! in the log have to be looked at again. The lists themselves keep who is where that way
//! (`sections.rs`).

use super::Entity;
use super::sections::{Lives, Reach, Sections, turn};
use crate::game::crew::{Shares, crew};
use crate::game::mob::Mob;
use crate::game::physics::Aabb;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, btree_map, hash_map};
use std::ops::{Bound, Deref};
use uuid::Uuid;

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
            /// Where they are.
            pub sections: Sections,
            /// Goes up when all were lent out at once. (Of one lent out alone, its own
            /// `Listed::lent` tells.)
            pub swept: u64,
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
                if self.sections.full() {
                    self.settle();
                }
                if self.sections.loose.last() != Some(id) {
                    self.sections.loose.push(*id);
                }
                let e = self.map.get_mut(id)?;
                e.listed_mut().lent = self.sections.moment();
                Some(e)
            }
            pub fn insert(&mut self, id: i32, mut e: $of) -> Option<$of> {
                self.touched.one(id);
                self.sections.come(id, &mut e);
                let new = (e.uuid(), e.kind());
                let old = self.map.insert(id, e);
                if let Some(o) = &old {
                    self.sections.replaced(id, o, new);
                }
                old
            }
            /// Out of the list, for good or for its turn: `insert` finds its place kept.
            pub fn remove(&mut self, id: &i32) -> Option<$of> {
                self.touched.one(*id);
                let e = self.map.remove(id)?;
                if self.sections.go(*id, &e) {
                    self.sections.sweep(|id| self.map.contains_key(&id));
                }
                Some(e)
            }
            pub fn clear(&mut self) {
                self.swept += 1;
                self.touched.all();
                self.map.clear();
                self.settle_all();
            }
            /// To change them in ways that move nobody.
            pub fn still_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.swept += 1;
                self.touched.all();
                self.map.values_mut()
            }
            /// To change them in ways that nobody else can tell: what was sent to clients.
            #[allow(dead_code)]
            pub fn secretly_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.map.values_mut()
            }
            #[allow(dead_code)]
            pub fn values_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.swept += 1;
                self.touched.all();
                self.sections.adrift = true;
                self.map.values_mut()
            }
            #[allow(dead_code)]
            pub fn retain(&mut self, f: impl FnMut(&i32, &mut $of) -> bool) {
                self.swept += 1;
                self.touched.all();
                self.map.retain(f);
                self.settle_all();
            }

            /// Note where those lent out are now.
            pub fn settle(&mut self) {
                if self.sections.adrift {
                    return self.settle_all();
                }
                let mut loose = std::mem::take(&mut self.sections.loose);
                for id in loose.drain(..) {
                    if let Some(e) = self.map.get_mut(&id) {
                        self.sections.settle(e);
                    }
                }
                self.sections.loose = loose;
            }

            fn settle_all(&mut self) {
                self.sections.renew(self.map.iter_mut().map(|(&id, e)| (id, e)));
            }

            /// Calls `f` with those whose box touches `area`, in no order, until it says so.
            fn look<'a>(&'a self, area: &Aabb, aside: bool, mut f: impl FnMut(&'a $of) -> bool) -> bool {
                let reach = Reach::of(area);
                let touches = |e: &&$of| !e.gone() && e.bb().intersects(area) && (aside || !e.aside());
                if self.sections.adrift {
                    return self.map.values().filter(|e| reach.holds(e.at())).filter(touches).any(f);
                }
                let loose = &self.sections.loose;
                self.sections.ids_in(&reach, area, aside, |id| !loose.contains(&id) && self.map.get(&id).filter(touches).is_some_and(&mut f))
                    || (0..loose.len()).filter(|&i| !loose[..i].contains(&loose[i])).filter_map(|i| self.map.get(&loose[i])).filter(|e| reach.holds(e.at())).filter(touches).any(f)
            }

            fn found(&self, area: &Aabb, aside: bool) -> Vec<&$of> {
                let mut found = Vec::new();
                self.look(area, aside, |e| {
                    found.push(e);
                    false
                });
                if found.len() > 1 {
                    found.sort_by_cached_key(|e| turn(e.listed(), e.at()));
                }
                #[cfg(test)]
                {
                    let (reach, mut b) = (Reach::of(area), found.iter().map(|e| e.listed().id).collect::<Vec<_>>());
                    let is = |e: &$of| reach.holds(e.at()) && !e.gone() && e.bb().intersects(area) && (aside || !e.aside());
                    let mut a: Vec<i32> = self.map.iter().filter(|(_, e)| is(e)).map(|(&id, _)| id).collect();
                    a.sort_unstable();
                    b.sort_unstable();
                    assert_eq!(b, a, "a search by place found others than a look at everything");
                }
                found
            }

            /// Those whose box touches `area`, in the order vanilla finds them
            /// (`Level.getEntities`).
            pub fn near(&self, area: &Aabb) -> Vec<&$of> {
                self.found(area, true)
            }

            /// The same without arrows, markers and the like (`Lives::aside`).
            #[allow(dead_code)]
            pub fn bodies_near(&self, area: &Aabb) -> Vec<&$of> {
                self.found(area, false)
            }

            /// Whether one of those is such a one.
            pub fn any_near(&self, area: &Aabb, mut f: impl FnMut(&$of) -> bool) -> bool {
                self.look(area, true, |e| f(e))
            }

            /// The one with this UUID.
            pub fn by_uuid(&self, u: Uuid) -> Option<i32> {
                let id = self.sections.of_uuid(u).filter(|id| self.map.get(id).is_some_and(|e| !e.gone() && e.uuid() == u));
                #[cfg(test)]
                assert_eq!(id.is_some(), self.map.values().any(|e| !e.gone() && e.uuid() == u), "{u}");
                id
            }

            /// Those of a type, in the order they joined.
            #[allow(dead_code)]
            pub fn of_kind(&self, ty: u16) -> impl Iterator<Item = &$of> {
                self.sections.of_kind(ty).iter().filter_map(|id| self.map.get(id)).filter(move |e| e.kind() == Some(ty) && !e.gone())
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
                self.touched.all();
                self.swept += 1;
                self.sections.adrift = true;
                self.map.iter_mut()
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

/// With fewer mobs than this, looking at each is done sooner than sharing them out.
const FEW: usize = if cfg!(test) { 8 } else { 1024 };

impl MobList {
    /// What `f` finds of each mob, in the order of their ids, worked out on every core. What it
    /// changes nobody else can tell (`secretly_mut`).
    pub fn of_each<R: Send>(&mut self, f: impl Fn(i32, &mut Box<Mob>, &mut Vec<R>) + Sync) -> Vec<R> {
        let mut out = Vec::new();
        if self.map.len() < FEW || crew().helpers() == 0 {
            self.map.iter_mut().for_each(|(&id, m)| f(id, m, &mut out));
            return out;
        }
        let mut all: Vec<(i32, &mut Box<Mob>)> = self.map.iter_mut().map(|(&id, m)| (id, m)).collect();
        let found = Mutex::new(Vec::new());
        let shares = Shares::new(crew().helpers() + 1, &mut all, |m| m.0);
        crew().run(&|me| {
            let mut mine = Vec::new();
            shares.work(me, |_, piece| {
                let (first, mut list) = (piece[0].0, Vec::new());
                piece.iter_mut().for_each(|(id, m)| f(*id, m, &mut list));
                if !list.is_empty() {
                    mine.push((first, list));
                }
            });
            found.lock().append(&mut mine);
        });
        let mut found = found.into_inner();
        found.sort_unstable_by_key(|f| f.0);
        out.reserve(found.iter().map(|f| f.1.len()).sum());
        found.iter_mut().for_each(|f| out.append(&mut f.1));
        out
    }

    /// To change those after `last`, up to `newest`, one by one, each being settled
    /// (`Sections::had_turn`) after it.
    pub fn turns(&mut self, last: i32, newest: i32) -> (impl Iterator<Item = (i32, &mut Box<Mob>)>, &mut Sections) {
        self.touched.all();
        self.settle();
        let after = if last < newest { (Bound::Excluded(last), Bound::Included(newest)) } else { (Bound::Excluded(newest), Bound::Included(newest)) };
        (self.map.range_mut(after).map(|(&id, m)| (id, m)), &mut self.sections)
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
