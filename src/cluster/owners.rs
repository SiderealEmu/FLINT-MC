//! Which machine owns which land. The lead keeps this list, and nobody else decides anything about it.
//!
//! Land is owned by tiles of 4 x 4 chunks. A chunk may only be loaded by the machine that owns its tile and the
//! eight around it: what makes land (the generator) leaves half-made chunks that far around what it was asked
//! for. So no chunk is ever on two machines, and two machines never see each other's land.
//!
//! What hangs together of one machine's land is a *patch*. Patches that do not touch have nothing to do
//! with each other and can be anywhere. Where two machines want the same land their patches have met, and
//! become one: the lighter of the two moves to where the other one is.

use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, BTreeSet};

/// The lead is the first one.
pub type Machine = u32;
pub const LEAD: Machine = 0;

/// How many chunks a tile is wide.
pub const TILE: i32 = 4;

/// So many looks (`Owners::spread`) a patch has to stand apart before it moves to another machine by itself.
const SETTLED: u32 = 5;

/// A tile, in the dimension with this number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tile {
    pub dim: u16,
    pub x: i32,
    pub z: i32,
}

impl Tile {
    pub fn of_chunk(dim: u16, x: i32, z: i32) -> Tile {
        Tile { dim, x: x.div_euclid(TILE), z: z.div_euclid(TILE) }
    }

    /// Itself and the eight around it.
    pub fn around(self) -> impl Iterator<Item = Tile> {
        (-1..=1).flat_map(move |z| (-1..=1).map(move |x| Tile { x: self.x + x, z: self.z + z, ..self }))
    }
}

/// A patch goes to another machine, with everybody in it.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Move {
    pub from: Machine,
    pub to: Machine,
    /// All that is given away.
    pub land: Vec<Tile>,
    /// What those in it were waiting for besides.
    pub wished: Vec<Tile>,
}

/// What a machine said of itself last.
#[derive(Default)]
struct About {
    /// Where its players are, one for each.
    players: Vec<Tile>,
    /// What has to stay with the lead. Of a helper's land: what has to go there.
    pinned: FxHashSet<Tile>,
    /// It is about to leave: all it has goes to the lead.
    retires: bool,
}

/// A wish for land that somebody else has.
#[derive(Clone, Copy)]
struct Wish {
    by: Machine,
    /// Where the one is who needs it, if that is somewhere else (on the other side of a portal).
    from: Option<Tile>,
}

#[derive(Default)]
pub struct Owners {
    land: FxHashMap<Tile, Machine>,
    /// In the order of their places.
    wishes: BTreeMap<Tile, Vec<Wish>>,
    machines: BTreeMap<Machine, About>,
    moving: Vec<Move>,
    /// A patch that could move to where there is more room, and for how many looks it could.
    apart: Option<(Tile, Machine, u32)>,
}

impl Owners {
    /// One more machine, which has nothing yet.
    pub fn join(&mut self, m: Machine) {
        self.machines.entry(m).or_default();
    }

    /// A machine is gone. What it had is free, and given to who waited for it.
    pub fn gone(&mut self, m: Machine) -> Vec<(Machine, Tile)> {
        self.machines.remove(&m);
        self.wishes.retain(|_, all| {
            all.retain(|w| w.by != m);
            !all.is_empty()
        });
        self.moving.retain(|v| v.from != m && v.to != m);
        let had: Vec<Tile> = self.land.iter().filter(|(_, o)| **o == m).map(|(t, _)| *t).collect();
        self.back(m, &had)
    }

    pub fn owner(&self, t: Tile) -> Option<Machine> {
        self.land.get(&t).copied()
    }

    /// A machine wants to go, and gets nothing new.
    pub fn retires(&mut self, m: Machine) {
        if let Some(a) = self.machines.get_mut(&m) {
            a.retires = true;
        }
    }

    /// Those that wanted to go and have nothing any more. Each is told once.
    pub fn retired(&mut self) -> Vec<Machine> {
        let all: Vec<Machine> = self.machines.iter().filter(|(_, a)| a.retires && a.players.is_empty()).map(|(m, _)| *m).collect();
        let free = |m: &Machine| !self.land.values().any(|o| o == m) && !self.moving.iter().any(|v| v.from == *m || v.to == *m);
        let gone: Vec<Machine> = all.into_iter().filter(free).collect();
        gone.iter().for_each(|m| _ = self.machines.remove(m));
        gone
    }

