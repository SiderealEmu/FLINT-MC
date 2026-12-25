//! Sets of events: which ones a plugin hears of, or any of them.

use super::Ev;

const WORDS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Evs([u64; WORDS]);

const _: () = assert!(Ev::ALL.len() <= WORDS * 64, "make it wider");

const fn place(ev: Ev) -> (usize, u32) {
    (ev as usize / 64, ev as u32 % 64)
}

impl Evs {
    pub const NONE: Evs = Evs([0; WORDS]);

    pub const ALL: Evs = {
        let mut all = Evs::NONE;
        let mut i = 0;
        while i < Ev::ALL.len() {
            let (word, bit) = place(Ev::ALL[i]);
            all.0[word] |= 1 << bit;
            i += 1;
        }
        all
    };

    #[inline]
    pub const fn has(&self, ev: Ev) -> bool {
        let (word, bit) = place(ev);
        self.0[word] >> bit & 1 != 0
    }

    #[inline]
    pub fn set(&mut self, ev: Ev, on: bool) {
        let (word, bit) = place(ev);
        self.0[word] = self.0[word] & !(1 << bit) | (on as u64) << bit;
    }

    /// Those of either.
    pub fn and(self, other: Evs) -> Evs {
        Evs(std::array::from_fn(|i| self.0[i] | other.0[i]))
    }

    /// Those that are not in `other`.
    pub fn without(self, other: Evs) -> Evs {
        Evs(std::array::from_fn(|i| self.0[i] & !other.0[i]))
    }
}

#[test]
fn sets_of_events() {
    assert!(Ev::ALL.iter().all(|&ev| Evs::ALL.has(ev) && !Evs::NONE.has(ev)));
    let mut some = Evs::NONE;
    for &ev in Ev::ALL {
        some.set(ev, true);
        assert_eq!(Ev::ALL.iter().filter(|&&e| some.has(e)).collect::<Vec<_>>(), [&ev]);
        assert_eq!((some.and(Evs::NONE), some.without(Evs::ALL), Evs::ALL.without(some).and(some)), (some, Evs::NONE, Evs::ALL));
        some.set(ev, false);
        assert_eq!(some, Evs::NONE);
    }
}
