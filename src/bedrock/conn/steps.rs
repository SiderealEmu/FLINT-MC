//! Blocks that move: block displays, and the blocks of moving structures.
//!
//! Bedrock draws them as falling blocks, and its game lets those fall unless they are told to
//! have no will of their own (`NO_AI`). One that has none stays where it came, whatever moves
//! the server sends for it. So a block that moved comes anew where it is now, and the old one
//! goes once the client has drawn the new one. The two have numbers of their own
//! (`mobs::actor`), and what belongs together (the blocks of a structure) goes together: in
//! steps, at most every few ticks, and once more where it comes to rest.
//!
//! The blocks of a structure that moves are held up by something that does glide, if anything
//! can hold them (`mobs::hold_piece`): these take no steps.

use super::super::mobs::{self, Lag};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(50);
/// The least time between two steps.
const EVERY: Duration = TICK.saturating_mul(4);
/// How many blocks may come anew each tick: large structures go in fewer, longer steps.
const PER_TICK: u32 = 100;
/// What has not moved for so long has come to rest.
const REST: Duration = TICK.saturating_mul(3);
/// A client draws a new falling block some frames after it came: so long the old one stays.
/// (Less than `EVERY`, for its number is the next one's.)
const OVERLAP: Duration = TICK.saturating_mul(3);

#[derive(Default)]
pub(super) struct Steps {
    groups: BTreeMap<i32, Group>,
    /// Actors that were replaced, and when they go.
    old: Vec<(Instant, i32)>,
}

struct Group {
    /// When it may step again, and when it last moved.
    next: Instant,
    moved: Instant,
    /// The blocks that are not drawn where they are, and whether one is far off.
    behind: BTreeSet<i32>,
    far: bool,
}

impl Steps {
    /// A block was told to be elsewhere, or to be another one.
    pub fn moved(&mut self, group: i32, id: i32, lag: Lag, now: Instant) {
        let g = self.groups.entry(group).or_insert(Group { next: now, moved: now, behind: BTreeSet::new(), far: false });
        g.moved = now;
        if lag == Lag::None {
            g.behind.remove(&id);
        } else {
            g.behind.insert(id);
            g.far |= lag == Lag::Far;
        }
    }

    /// The blocks that come anew now.
    pub fn due(&mut self, now: Instant) -> Vec<i32> {
        let mut out = Vec::new();
        self.groups.retain(|_, g| {
            if now < g.next {
                return true;
            }
            if g.behind.is_empty() {
                return false;
            }
            if g.far || now >= g.moved + REST {
                g.next = now + EVERY.max(TICK * (g.behind.len() as u32 / PER_TICK));
                g.far = false;
                out.extend(std::mem::take(&mut g.behind));
            }
            true
        });
        out
    }

    /// When there is something to do next.
    pub fn deadline(&self) -> Option<Instant> {
        let group = |g: &Group| (!g.behind.is_empty()).then(|| if g.far { g.next } else { g.next.max(g.moved + REST) });
        self.groups.values().filter_map(group).chain(self.old.iter().map(|o| o.0)).min()
    }

    /// An actor whose block has another one now.
    pub fn replaced(&mut self, actor: i32, now: Instant) {
        self.old.push((now + OVERLAP, actor));
    }

    /// The replaced actors whose time has come.
    pub fn gone(&mut self, now: Instant) -> Vec<i32> {
        if self.old.is_empty() {
            return Vec::new();
        }
        self.old.extract_if(.., |o| o.0 <= now).map(|o| o.1).collect()
    }

    /// An entity's block is no more: what is left of it goes at once.
    pub fn forget(&mut self, id: i32) -> Vec<i32> {
        self.groups.values_mut().for_each(|g| {
            g.behind.remove(&id);
        });
        self.old.extract_if(.., |o| mobs::same_block(o.1, id)).map(|o| o.1).collect()
    }

    /// Everything goes: the actors still to take away.
    pub fn clear(&mut self) -> Vec<i32> {
        self.groups.clear();
        std::mem::take(&mut self.old).into_iter().map(|o| o.1).collect()
    }

    /// The replaced actors a client still has.
    pub fn left(&self) -> impl Iterator<Item = i32> {
        self.old.iter().map(|o| o.1)
    }
}