    /// How many players a machine has.
    pub fn load(&self, m: Machine) -> usize {
        self.machines.get(&m).map_or(0, |a| a.players.len())
    }

    /// The machine with the fewest players, for somebody new.
    pub fn idlest(&self) -> Machine {
        self.machines.iter().filter(|(_, a)| !a.retires).min_by_key(|(m, a)| (a.players.len(), **m)).map_or(LEAD, |(m, _)| *m)
    }

    /// All of it in one line, for whoever looks for what goes wrong.
    #[cfg(test)]
    pub fn told(&self) -> String {
        let of = |m: Machine| {
            let has: BTreeSet<Tile> = self.land.iter().filter(|(_, o)| **o == m).map(|(t, _)| *t).collect();
            let wants: Vec<Tile> = self.wishes.iter().filter(|(_, all)| all.iter().any(|w| w.by == m)).map(|(t, _)| *t).collect();
            let name = |t: Option<&Tile>| t.map_or(String::new(), |t| format!(" ({} {} in {} first)", t.x, t.z, t.dim));
            format!("machine {m} has {}{} and wants {}{}, {} player(s)", has.len(), name(has.first()), wants.len(), name(wants.first()), self.load(m))
        };
        let moving: Vec<String> = self.moving.iter().map(|v| format!("{} + {} from {} to {}", v.land.len(), v.wished.len(), v.from, v.to)).collect();
        format!("{}; on its way: [{}]", self.machines.keys().map(|m| of(*m)).collect::<Vec<_>>().join("; "), moving.join(", "))
    }

    /// Where a machine's players are, and what has to stay with it.
    pub fn about(&mut self, m: Machine, players: Vec<Tile>, pinned: impl IntoIterator<Item = Tile>) {
        if let Some(a) = self.machines.get_mut(&m) {
            (a.players, a.pinned) = (players, pinned.into_iter().collect());
        }
    }

    /// A machine needs these tiles. Returns those it has from now on (or had already). The others belong to
    /// somebody: it gets them later, or has to give up its own.
    pub fn ask(&mut self, m: Machine, tiles: &[Tile], from: Option<Tile>) -> Vec<Tile> {
        // (What is on its way to somebody else does not grow any more.)
        let leaving: FxHashSet<Tile> = self.moving.iter().filter(|v| v.from == m).flat_map(|v| &v.land).copied().collect();
        let mut got = Vec::new();
        for &t in tiles {
            match self.land.get(&t) {
                Some(&o) if o == m => got.push(t),
                None if !t.around().any(|n| leaving.contains(&n)) => {
                    self.land.insert(t, m);
                    self.fulfilled(t, m);
                    got.push(t);
                }
                _ => {
                    let all = self.wishes.entry(t).or_default();
                    match all.iter_mut().find(|w| w.by == m) {
                        Some(w) => w.from = from.or(w.from),
                        None => all.push(Wish { by: m, from }),
                    }
                }
            }
        }
        got
    }

    fn fulfilled(&mut self, t: Tile, m: Machine) {
        if let Some(all) = self.wishes.get_mut(&t) {
            all.retain(|w| w.by != m);
            if all.is_empty() {
                self.wishes.remove(&t);
            }
        }
    }

    /// A machine does not wait for these any more.
    pub fn never_mind(&mut self, m: Machine, tiles: &[Tile]) {
        tiles.iter().for_each(|&t| self.fulfilled(t, m));
    }

    /// A machine has no use for these tiles any more, and has saved all there was. Returns who has them now.
    pub fn back(&mut self, m: Machine, tiles: &[Tile]) -> Vec<(Machine, Tile)> {
        let mut given = Vec::new();
        for &t in tiles {
            if self.land.get(&t) != Some(&m) {
                continue;
            }
            self.land.remove(&t);
            let next = self.wishes.get(&t).and_then(|all| all.iter().map(|w| w.by).find(|&b| b != m && !self.leaves(b, t)));
            if let Some(next) = next {
                self.land.insert(t, next);
                self.fulfilled(t, next);
                given.push((next, t));
            }
        }
        given
    }

