//! Blocks thought ahead: while a thread is in a thought (`think`), what it changes in the world
//! is only written down, on a sheet laid over the world, and what it reads is read through that
//! sheet. The world itself stays as it is, so many threads can think at once. The sheet also
//! notes where the thought has looked, in cubes of 8 x 8 x 8 blocks: if nothing changes there
//! until its results are wanted, thinking again would come to the same.
//!
//! Only blocks and scheduled ticks can be thought about. Whoever asks the world for anything
//! else in a thought (light, a block entity, a chunk that is not there) spoils it: what comes of
//! it from then on is not used.

use super::ticks::Kind;
use super::{ChunkPos, Near, World, ids};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{Cell, RefCell};

type P = [i32; 3];

/// How many blocks are kept at hand: 16 by 16, 4 high.
const KEPT: usize = 16 * 16 * 4;
const NOWHERE: u64 = 1 << 63;

/// A place in one number; no two places in a world share one.
#[inline]
fn key([x, y, z]: P) -> u64 {
    (x as u64 & 0x3ff_ffff) << 38 | (z as u64 & 0x3ff_ffff) << 12 | y as u64 & 0xfff
}

#[inline]
fn place(key: u64) -> usize {
    ((key >> 38 & 15) | (key >> 12 & 15) << 4 | (key & 3) << 8) as usize
}

/// The cube of 8 x 8 x 8 blocks a place is in.
#[inline]
pub fn cube(p: P) -> u64 {
    key(p.map(|c| c >> 3))
}

/// A tick that is to be scheduled: what, where, which, in how many ticks, how urgent.
pub type Later = (Kind, P, u16, u32, i8);

struct Sheet {
    /// The blocks read last.
    keys: Box<[u64; KEPT]>,
    states: Box<[u16; KEPT]>,
    /// What stands where the thought has changed something.
    own: FxHashMap<P, u16>,
    /// The places changed in this step, in that order, with what was there before it.
    set: Vec<(P, u16)>,
    /// All places changed in the thought, and whether by more than power that came or went; and how
    /// many of these.
    changed: Vec<(P, bool)>,
    built: u64,
    /// What was scheduled in this step, and all that was in the whole thought.
    later: Vec<Later>,
    waits: FxHashSet<(Kind, P, u16)>,
    /// The ticks that have run in this thought.
    ran: FxHashSet<(Kind, P, u16)>,
    /// The chunks whose ticks are all part of this thought.
    mine: Vec<ChunkPos>,
    cubes: FxHashSet<u64>,
    last: u64,
    near: Near,
}

impl Default for Sheet {
    fn default() -> Sheet {
        Sheet { keys: Box::new([NOWHERE; KEPT]), states: Box::new([0; KEPT]), own: Default::default(), set: Vec::new(), changed: Vec::new(), built: 0, later: Vec::new(), waits: Default::default(), ran: Default::default(), mine: Vec::new(), cubes: Default::default(), last: NOWHERE, near: Near::default() }
    }
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static SPOILED: Cell<bool> = const { Cell::new(false) };
    static SHEET: RefCell<Sheet> = RefCell::default();
}

/// Whether this thread is in a thought.
#[inline]
pub fn on() -> bool {
    ON.get()
}

/// The thought has met something it cannot tell the outcome of.
#[cold]
pub fn spoil() {
    SPOILED.set(true);
}

/// For those who know nothing but the real world: spoils the thought, if there is one.
#[inline]
pub(super) fn not_in_thoughts() {
    if on() {
        spoil();
    }
}

#[inline]
pub fn spoiled() -> bool {
    SPOILED.get()
}

/// A thought, begun on a clean sheet; it ends when this is dropped.
pub struct Thought(());

impl Drop for Thought {
    fn drop(&mut self) {
        ON.set(false);
    }
}

/// Begin to think, about all the ticks that are due in some chunks.
pub fn begin(mine: impl Iterator<Item = ChunkPos>) -> Thought {
    SHEET.with_borrow_mut(|s| {
        s.keys.fill(NOWHERE);
        s.own.clear();
        s.set.clear();
        s.changed.clear();
        s.built = 0;
        s.later.clear();
        s.waits.clear();
        s.ran.clear();
        s.mine.clear();
        s.mine.extend(mine);
        s.cubes.clear();
        s.last = NOWHERE;
    });
    SPOILED.set(false);
    ON.set(true);
    Thought(())
}

/// Ask the real world something in the middle of a thought: only what nothing can change until
/// the thought's results are wanted.
pub fn aside<R>(f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            ON.set(self.0);
        }
    }
    let _back = Back(ON.replace(false));
    f()
}

/// How many blocks the thought has changed so far, and how many by more than power that came or went.
#[inline]
pub fn changes() -> (u64, u64) {
    SHEET.with_borrow(|s| (s.changed.len() as u64, s.built))
}

/// The places it has changed after the first `known` changes, and whether by more than that.
pub fn changed_since(known: u64, f: impl FnMut((P, bool))) {
    SHEET.with_borrow(|s| s.changed[known as usize..].iter().copied().for_each(f));
}

/// The thought rests on what is there (as if it had looked).
pub fn rests_on(p: P) {
    SHEET.with_borrow_mut(|s| s.note(p));
}

/// Let go of the chunks this thread holds on to between thoughts.
pub fn rest() {
    SHEET.with_borrow(|s| s.near.forget());
}