impl super::Conn {
    /// Blocks that moved come anew where they are now.
    pub(super) fn steps_turn(&mut self) {
        let now = Instant::now();
        if self.steps.deadline().is_none_or(|d| d > now) {
            return;
        }
        for actor in self.steps.gone(now) {
            self.send_all([mobs::remove(actor)]);
        }
        for id in self.steps.due(now) {
            let Some(shown) = self.mobs.get_mut(&id) else { continue };
            let Some((old, body)) = mobs::step(id, shown) else { continue };
            // (The new actor may have the number of one that is still to go.)
            for actor in self.steps.forget(id) {
                self.send_all([mobs::remove(actor)]);
            }
            self.steps.replaced(old, now);
            self.send_all(body);
            // Who sat on the old one sits on the new one.
            if self.linked.remove(&id).is_some() {
                self.sync_links(id);
            }
        }
    }

    pub(super) fn steps_deadline(&self) -> Option<Instant> {
        self.steps.deadline()
    }

    /// A mob was told of something: if it is a block that is not drawn where it is, it has a
    /// step to take.
    pub(super) fn note_step(&mut self, id: i32) {
        // Something holds it from now on, and it needs no more steps.
        if let Some(old) = self.mobs.get_mut(&id).and_then(|shown| shown.replaced.take()) {
            let now = Instant::now();
            let left = self.steps.forget(id);
            self.send_all(left.into_iter().map(mobs::remove));
            self.steps.replaced(old, now);
            self.replays.push((now + super::REPLAY, id));
        }
        if let Some((group, lag)) = self.mobs.get(&id).and_then(mobs::lags) {
            self.steps.moved(group, id, lag, Instant::now());
        }
    }

    /// The entity an actor of this client shows.
    pub(super) fn entity_of(&self, actor: i32) -> i32 {
        let entity = mobs::block_of(actor);
        if entity != actor && !self.mobs.contains_key(&actor) && self.mobs.contains_key(&entity) { entity } else { actor }
    }

    pub(super) fn send_all(&mut self, list: impl IntoIterator<Item = (u32, Vec<u8>)>) {
        for (pid, body) in list {
            self.send(pid, |b| b.extend_from_slice(&body));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_go_together_in_steps() {
        let start = Instant::now();
        let at = |t: u32| start + TICK * t;
        let mut s = Steps::default();
        s.moved(7, 8, Lag::Far, at(0));
        s.moved(7, 9, Lag::Near, at(0));
        assert_eq!(s.due(at(0)), [8, 9], "at once, and all of them");
        s.moved(7, 8, Lag::Far, at(1));
        assert!(s.due(at(3)).is_empty(), "not too often");
        assert_eq!(s.due(at(4)), [8]);
        s.moved(7, 9, Lag::Near, at(8));
        assert!(s.due(at(9)).is_empty(), "not for a little");
        assert_eq!(s.deadline(), Some(at(11)));
        assert_eq!(s.due(at(11)), [9], "but where it comes to rest");
        s.moved(7, 9, Lag::Near, at(16));
        s.moved(7, 9, Lag::None, at(17));
        assert!(s.deadline().is_none() && s.due(at(30)).is_empty() && s.groups.is_empty(), "it went back");
        (0..1000).for_each(|n| s.moved(1, n, Lag::Far, at(40)));
        assert_eq!(s.due(at(40)).len(), 1000);
        s.moved(1, 5, Lag::Far, at(41));
        assert!(s.due(at(49)).is_empty() && s.due(at(50)) == [5], "large ones less often");
    }

    #[test]
    fn the_old_block_stays_until_the_new_one_is_drawn() {
        let start = Instant::now();
        let mut s = Steps::default();
        s.replaced(8, start);
        assert!(s.gone(start + TICK * 2).is_empty());
        assert_eq!(s.gone(start + TICK * 3), [8]);
        s.replaced(8, start);
        s.replaced(9, start);
        assert_eq!(s.deadline(), Some(start + OVERLAP));
        assert_eq!(s.forget(8), [8]);
        assert_eq!(s.clear(), [9]);
        assert!(OVERLAP < EVERY);
    }
}
