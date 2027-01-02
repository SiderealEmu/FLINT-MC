//! The entities of a level by id, and a log of those lent out to be changed. Whoever keeps
//! something worked out about all of them (where they are, say) marks where the log stands:
//! nobody can change one without its id going in, so nothing has to tell of it, and only those
//! in the log have to be looked at again. The lists themselves keep who is where that way
//! (`sections.rs`).

use super::Entity;
use super::at_rest::{Either, Lying, Rest, Up};
use super::sections::{Entry, Lives, Reach, Sections, turn};
use super::tagged::{MOST, Tagged};
use crate::game::crew::{Shares, crew};
use crate::game::mob::Mob;
use super::meanwhile::{Loans, back};
use crate::game::physics::Aabb;
use crate::memory::slim;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map, hash_map};
use std::ops::{Bound, Deref};
use std::sync::Arc;
use uuid::Uuid;

/// A log this long is not worth keeping: better to look at everything again.
const LONGEST: usize = 1 << 16;

/// The ids lent out to be changed, in order. Nothing is written while nobody has a mark.
pub struct Touched {
    on: bool,
    /// Another one when any of them may have changed; marks from before are worth nothing then.
    /// No two logs have the same: a mark may come to a level's data from another simulation's.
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

impl Default for Touched {
    fn default() -> Touched {
        Touched { on: false, era: era(), ids: Vec::new(), marked: 0 }
    }
}

fn era() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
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
            *self = Touched { on: false, era: era(), ids: std::mem::take(&mut self.ids), marked: 0 };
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
            map: Arc<$map>,
            /// The map may be out on loan (`meanwhile.rs`).
            pub loans: Option<Arc<Loans>>,
            pub touched: Touched,
            /// Where they are.
            pub sections: Sections,
            /// Who has which scoreboard tag.
            tagged: Tagged,
            /// Goes up when all were lent out at once. (Of one lent out alone, its own
            /// `Listed::lent` tells.)
            pub swept: u64,
            /// Those that are left out of what goes through all of them.
            pub rest: Rest,
        }

        impl Deref for $list {
            type Target = $map;
            #[inline]
            fn deref(&self) -> &$map {
                &self.map
            }
        }

        impl $list {
            /// The map, to change it.
            #[inline]
            fn own(&mut self) -> &mut $map {
                back(&mut self.map, &self.loans)
            }
            #[inline]
            pub fn get_mut(&mut self, id: &i32) -> Option<&mut $of> {
                self.touched.one(*id);
                if self.sections.full() {
                    self.settle();
                }
                if self.sections.loose.last() != Some(id) {
                    self.sections.loose.push(*id);
                }
                let e = back(&mut self.map, &self.loans).get_mut(id)?;
                e.listed_mut().lent = self.sections.moment();
                rouse(e, &mut self.rest);
                Some(e)
            }
            /// The same, to change one in a way that moves it nowhere: a search still finds it where it was.
            #[allow(dead_code)]
            #[inline]
            pub fn still_one(&mut self, id: i32) -> Option<&mut $of> {
                self.touched.one(id);
                let e = back(&mut self.map, &self.loans).get_mut(&id)?;
                e.listed_mut().lent = self.sections.moment();
                rouse(e, &mut self.rest);
                Some(e)
            }
            /// Brings one that was left out to where it would be, for those who only look at it.
            #[inline]
            pub fn wake(&mut self, id: i32) {
                if let Some(missed) = self.rest.wake(id) {
                    let e = self.own().get_mut(&id).expect("who is at rest is here");
                    e.listed_mut().asleep = false;
                    e.catch_up(missed);
                }
            }
            #[inline]
            pub fn wake_all(&mut self) {
                if !self.rest.is_empty() {
                    self.rest.ids().into_iter().for_each(|id| self.wake(id));
                }
            }
            /// These may miss much of what comes.
            pub fn lie_down(&mut self, who: Vec<Lying>) {
                for l in &who {
                    if let Some(e) = self.own().get_mut(&l.mark.id) {
                        e.listed_mut().asleep = true;
                    }
                }
                self.rest.lie_down(who, self.map.keys().copied());
            }
            pub fn insert(&mut self, id: i32, mut e: $of) -> Option<$of> {
                self.touched.one(id);
                self.wake(id);
                let arrived = self.sections.come(id, &mut e);
                let new = (e.uuid(), e.kind());
                let tags = e.tags_mut().filter(|t| !t.is_empty() && (arrived || !t.noted())).is_some();
                let old = self.own().insert(id, e);
                self.rest.comes(id);
                if tags {
                    self.note_tags(id);
                }
                if let Some(o) = &old {
                    self.sections.replaced(id, o, new);
                }
                old
            }
            /// Out of the list, for good or for its turn: `insert` finds its place kept.
            pub fn remove(&mut self, id: &i32) -> Option<$of> {
                self.touched.one(*id);
                self.wake(*id);
                let e = self.own().remove(id)?;
                slim(self.own());
                if self.sections.go(*id, &e) {
                    self.sections.sweep(|id| self.map.contains_key(&id));
                }
                Some(e)
            }
            /// Out of this list and into another one, with their places in the order of those who came
            /// into a section: `adopt` them there.
            pub fn hand_out(&mut self, ids: impl Iterator<Item = i32>) -> Vec<$of> {
                self.settle();
                let mut out = Vec::with_capacity(ids.size_hint().0.min(self.map.len()));
                for id in ids {
                    self.touched.one(id);
                    self.wake(id);
                    if let Some(e) = self.own().remove(&id) {
                        self.sections.gives(id, &e);
                        out.push(e);
                    }
                }
                let map = &self.map;
                self.sections.sweep(|id| map.contains_key(&id));
                out
            }
            /// The same with all of them, in no order.
            pub fn hand_all(&mut self) -> Vec<$of> {
                self.settle();
                self.wake_all();
                self.touched.all();
                self.sections.gives_all();
                std::mem::take(self.own()).into_values().collect()
            }
            /// They come from another list of the same level.
            pub fn adopt(&mut self, all: Vec<$of>) {
                for mut e in all {
                    let id = e.listed().id;
                    self.touched.one(id);
                    self.sections.takes(&mut e);
                    let tags = e.tags_mut().is_some_and(|t| t.unnoted());
                    self.own().insert(id, e);
                    self.rest.comes(id);
                    if tags {
                        self.note_tags(id);
                    }
                }
            }
            #[cfg(test)]
            pub fn clear(&mut self) {
                self.wake_all();
                self.swept += 1;
                self.touched.all();
                self.own().clear();
                self.settle_all();
            }
            /// To change them in ways that move nobody.
            #[allow(dead_code)] // not every list needs it
            pub fn still_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.wake_all();
                self.swept += 1;
                self.touched.all();
                self.own().values_mut()
            }
            /// To count on in one of them (how old it is), which nobody else can tell.
            #[allow(dead_code)]
            #[inline]
            pub fn secretly_one(&mut self, id: i32) -> Option<&mut $of> {
                let e = back(&mut self.map, &self.loans).get_mut(&id)?;
                rouse(e, &mut self.rest);
                Some(e)
            }
            /// To change them in ways that nobody else can tell: what was sent to clients.
            #[allow(dead_code)]
            pub fn secretly_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.wake_all();
                self.own().values_mut()
            }
            #[allow(dead_code)]
            pub fn values_mut(&mut self) -> $kind::ValuesMut<'_, i32, $of> {
                self.wake_all();
                self.swept += 1;
                self.touched.all();
                self.sections.adrift = true;
                self.own().values_mut()
            }
            #[allow(dead_code)]
            pub fn retain(&mut self, f: impl FnMut(&i32, &mut $of) -> bool) {
                self.wake_all();
                self.swept += 1;
                self.touched.all();
                self.own().retain(f);
                self.settle_all();
            }

            /// Note where those lent out are now.
            pub fn settle(&mut self) {
                if self.sections.adrift {
                    return self.settle_all();
                }
                let mut loose = std::mem::take(&mut self.sections.loose);
                for id in loose.drain(..) {
                    if let Some(e) = back(&mut self.map, &self.loans).get_mut(&id) {
                        self.sections.settle(e);
                        if e.tags_mut().is_some_and(|t| !t.noted()) {
                            self.note_tags(id);
                        }
                    }
                }
                self.sections.loose = loose;
            }

            fn settle_all(&mut self) {
                self.sections.renew(back(&mut self.map, &self.loans).iter_mut().map(|(&id, e)| (id, e)));
                let new: Vec<i32> = self.map.iter().filter(|(_, e)| !e.tags().noted()).map(|(&id, _)| id).collect();
                new.into_iter().for_each(|id| self.note_tags(id));
            }

            #[cold]
            fn note_tags(&mut self, id: i32) {
                let Some(mut tags) = self.own().get_mut(&id).and_then(|e| e.tags_mut()).map(std::mem::take) else { return };
                let mut tagged = std::mem::take(&mut self.tagged);
                tagged.note(id, &mut tags, |id, tag| self.keeps_tag(id, tag));
                self.tagged = tagged;
                if let Some(t) = self.own().get_mut(&id).and_then(|e| e.tags_mut()) {
                    *t = tags;
                }
            }

            /// Whether one has a tag. Those that are out for their turn may.
            fn keeps_tag(&self, id: i32, tag: &str) -> bool {
                self.map.get(&id).map_or_else(|| self.sections.is_out(id), |e| !e.gone() && has_tag(e, tag))
            }

            /// Gives one a scoreboard tag, or takes it away, which moves nobody. Whether that
            /// changed anything; None if it is not here, or has nothing to keep tags in.
            pub fn set_tag(&mut self, id: i32, tag: &str, on: bool) -> Option<bool> {
                let e = back(&mut self.map, &self.loans).get_mut(&id).filter(|e| !e.gone())?;
                e.tags_mut()?;
                if has_tag(e, tag) == on || on && e.tags().len() >= MOST {
                    return Some(false);
                }
                self.touched.one(id);
                e.listed_mut().lent = self.sections.moment();
                let tags = e.tags_mut()?;
                if !on {
                    tags.take_away(tag);
                } else if tags.push(self.tagged.name(tag)) {
                    let mut tagged = std::mem::take(&mut self.tagged);
                    tagged.add(id, tag, &|id, tag| self.keeps_tag(id, tag));
                    self.tagged = tagged;
                } else {
                    self.note_tags(id);
                }
                Some(true)
            }

            /// No more than so many have a scoreboard tag, and `with_tag` finds them.
            pub fn tag_count(&self, tag: &str) -> usize {
                if self.sections.adrift { usize::MAX } else { self.tagged.with(tag).len() + self.sections.loose.len() }
            }

            /// Whether anybody may have a scoreboard tag. A no is certain.
            pub fn may_have_tag(&self, tag: &str) -> bool {
                let loose = &self.sections.loose;
                self.sections.adrift || !self.tagged.with(tag).is_empty() || loose.iter().any(|id| self.map.get(id).is_some_and(|e| has_tag(e, tag)))
            }

            /// Those with a scoreboard tag, in the order they joined. Not for a list of which any
            /// may have changed (`tag_count`).
            pub fn with_tag(&self, tag: &str) -> Vec<&$of> {
                let loose = &self.sections.loose;
                let here = |id: &i32| self.map.get(id).filter(|e| !e.gone() && has_tag(*e, tag)).map(|e| (*id, e));
                let mut found: Vec<(i32, &$of)> = self.tagged.with(tag).iter().filter(|id| !loose.contains(id)).filter_map(here).collect();
                let known = found.len();
                self.tagged.had(tag, known + loose.len());
                found.extend(loose.iter().filter_map(here));
                if found.len() > known {
                    found.sort_unstable_by_key(|e| e.0);
                    found.dedup_by_key(|e| e.0);
                }
                #[cfg(test)]
                {
                    let mut all: Vec<i32> = self.map.iter().filter(|(_, e)| !e.gone() && has_tag(*e, tag)).map(|(&id, _)| id).collect();
                    all.sort_unstable();
                    assert_eq!(found.iter().map(|e| e.0).collect::<Vec<_>>(), all, "a search by tag found others than a look at everything");
                }
                found.into_iter().map(|e| e.1).collect()
            }

            /// Calls `f` with those whose box touches `area`, in no order, until it says so.
            /// Only those are asked about their box that `want` lets pass.
            fn look<'a>(&'a self, area: &Aabb, aside: bool, want: impl Fn(&$of) -> bool, f: impl FnMut(&'a $of) -> bool) -> bool {
                self.look_if(area, aside, |_| true, want, f)
            }

            /// `look`, without those whose box alone tells that they are not `worth` one.
            fn look_if<'a>(&'a self, area: &Aabb, aside: bool, worth: impl Fn(&Entry) -> bool, want: impl Fn(&$of) -> bool, mut f: impl FnMut(&'a $of) -> bool) -> bool {
                let reach = Reach::of(area);
                let touches = |e: &&$of| !e.gone() && want(e) && e.bb().intersects(area) && (aside || !e.aside());
                if self.sections.adrift {
                    return self.map.values().filter(|e| reach.holds(e.at())).filter(touches).any(f);
                }
                let loose = &self.sections.loose;
                self.sections.ids_in(&reach, area, aside, |e| worth(e) && !loose.contains(&e.id) && self.map.get(&e.id).filter(touches).is_some_and(&mut f))
                    || (0..loose.len()).filter(|&i| !loose[..i].contains(&loose[i])).filter_map(|i| self.map.get(&loose[i])).filter(|e| reach.holds(e.at())).filter(touches).any(f)
            }

            fn found(&self, area: &Aabb, aside: bool, want: impl Fn(&$of) -> bool) -> Vec<&$of> {
                let mut found = Vec::new();
                self.look(area, aside, &want, |e| {
                    found.push(e);
                    false
                });
                self.in_turn(&mut found);
                #[cfg(test)]
                {
                    let (reach, mut b) = (Reach::of(area), found.iter().map(|e| e.listed().id).collect::<Vec<_>>());
                    let is = |e: &$of| reach.holds(e.at()) && !e.gone() && want(e) && e.bb().intersects(area) && (aside || !e.aside());
                    let mut a: Vec<i32> = self.map.iter().filter(|(_, e)| is(e)).map(|(&id, _)| id).collect();
                    a.sort_unstable();
                    b.sort_unstable();
                    assert_eq!(b, a, "a search by place found others than a look at everything");
                }
                found
            }

            /// In the order of a search by place.
            fn in_turn(&self, found: &mut Vec<&$of>) {
                if found.len() > 1 {
                    found.sort_by_cached_key(|e| turn(e.listed(), e.at()));
                }
            }

            /// `near`, of those that `want` lets pass. With a scoreboard tag those without it may be
            /// missing.
            pub fn near_that(&self, area: &Aabb, tag: Option<&str>, want: impl Fn(&$of) -> bool) -> Vec<&$of> {
                let reach = Reach::of(area);
                let few = 16 + self.sections.effort(&reach);
                let Some(tag) = tag.filter(|t| self.tag_count(t) <= few) else {
                    return self.found(area, true, want);
                };
                let mut found = self.with_tag(tag);
                found.retain(|e| want(e) && reach.holds(e.at()) && e.bb().intersects(area));
                self.in_turn(&mut found);
                found
            }

            /// `near_that` of these types: a few of a kind are looked at one by one, wherever they are.
            #[allow(dead_code)]
            pub fn near_of(&self, area: &Aabb, tag: Option<&str>, tys: &[u16], want: impl Fn(&$of) -> bool) -> Vec<&$of> {
                let reach = Reach::of(area);
                let many: usize = tys.iter().map(|&t| self.sections.of_kind(t).len()).sum();
                if many > 16 + self.sections.effort(&reach) || tag.is_some_and(|t| self.tag_count(t) < many) {
                    return self.near_that(area, tag, |e| want(e) && e.kind().is_some_and(|k| tys.contains(&k)));
                }
                let mut found: Vec<&$of> = tys.iter().flat_map(|&t| self.of_kind(t)).filter(|e| want(e) && reach.holds(e.at()) && e.bb().intersects(area)).collect();
                self.in_turn(&mut found);
                #[cfg(test)]
                {
                    let ids = |l: &[&$of]| l.iter().map(|e| e.listed().id).collect::<Vec<_>>();
                    assert_eq!(ids(&found), ids(&self.found(area, true, |e| want(e) && e.kind().is_some_and(|k| tys.contains(&k)))), "a search by type found others than one by place");
                }
                found
            }

            /// Those whose box touches `area`, in the order vanilla finds them
            /// (`Level.getEntities`).
            pub fn near(&self, area: &Aabb) -> Vec<&$of> {
                self.found(area, true, |_| true)
            }

            /// The same without arrows, markers and the like (`Lives::aside`).
            #[allow(dead_code)]
            pub fn bodies_near(&self, area: &Aabb) -> Vec<&$of> {
                self.found(area, false, |_| true)
            }

            /// Those of them that are no further from `p` than `far`, in the same order.
            #[allow(dead_code)]
            pub fn near_within(&self, area: &Aabb, p: [f64; 3], far: f64) -> Vec<&$of> {
                let mut found = Vec::new();
                let within = |e: &$of| (0..3).map(|a| (e.at()[a] - p[a]).powi(2)).sum::<f64>() <= far * far;
                self.look_if(area, true, |e| e.dist_sqr(p) <= far * far, within, |e| {
                    found.push(e);
                    false
                });
                self.in_turn(&mut found);
                #[cfg(test)]
                {
                    let ids = |l: &[&$of]| l.iter().map(|e| e.listed().id).collect::<Vec<_>>();
                    assert_eq!(ids(&found), ids(&self.found(area, true, within)), "a search around a place found others than one in a box");
                }
                found
            }

            /// Calls `f` with those of them that `want` lets pass, in no order.
            pub fn each_near(&self, area: &Aabb, want: impl Fn(&$of) -> bool, mut f: impl FnMut(&$of)) {
                self.look(area, true, want, |e| {
                    f(e);
                    false
                });
            }

            /// Whether those with this scoreboard tag, or of these types, are so few that it is best to go
            /// through them one by one, wherever they are.
            fn few(&self, area: &Aabb, tag: Option<&str>, tys: Option<&[u16]>) -> bool {
                let few = 16 + self.sections.effort(&Reach::of(area));
                tag.is_some_and(|t| self.tag_count(t) <= few) || tys.is_some_and(|tys| tys.iter().map(|&t| self.sections.of_kind(t).len()).sum::<usize>() <= few)
            }

            /// One of those whose box touches `area` that is such a one, whoever it is; `want` is asked before
            /// its box. With a tag or types those without may be missing.
            pub fn one_near(&self, area: &Aabb, tag: Option<&str>, tys: Option<&[u16]>, want: impl Fn(&$of) -> bool, f: impl Fn(&$of) -> bool) -> Option<&$of> {
                let reach = Reach::of(area);
                let is = |e: &&$of| want(e) && reach.holds(e.at()) && e.bb().intersects(area) && f(e);
                if let Some(t) = tag.filter(|_| self.few(area, tag, None)) {
                    return self.with_tag(t).into_iter().find(is);
                }
                if let Some(tys) = tys.filter(|_| self.few(area, None, tys)) {
                    return tys.iter().flat_map(|&t| self.of_kind(t)).find(is);
                }
                let mut one = None;
                self.look(area, true, want, |e| {
                    if f(e) {
                        one = Some(e);
                    }
                    one.is_some()
                });
                one
            }

            /// Calls `f` with those whose box touches `area`, in no order and without some that are further
            /// from `from` than `far` says by then (squared). False if nobody was looked at, because those
            /// with the tag or of the types are so few that another search is as good.
            #[allow(dead_code)] // not every list needs it
            pub fn each_nearer<'a>(&'a self, area: &Aabb, tag: Option<&str>, tys: Option<&[u16]>, from: [f64; 3], far: &std::cell::Cell<f64>, mut f: impl FnMut(&'a $of)) -> bool {
                if self.few(area, tag, tys) {
                    return false;
                }
                let want = |e: &$of| tys.is_none_or(|tys| e.kind().is_some_and(|k| tys.contains(&k)));
                self.look_if(area, true, |e| e.dist_sqr(from) <= far.get(), want, |e| {
                    f(e);
                    false
                });
                true
            }

            /// Whether one of those is such a one.
            pub fn any_near(&self, area: &Aabb, mut f: impl FnMut(&$of) -> bool) -> bool {
                self.look(area, true, |_| true, |e| f(e))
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
                self.wake_all();
                self.swept += 1;
                self.sections.adrift = true;
                self.own().iter_mut()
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

/// One that is about to be changed is awake.
#[inline]
fn rouse(e: &mut impl Lives, rest: &mut Rest) {
    if e.listed().asleep {
        let missed = rest.wake(e.listed().id).unwrap_or_default();
        e.listed_mut().asleep = false;
        e.catch_up(missed);
    }
}

fn has_tag(e: &impl Lives, tag: &str) -> bool {
    e.tags().has(tag)
}

/// With fewer mobs than this, looking at each is done sooner than sharing them out.
const FEW: usize = if cfg!(test) { 8 } else { 1024 };

impl MobList {
    /// To the helpers, who look at the mobs until one is to be changed.
    pub fn lend(&self) -> Arc<BTreeMap<i32, Box<Mob>>> {
        self.map.clone()
    }

    /// Those of these ids, which go up, that are there. Where they are many of all, the list is gone through in a row and
    /// they are not looked up one by one: to go on to the next is some ten times quicker.
    pub fn these<'a, 'i>(&'a self, ids: &'i [i32]) -> impl Iterator<Item = &'a Mob> + use<'a, 'i> {
        debug_assert!(ids.windows(2).all(|w| w[0] < w[1]));
        let first = ids.first().copied().filter(|_| ids.len() * 8 >= self.map.len());
        let mut row = first.map(|first| self.map.range(first..).peekable());
        ids.iter().filter_map(move |id| match &mut row {
            Some(row) => {
                while row.next_if(|e| e.0 < id).is_some() {}
                row.next_if(|e| e.0 == id).map(|e| &**e.1)
            }
            None => self.map.get(id).map(|m| &**m),
        })
    }

    /// `set_tag` for many, and what it says of each.
    pub fn set_tags(&mut self, ids: &[i32], tag: &str, on: bool) -> Vec<Option<bool>> {
        let name = self.tagged.name(tag);
        let (mut got, mut others) = (Vec::with_capacity(ids.len()), Vec::new());
        let map = back(&mut self.map, &self.loans);
        let mut one = |id: i32, e: Option<&mut Box<Mob>>| {
            let e = e.filter(|e| !e.gone())?;
            let tags = e.tags_mut()?;
            if tags.has(&name) == on || on && tags.len() >= MOST {
                return Some(false);
            }
            if !on {
                tags.take_away(&name);
            } else if tags.push(name.clone()) {
                got.push(id);
            } else {
                others.push(id);
            }
            self.touched.one(id);
            e.listed_mut().lent = self.sections.moment();
            Some(true)
        };
        // (As in `these`.)
        let rising = ids.windows(2).all(|w| w[0] < w[1]);
        let said = if ids.len() * 8 >= map.len() && rising {
            let mut row = map.range_mut(ids.first().copied().unwrap_or(0)..).peekable();
            ids.iter()
                .map(|&id| {
                    while row.next_if(|e| *e.0 < id).is_some() {}
                    one(id, row.next_if(|e| *e.0 == id).map(|e| e.1))
                })
                .collect()
        } else {
            ids.iter().map(|&id| one(id, map.get_mut(&id))).collect()
        };
        let mut tagged = std::mem::take(&mut self.tagged);
        if rising {
            tagged.add_all(&got, &name, &|id, tag| self.keeps_tag(id, tag));
        } else {
            got.into_iter().for_each(|id| tagged.add(id, &name, &|id, tag| self.keeps_tag(id, tag)));
        }
        self.tagged = tagged;
        others.into_iter().for_each(|id| self.note_tags(id));
        said
    }

    /// Somebody shoves one: `f` may change how fast it goes and nothing else, so nobody has to
    /// look where it is now. `None` if it is not here.
    pub fn shove<R>(&mut self, id: i32, f: impl FnOnce(&mut Mob) -> R) -> Option<R> {
        let m = back(&mut self.map, &self.loans).get_mut(&id).filter(|m| !m.removed)?;
        self.touched.one(id);
        m.listed.lent = self.sections.moment();
        rouse(m, &mut self.rest);
        let was = m.pos;
        let out = f(m);
        debug_assert_eq!(was, m.pos);
        Some(out)
    }

    /// Those that are not at rest, which are not alive, carry nobody and have not gone.
    pub fn busy(&self) -> impl Iterator<Item = (i32, &Mob)> {
        self.busy_in(i32::MIN, i32::MAX).map(|(id, m)| (id, &**m))
    }

    /// How many those are.
    pub fn busy_ones(&self) -> usize {
        self.map.len() - self.rest.len().min(self.map.len())
    }

    /// The first of them after `last` up to `newest`, and the others.
    pub fn busy_in(&self, last: i32, newest: i32) -> impl Iterator<Item = (i32, &Box<Mob>)> {
        let span = (after(last, newest), Bound::Included(newest));
        match self.rest.few_up(self.map.len()) {
            None => Either::All(Up { all: self.map.range(span), rest: self.rest.from(last) }),
            Some(up) => Either::Few(within(up, last, newest).iter().filter_map(|id| Some((*id, self.map.get(id)?)))),
        }
    }

    /// What `f` finds of each mob that is not at rest, in the order of their ids, worked out on every
    /// core. What it changes nobody else can tell (`secretly_mut`).
    pub fn of_busy<O: Found>(&mut self, f: impl Fn(i32, &mut Box<Mob>, &mut O) + Sync) -> O {
        let map = back(&mut self.map, &self.loans);
        if self.rest.many_gone(map.len()) {
            self.rest.forget_gone(|id| map.contains_key(id));
        }
        if let Some(up) = self.rest.few_up(map.len()).filter(|up| up.len() < FEW) {
            let mut out = O::default();
            for id in up {
                if let Some(m) = map.get_mut(id) {
                    f(*id, m, &mut out);
                }
            }
            return out;
        }
        shared_out(Up { all: map.iter_mut(), rest: self.rest.from(i32::MIN) }.collect(), |id, m, out| f(id, m, out))
    }

    /// The same without changing any.
    pub fn seen_of_busy<O: Found>(&self, f: impl Fn(i32, &Mob, &mut O) + Sync) -> O {
        shared_out(self.busy().collect(), |id, m, out| f(id, m, out))
    }

    /// To change those after `last`, up to `newest`, that are not at rest, one by one, each being
    /// settled (`Sections::had_turn`) after it.
    pub fn turns(&mut self, last: i32, newest: i32) -> (Turns<'_>, &mut Sections) {
        self.touched.all();
        self.settle();
        let map = back(&mut self.map, &self.loans);
        let turns = match self.rest.few_up(map.len()) {
            None => Turns::All(Up { all: map.range_mut((after(last, newest), Bound::Included(newest))), rest: self.rest.from(last.min(newest)) }),
            Some(up) => Turns::Few(within(up, last, newest).iter(), map),
        };
        (turns, &mut self.sections)
    }

    /// `turns`, of whom several are held at once.
    pub fn turns_at_once(&mut self, last: i32, newest: i32) -> impl Iterator<Item = (i32, &mut Box<Mob>)> {
        self.touched.all();
        self.settle();
        Up { all: back(&mut self.map, &self.loans).range_mut((after(last, newest), Bound::Included(newest))), rest: self.rest.from(last.min(newest)) }
    }
}

