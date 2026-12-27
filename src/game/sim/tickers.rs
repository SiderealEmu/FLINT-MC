//! The working block entities of a level in the order of their turns, and which of them have
//! anything to do. A hopper that waits after moving an item sleeps until the wait is over; a
//! hopper, furnace or brewing stand that found nothing to do sleeps until something it looked
//! at changes. So a storage hall at rest costs nothing, however large it is: what changes looks
//! for who sleeps beside it, instead of each sleeper asking every tick whether anything has.
//!
//! Waking one for nothing does no harm (its turn finds nothing to do, as vanilla's does).

use super::areas::{Deal, Levels};
use crate::world::ChunkPos;
use crate::world::border::Edges;
use rustc_hash::FxHashMap;
use std::ops::Deref;

type P = [i32; 3];

/// How many places a sleeper watches at most: itself, and both halves of two double chests.
pub(super) const WATCHED: usize = 5;
/// Nobody (a link's end, a head without a list).
const NONE: u32 = u32::MAX;
/// How far ahead turns are planned.
const AHEAD: u64 = 64;
/// Every so many rounds the next 64 machines have a turn whether woken or not: whatever changed
/// without anybody saying so does not stay unseen for good.
const SWEEP: u64 = 4;

/// Whose turn it is outside a round: all had theirs.
const OVER: i64 = i64::MAX;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sleep {
    Awake,
    /// Until its turn in this round.
    Until(u64),
    /// The same, or until something it watches changes.
    Beside(u64),
    /// Until something it watches changes.
    Rest { items: bool, vehicles: bool },
}

/// The places a machine has slept beside, each a link in the list of all who watch that place.
struct Watch {
    at: [P; WATCHED],
    next: [u32; WATCHED],
    n: u8,
}

struct Slot {
    pos: P,
    /// Its place in the order of turns.
    at: u32,
    sleep: Sleep,
    watch: Option<Box<Watch>>,
}

/// Why a machine has nothing to do: as long as nothing here changes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rest {
    pub seen: [P; WATCHED],
    pub n: usize,
    /// An item that comes to lie on it would count.
    pub items: bool,
    /// The chest of a vehicle that comes to stand in one of these blocks would count.
    pub vehicles: bool,
}

impl Rest {
    pub fn beside(pos: P) -> Rest {
        Rest { seen: [pos; WATCHED], n: 1, items: false, vehicles: false }
    }

    pub fn saw(&mut self, pos: P) {
        if !self.seen[..self.n].contains(&pos) {
            self.seen[self.n] = pos;
            self.n += 1;
        }
    }
}

#[derive(Default)]
pub(super) struct Tickers {
    /// Their blocks, in the order of their turns, and the slot of each.
    list: Vec<P>,
    order: Vec<u32>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    ids: FxHashMap<P, u32>,
    /// A bit for each place in the order: it has a turn.
    awake: Vec<u64>,
    /// The first link of the list of those that watch a place (slot * 8 + which of its places).
    watchers: FxHashMap<P, u32>,
    /// Who has a turn in one of the next rounds.
    due: Vec<Vec<u32>>,
    round: u64,
    /// Whose turn it is in this round.
    turn: Turn,
    border: Option<Edges>,
    /// What the list was made of (`Sim::refresh_tickers`): the chunks, and how many listeners there were.
    pub made_of: (Vec<ChunkPos>, usize),
    /// The entities of a chunk have come: those of its machines that waited for them may go on.
    pub more_there: bool,
    /// The recipes there were in the last round.
    recipes: usize,
    /// Everyone has a turn in every round, as in vanilla: to compare with.
    #[cfg(test)]
    pub nobody_sleeps: bool,
    /// How many rest that an item, or a vehicle, would wake.
    bowls: u32,
    berths: u32,
    /// How many places somebody has watched and does not any more.
    left: usize,
}

struct Turn(i64);

impl Default for Turn {
    fn default() -> Turn {
        Turn(OVER)
    }
}

impl Deref for Tickers {
    type Target = [P];

    fn deref(&self) -> &[P] {
        &self.list
    }
}

