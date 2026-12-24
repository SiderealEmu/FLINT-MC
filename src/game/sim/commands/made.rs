//! The commands made of macro functions, kept by the values they were made for. Vanilla keeps
//! the last 8 of each function, so a pack that goes through a longer list in every round reads
//! every line anew each time. Here a function gets twice the room when it is called with values
//! whose commands it has just given up, and one that never sees a value twice stays small.

use super::functions::Body;
use rustc_hash::{FxHashMap, FxHasher};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// How many each function keeps at first, and at most.
const USUAL: usize = 8;
const MOST: usize = 256;
/// How many lines may be kept because functions got more room.
const LINES: usize = 8192;

struct Kept {
    hash: u64,
    values: Vec<String>,
    /// When it was last asked for.
    used: u64,
    body: Body,
}

struct Of {
    kept: Vec<Kept>,
    /// The one made or used last.
    last: usize,
    room: usize,
    uses: u64,
    /// The hashes of values whose commands were given up, the last at the end.
    gone: VecDeque<u64>,
}

#[derive(Default)]
pub(super) struct Macros {
    of: FxHashMap<Arc<str>, Of>,
    /// Lines there is room for beyond the usual.
    extra: usize,
}

fn hash_of(values: &[String]) -> u64 {
    let mut h = FxHasher::default();
    values.hash(&mut h);
    h.finish()
}

impl Macros {
    /// What was made of this function for these values, if it is still here.
    pub fn find(&mut self, id: &str, values: &[String]) -> Option<Body> {
        let of = self.of.get_mut(id)?;
        let hash = hash_of(values);
        let at = of.kept.iter().position(|k| k.hash == hash && k.values == values)?;
        of.uses += 1;
        (of.last, of.kept[at].used) = (at, of.uses);
        Some(of.kept[at].body.clone())
    }

    /// What was made or used last of this function, and for which values.
    pub fn last(&self, id: &str) -> Option<(&[String], &Body)> {
        let of = self.of.get(id)?;
        of.kept.get(of.last).map(|k| (&k.values[..], &k.body))
    }

    pub fn keep(&mut self, id: &Arc<str>, values: Vec<String>, body: Body) {
        let of = self.of.entry(id.clone()).or_insert_with(|| Of { kept: Vec::new(), last: 0, room: USUAL, uses: 0, gone: VecDeque::new() });
        let hash = hash_of(&values);
        if let Some(at) = of.gone.iter().rposition(|h| *h == hash) {
            of.gone.remove(at);
            let more = of.room * body.len();
            if of.room < MOST && self.extra + more <= LINES {
                self.extra += more;
                of.room *= 2;
            }
        }
        of.uses += 1;
        let new = Kept { hash, values, used: of.uses, body };
        if of.kept.len() < of.room {
            of.last = of.kept.len();
            of.kept.push(new);
            return;
        }
        of.last = (0..of.kept.len()).min_by_key(|&i| of.kept[i].used).unwrap_or(0);
        let old = std::mem::replace(&mut of.kept[of.last], new);
        if of.gone.len() >= MOST {
            of.gone.pop_front();
        }
        of.gone.push_back(old.hash);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::commands::functions::Commands;

    #[test]
    fn room_grows_for_values_that_come_back() {
        let mut m = Macros::default();
        let id: Arc<str> = "a:b".into();
        let mut round = |name: &str, n: usize| {
            let mut made = 0;
            for i in 0..n {
                let values = vec![format!("{name}{i}")];
                if m.find(&id, &values).is_none() {
                    made += 1;
                    m.keep(&id, values, Arc::new(Commands::new(id.clone(), Vec::new(), None)));
                }
                assert_eq!(m.last(&id).unwrap().0, [format!("{name}{i}")]);
            }
            (made, m.of[&id].room)
        };
        // Values that never come back get no more room than vanilla gives them.
        assert_eq!(round("once", 1000), (1000, 8));
        // A hundred in a row: all are made in the first round, and again in the second, for
        // which there was no room yet.
        assert_eq!(round("row", 100), (100, 8));
        assert_eq!(round("row", 100).1, 128);
        assert_eq!(round("row", 100), (0, 128));
        // Too many to be kept.
        assert_eq!(round("many", 400), (400, 128));
        assert_eq!(round("many", 400), (400, 128));
    }
}