impl LightList {
    /// Those that are not at rest, in order only if some are.
    pub fn busy(&self) -> impl Iterator<Item = (i32, &Entity)> {
        match self.rest.others() {
            None => Either::All(self.map.iter().map(|(&id, e)| (id, e))),
            Some(up) => Either::Few(up.iter().filter_map(|id| Some((*id, self.map.get(id)?)))),
        }
    }

    /// To change those that are not at rest in ways that nobody else can tell.
    pub fn each_busy(&mut self, mut f: impl FnMut(i32, &mut Entity)) {
        let map = back(&mut self.map, &self.loans);
        if self.rest.many_gone(map.len()) {
            self.rest.forget_gone(|id| map.contains_key(id));
        }
        match self.rest.others() {
            None => map.iter_mut().for_each(|(&id, e)| f(id, e)),
            Some(up) => up.iter().for_each(|id| _ = map.get_mut(id).map(|e| f(*id, e))),
        }
    }

    /// One as it would be if it had never been left out.
    pub fn as_now(&self, id: i32) -> Option<Cow<'_, Entity>> {
        let e = self.map.get(&id)?;
        let Some(missed) = self.rest.missed(id).filter(|_| e.listed.asleep) else { return Some(Cow::Borrowed(e)) };
        let mut e = e.clone();
        e.listed.asleep = false;
        e.catch_up(missed);
        Some(Cow::Owned(e))
    }

    /// Of these at rest there may be something to tell: `f` does, and says with how many rounds after that
    /// there is more. They stay at rest (`Rest::goes_on`, when the round is over), or wake if it says none.
    pub fn told_at_rest(&mut self, ids: &[i32], mut f: impl FnMut(&mut Entity, bool) -> Option<u32>) -> Vec<(i32, u32)> {
        let map = back(&mut self.map, &self.loans);
        let mut more = Vec::with_capacity(ids.len());
        for &id in ids {
            let (Some(missed), Some(e)) = (self.rest.missed(id), map.get_mut(&id)) else { continue };
            e.catch_up(missed);
            match f(e, self.rest.ticks(id)) {
                Some(rounds) => more.push((id, rounds)),
                None => {
                    e.listed.asleep = false;
                    self.rest.wake(id);
                }
            }
        }
        more
    }
}