impl Tickers {
    /// These have turns from now on, in this order. Those that stay sleep on.
    pub fn set(&mut self, list: Vec<P>) {
        let mut stays = vec![false; self.slots.len()];
        let called: Vec<u32> = self.order.iter().enumerate().filter(|(at, _)| self.awake[at / 64] >> (at % 64) & 1 != 0).map(|(_, &id)| id).collect();
        let mut order = Vec::with_capacity(list.len());
        for (at, &pos) in list.iter().enumerate() {
            let id = match self.ids.get(&pos) {
                Some(&id) => id,
                None => self.add(pos),
            };
            if let Some(s) = stays.get_mut(id as usize) {
                *s = true;
            }
            self.slots[id as usize].at = at as u32;
            order.push(id);
        }
        for id in std::mem::replace(&mut self.order, order) {
            if !stays[id as usize] {
                self.drop_slot(id);
            }
        }
        self.list = list;
        self.awake.clear();
        self.awake.resize(self.list.len().div_ceil(64), 0);
        // Those that were to have a turn, and the new ones.
        for id in called {
            self.call(id);
        }
        for (at, &id) in self.order.iter().enumerate() {
            if self.slots[id as usize].sleep == Sleep::Awake {
                self.awake[at / 64] |= 1 << (at % 64);
            }
        }
    }

