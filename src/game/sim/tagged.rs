//! Entities by their scoreboard tags (`/tag`): `@e[tag=boss]` is what data packs ask most, many
//! times a tick, and vanilla looks at every entity of the level each time. Here each tag knows
//! who has had it. Like the store of who is where (`sections.rs`) the lists of entities own it,
//! and nobody has to tell it anything: tags that were set are noted when their entity comes into
//! the list, or is back from being lent out.

use rustc_hash::FxHashMap;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// So many tags an entity can have (`Entity.addTag`).
pub const MOST: usize = 1024;

/// Whether two names are the same, which one copy is with itself. (The names of a pack begin alike: their ends
/// tell most of them apart.)
#[inline]
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && (a.as_ptr() == b.as_ptr() || a.as_bytes().last() == b.as_bytes().last() && a == b)
}

/// The tags of an entity. The list its entity is in has one copy of each name, for all.
#[derive(Debug, Default)]
pub struct Tags {
    names: Vec<Arc<str>>,
    /// The list its entity is in knows of all of them.
    noted: bool,
}

impl Tags {
    pub const NONE: &'static Tags = &Tags { names: Vec::new(), noted: true };

    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|t| same(t, name))
    }

    /// To change them.
    pub fn names_mut(&mut self) -> &mut Vec<Arc<str>> {
        self.noted = false;
        &mut self.names
    }

    /// One more. Whether the list knows of the others: then it has to hear only of this one
    /// (`Tagged::add`).
    pub fn push(&mut self, name: Arc<str>) -> bool {
        self.noted = self.noted();
        self.names.push(name);
        self.noted
    }

    /// One less, which is nothing to tell the list.
    pub fn take_away(&mut self, name: &str) {
        if let Some(at) = self.names.iter().position(|t| same(t, name)) {
            self.names.remove(at);
        }
    }

    /// There are some, and the list its entity comes into knows of none of them.
    pub fn unnoted(&mut self) -> bool {
        self.noted = false;
        !self.names.is_empty()
    }

    /// Nothing is left to tell the list.
    #[inline]
    pub fn noted(&self) -> bool {
        self.noted || self.names.is_empty()
    }
}

impl Deref for Tags {
    type Target = [Arc<str>];
    fn deref(&self) -> &[Arc<str>] {
        &self.names
    }
}

impl From<Vec<Arc<str>>> for Tags {
    fn from(names: Vec<Arc<str>>) -> Tags {
        Tags { names, noted: false }
    }
}

impl<T: Into<Arc<str>>> FromIterator<T> for Tags {
    fn from_iter<I: IntoIterator<Item = T>>(names: I) -> Tags {
        names.into_iter().map(T::into).collect::<Vec<_>>().into()
    }
}

/// (Those of somebody else, whom no list knows by them.)
impl Clone for Tags {
    fn clone(&self) -> Tags {
        self.names.clone().into()
    }
}

/// Who has had which tag.
#[derive(Default)]
pub struct Tagged {
    places: FxHashMap<Arc<str>, usize>,
    tags: Vec<(Arc<str>, Ids)>,
    /// The one that was noted last: the next is often the same.
    last: usize,
    /// How many tags there may be before those that nobody has any more are forgotten.
    room: usize,
}

/// Ids going up. Some of them may be gone, or have lost the tag since.
#[derive(Default)]
struct Ids {
    list: Vec<i32>,
    /// How long the list may get before those are taken out.
    room: usize,
    /// They are to be taken out right away.
    thin: AtomicBool,
}

const FEW: usize = 16;
/// So many tags are kept whether somebody has them or not.
const KNOWN: usize = 512;

impl Tagged {
    /// Notes who has these tags. `has` tells whether somebody else has a tag still.
    pub fn note(&mut self, id: i32, tags: &mut Tags, has: impl Fn(i32, &str) -> bool) {
        tags.noted = true;
        // (Room for all of them first: what is noted of this one must not be forgotten for the next.)
        if self.tags.len() + tags.len() > self.room.max(KNOWN) {
            self.forget(&|i, tag| if i == id { tags.has(tag) } else { has(i, tag) });
            self.room = self.room.max(self.tags.len() + tags.len());
        }
        for t in &mut tags.names {
            self.add(id, t, &has);
            t.clone_from(&self.tags[self.last].0);
        }
    }

    /// The one copy of a tag's name.
    pub fn name(&mut self, tag: &str) -> Arc<str> {
        self.find(tag);
        self.tags[self.last].0.clone()
    }

    /// Makes `last` a tag's place.
    fn find(&mut self, tag: &str) {
        if self.tags.get(self.last).is_none_or(|t| !same(&t.0, tag)) {
            self.last = match self.places.get(tag) {
                Some(&at) => at,
                None => {
                    let name: Arc<str> = tag.into();
                    self.places.insert(name.clone(), self.tags.len());
                    self.tags.push((name, Ids::default()));
                    self.tags.len() - 1
                }
            };
        }
    }

    /// Notes that somebody has got a tag.
    pub fn add(&mut self, id: i32, tag: &str, has: &impl Fn(i32, &str) -> bool) {
        if self.tags.len() >= self.room.max(KNOWN) {
            self.forget(has);
        }
        self.find(tag);
        let ids = &mut self.tags[self.last].1;
        if ids.list.len() >= ids.room.max(FEW) || *ids.thin.get_mut() {
            ids.list.retain(|&i| has(i, tag));
            ids.room = ids.list.len() * 2;
            *ids.thin.get_mut() = false;
        }
        if ids.list.last().is_none_or(|&l| l < id) {
            ids.list.push(id);
        } else if let Err(i) = ids.list.binary_search(&id) {
            ids.list.insert(i, id);
        }
    }