/// Where those after `last` begin, if some may come up to `newest`.
fn after(last: i32, newest: i32) -> Bound<i32> {
    Bound::Excluded(last.min(newest))
}

/// The ids after `last`, up to `newest`.
fn within(ids: &[i32], last: i32, newest: i32) -> &[i32] {
    let ids = &ids[ids.partition_point(|id| *id <= last)..];
    &ids[..ids.partition_point(|id| *id <= newest)]
}

/// Mobs that have their turns, lent out one by one.
pub enum Turns<'a> {
    All(Up<'a, btree_map::RangeMut<'a, i32, Box<Mob>>>),
    Few(std::slice::Iter<'a, i32>, &'a mut BTreeMap<i32, Box<Mob>>),
}

impl Turns<'_> {
    #[inline]
    pub fn next(&mut self) -> Option<(i32, &mut Box<Mob>)> {
        match self {
            Turns::All(all) => all.next(),
            Turns::Few(ids, map) => {
                let id = ids.find(|id| map.contains_key(id))?;
                Some((*id, map.get_mut(id)?))
            }
        }
    }
}

/// What is found of mobs when all are looked at: one list, or two.
pub trait Found: Default + Send {
    fn nothing(&self) -> bool;
    /// What was found of those that come after.
    fn and(&mut self, more: &mut Self);
}

