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

/// The tags of an entity.
#[derive(Debug, Default)]
pub struct Tags {
    names: Vec<String>,
    /// The list its entity is in knows of all of them.
    noted: bool,
}

impl Tags {
    pub const NONE: &'static Tags = &Tags { names: Vec::new(), noted: true };

    /// To change them.
    pub fn names_mut(&mut self) -> &mut Vec<String> {
        self.noted = false;
        &mut self.names
    }

    /// One more. Whether the list knows of the others: then it has to hear only of this one
    /// (`Tagged::add`).
    pub fn push(&mut self, name: &str) -> bool {
        self.noted = self.noted();
        self.names.push(name.to_string());
        self.noted
    }

    /// One less, which is nothing to tell the list.
    pub fn take_away(&mut self, name: &str) {
        self.names.retain(|t| t != name);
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
    type Target = [String];
    fn deref(&self) -> &[String] {
        &self.names
    }
}

impl From<Vec<String>> for Tags {
    fn from(names: Vec<String>) -> Tags {
        Tags { names, noted: false }
    }
}

impl FromIterator<String> for Tags {
    fn from_iter<I: IntoIterator<Item = String>>(names: I) -> Tags {
        names.into_iter().collect::<Vec<_>>().into()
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

impl Tagged {
    /// Notes who has these tags. `has` tells whether somebody has a tag still.
    pub fn note(&mut self, id: i32, tags: &mut Tags, has: impl Fn(i32, &str) -> bool) {
        tags.noted = true;
        for t in &tags.names {
            self.add(id, t, &has);
        }
    }

    /// Notes that somebody has got a tag.
    pub fn add(&mut self, id: i32, tag: &str, has: &impl Fn(i32, &str) -> bool) {
        if self.tags.get(self.last).is_none_or(|t| &*t.0 != tag) {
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
        let mut one: Tags = vec!["x".to_string(), "y".to_string()].into();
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
        // Those that are gone do not pile up.
        for id in 10..10_000 {
            let mut t: Tags = vec!["x".to_string()].into();
            all.note(id, &mut t, has);
            assert!(all.with("x").len() <= FEW + 1);
        }
        assert_eq!(all.with("x")[..2], [3, 5]);
        // Not even where many had it at once.
        have.borrow_mut().extend(20_000..21_000);
        for id in 20_000..21_000 {
            all.note(id, &mut vec!["x".to_string()].into(), has);
        }
        have.borrow_mut().retain(|&id| id < 20_000);
        all.had("x", 2);
        all.note(21_000, &mut vec!["x".to_string()].into(), has);
        assert_eq!(all.with("x"), [3, 5, 21_000]);
    }
}