/// A tick that was due runs now.
pub fn runs(kind: Kind, p: P, ty: u16) {
    SHEET.with_borrow_mut(|s| s.ran.insert((kind, p, ty)));
}

/// The step is done. What it changed: the place, what was there before, what is there now (no
/// place twice, and none that is as it was), and what is to be scheduled, in order.
pub fn step(sets: &mut Vec<(P, u16, u16)>, later: &mut Vec<Later>) {
    SHEET.with_borrow_mut(|s| {
        let from = sets.len();
        for (p, was) in s.set.drain(..) {
            // (Hardly ever more than a few dozen, and mostly one.)
            if sets[from..].iter().all(|o| o.0 != p) {
                sets.push((p, was, s.own[&p]));
            }
        }
        let mut kept = from;
        for i in from..sets.len() {
            if sets[i].1 != sets[i].2 {
                sets.swap(kept, i);
                kept += 1;
            }
        }
        sets.truncate(kept);
        later.append(&mut s.later);
    });
}

/// The cubes the thought has looked into, or scheduled something in.
pub fn cubes(into: &mut Vec<u64>) {
    SHEET.with_borrow(|s| into.extend(&s.cubes));
}

impl Sheet {
    #[inline]
    fn note(&mut self, p: P) {
        let c = cube(p);
        if c != self.last {
            self.last = c;
            self.cubes.insert(c);
        }
    }

    #[inline]
    fn get(&mut self, w: &World, p: P) -> Option<u16> {
        let k = key(p);
        let at = place(k);
        if self.keys[at] == k {
            return Some(self.states[at]);
        }
        self.look(w, p, k, at)
    }

    #[inline(never)]
    fn look(&mut self, w: &World, p: P, k: u64, at: usize) -> Option<u16> {
        self.note(p);
        let state = match self.own.get(&p) {
            Some(&s) => s,
            None => w.read_chunk_near(&self.near, p[0], p[1], p[2], |pos| w.in_memory(pos))?,
        };
        (self.keys[at], self.states[at]) = (k, state);
        Some(state)
    }
}

impl World {
    /// A block as the thought sees it.
    #[inline]
    pub(super) fn thought_block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        if !self.dim.contains_y(y) {
            return Some(ids::AIR);
        }
        let s = SHEET.with_borrow_mut(|s| s.get(self, [x, y, z]));
        if s.is_none() {
            // (Whether a chunk is there is not noted, nor waited for.)
            spoil();
        }
        s
    }

    /// `set_block` in a thought.
    pub(super) fn think_block(&self, p: P, state: u16) -> Option<u16> {
        let prev = self.thought_block(p[0], p[1], p[2])?;
        if prev == state || self.keeps_out(p, prev, state) {
            return None;
        }
        SHEET.with_borrow_mut(|s| {
            s.own.insert(p, state);
            s.set.push((p, prev));
            let built = !crate::game::kind::only_power(prev, state);
            s.changed.push((p, built));
            s.built += built as u64;
            let k = key(p);
            (s.keys[place(k)], s.states[place(k)]) = (k, state);
        });
        Some(prev)
    }

    /// Whether `set_block` would leave the block out although it differs: cave air for air in a
    /// section with nothing in it. A thought does not look into sections, and is spoiled.
    fn keeps_out(&self, p: P, prev: u16, state: u16) -> bool {
        use crate::data::blocks::{flag, registry};
        let r = registry();
        if state as usize >= r.state_count() || self.debug || !self.dim.contains_y(p[1]) {
            return true;
        }
        if [prev, state].iter().all(|&s| r.info(s).has(flag::AIR)) {
            spoil();
        }
        false
    }

    /// `schedule_tick` in a thought.
    pub(super) fn think_tick(&self, later: Later) {
        SHEET.with_borrow_mut(|s| {
            s.note(later.1);
            s.waits.insert((later.0, later.1, later.2));
            s.later.push(later);
        });
    }

    /// Something at a place has changed that is no block (`Ticks::told`).
    pub fn tell_of(&self, p: P) {
        if let Some(told) = &mut self.at(ChunkPos::of_block(p[0], p[2])).ticks.lock().told {
            told.push(p);
        }
    }

    /// Whether a place waits for a tick of a kind (vanilla `hasScheduledTick`).
    pub fn has_tick(&self, kind: Kind, p: P, ty: u16) -> bool {
        if on() {
            let own = SHEET.with_borrow_mut(|s| {
                s.note(p);
                s.waits.contains(&(kind, p, ty))
            });
            if own {
                return true;
            }
        }
        self.at(ChunkPos::of_block(p[0], p[2])).ticks.lock().has(kind, p, ty)
    }

    /// Whether a tick of this moment is still to come there (vanilla `willTickThisTick`).
    pub fn will_tick(&self, kind: Kind, p: P, ty: u16) -> bool {
        let due = self.at(ChunkPos::of_block(p[0], p[2])).ticks.lock().will_tick_this_tick(kind, p, ty);
        if due && on() {
            let (ran, mine) = SHEET.with_borrow(|s| (s.ran.contains(&(kind, p, ty)), s.mine.contains(&ChunkPos::of_block(p[0], p[2]))));
            if !mine {
                // (Whether it comes before or after this one, the thought does not know.)
                spoil();
            }
            return !ran;
        }
        due
    }
}