    /// Those on land that others have now have their turns with them. (All awake, and last in line
    /// until `Sim::refresh_tickers` looks at them.)
    pub fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        let mut stay = self.list.clone();
        let mut gone = Vec::new();
        stay.retain(|p| deal.at(*p).map(|a| gone.push((a, *p))).is_none());
        if gone.is_empty() {
            return;
        }
        self.set(stay);
        gone.sort_by_key(|g| g.0);
        for some in gone.chunk_by(|a, b| a.0 == b.0) {
            let t = &mut to[some[0].0].as_mut().expect("it is here").tickers;
            let mut list = t.list.clone();
            list.extend(some.iter().map(|g| g.1));
            t.set(list);
        }
    }

    /// One more, last in line (the world of a test has nobody for them to be near).
    #[cfg(test)]
    pub fn push(&mut self, pos: P) {
        self.made_of = (Vec::new(), usize::MAX);
        let mut list = self.list.clone();
        list.push(pos);
        self.set(list);
    }

    fn add(&mut self, pos: P) -> u32 {
        let slot = Slot { pos, at: 0, sleep: Sleep::Awake, watch: None };
        let id = match self.free.pop() {
            Some(id) => {
                self.slots[id as usize] = slot;
                id
            }
            None => {
                self.slots.push(slot);
                self.slots.len() as u32 - 1
            }
        };
        self.ids.insert(pos, id);
        id
    }

    fn drop_slot(&mut self, id: u32) {
        self.rouse(id);
        self.unwatch(id);
        self.ids.remove(&self.slots[id as usize].pos);
        self.free.push(id);
    }

    pub fn has(&self, pos: &P) -> bool {
        self.ids.contains_key(pos)
    }

    /// Whether there are other recipes than when this was asked last: nobody can know then what
    /// there is to do.
    pub fn other_recipes(&mut self) -> bool {
        let now = std::ptr::from_ref(crate::game::recipe::recipes()).addr();
        let others = std::mem::replace(&mut self.recipes, now) != now;
        #[cfg(test)]
        let others = others || self.nobody_sleeps;
        others
    }

    /// The rounds have the same numbers as those of another level.
    pub fn same_rounds(&mut self, other: &Tickers) {
        self.round = other.round;
    }

    /// A round begins. Returns whether the border is another one than in the last round.
    pub fn begin(&mut self, border: Edges) -> bool {
        self.round += 1;
        self.turn = Turn(-1);
        self.due.resize_with(AHEAD as usize, Vec::new);
        let mut due = std::mem::take(&mut self.due[(self.round % AHEAD) as usize]);
        for id in due.drain(..) {
            // (Somebody may have woken it since, or its slot is another's now.)
            if let Sleep::Until(r) | Sleep::Beside(r) = self.slots[id as usize].sleep
                && r == self.round
            {
                self.call(id);
            }
        }
        self.due[(self.round % AHEAD) as usize] = due;
        if self.round % SWEEP == 0 && !self.awake.is_empty() {
            let w = (self.round / SWEEP) as usize % self.awake.len();
            let n = self.list.len() - w * 64;
            self.awake[w] |= if n < 64 { (1 << n) - 1 } else { u64::MAX };
        }
        self.border.replace(border).is_some_and(|b| b != border)
    }

    /// The next one from a place in the order on that has a turn.
    pub fn next(&self, from: usize) -> Option<usize> {
        let mut w = from / 64;
        let mut bits = *self.awake.get(w)? & (u64::MAX << (from % 64));
        while bits == 0 {
            w += 1;
            bits = *self.awake.get(w)?;
        }
        Some(w * 64 + bits.trailing_zeros() as usize)
    }

    /// Its turn begins: it is awake.
    pub fn turn(&mut self, at: usize) {
        self.turn = Turn(at as i64);
        self.rouse(self.order[at]);
    }

    pub fn end(&mut self) {
        self.turn = Turn(OVER);
    }

    pub fn round(&self) -> u64 {
        self.round
    }

    /// The round in which a machine had its last turn, asleep or not.
    pub fn last_turn(&self, pos: &P) -> Option<u64> {
        let at = self.slots[*self.ids.get(pos)? as usize].at;
        Some(if at as i64 <= self.turn.0 { self.round } else { self.round - 1 })
    }

    /// It has a turn in this round if that is still to come, or else in the next.
    pub fn wake(&mut self, pos: &P) {
        if let Some(&id) = self.ids.get(pos) {
            self.rouse(id);
        }
    }

    fn call(&mut self, id: u32) {
        // (Its slot may have been let go since.)
        let at = self.slots[id as usize].at as usize;
        if self.order.get(at) == Some(&id) {
            self.awake[at / 64] |= 1 << (at % 64);
        }
    }

    fn rouse(&mut self, id: u32) {
        let s = &mut self.slots[id as usize];
        if let Sleep::Rest { items, vehicles } = s.sleep {
            self.bowls -= items as u32;
            self.berths -= vehicles as u32;
        }
        s.sleep = Sleep::Awake;
        self.call(id);
    }

    /// Everyone who rests or waits, to be woken.
    pub fn sleepers(&self) -> Vec<P> {
        self.order.iter().map(|&id| &self.slots[id as usize]).filter(|s| s.sleep != Sleep::Awake).map(|s| s.pos).collect()
    }

    /// The machine whose turn it is has nothing to do for so many rounds.
    pub fn wait(&mut self, rounds: i32) {
        self.sleeps_until(rounds, Sleep::Until);
    }

    /// The same as long as nothing changes that it watches (see `rest`; items and vehicles do not count).
    pub fn wait_beside(&mut self, rounds: i32, r: &Rest) {
        self.watch(self.order[self.turn.0 as usize], r);
        self.sleeps_until(rounds, Sleep::Beside);
    }

    fn sleeps_until(&mut self, rounds: i32, how: impl Fn(u64) -> Sleep) {
        let id = self.order[self.turn.0 as usize];
        let until = self.round + (rounds as u64).min(AHEAD - 1);
        self.slots[id as usize].sleep = how(until);
        self.due[(until % AHEAD) as usize].push(id);
        self.lie_down();
    }

    /// The machine whose turn it is has nothing to do until something changes. (The world tells
    /// of the blocks it watches, the containers of theirs: whoever calls this asks them to.)
    pub fn rest(&mut self, r: &Rest) {
        let id = self.order[self.turn.0 as usize];
        self.watch(id, r);
        self.bowls += r.items as u32;
        self.berths += r.vehicles as u32;
        self.slots[id as usize].sleep = Sleep::Rest { items: r.items, vehicles: r.vehicles };
        self.lie_down();
    }

    fn watch(&mut self, id: u32, r: &Rest) {
        let seen = &r.seen[..r.n];
        if self.slots[id as usize].watch.as_ref().is_none_or(|w| w.at[..w.n as usize] != *seen) {
            self.unwatch(id);
            let mut w = Watch { at: r.seen, next: [NONE; WATCHED], n: r.n as u8 };
            for (k, &p) in seen.iter().enumerate() {
                w.next[k] = self.watchers.insert(p, id << 3 | k as u32).unwrap_or(NONE);
            }
            self.slots[id as usize].watch = Some(Box::new(w));
        }
    }

    fn lie_down(&mut self) {
        let at = self.turn.0 as usize;
        self.awake[at / 64] &= !(1 << (at % 64));
    }

    fn unwatch(&mut self, id: u32) {
        let Some(w) = self.slots[id as usize].watch.take() else { return };
        self.left += w.n as usize;
        for k in 0..w.n as usize {
            let me = id << 3 | k as u32;
            let head = self.watchers[&w.at[k]];
            if head == me {
                match w.next[k] {
                    NONE => self.watchers.remove(&w.at[k]),
                    next => self.watchers.insert(w.at[k], next),
                };
                continue;
            }
            let mut link = head;
            while link != NONE {
                let Some(o) = self.slots[(link >> 3) as usize].watch.as_mut() else { break };
                let next = &mut o.next[(link & 7) as usize];
                if *next == me {
                    *next = w.next[k];
                    break;
                }
                link = *next;
            }
        }
    }

    /// Whether the world tells of far more blocks than anybody watches: it is to forget them
    /// all then, and everyone to be woken.
    pub fn watched_too_many(&mut self) -> bool {
        let many = self.left > 4096.max(self.watchers.len());
        if many {
            self.left = 0;
        }
        many
    }

    /// Those that watch a place, one after the other.
    fn watching(&self, p: &P) -> impl Iterator<Item = u32> {
        let mut link = self.watchers.get(p).copied().unwrap_or(NONE);
        std::iter::from_fn(move || {
            if link == NONE {
                return None;
            }
            let id = link >> 3;
            link = self.slots[id as usize].watch.as_ref().map_or(NONE, |w| w.next[(link & 7) as usize]);
            Some(id)
        })
    }

    /// Something changed there: those that rest beside it have a turn again.
    pub fn changed(&mut self, p: &P) {
        let mut link = self.watchers.get(p).copied().unwrap_or(NONE);
        while link != NONE {
            let id = link >> 3;
            if matches!(self.slots[id as usize].sleep, Sleep::Rest { .. } | Sleep::Beside(_)) {
                self.call(id);
            }
            link = self.slots[id as usize].watch.as_ref().map_or(NONE, |w| w.next[(link & 7) as usize]);
        }
    }

    /// Whether somebody rests beside this and counts on being told when it changes.
    pub fn is_watched(&self, p: &P) -> bool {
        self.watching(p).any(|id| matches!(self.slots[id as usize].sleep, Sleep::Rest { .. } | Sleep::Beside(_)))
    }

    pub fn wants_items(&self) -> bool {
        self.bowls > 0
    }

    pub fn wants_vehicles(&self) -> bool {
        self.berths > 0
    }

    /// An item lies in a block, in or on a hopper's bowl.
    pub fn item_over(&mut self, p: &P) {
        if let Some(&id) = self.ids.get(p)
            && matches!(self.slots[id as usize].sleep, Sleep::Rest { items: true, .. })
        {
            self.call(id);
        }
    }

    /// Whether a machine rests until something changes.
    #[cfg(test)]
    pub fn rests(&self, pos: &P) -> bool {
        self.ids.get(pos).is_some_and(|&id| matches!(self.slots[id as usize].sleep, Sleep::Rest { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::Rng;
    use std::collections::{BTreeMap, HashSet};

    /// What a machine does, written down as plainly as can be.
    #[derive(Clone, Debug, PartialEq)]
    enum Does {
        Works,
        Waits(u64),
        /// (Until a round at the latest, if there is one.)
        Rests { seen: Vec<P>, items: bool, until: Option<u64> },
    }

    /// Machines that work, wait, rest, come and go by chance: everyone the plain account says has
    /// a turn has one, in order, and nobody else (but for the 64 of every fourth round).
    #[test]
    fn everyone_has_the_turns_they_should() {
        for seed in 0..40 {
            let mut r = Rng::seeded(seed);
            let mut t = Tickers::default();
            let mut plain: BTreeMap<P, Does> = BTreeMap::new();
            let place = |r: &mut Rng| [r.int(9), r.int(4), r.int(9)];
            let mut called: HashSet<P> = HashSet::new();
            for round in 1..400u64 {
                if r.int(8) == 0 {
                    for p in (0..r.int(40)).map(|_| place(&mut r)).collect::<HashSet<P>>() {
                        if plain.remove(&p).is_none() {
                            plain.insert(p, Does::Works);
                        }
                        called.remove(&p);
                    }
                    t.set(plain.keys().copied().collect());
                }
                assert!(!t.begin(Edges::NONE));
                assert_eq!((t.round(), t.to_vec()), (round, plain.keys().copied().collect()));
                let swept = if round % SWEEP == 0 && !plain.is_empty() { (round / SWEEP) as usize % plain.len().div_ceil(64) } else { usize::MAX };
                let mut from = 0;
                for (i, p) in plain.keys().copied().collect::<Vec<_>>().into_iter().enumerate() {
                    let due = called.contains(&p) || matches!(plain[&p], Does::Works) || plain[&p] == Does::Waits(round) || matches!(plain[&p], Does::Rests { until: Some(u), .. } if u == round);
                    if t.next(from) != Some(i) {
                        assert!(!due && i / 64 != swept, "seed {seed} round {round}: {p:?} has no turn, and {:?}", plain[&p]);
                        assert_eq!(t.last_turn(&p), Some(round - 1));
                        continue;
                    }
                    assert!(due || i / 64 == swept, "seed {seed} round {round}: {p:?} has a turn, and {:?}", plain[&p]);
                    from = i + 1;
                    t.turn(i);
                    assert_eq!(t.last_turn(&p), Some(round));
                    called.remove(&p);
                    plain.insert(p, Does::Works);
                    // It changes something, for others too (and for itself, before it lies down).
                    if r.int(3) == 0 {
                        change(&mut t, &plain, &mut called, place(&mut r));
                        called.remove(&p);
                    }
                    match r.int(5) {
                        0 => {}
                        1 => {
                            let n = 1 + r.int(AHEAD as i32 - 1);
                            t.wait(n);
                            plain.insert(p, Does::Waits(round + n as u64));
                        }
                        _ => {
                            let mut rest = Rest { items: r.int(2) == 0, ..Rest::beside(p) };
                            for _ in 0..r.int(WATCHED as i32) {
                                rest.saw(place(&mut r));
                            }
                            let mut until = None;
                            if r.int(3) == 0 {
                                rest.items = false;
                                let n = 1 + r.int(AHEAD as i32 - 1);
                                t.wait_beside(n, &rest);
                                until = Some(round + n as u64);
                            } else {
                                t.rest(&rest);
                            }
                            plain.insert(p, Does::Rests { seen: rest.seen[..rest.n].to_vec(), items: rest.items, until });
                        }
                    }
                }
                assert_eq!(t.next(from), None);
                t.end();
                // Between the rounds: changes, items, and somebody woken by name.
                for _ in 0..r.int(6) {
                    let p = place(&mut r);
                    match r.int(3) {
                        0 => change(&mut t, &plain, &mut called, p),
                        1 => {
                            t.item_over(&p);
                            if matches!(plain.get(&p), Some(Does::Rests { items: true, .. })) {
                                called.insert(p);
                            }
                        }
                        _ => {
                            t.wake(&p);
                            if let Some(d) = plain.get_mut(&p) {
                                *d = Does::Works;
                            }
                        }
                    }
                }
                let bowls = plain.values().any(|d| matches!(d, Does::Rests { items: true, .. }));
                assert_eq!((t.wants_items(), t.wants_vehicles()), (bowls, false));
                let asleep: Vec<P> = plain.iter().filter(|(_, d)| **d != Does::Works).map(|(p, _)| *p).collect();
                assert_eq!(t.sleepers(), asleep);
            }
        }
    }

    fn change(t: &mut Tickers, plain: &BTreeMap<P, Does>, called: &mut HashSet<P>, at: P) {
        let beside: Vec<P> = plain.iter().filter(|(_, d)| matches!(d, Does::Rests { seen, .. } if seen.contains(&at))).map(|(p, _)| *p).collect();
        assert_eq!(t.is_watched(&at), !beside.is_empty(), "{at:?}");
        t.changed(&at);
        called.extend(beside);
    }
}
