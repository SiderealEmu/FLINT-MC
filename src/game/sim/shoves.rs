//! Shoves between mobs during their turns. In vanilla whoever touches another shoves it at
//! once: one whose turn is still to come moves on with the shove in this tick, one that had
//! its turn in the next. The mobs' pass lends out one mob at a time, so what the others get
//! waits here until then.

use super::moblist::MobList;
use crate::game::mob::decor::Note;
use crate::game::mob::motion::nudge;
use crate::game::mob::{Action, Mob};
use rustc_hash::FxHashMap;

const LAST: u32 = u32::MAX;

/// One shove, and the next one for the same mob.
struct Shove {
    vel: [f64; 2],
    next: u32,
}

#[derive(Default)]
pub(super) struct Shoves {
    all: Vec<Shove>,
    /// The first and the last one for each mob.
    of: FxHashMap<i32, (u32, u32)>,
}

impl Shoves {
    /// Take the shoves out of what a mob did in its turn (the actions from `start` on). True:
    /// there is more that has to be done before the next one's turn (`Sim::at_once`).
    #[inline]
    pub fn collect(&mut self, out: &mut Vec<Action>, start: usize) -> bool {
        let (mut kept, mut more) = (start, false);
        for i in start..out.len() {
            if let Action::Nudge { target, vel } = out[i] {
                self.add(target, vel);
                continue;
            }
            more |= matches!(out[i], Action::PushCart { .. } | Action::Mount { .. } | Action::Dismount { .. } | Action::Decor(Note::CartShove { .. }));
            if kept < i {
                out.swap(kept, i);
            }
            kept += 1;
        }
        out.truncate(kept);
        more
    }

    fn add(&mut self, id: i32, vel: [f64; 2]) {
        let i = self.all.len() as u32;
        self.all.push(Shove { vel, next: LAST });
        let ends = self.of.entry(id).or_insert((i, i));
        if ends.1 != i {
            self.all[ends.1 as usize].next = i;
            ends.1 = i;
        }
    }

    /// The shoves waiting for a mob, one after another as they came.
    #[inline]
    pub fn give(&mut self, m: &mut Mob) {
        if !self.of.is_empty()
            && let Some((first, _)) = self.of.remove(&m.id)
        {
            self.pass_on(m, first);
        }
    }

    /// One that starts from rest: a rider's turn.
    #[inline]
    pub fn forget(&mut self, id: i32) {
        if !self.of.is_empty() {
            self.of.remove(&id);
        }
    }

    fn pass_on(&self, m: &mut Mob, first: u32) {
        let mut i = first;
        while i != LAST {
            let s = &self.all[i as usize];
            nudge(m, s.vel);
            i = s.next;
        }
    }

    /// The pass is over: those that had their turn before they were shoved.
    pub fn rest(&mut self, mobs: &mut MobList) {
        for (id, (first, _)) in std::mem::take(&mut self.of) {
            if let Some(m) = mobs.get_mut(&id) {
                self.pass_on(m, first);
            }
        }
        self.all.clear();
    }
}
