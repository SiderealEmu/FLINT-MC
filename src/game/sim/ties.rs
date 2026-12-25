//! What repeaters, comparators and observers know of their surroundings.
//!
//! In vanilla a repeater that goes on or off asks twelve blocks whether that means anything to
//! them: its six neighbours, whose shape might change, the block in front of it and that one's
//! other neighbours, which might be powered. Nearly always one of them does, the next repeater in
//! the row, and the others are stone and air. That one then looks at the block it lies on and at
//! those beside it, which could lock it.
//!
//! None of that changes until somebody builds something there. So who hears of a diode, and what
//! it has to look at itself, is kept as a few bits (`Sim::tie`) until a block near it becomes
//! another one, and only those who hear are told, in vanilla's order.

use super::dust::{part, stays_still};
use super::redstone::is_diode;
use super::update::*;
use super::*;
use crate::data::behavior::{self, Support};
use crate::game::kind;
use rustc_hash::FxHashMap;

/// Who does something when the diode gets another signal: neighbours by their place in
/// `SHAPE_ORDER`.
const SHAPES: u16 = 0x3f;
/// Who does something when told that the diode's output has changed: the block in front, and that
/// one's neighbours by their place in `UPDATE_ORDER`.
const FRONT: u16 = 1 << 6;
const BEYOND: u32 = 7;
/// It lies on firm ground.
pub(super) const FIRM: u16 = 1 << 13;
/// No diode is beside it that could lock it.
pub(super) const ALONE: u16 = 1 << 14;
/// It leads into another diode that does not face it (`shouldPrioritize`).
pub(super) const FIRST: u16 = 1 << 15;

/// So many places are kept.
const MOST: usize = 1 << 16;
/// After so many built blocks it is quicker to forget all.
const FEW: u64 = 256;
/// For so many ticks they are kept when no diode asks.
const REMEMBERED: u64 = 1200;

/// The ties of a level.
#[derive(Default)]
pub struct Ties {
    /// Everything goes the usual way (tests compare the two).
    #[cfg(test)]
    pub never: bool,
    /// Which world this is about, and how many of the blocks built there are taken into account.
    world: usize,
    known: u64,
    used: u64,
    all: FxHashMap<P, u16>,
}

impl Ties {
    /// Land has changed hands: what is known of it holds no more.
    pub(super) fn forget(&mut self) {
        self.all.clear();
    }

    #[cold]
    fn catch_up(&mut self, world: &Arc<World>, now: u64) {
        let which = Arc::as_ptr(world) as usize;
        let few = self.world == which && now - self.known < FEW && self.all.len() < MOST;
        match world.blocks_built_since(self.known).filter(|_| few) {
            _ if self.all.is_empty() => {}
            // What a tie rests on lies within two steps of it.
            Some(built) => built.for_each(|p| {
                for y in -2i32..=2 {
                    for z in -2i32..=2 {
                        for x in -2i32..=2 {
                            if x.abs() + y.abs() + z.abs() <= 2 {
                                self.all.remove(&[p[0] + x, p[1] + y, p[2] + z]);
                            }
                        }
                    }
                }
            }),
            None => self.all.clear(),
        }
        (self.world, self.known) = (which, now);
    }
}

impl Sim {
    /// What is known of the diode or observer `state` at `p`. (A thought keeps nothing: it would
    /// have to note what that rests on.)
    #[inline]
    pub(super) fn tie(&mut self, state: u16, p: P) -> Option<u16> {
        if self.helper.is_some() {
            return None;
        }
        #[cfg(test)]
        if self.eng.ties.never {
            return None;
        }
        // (One that was taken away tells its neighbours too, when something else is there already.)
        let there = self.bs(p);
        if there != state && !kind::only_power(there, state) {
            return None;
        }
        let built = self.world.changes_and_built().1;
        let t = &mut self.eng.ties;
        if t.known != built || t.world != Arc::as_ptr(&self.world) as usize || t.all.len() >= MOST {
            t.catch_up(&self.world, built);
        }
        t.used = self.tick;
        if let Some(&tie) = t.all.get(&p) {
            return Some(tie);
        }
        let tie = self.look_round(state, p)?;
        self.eng.ties.all.insert(p, tie);
        Some(tie)
    }

