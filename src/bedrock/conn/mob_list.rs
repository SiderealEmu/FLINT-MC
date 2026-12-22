//! The mobs a Bedrock client shows, in the order of their ids. Every movement of a tick is
//! looked up here for every client; the updates mostly come in rising order too, so the next
//! one is nearly always the next entry.

use crate::bedrock::mobs::Shown;

#[derive(Default)]
pub(super) struct Mobs {
    ids: Vec<i32>,
    list: Vec<Box<Shown>>,
}

impl Mobs {
    pub fn contains_key(&self, id: &i32) -> bool {
        self.ids.binary_search(id).is_ok()
    }

    pub fn get(&self, id: &i32) -> Option<&Shown> {
        self.ids.binary_search(id).ok().map(|i| &*self.list[i])
    }

    pub fn get_mut(&mut self, id: &i32) -> Option<&mut Shown> {
        self.ids.binary_search(id).ok().map(|i| &mut *self.list[i])
    }

    /// As `get_mut`, for one id after the other: `at` is where the last one was.
    pub fn next_mut(&mut self, id: i32, at: &mut usize) -> Option<&mut Shown> {
        for _ in 0..2 {
            match self.ids.get(*at) {
                Some(&here) if here == id => return Some(&mut self.list[*at]),
                Some(&here) if here < id => *at += 1,
                _ => break,
            }
        }
        match self.ids.binary_search(&id) {
            Ok(i) => {
                *at = i;
                Some(&mut self.list[i])
            }
            Err(i) => {
                *at = i;
                None
            }
        }
    }

    pub fn insert(&mut self, id: i32, shown: Shown) {
        match self.ids.binary_search(&id) {
            Ok(i) => *self.list[i] = shown,
            Err(i) => {
                self.ids.insert(i, id);
                self.list.insert(i, Box::new(shown));
            }
        }
    }

    pub fn remove(&mut self, id: &i32) -> Option<Box<Shown>> {
        let i = self.ids.binary_search(id).ok()?;
        self.ids.remove(i);
        Some(self.list.remove(i))
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, &Shown)> {
        self.ids.iter().copied().zip(self.list.iter().map(|m| &**m))
    }
}