    /// Wishes for land that is free: it was beside a patch on its way when it was asked for.
    pub fn overdue(&mut self) -> Vec<(Machine, Tile)> {
        let free: Vec<(Tile, Vec<Machine>)> = self.wishes.iter().filter(|(t, _)| !self.land.contains_key(t)).map(|(t, all)| (*t, all.iter().map(|w| w.by).collect())).collect();
        let mut given = Vec::new();
        for (t, by) in free {
            if let Some(m) = by.into_iter().find(|&m| !self.leaves(m, t)) {
                self.land.insert(t, m);
                self.fulfilled(t, m);
                given.push((m, t));
            }
        }
        given
    }

    /// Whether land at `t` would come to a patch of `m`'s that is on its way to somebody else.
    fn leaves(&self, m: Machine, t: Tile) -> bool {
        self.moving.iter().any(|v| v.from == m && v.land.iter().any(|l| t.around().any(|n| n == *l)))
    }

    /// What was to move has moved: saved, and gone from where it was. Returns what the new owner has of it.
    pub fn moved(&mut self, from: Machine, to: Machine, tiles: &[Tile]) -> Vec<Tile> {
        let mut ours = Vec::new();
        if let Some(i) = self.moving.iter().position(|v| v.from == from && v.to == to) {
            self.moving.swap_remove(i);
        }
        let there = self.machines.contains_key(&to);
        for &t in tiles {
            if self.land.get(&t) == Some(&from) {
                if there {
                    self.land.insert(t, to);
                    self.fulfilled(t, to);
                    ours.push(t);
                } else {
                    self.land.remove(&t);
                }
            }
        }
        ours
    }

    /// What hangs together with these tiles of all that `m` has and wishes for.
    fn patch(&self, m: Machine, seeds: impl IntoIterator<Item = Tile>) -> Patch {
        let mut p = Patch::default();
        let wishes = |t: &Tile| self.wishes.get(t).is_some_and(|all| all.iter().any(|w| w.by == m));
        let mut open: Vec<Tile> = seeds.into_iter().collect();
        while let Some(t) = open.pop() {
            let new = match self.land.get(&t) {
                Some(o) if *o == m => p.land.insert(t),
                _ if wishes(&t) => p.wished.insert(t),
                _ => false,
            };
            if new {
                open.extend(t.around());
            }
        }
        if let Some(a) = self.machines.get(&m) {
            p.players = a.players.iter().filter(|t| p.has(t)).count();
            p.pinned = m == LEAD && a.pinned.iter().any(|t| p.has(t));
        }
        p
    }

    /// Whether a patch of `m`'s is part of one that is on its way, or touches one that leaves there or is about to
    /// come.
    fn is_moving(&self, m: Machine, p: &Patch) -> bool {
        self.moving.iter().any(|v| {
            v.land.iter().any(|t| p.land.contains(t)) || (v.from == m || v.to == m) && v.land.iter().chain(&v.wished).any(|t| t.around().any(|n| p.land.contains(&n) || p.wished.contains(&n)))
        })
    }