    /// Nobody has asked for a while: what is known goes.
    pub(super) fn ties_rest(&mut self) {
        let t = &mut self.eng.ties;
        if !t.all.is_empty() && self.tick.saturating_sub(t.used) > REMEMBERED {
            t.all = Default::default();
        }
    }

    #[inline(never)]
    fn look_round(&self, state: u16, p: P) -> Option<u16> {
        let facing = kind::facing(state)?;
        let front = rel(p, opposite(facing));
        let (mut tie, mut odd) = (0, false);
        let mut look = |q: P| {
            let s = self.bs(q);
            odd |= part(s).odd;
            s
        };
        for (i, d) in SHAPE_ORDER.into_iter().enumerate() {
            tie |= (!stays_still(look(rel(p, d)), opposite(d)) as u16) << i;
        }
        let first = look(front);
        tie |= if part(first).deaf { 0 } else { FRONT };
        for (i, d) in UPDATE_ORDER.into_iter().enumerate() {
            if d != facing {
                tie |= (!part(look(rel(front, d))).deaf as u16) << (BEYOND + i as u32);
            }
        }
        if behavior::sturdy(look(rel(p, DOWN)), UP, Support::Rigid) {
            tie |= FIRM;
        }
        if facing >= 2 && !is_diode(look(rel(p, clockwise(facing)))) && !is_diode(look(rel(p, counter_clockwise(facing)))) {
            tie |= ALONE;
        }
        if is_diode(first) && kind::facing(first) != Some(opposite(facing)) {
            tie |= FIRST;
        }
        // (What a moving block or a shulker box is to others changes without the block doing so.)
        (!odd).then_some(tie)
    }

    /// Whether nothing is going on that an update would have to wait for, or be counted with.
    #[inline]
    fn may_skip(&self) -> bool {
        let most = self.knows().map_or_else(|| self.cmd.admin.settings.max_chained_neighbor_updates, |s| s.chain_limit);
        self.eng.upd.idle() && !(0..1_000_000).contains(&most) && !self.debug.wants(debug_views::UPDATES)
    }

    /// The diode or observer at `p` is `state` now, which is only another signal: its neighbours
    /// hear of it (`updateNeighbourShapes`). Whether that is done with.
    pub(super) fn tied_shapes(&mut self, state: u16, p: P, flags: u32, limit: i32) -> bool {
        if !self.may_skip() {
            return false;
        }
        let Some(tie) = self.tie(state, p) else { return false };
        let built = self.world.changes_and_built().1;
        let mut left = tie & SHAPES;
        while left != 0 {
            let i = left.trailing_zeros();
            left &= left - 1;
            let d = SHAPE_ORDER[i as usize];
            self.neighbor_shape_changed(opposite(d), rel(p, d), p, state, flags, limit);
            if self.world.changes_and_built().1 != built {
                // It is not as it was: all others are asked.
                left = SHAPES & (!0 << (i + 1));
            }
        }
        true
    }

    /// `updateNeighborsInFront` for those who hear it. Whether that is done with.
    pub(super) fn tied_front(&mut self, state: u16, p: P) -> bool {
        if !self.may_skip() || self.redstone_experiment() {
            return false;
        }
        let Some(tie) = self.tie(state, p) else { return false };
        let facing = kind::facing(state).expect("it has ties");
        let (front, block) = (rel(p, opposite(facing)), kind::block(state));
        let built = self.world.changes_and_built().1;
        let mut left = tie & (FRONT | 0x3f << BEYOND);
        while left != 0 {
            let i = left.trailing_zeros();
            left &= left - 1;
            let q = if i < BEYOND { front } else { rel(front, UPDATE_ORDER[(i - BEYOND) as usize]) };
            let there = self.bs(q);
            if is_diode(there) && self.tie(there, q).is_some_and(|t| t & FIRM != 0) {
                // (All it may do is to put itself on the list for later.)
                self.diode_check_tick(there, q);
                continue;
            }
            self.neighbor_changed(q, block);
            if self.world.changes_and_built().1 != built {
                left = (0x3f << BEYOND) & (!0 << (i + 1));
                if let Some(back) = UPDATE_ORDER.iter().position(|&d| d == facing) {
                    left &= !(1 << (BEYOND + back as u32));
                }
            }
        }
        true
    }
}
