//! Who of the mobs, and of the dropped items, is at rest. A storage hall has hundreds of item frames, a server's spawn as many
//! signs in the air, and nothing happens to them for hours. Vanilla and most servers go through all
//! of them several times a tick, and just fetching each from memory costs more than what is
//! done with it. Here the list of mobs (`moblist.rs`) keeps those of which is known that nothing
//! happens to them for a while (`mob/at_rest.rs`), and what goes through the mobs in every tick leaves
//! them out: their turns, what players are told, and all that looks for the living, the ridden
//! and the gone, which these are not.
//!
//! - Whoever asks the list for one to change it wakes it, also in the middle of the turns. It is
//!   brought to where it would be, and from then on all is as if it had never been left out. Nobody has
//!   to think of that.
//! - It wakes by itself when something is due: its look at its wall, or its place told again.
//! - When its chunk stops ticking, or ticks again, it wakes, and may rest there the other way.
//!
//! - What rests by its blocks (armor stands, items) wakes when one of them changes, and when a cart comes near.
//! - Dropped items (`item_rest.rs`) are told of every few ticks even so: that is done without waking them
//!   (`goes_on`).
//!
//! To wake one too many costs a little time and nothing else.

use super::mobs::Mark;
use crate::game::mob::at_rest::Missed;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::sync::Arc;
use uuid::Uuid;

/// One that lies down.
pub struct Lying {
    /// Where players see it, and the only ones who do (`Mob::seen_by`).
    pub mark: Mark,
    pub only: Option<Arc<[Uuid]>>,
    /// How much of what comes it can miss.
    pub can: Missed,
    /// It is where things tick.
    pub ticks: bool,
}

/// One at rest.
pub struct Asleep {
    /// Where players see it, and the only ones who do.
    pub mark: Mark,
    only: Option<Arc<[Uuid]>>,
    /// It is awake again. (Its place in the list is kept: most are back soon.)
    up: bool,
    /// Its chunk ticks.
    ticks: bool,
    /// How many turns and rounds there had been when it lay down, and with which it has something to do.
    since: Missed,
    due: Missed,
}

/// Those at rest, in the order of their ids.
#[derive(Default)]
pub struct Rest {
    list: Vec<Asleep>,
    /// How many of them are awake again.
    up: usize,
    /// How many times all mobs have had their turns, and players were told of them.
    now: Missed,
    /// In the turns that are on, those up to this id have had theirs.
    passed: Option<i32>,
    /// The chunks they are in: how many, and whether these tick.
    chunks: FxHashMap<(i32, i32), (u32, bool)>,
    /// Some lay down as if theirs did the other.
    unlike: bool,
    /// Who has something to do with which turn or round. (Some have been awake since.)
    turns: BTreeMap<u32, Vec<i32>>,
    rounds: BTreeMap<u32, Vec<i32>>,
    /// As long as anybody is in the list: all others of the level by their ids. (Some have gone.)
    others: Vec<i32>,
    /// Those that rest as long as the blocks around them stay what they are, by the chunks these are
    /// in, in the order of their ids. (Some have been awake since.)
    beside: FxHashMap<(i32, i32), Vec<Beside>>,
    /// How many blocks the world has been asked to watch for them since it last forgot all.
    watched: usize,
    pub refused: Refused,
    /// Nobody rests (tests compare the two).
    pub never: bool,
    /// How many turns there had been when the last round was over.
    kept_to: u32,
    /// Those who woke during the turns that are on, and before theirs.
    pub woken: Vec<i32>,
}

/// Who could not lie down for what is around it: that mostly stays so, and asking has its price. Each of
/// them is asked again in one round of `ASKED_EVERY`.
#[derive(Default)]
pub struct Refused([FxHashSet<i32>; ASKED_EVERY as usize]);

const ASKED_EVERY: u32 = 32;

impl Refused {
    pub fn has(&self, id: i32) -> bool {
        self.0[id.rem_euclid(ASKED_EVERY as i32) as usize].contains(&id)
    }

    pub fn add(&mut self, id: i32) {
        self.0[id.rem_euclid(ASKED_EVERY as i32) as usize].insert(id);
    }
}

