//! The entity ids a client was shown, packed in order. Every movement update of a tick is
//! checked against them for every connection, so the check has to stay inside a few cache
//! lines; ids mostly come in rising order both here and in the updates.

use super::Play;
use crate::game::mob::track::{MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{meta, ser};
use crate::java::packets::cb;
use crate::net::buf::Put;
use rustc_hash::FxHashMap;
use std::time::{Duration, Instant};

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

/// The displays that the client has the body of another one for (`mob::decor::stand_in`): what they are
/// called in the game, and what the client calls them.
#[derive(Debug, Default)]
pub(super) struct Bodies {
    of: FxHashMap<i32, i32>,
    /// Those nobody sees now: what the one that went was called in the game, what the client calls it,
    /// and since when.
    waiting: Vec<(i32, i32, Instant)>,
}

/// After this long a body that waits is taken away. (The game gives none away that waits that long, `WAIT`.)
const WAITS: Duration = Duration::from_millis(2500);
/// The most that wait.
const MANY: usize = 512;

impl Bodies {
    /// What the client calls it.
    pub fn of(&self, id: i32) -> i32 {
        if self.of.is_empty() { id } else { self.of.get(&id).copied().unwrap_or(id) }
    }

    /// It is gone. What the client called it.
    pub fn take(&mut self, id: i32) -> i32 {
        if self.of.is_empty() { id } else { self.of.remove(&id).unwrap_or(id) }
    }

    pub fn clear(&mut self) {
        self.of.clear();
        self.waiting.clear();
    }

    /// Those that wait, by what the client calls them.
    pub fn waiting(&self) -> impl Iterator<Item = i32> {
        self.waiting.iter().map(|w| w.1)
    }

    pub fn has(&self, id: i32) -> bool {
        !self.of.is_empty() && self.of.contains_key(&id)
    }
}

impl Play {
    /// Whether the client can have one display stand in for another. (Older ones would draw it on its way
    /// there. And what a client that gets less is told late is not known here.)
    fn lets_stand_in(&self) -> bool {
        self.c.wr.older.is_none() && self.tune.full_detail()
    }

    /// Whether the client has somebody gone whose body this display can have (`mob::decor::stand_in`): it
    /// is put where the display is.
    pub(super) fn stands_in(&mut self, m: &MobSpawn) -> bool {
        let Some((from, at)) = m.instead else { return false };
        let waits = self.bodies.waiting.iter().position(|w| w.0 == from);
        let id = match waits {
            Some(i) => self.bodies.waiting.remove(i).1,
            None if self.lets_stand_in() && !self.tune.throttle.holds(from) && self.mobs.remove(&from) => self.bodies.take(from),
            None => return false,
        };
        self.bodies.of.insert(m.id, id);
        let (yaw, pitch) = (m.yaw, m.pitch);
        let way = MobUpdate::Move { id, ty: m.ty, from: at, to: m.pos, pos: true, rot: false, sync: false, near: false, yaw, pitch, head_yaw: 0.0, on_ground: m.on_ground, path: Default::default() };
        if let Some((pid, body)) = crate::java::mobs::update(&way) {
            self.c.send(pid, |b| b.extend_from_slice(&body));
        }
        if waits.is_some() {
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                crate::java::mobs::entity_data(b, id, &m.data, 1 << meta::DISPLAY_VIEW_RANGE);
            });
        }
        true
    }

    /// These go, but others may soon take over from them: until then nobody sees them.
    pub(super) fn let_wait(&mut self, list: &[i32]) {
        if !self.lets_stand_in() {
            return;
        }
        let now = Instant::now();
        for &id in list {
            if self.bodies.waiting.len() >= MANY || self.tune.throttle.holds(id) || !self.mobs.remove(&id) {
                continue;
            }
            let body = self.bodies.take(id);
            self.bodies.waiting.push((id, body, now));
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(body);
                b.u8(meta::DISPLAY_VIEW_RANGE);
                b.var(ser::FLOAT as i32);
                b.f32_be(0.0);
                b.u8(0xff);
            });
        }
    }

    /// Nobody took over from those that have waited long enough.
    pub(super) fn send_away(&mut self) {
        // (In the order they came, but for those that left from among them.)
        if self.bodies.waiting.first().is_none_or(|w| w.2.elapsed() < WAITS) {
            return;
        }
        let gone: Vec<i32> = self.bodies.waiting.extract_if(.., |w| w.2.elapsed() >= WAITS).map(|w| w.1).collect();
        self.forget_entities(gone);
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
