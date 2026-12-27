//! The scores of one objective, and between which numbers they lie.
//!
//! Data packs ask `execute as @e[scores={timer=100..}]` every tick, for dozens of timers, and nearly
//! always there is nobody. So each objective keeps the lowest and the highest score that entities and
//! players have: a range beyond them needs no search. A new score only ever moves these two apart.
//! Once the highest is reset nobody may be as high any more; that shows when a search finds
//! nobody after all, and then they are measured anew.

use super::scoreboard::Score;
use super::*;
use crate::command::selector::{Range, in_range};
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

/// Who has a score, as far as selectors tell them apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::game::sim) enum Whose {
    Entity,
    /// A name that begins as those of players do.
    Name,
    /// `#counter`, `$max`, `.x`: hardly ever a player.
    Sign,
}

impl Whose {
    fn of(h: &Holder) -> Whose {
        match h {
            Holder::Entity(_) => Whose::Entity,
            Holder::Name(n) if begins_with_sign(n) => Whose::Sign,
            Holder::Name(_) => Whose::Name,
        }
    }
}

pub(in crate::game::sim) fn begins_with_sign(name: &str) -> bool {
    !name.as_bytes().first().is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

#[derive(Debug, Default)]
pub(in crate::game::sim) struct Scores {
    all: FxHashMap<Holder, Score>,
    /// By `Whose`.
    spans: [Span; 3],
    /// How often there was nobody although there might have been, since the spans were measured.
    vain: AtomicU32,
}

/// No score is below or above these two.
#[derive(Debug)]
struct Span {
    low: AtomicI32,
    high: AtomicI32,
}

impl Default for Span {
    fn default() -> Span {
        Span { low: i32::MAX.into(), high: i32::MIN.into() }
    }
}

impl Span {
    fn set(&self, low: i32, high: i32) {
        self.low.store(low, Relaxed);
        self.high.store(high, Relaxed);
    }
    #[inline]
    fn add(&mut self, v: i32) {
        if v < *self.low.get_mut() {
            *self.low.get_mut() = v;
        }
        if v > *self.high.get_mut() {
            *self.high.get_mut() = v;
        }
    }
}

impl std::ops::Deref for Scores {
    type Target = FxHashMap<Holder, Score>;
    fn deref(&self) -> &FxHashMap<Holder, Score> {
        &self.all
    }
}

impl Clone for Scores {
    fn clone(&self) -> Scores {
        let new = Scores { all: self.all.clone(), ..Default::default() };
        new.measure();
        new
    }
}

impl Scores {
    /// Change a score, if there is one.
    #[inline]
    pub fn change<R>(&mut self, who: &Holder, f: impl FnOnce(&mut Score) -> R) -> Option<R> {
        let s = self.all.get_mut(who)?;
        let r = f(s);
        self.spans[Whose::of(who) as usize].add(s.value);
        Some(r)
    }
    /// The same, made as 0 if there is none.
    pub fn change_or_make<R>(&mut self, who: &Holder, f: impl FnOnce(&mut Score) -> R) -> R {
        let s = self.all.entry(who.clone()).or_default();
        let r = f(s);
        self.spans[Whose::of(who) as usize].add(s.value);
        r
    }
    /// Whether there was one.
    pub fn remove(&mut self, who: &Holder) -> bool {
        let had = self.all.remove(who).is_some();
        if had && self.all.is_empty() {
            self.spans = Default::default();
        }
        had
    }

    /// Whether somebody may have a score like that: a no is certain.
    #[inline]
    pub fn may(&self, whose: Whose, range: &Range<i64>) -> bool {
        let s = &self.spans[whose as usize];
        let (low, high) = (s.low.load(Relaxed) as i64, s.high.load(Relaxed) as i64);
        low <= high && range.0.is_none_or(|from| from <= high) && range.1.is_none_or(|to| to >= low)
    }

    /// There was nobody, although there might have been. Every now and then that is worth a look at all scores.
    pub fn in_vain(&self) {
        if self.vain.fetch_add(8, Relaxed) as usize >= self.all.len() {
            self.measure();
        }
    }

    fn measure(&self) {
        self.fitting(|_| false, usize::MAX);
    }

    /// The entities with a score like that, unless they are more than `most`.
    pub fn entities(&self, range: &Range<i64>, most: usize) -> Option<Vec<Uuid>> {
        self.fitting(|v| in_range(range, v as i64), most)
    }

    fn fitting(&self, fits: impl Fn(i32) -> bool, most: usize) -> Option<Vec<Uuid>> {
        let (mut spans, mut them) = ([(i32::MAX, i32::MIN); 3], Vec::new());
        for (h, s) in &self.all {
            let span = &mut spans[Whose::of(h) as usize];
            *span = (span.0.min(s.value), span.1.max(s.value));
            if let Holder::Entity(u) = h
                && fits(s.value)
            {
                if them.len() >= most {
                    return None;
                }
                them.push(*u);
            }
        }
        for (s, (low, high)) in self.spans.iter().zip(spans) {
            s.set(low, high);
        }
        self.vain.store(0, Relaxed);
        Some(them)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever has a score that is asked for is never left out, and after a while nobody is
    /// thought to be where nobody is.
    #[test]
    fn spans_hold_every_score() {
        let mut dice = fastrand::Rng::with_seed(3);
        let who: Vec<Holder> = (0..12).map(|i| if i % 3 == 0 { Holder::Entity(Uuid::from_u128(i)) } else { Holder::of(["#a", "Bob", "$x", "_y", ".z"][i as usize % 5]) }).collect();
        let mut s = Scores::default();
        let mut no = 0;
        for _ in 0..4000 {
            let h = &who[dice.usize(..who.len())];
            match dice.u8(..6) {
                0 => drop(s.remove(h)),
                1 => s.change_or_make(h, |s| s.value = dice.i32(-9..9)),
                2 => drop(s.change(h, |s| s.value += 1)),
                3 => s.in_vain(),
                _ => {
                    let from = dice.i64(-12..12);
                    let range = [(Some(from), None), (None, Some(from)), (Some(from), Some(from + 2))][dice.usize(..3)];
                    for whose in [Whose::Entity, Whose::Name, Whose::Sign] {
                        let some = s.iter().any(|(h, s)| Whose::of(h) == whose && in_range(&range, s.value as i64));
                        assert!(s.may(whose, &range) || !some, "{whose:?} {range:?}");
                        no += !s.may(whose, &range) as u32;
                    }
                    let them = s.entities(&range, usize::MAX).unwrap();
                    assert!(them.iter().all(|u| in_range(&range, s[&Holder::Entity(*u)].value as i64)));
                    assert_eq!(them.len(), s.iter().filter(|(h, s)| Whose::of(h) == Whose::Entity && in_range(&range, s.value as i64)).count());
                }
            }
        }
        assert!(no > 500, "{no}");
    }
}