/// Who rests by the blocks from the first to the last of these.
struct Beside {
    id: i32,
    blocks: [[i32; 3]; 2],
}

impl Beside {
    fn chunks(&self) -> impl Iterator<Item = (i32, i32)> + use<> {
        let [lo, hi] = self.blocks.map(|p| [p[0] >> 4, p[2] >> 4]);
        (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).map(move |z| (x, z)))
    }

    fn meets(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        (0..3).all(|k| self.blocks[0][k] <= hi[k] && lo[k] <= self.blocks[1][k])
    }
}

/// After so many blocks watched anew it is time to forget those nobody asks for any more: the world
/// has a bit for each 65,536th of them.
const WATCHED: usize = 1 << 14;

/// With more than so many at rest for each of the others, these are fetched one by one instead of
/// going through all.
const MOSTLY: usize = if cfg!(test) { 1 } else { 4 };

/// `n` more than `now`; what never comes stays far off.
fn after(now: u32, n: u32) -> u32 {
    if n == u32::MAX { n } else { now.saturating_add(n) }
}

/// Whoever has something to do by `now`, each once: who was awake in between may be there twice.
fn due(at: &mut BTreeMap<u32, Vec<i32>>, now: u32) -> Vec<i32> {
    let later = at.split_off(&(now + 1));
    let mut ids: Vec<i32> = std::mem::replace(at, later).into_values().flatten().collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

impl Rest {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.up == self.list.len()
    }

    pub fn len(&self) -> usize {
        self.list.len() - self.up
    }

    /// Of so many in all, most are at rest: go by the ids of the others.
    #[inline]
    pub fn few_up(&self, all: usize) -> Option<&[i32]> {
        (self.len() > MOSTLY * all.saturating_sub(self.len())).then_some(&self.others[..])
    }

    /// One is here now.
    #[inline]
    pub fn comes(&mut self, id: i32) {
        if !self.list.is_empty() {
            match self.others.last() {
                Some(last) if id <= *last => _ = self.others.binary_search(&id).map_err(|at| self.others.insert(at, id)),
                _ => self.others.push(id),
            }
        }
    }

    /// Of so many in all: so many of the others are not here any more that it is time to look.
    pub fn many_gone(&self, all: usize) -> bool {
        self.others.len() > 2 * all.saturating_sub(self.len()) + 64
    }

    /// The ids of all who are not at rest, in order, and maybe of some who have gone. None: nobody is.
    pub fn others(&self) -> Option<&[i32]> {
        (!self.list.is_empty()).then_some(&self.others[..])
    }

    pub fn forget_gone(&mut self, here: impl Fn(&i32) -> bool) {
        self.others.retain(here);
    }

    fn find(&self, id: i32) -> Option<usize> {
        self.list.binary_search_by_key(&id, |a| a.mark.id).ok().filter(|&i| !self.list[i].up)
    }

    /// Those who come after `last`, for `Up`.
    pub fn from(&self, last: i32) -> &[Asleep] {
        if self.is_empty() { &[] } else { &self.list[self.list.partition_point(|a| a.mark.id <= last)..] }
    }

    pub fn ids(&self) -> Vec<i32> {
        self.asleep().map(|m| m.id).collect()
    }

    /// What players see of them.
    pub fn asleep(&self) -> impl Iterator<Item = &Mark> {
        self.list.iter().filter(|a| !a.up).map(|a| &a.mark)
    }

    /// Those of them that only some players are shown, and who these are.
    pub fn private(&self) -> impl Iterator<Item = (i32, &Arc<[Uuid]>)> {
        self.list.iter().filter(|a| !a.up).filter_map(|a| Some((a.mark.id, a.only.as_ref()?)))
    }

    pub fn chunks(&self) -> impl Iterator<Item = (i32, i32)> {
        self.chunks.keys().copied()
    }

    /// Some may rest by the blocks around them.
    #[inline]
    pub fn any_beside(&self) -> bool {
        !self.beside.is_empty()
    }

    /// Those that rest by one of the blocks from `lo` to `hi`.
    pub fn beside(&self, lo: [i32; 3], hi: [i32; 3]) -> Vec<i32> {
        let mut found = Vec::new();
        for x in lo[0] >> 4..=hi[0] >> 4 {
            for z in lo[2] >> 4..=hi[2] >> 4 {
                let here = self.beside.get(&(x, z)).into_iter().flatten();
                found.extend(here.filter(|b| b.meets(lo, hi) && self.find(b.id).is_some()).map(|b| b.id));
            }
        }
        found
    }

    /// All that rest by blocks, which the world is not asked to watch from now on.
    pub fn all_beside(&mut self) -> Vec<i32> {
        self.watched = 0;
        let mut ids: Vec<i32> = std::mem::take(&mut self.beside).into_values().flatten().map(|b| b.id).filter(|id| self.find(*id).is_some()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// One that lies down rests by these blocks; `new` of them were not watched yet.
    pub fn rests_beside(&mut self, id: i32, blocks: [[i32; 3]; 2], new: usize) {
        self.watched += new;
        for c in (Beside { id, blocks }).chunks() {
            let here = self.beside.entry(c).or_default();
            match here.binary_search_by_key(&id, |b| b.id) {
                Ok(i) => here[i].blocks = blocks,
                Err(i) => here.insert(i, Beside { id, blocks }),
            }
        }
    }

    /// Far more blocks have been watched for them than they rest by.
    pub fn watched_too_many(&self) -> bool {
        self.watched > WATCHED.max(self.beside.values().map(Vec::len).sum::<usize>() * 16)
    }

    /// What one at rest has missed so far.
    pub fn missed(&self, id: i32) -> Option<Missed> {
        let a = &self.list[self.find(id)?];
        let turn = self.now.turns + self.passed.is_some_and(|p| id <= p) as u32;
        Some(Missed { turns: if a.ticks { turn - a.since.turns } else { 0 }, rounds: self.now.rounds - a.since.rounds })
    }

    /// Whether one at rest is where things tick.
    pub fn ticks(&self, id: i32) -> bool {
        self.find(id).is_some_and(|i| self.list[i].ticks)
    }

    /// One is wanted: what it has missed.
    pub fn wake(&mut self, id: i32) -> Option<Missed> {
        let missed = self.missed(id)?;
        let i = self.find(id)?;
        let a = &mut self.list[i];
        a.up = true;
        self.up += 1;
        if a.ticks && self.passed.is_some_and(|p| id > p) {
            self.woken.push(id);
        }
        self.comes(id);
        let a = &self.list[i];
        if let Some(c) = self.chunks.get_mut(&a.mark.chunk) {
            c.0 -= 1;
            if c.0 == 0 {
                self.chunks.remove(&a.mark.chunk);
            }
        }
        Some(missed)
    }

    /// One at rest has caught up, without waking, now that a round is over: with the one after so many more
    /// there is something to tell of it again.
    pub fn goes_on(&mut self, id: i32, rounds: u32) {
        let Some(i) = self.find(id) else { return };
        let due = after(self.now.rounds, rounds);
        let a = &mut self.list[i];
        (a.since, a.due.rounds) = (self.now, due);
        if due != u32::MAX {
            self.rounds.entry(due).or_default().push(id);
        }
    }

    /// Since the last round there were turns just once. (Not so while the game is frozen.)
    pub fn in_step(&self) -> bool {
        self.now.turns == self.kept_to.wrapping_add(1)
    }

    /// There were turns since the last round already.
    pub fn ahead(&self) -> bool {
        self.now.turns != self.kept_to
    }

    /// The turns of all mobs begin: who has something to do in his. `ticks` says of a chunk whether
    /// what is in it has turns.
    pub fn turns_begin(&mut self, ticks: impl Fn((i32, i32)) -> bool) -> Vec<i32> {
        self.passed = Some(i32::MIN);
        let mut wake: Vec<i32> = due(&mut self.turns, self.now.turns);
        wake.retain(|&id| self.find(id).is_some_and(|i| self.list[i].ticks && self.list[i].due.turns <= self.now.turns));
        let mut other = std::mem::take(&mut self.unlike);
        for (c, (_, was)) in &mut self.chunks {
            let is = ticks(*c);
            other |= is != std::mem::replace(was, is);
        }
        if other {
            wake.extend(self.list.iter().filter(|a| !a.up && self.chunks.get(&a.mark.chunk).is_some_and(|c| c.1 != a.ticks)).map(|a| a.mark.id));
        }
        wake
    }

    /// The turns of those up to `id` are over.
    #[inline]
    pub fn pass(&mut self, id: i32) {
        self.passed = self.passed.map(|p| p.max(id));
    }

    pub fn turns_end(&mut self) {
        if self.passed.take().is_some() {
            self.now.turns += 1;
        }
        self.woken.clear();
    }

    /// Players are about to be told what is new of the mobs: of whom there is something.
    pub fn round_begins(&mut self) -> Vec<i32> {
        self.refused.0[(self.now.rounds % ASKED_EVERY) as usize].clear();
        let mut wake: Vec<i32> = due(&mut self.rounds, self.now.rounds);
        wake.retain(|&id| self.find(id).is_some_and(|i| self.list[i].due.rounds <= self.now.rounds));
        wake
    }

    pub fn round_ends(&mut self) {
        self.now.rounds += 1;
        self.kept_to = self.now.turns;
    }

    /// These lie down, in the order of their ids. `all`: whoever is here.
    pub fn lie_down(&mut self, who: Vec<Lying>, all: impl Iterator<Item = i32>) {
        let had = self.list.len();
        if had == 0 {
            self.others = all.collect();
            self.others.sort_unstable();
        }
        let mut lying = who.iter().map(|w| w.mark.id).peekable();
        self.others.retain(|&id| {
            while lying.next_if(|&l| l < id).is_some() {}
            lying.next_if_eq(&id).is_none()
        });
        for Lying { mark, only, can, ticks } in who {
            let due = Missed { turns: if ticks { after(self.now.turns, can.turns) } else { u32::MAX }, rounds: after(self.now.rounds, can.rounds) };
            for (at, when) in [(&mut self.turns, due.turns), (&mut self.rounds, due.rounds)] {
                if when != u32::MAX {
                    at.entry(when).or_default().push(mark.id);
                }
            }
            let c = self.chunks.entry(mark.chunk).or_insert((0, ticks));
            c.0 += 1;
            self.unlike |= c.1 != ticks;
            let a = Asleep { up: false, ticks, since: self.now, due, mark, only };
            match self.list[..had].binary_search_by_key(&a.mark.id, |a| a.mark.id) {
                Ok(i) => {
                    debug_assert!(self.list[i].up);
                    self.up -= 1;
                    self.list[i] = a;
                }
                Err(_) => self.list.push(a),
            }
        }
        if self.list.len() > had {
            // (Two rows in order: that takes next to no time.)
            self.list.sort_by_key(|a| a.mark.id);
        }
        if self.up * 4 > self.list.len() {
            self.list.retain(|a| !a.up);
            self.up = 0;
            if self.list.is_empty() {
                self.others = Vec::new();
            }
            let list = &self.list;
            self.beside.retain(|_, here| {
                here.retain(|b| list.binary_search_by_key(&b.id, |a| a.mark.id).is_ok());
                !here.is_empty()
            });
        }
    }
}

/// Either of two ways to go through the same.
pub enum Either<A, B> {
    All(A),
    Few(B),
}

impl<T, A: Iterator<Item = T>, B: Iterator<Item = T>> Iterator for Either<A, B> {
    type Item = T;

    #[inline]
    fn next(&mut self) -> Option<T> {
        match self {
            Either::All(a) => a.next(),
            Either::Few(b) => b.next(),
        }
    }
}

/// The mobs of a list in the order of their ids, without those at rest.
pub struct Up<'a, I> {
    pub all: I,
    /// From the first one on that may come.
    pub rest: &'a [Asleep],
}

impl<'a, 'b, T, I: Iterator<Item = (&'b i32, T)>> Iterator for Up<'a, I> {
    type Item = (i32, T);

    #[inline]
    fn next(&mut self) -> Option<(i32, T)> {
        loop {
            let (&id, m) = self.all.next()?;
            while let Some((a, others)) = self.rest.split_first().filter(|a| a.0.mark.id < id) {
                _ = a;
                self.rest = others;
            }
            if self.rest.first().is_none_or(|a| a.mark.id != id || a.up) {
                return Some((id, m));
            }
        }
    }
}