impl<A: Send> Found for Vec<A> {
    fn nothing(&self) -> bool {
        self.is_empty()
    }
    fn and(&mut self, more: &mut Self) {
        self.append(more);
    }
}

impl<A: Send, B: Send> Found for (Vec<A>, Vec<B>) {
    fn nothing(&self) -> bool {
        self.0.is_empty() && self.1.is_empty()
    }
    fn and(&mut self, more: &mut Self) {
        self.0.append(&mut more.0);
        self.1.append(&mut more.1);
    }
}

/// What `f` finds of each, in the order of their ids, worked out on every core.
fn shared_out<T: Send, O: Found>(mut all: Vec<(i32, T)>, f: impl Fn(i32, &mut T, &mut O) + Sync) -> O {
    let mut out = O::default();
    if all.len() < FEW || crew().helpers() == 0 {
        all.iter_mut().for_each(|(id, m)| f(*id, m, &mut out));
        return out;
    }
    let found = Mutex::new(Vec::new());
    let shares = Shares::new(crew().helpers() + 1, &mut all, |m| m.0);
    crew().run(&|me| {
        let mut mine = Vec::new();
        shares.work(me, |_, piece| {
            let (first, mut list) = (piece[0].0, O::default());
            piece.iter_mut().for_each(|(id, m)| f(*id, m, &mut list));
            if !list.nothing() {
                mine.push((first, list));
            }
        });
        found.lock().append(&mut mine);
    });
    let mut found = found.into_inner();
    found.sort_unstable_by_key(|f| f.0);
    found.iter_mut().for_each(|f| out.and(&mut f.1));
    out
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