    /// Which patches have to move, as two machines want the same land. Each is told once.
    pub fn decide(&mut self) -> Vec<Move> {
        let mut new = Vec::new();
        let all: Vec<(Tile, Wish)> = self.wishes.iter().flat_map(|(t, w)| w.iter().map(move |w| (*t, *w))).collect();
        let home: Vec<(Machine, Tile)> = self.machines.iter().filter(|(m, _)| **m != LEAD).flat_map(|(m, a)| a.pinned.iter().map(|t| (*m, *t))).collect();
        let retire = |m: &Machine| self.machines.get(m).is_some_and(|a| a.retires);
        let mut leave: Vec<(Machine, Tile)> = self.land.iter().filter(|(_, m)| retire(m)).map(|(t, m)| (*m, *t)).collect();
        leave.sort_unstable();
        for (m, t) in home.into_iter().chain(leave) {
            let p = self.patch(m, [t]);
            if !p.land.is_empty() && !self.is_moving(m, &p) {
                let v = p.goes(m, LEAD);
                self.moving.push(v.clone());
                new.push(v);
            }
        }
        let mut looked: BTreeSet<(Machine, Tile)> = BTreeSet::new();
        for (t, w) in all {
            // (Free by now, but next to what is leaving: it is asked for again.)
            let Some(&owner) = self.land.get(&t) else { continue };
            if owner == w.by || looked.contains(&(w.by, t)) {
                continue;
            }
            let asks = self.patch(w.by, [t].into_iter().chain(w.from));
            looked.extend(asks.wished.iter().map(|t| (w.by, *t)));
            let has = self.patch(owner, [t]);
            if self.is_moving(w.by, &asks) || self.is_moving(owner, &has) {
                continue;
            }
            // (The same on both sides: to where there are fewer.)
            let comes = (has.players, self.load(w.by)) < (asks.players, self.load(owner)) || (has.players, self.load(w.by), owner) == (asks.players, self.load(owner), owner.max(w.by));
            let v = match (has.pinned, asks.pinned) {
                (false, true) => has.goes(owner, w.by),
                (false, false) if comes && !self.machines.get(&w.by).is_some_and(|a| a.retires) => has.goes(owner, w.by),
                (_, false) => asks.goes(w.by, owner),
                // (Neither can go. Only the lead pins anything, so that this does not happen.)
                (true, true) => continue,
            };
            self.moving.push(v.clone());
            new.push(v);
        }
        new
    }

    /// Whether a patch could move to where there is more room, looked at now and again. It has to stand alone
    /// for a while, and nothing else may be going on.
    pub fn spread(&mut self) -> Option<Move> {
        let best = self.could_spread();
        let n = match (&best, self.apart) {
            (Some((seed, to, _)), Some((s, t, n))) if *to == t && best.as_ref().is_some_and(|b| b.2.land.contains(&s)) => {
                self.apart = Some((*seed, t, n + 1));
                n + 1
            }
            (Some((seed, to, _)), _) => {
                self.apart = Some((*seed, *to, 1));
                1
            }
            (None, _) => {
                self.apart = None;
                0
            }
        };
        if n < SETTLED {
            return None;
        }
        self.apart = None;
        let (_, to, p) = best?;
        let from = self.owner(*p.land.first()?)?;
        let v = p.goes(from, to);
        self.moving.push(v.clone());
        Some(v)
    }

    fn could_spread(&self) -> Option<(Tile, Machine, Patch)> {
        if !self.moving.is_empty() || self.wishes.keys().any(|t| self.land.contains_key(t)) {
            return None;
        }
        let to = self.idlest();
        let (from, about) = self.machines.iter().max_by_key(|(m, a)| (a.players.len(), std::cmp::Reverse(**m)))?;
        let room = about.players.len().checked_sub(self.load(to))? / 2;
        let mut left: BTreeSet<Tile> = about.players.iter().copied().filter(|t| self.owner(*t) == Some(*from)).collect();
        let mut best: Option<(Tile, Machine, Patch)> = None;
        while let Some(seed) = left.pop_first() {
            let p = self.patch(*from, [seed]);
            left.retain(|t| !p.land.contains(t));
            if !p.pinned && (1..=room).contains(&p.players) && best.as_ref().is_none_or(|b| b.2.players < p.players) {
                best = Some((seed, to, p));
            }
        }
        best
    }
}

#[derive(Default)]
struct Patch {
    land: BTreeSet<Tile>,
    wished: BTreeSet<Tile>,
    players: usize,
    pinned: bool,
}

impl Patch {
    fn has(&self, t: &Tile) -> bool {
        self.land.contains(t) || self.wished.contains(t)
    }

