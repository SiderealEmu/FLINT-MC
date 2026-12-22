//! The entity ids a client was shown, packed in order. Every movement update of a tick is
//! checked against them for every connection, so the check has to stay inside a few cache
//! lines; ids mostly come in rising order both here and in the updates.

#[derive(Debug, Default)]
pub(super) struct Ids(Vec<i32>);

impl Ids {
    pub fn contains(&self, id: &i32) -> bool {
        self.0.binary_search(id).is_ok()
    }

    /// False if it was there already.
    pub fn insert(&mut self, id: i32) -> bool {
        if self.0.last().is_none_or(|&l| l < id) {
            self.0.push(id);
            return true;
        }
        match self.0.binary_search(&id) {
            Ok(_) => false,
            Err(i) => {
                self.0.insert(i, id);
                true
            }
        }
    }

    /// Whether it was there.
    pub fn remove(&mut self, id: &i32) -> bool {
        match self.0.binary_search(id) {
            Ok(i) => {
                self.0.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = &i32> {
        self.0.iter()
    }

    /// Checks many ids; quickest for ids in rising order.
    pub fn walk(&self) -> impl FnMut(i32) -> bool + '_ {
        let mut at = 0;
        move |id| {
            for _ in 0..2 {
                match self.0.get(at) {
                    Some(&here) if here == id => return true,
                    Some(&here) if here < id => at += 1,
                    _ => break,
                }
            }
            match self.0.binary_search(&id) {
                Ok(i) => {
                    at = i;
                    true
                }
                Err(i) => {
                    at = i;
                    false
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_match_a_set() {
        let mut rng = fastrand::Rng::with_seed(7);
        for _ in 0..200 {
            let (mut ids, mut set) = (Ids::default(), std::collections::BTreeSet::new());
            for _ in 0..rng.usize(0..80) {
                let id = rng.i32(-5..60);
                if rng.u8(0..3) == 0 {
                    assert_eq!(ids.remove(&id), set.remove(&id));
                } else {
                    assert_eq!(ids.insert(id), set.insert(id));
                }
            }
            assert!(ids.iter().eq(set.iter()));
            // In rising order with repeats, and in any order.
            let mut asked: Vec<i32> = (0..100).map(|_| rng.i32(-8..64)).collect();
            for sorted in [false, true] {
                if sorted {
                    asked.sort_unstable();
                }
                let mut known = ids.walk();
                for &id in &asked {
                    assert_eq!(known(id), set.contains(&id), "{id} in {set:?}");
                    assert_eq!(ids.contains(&id), set.contains(&id));
                }
            }
        }
    }
}
