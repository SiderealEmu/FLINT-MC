//! Shoves between mobs during their turns. In vanilla whoever touches another shoves it at
//! once: one whose turn is still to come moves on with the shove in this tick, one that had
//! its turn in the next. The mobs' loop (`turns.rs`) lends out one mob at a time, so what the
//! others get waits here until then, or until something else happens.

use super::moblist::MobList;
use super::turns::only_tells;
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
    /// Take the shoves out of what a mob did in its turn (the actions from `start` on), if that
    /// was all but for what clients are told. True: there is more, which has to be done before
    /// the next one's turn (`Sim::act_now`).
    #[inline]
    pub fn collect(&mut self, out: &mut Vec<Action>, start: usize, quiet: bool) -> bool {
        if out[start..].iter().any(|a| !matches!(a, Action::Nudge { .. }) && !only_tells(a, quiet)) {
            return true;
        }
        let mut kept = start;
        for i in start..out.len() {
            if let Action::Nudge { target, vel } = out[i] {
                self.add(target, vel);
                continue;
            }
            if kept < i {
                out.swap(kept, i);
            }
            kept += 1;
        }
        out.truncate(kept);
        false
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

    /// Whether shoves wait for a mob.
    #[inline]
    pub fn wait_for(&self, id: i32) -> bool {
        !self.of.is_empty() && self.of.contains_key(&id)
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

    fn pass_on(&self, m: &mut Mob, first: u32) {
        let mut i = first;
        while i != LAST {
            let s = &self.all[i as usize];
            nudge(m, s.vel);
            i = s.next;
        }
    }

    /// All that wait get what they are due.
    #[inline]
    pub fn rest(&mut self, mobs: &mut MobList) {
        if self.all.is_empty() {
            return;
        }
        for (id, (first, _)) in std::mem::take(&mut self.of) {
            if let Some(m) = mobs.get_mut(&id) {
                self.pass_on(m, first);
            }
        }
        self.all.clear();
    }
}