    fn goes(self, from: Machine, to: Machine) -> Move {
        Move { from, to, land: self.land.into_iter().collect(), wished: self.wished.into_iter().collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: i32, z: i32, r: i32) -> Vec<Tile> {
        (-r..=r).flat_map(|i| (-r..=r).map(move |j| Tile { dim: 0, x: x + j, z: z + i })).collect()
    }

    fn with(n: u32) -> Owners {
        let mut o = Owners::default();
        (0..n).for_each(|m| o.join(m));
        o
    }

    #[test]
    fn free_land_is_given_at_once_and_only_once() {
        let mut o = with(2);
        let all = square(0, 0, 2);
        assert_eq!(o.ask(1, &all, None), all);
        assert_eq!(o.ask(1, &all, None), all, "asked again it is still there");
        assert!(o.ask(0, &[all[3]], None).is_empty());
        assert_eq!(o.back(1, &all), vec![(0, all[3])], "who waited has it now");
        assert_eq!(o.owner(all[3]), Some(0));
        assert_eq!(o.owner(all[4]), None);
        assert!(o.back(1, &[all[3]]).is_empty() && o.owner(all[3]) == Some(0), "nobody gives back what is not theirs");
    }

    #[test]
    fn who_leaves_gives_all_it_has_to_the_lead() {
        let mut o = with(2);
        let (here, there) = (square(0, 0, 1), square(20, 0, 1));
        o.ask(1, &[here.clone(), there.clone()].concat(), None);
        o.about(1, square(0, 0, 0), []);
        assert!(o.decide().is_empty() && o.retired().is_empty());
        o.retires(1);
        assert_eq!(o.idlest(), LEAD);
        let all = o.decide();
        assert_eq!(all.iter().map(|v| (v.from, v.to, v.land.len())).collect::<Vec<_>>(), [(1, 0, 9), (1, 0, 9)]);
        assert!(o.decide().is_empty(), "they are told once");
        o.about(1, Vec::new(), []);
        o.moved(1, 0, &all[0].land);
        assert!(o.retired().is_empty());
        o.moved(1, 0, &all[1].land);
        assert_eq!((o.retired(), o.retired()), (vec![1], vec![]));
        assert_eq!(o.owner(here[0]), Some(0));
    }

    #[test]
    fn who_has_to_be_with_the_lead_goes_there() {
        let mut o = with(2);
        let at = square(0, 0, 1);
        o.ask(1, &at, None);
        o.about(1, square(0, 0, 0), square(0, 0, 0));
        let all = o.decide();
        assert_eq!((all.len(), all[0].to), (1, LEAD));
        o.moved(1, 0, &all[0].land);
        o.about(1, Vec::new(), []);
        // (And stays there, however many want that land.)
        o.about(0, square(0, 0, 0), square(0, 0, 0));
        o.ask(1, &square(2, 0, 1), None);
        o.about(1, vec![square(2, 0, 0)[0]; 5], []);
        let all = o.decide();
        assert_eq!((all.len(), all[0].from, all[0].to), (1, 1, 0));
    }

    #[test]
    fn where_patches_meet_the_lighter_one_moves() {
        let mut o = with(3);
        o.ask(1, &square(0, 0, 3), None);
        o.ask(2, &square(10, 0, 3), None);
        o.about(1, square(0, 0, 0), []);
        o.about(2, [square(10, 0, 0), square(9, 0, 0)].concat(), []);
        assert!(o.decide().is_empty());
        // The one player walks over.
        let want = square(4, 0, 3);
        let got = o.ask(1, &want, None);
        assert!(got.len() < want.len());
        let all = o.decide();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].from, all[0].to), (1, 2));
        assert!(square(0, 0, 3).iter().all(|t| all[0].land.contains(t)) && !all[0].wished.is_empty());
        assert!(o.decide().is_empty(), "said once");
        // It does not grow while it goes.
        assert!(o.ask(1, &square(0, 4, 0), None).is_empty());
        let land = all[0].land.clone();
        // (As `World::land_leaves` does.)
        o.never_mind(1, &all[0].wished);
        assert_eq!(o.moved(1, 2, &land), land);
        assert!(land.iter().all(|t| o.owner(*t) == Some(2)));
        assert!(o.decide().is_empty() && o.wishes.len() == 1, "only what was asked for at last is open: {}", o.wishes.len());
    }

    #[test]
    fn what_is_pinned_stays() {
        let mut o = with(2);
        o.ask(0, &square(0, 0, 3), None);
        o.ask(1, &square(7, 0, 3), None);
        o.about(0, vec![], square(0, 0, 0));
        o.about(1, square(7, 0, 1), []);
        o.ask(0, &square(4, 0, 0), None);
        let all = o.decide();
        assert_eq!((all.len(), all[0].from, all[0].to), (1, 1, 0));
    }

    #[test]
    fn through_a_portal_the_land_before_it_counts() {
        let mut o = with(3);
        let there = |t: Tile| Tile { dim: 1, ..t };
        let other: Vec<Tile> = square(0, 0, 3).into_iter().map(there).collect();
        o.ask(1, &square(0, 0, 3), None);
        o.ask(2, &other, None);
        o.about(1, square(0, 0, 0), []);
        o.about(2, [other[0]; 3].to_vec(), []);
        o.ask(1, &[other[5]], Some(square(0, 0, 0)[0]));
        let all = o.decide();
        assert_eq!((all.len(), all[0].from, all[0].to), (1, 1, 2));
        assert_eq!(all[0].land.len(), 49);
    }

    #[test]
    fn who_stands_alone_moves_to_an_idle_machine() {
        let mut o = with(2);
        o.ask(0, &[square(0, 0, 3), square(20, 0, 3)].concat(), None);
        o.about(0, [square(0, 0, 0), square(20, 0, 0)].concat(), square(0, 0, 0));
        let all: Vec<Move> = (0..SETTLED).filter_map(|_| o.spread()).collect();
        assert_eq!(all.len(), 1);
        let mut land = square(20, 0, 3);
        land.sort();
        assert_eq!((all[0].to, &all[0].land), (1, &land));
        o.moved(0, 1, &all[0].land);
        o.about(0, square(0, 0, 0), square(0, 0, 0));
        o.about(1, square(20, 0, 0), []);
        assert!((0..20).all(|_| o.spread().is_none()), "and it stays there");
        // One alone is as well off anywhere.
        o.about(1, vec![], []);
        assert!((0..20).all(|_| o.spread().is_none()));
    }

    /// Players walk about at random on a few machines, and every step follows the rules the machines do.
    #[test]
    fn nobody_waits_for_ever_and_no_land_is_lost() {
        for seed in 0..60 {
            let mut rng = fastrand::Rng::with_seed(seed);
            let n = rng.u32(2..5);
            let mut o = with(n);
            let mut at: Vec<(Machine, Tile)> = (0..rng.usize(2..8)).map(|i| (i as u32 % n, Tile { dim: 0, x: rng.i32(-12..12), z: rng.i32(-12..12) })).collect();
            let mut open: Vec<Move> = Vec::new();
            let round = |o: &mut Owners, at: &mut Vec<(Machine, Tile)>, open: &mut Vec<Move>| {
                // What was decided in the round before happens in this one.
                for v in open.drain(..) {
                    at.iter_mut().filter(|p| p.0 == v.from && (v.land.contains(&p.1) || v.wished.contains(&p.1))).for_each(|p| p.0 = v.to);
                    o.moved(v.from, v.to, &v.land);
                }
                for m in 0..n {
                    let need: BTreeSet<Tile> = at.iter().filter(|p| p.0 == m).flat_map(|p| square(p.1.x, p.1.z, 2)).collect();
                    let idle: Vec<Tile> = o.land.iter().filter(|(t, w)| **w == m && !need.contains(t)).map(|(t, _)| *t).collect();
                    o.back(m, &idle);
                    let over: Vec<Tile> = o.wishes.keys().filter(|t| !need.contains(t)).copied().collect();
                    o.never_mind(m, &over);
                    o.ask(m, &need.into_iter().collect::<Vec<_>>(), None);
                    let pins = at.iter().filter(|p| p.0 == m && m == LEAD).map(|p| p.1).take(1).collect::<Vec<_>>();
                    o.about(m, at.iter().filter(|p| p.0 == m).map(|p| p.1).collect(), pins);
                }
                open.extend(o.decide());
                open.extend(o.spread());
            };
            for _ in 0..60 {
                for p in &mut at {
                    (p.1.x, p.1.z) = if rng.u8(..40) == 0 { (rng.i32(-12..12), rng.i32(-12..12)) } else { (p.1.x + rng.i32(-1..2), p.1.z + rng.i32(-1..2)) };
                }
                round(&mut o, &mut at, &mut open);
            }
            // They stand still: soon everybody has all they need.
            for _ in 0..40 {
                round(&mut o, &mut at, &mut open);
            }
            for p in &at {
                assert!(square(p.1.x, p.1.z, 2).iter().all(|t| o.owner(*t) == Some(p.0)), "seed {seed}: {p:?} waits");
            }
        }
    }
}