    /// The same for many, whose ids go up. (Often it is a tag that they had a moment ago, so they are still in its list,
    /// one after the other.)
    pub fn add_all(&mut self, ids: &[i32], tag: &str, has: &impl Fn(i32, &str) -> bool) {
        let Some((&first, others)) = ids.split_first() else { return };
        self.add(first, tag, has);
        let list = &mut self.tags[self.last].1.list;
        let mut at = 0;
        for &id in others {
            if list.get(at) != Some(&id) {
                at += list[at..].partition_point(|&i| i < id);
                if list.get(at) != Some(&id) {
                    list.insert(at, id);
                }
            }
            at += 1;
        }
    }

    /// Forgets the tags nobody has: there are packs that give everything they make a tag of its own.
    fn forget(&mut self, has: &impl Fn(i32, &str) -> bool) {
        self.tags.retain(|(tag, ids)| ids.list.iter().any(|&i| has(i, tag)));
        self.places = self.tags.iter().enumerate().map(|(at, t)| (t.0.clone(), at)).collect();
        (self.last, self.room) = (0, self.tags.len() * 2);
    }

    /// The ids of all with a tag, going up, and of some who had it.
    pub fn with(&self, tag: &str) -> &[i32] {
        self.places.get(tag).map_or(&[], |&at| &self.tags[at].1.list)
    }

    /// So many of those that `with` gave had the tag. If most had not, they are taken out as soon
    /// as somebody gets it: a function that makes something and kills it again, over and over,
    /// does not look at all the dead of the tick each time.
    pub fn had(&self, tag: &str, those: usize) {
        if let Some(&at) = self.places.get(tag)
            && self.tags[at].1.list.len() > those * 2 + FEW / 4
        {
            self.tags[at].1.thin.store(true, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_tag_knows_who_has_it() {
        let have: RefCell<Vec<i32>> = RefCell::new(Vec::new());
        let has = |id: i32, tag: &str| tag == "x" && have.borrow().contains(&id);
        let mut all = Tagged::default();
        let mut one: Tags = ["x", "y"].into_iter().collect();
        have.borrow_mut().push(5);
        assert!(!one.noted());
        all.note(5, &mut one, has);
        // Those of somebody else are not known by that.
        let mut other = one.clone();
        assert!(one.noted() && !other.noted() && Tags::default().noted());
        assert_eq!((all.with("x"), all.with("y"), all.with("z")), (&[5][..], &[5][..], &[][..]));
        have.borrow_mut().push(3);
        all.note(3, &mut other, has);
        assert_eq!(all.with("x"), [3, 5]);
        // There is one copy of a name.
        assert!(Arc::ptr_eq(&one[0], &other[0]) && Arc::ptr_eq(&one[1], &all.name("y")));
        // Those that are gone do not pile up.
        for id in 10..10_000 {
            let mut t: Tags = ["x"].into_iter().collect();
            all.note(id, &mut t, has);
            assert!(all.with("x").len() <= FEW + 1);
        }
        assert_eq!(all.with("x")[..2], [3, 5]);
        // Not even where many had it at once.
        have.borrow_mut().extend(20_000..21_000);
        for id in 20_000..21_000 {
            all.note(id, &mut ["x"].into_iter().collect(), has);
        }
        have.borrow_mut().retain(|&id| id < 20_000);
        all.had("x", 2);
        all.note(21_000, &mut ["x"].into_iter().collect(), has);
        assert_eq!(all.with("x"), [3, 5, 21_000]);
    }

    #[test]
    fn many_get_a_tag_at_once() {
        let (mut all, mut each) = (Tagged::default(), Tagged::default());
        let has = |_: i32, _: &str| true;
        for ids in [&[][..], &[7], &[3, 5, 7, 9], &[3, 5, 7, 9], &[1, 4, 5, 10, 11], &[11, 12], &[0, 12, 13]] {
            all.add_all(ids, "x", &has);
            ids.iter().for_each(|&id| each.add(id, "x", &has));
            assert_eq!(all.with("x"), each.with("x"), "{ids:?}");
        }
        assert_eq!(all.with("x"), [0, 1, 3, 4, 5, 7, 9, 10, 11, 12, 13]);
    }

    #[test]
    fn tags_nobody_has_are_forgotten() {
        let mut all = Tagged::default();
        for id in 0..10_000 {
            // Everybody has two or three of their own, and only every hundredth keeps them. (Whoever is
            // being noted lent its tags for that.)
            let has = |i: i32, tag: &str| i != id && i % 100 == 0 && tag.ends_with(&format!(".{i}"));
            let mut own: Tags = ["a", "b", "c"][..2 + id as usize % 3 / 2].iter().map(|t| format!("{t}.{id}")).collect();
            all.note(id, &mut own, has);
            assert!(all.tags.len() <= KNOWN + 3 && all.places.len() == all.tags.len());
            assert!(own.iter().all(|t| all.with(t) == [id]), "{id}");
        }
        assert!((0..100).all(|i| all.with(&format!("a.{}", i * 100)) == [i * 100]));
    }
}
