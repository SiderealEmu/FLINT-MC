//! The world's random sequences (vanilla `RandomSequences`): every loot table draws from a
//! sequence of its own, made from the world's seed and the sequence's name, so a world gives
//! the same drops in the same order as in vanilla. Kept in
//! `data/minecraft/random_sequences.dat`. `/random` draws from them and starts them over.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;

use super::loot::Rand;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::rand::{sequence_seed, Random};

/// One sequence, shared by whoever draws from it.
pub type Sequence = Arc<Mutex<Random>>;

pub struct Sequences {
    world_seed: i64,
    state: Mutex<State>,
    dirty: AtomicBool,
    gate: Option<Gate>,
}

/// While levels tick side by side (`sim/apart.rs`), these are not the world's own.
struct Gate {
    way: Way,
    real: Arc<Sequences>,
}

enum Way {
    /// Whole levels wait for their turn before they draw, so all is drawn in vanilla's order.
    Wait(Box<dyn Fn() + Send + Sync>),
    /// Among areas of a level, where somebody draws all the time, everybody goes on from where the
    /// sequences were as the tick began (`Split`). The number: whose it is in the row. True: it
    /// has been handed in, and what is drawn now comes from the world's own.
    Fork(usize, AtomicBool),
}

/// The world's own sequences while there are forks of them. In the end each is where the only one
/// who drew from it left it, just as if nobody had been apart. If several did, in the same
/// tick and too far from each other to compare what they got, it goes on from a mix of where they
/// left it.
struct Split {
    how: How,
    /// As the tick began, of what was changed since (None: it had not begun).
    first: BTreeMap<String, Option<Random>>,
    changed: BTreeSet<String>,
    /// What was handed in and not taken over yet, with whether it was drawn from.
    forks: Vec<Vec<(String, Random, bool)>>,
}

struct State {
    how: How,
    /// By full name (`minecraft:blocks/gravel`).
    list: BTreeMap<String, Sequence>,
    split: Option<Split>,
}

impl State {
    /// Something is about to happen to the sequence of that name: false if something has already
    /// in this split.
    fn changes(&mut self, id: &str) -> bool {
        let Some(split) = &mut self.split else { return true };
        if !split.changed.insert(id.to_string()) {
            return false;
        }
        split.first.insert(id.to_string(), self.list.get(id).map(|s| s.lock().clone()));
        true
    }
}

/// What a new sequence starts from (`setSeedDefaults`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct How {
    pub salt: i32,
    pub world_seed: bool,
    pub sequence_id: bool,
}

impl Default for How {
    fn default() -> How {
        How { salt: 0, world_seed: true, sequence_id: true }
    }
}

/// Where a sequence goes on that two have drawn from at once.
fn mix(there: Option<(i64, i64)>, s: Random) -> Random {
    match (there, s.xoroshiro_state()) {
        (Some((lo, hi)), Some((l, h))) => Random::xoroshiro128(lo.rotate_left(17) ^ l, hi.rotate_left(31) ^ h),
        _ => s,
    }
}

fn full_name(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

impl Sequences {
    pub fn new(world_seed: i64) -> Sequences {
        Sequences { world_seed, state: Mutex::new(State { how: How::default(), list: BTreeMap::new(), split: None }), dirty: AtomicBool::new(false), gate: None }
    }

    /// The same ones, but `wait` is called before anything is drawn.
    pub fn behind(self: &Arc<Self>, wait: impl Fn() + Send + Sync + 'static) -> Sequences {
        self.gated(Way::Wait(Box::new(wait)))
    }

    fn gated(self: &Arc<Self>, way: Way) -> Sequences {
        Sequences { gate: Some(Gate { way, real: self.clone() }), ..Sequences::new(self.world_seed) }
    }

    /// From now on, and until `join`, so many draw from forks.
    pub fn split(&self, forks: usize) {
        let mut st = self.state.lock();
        st.split = Some(Split { how: st.how, first: BTreeMap::new(), changed: BTreeSet::new(), forks: (0..forks).map(|_| Vec::new()).collect() });
    }

    pub fn fork(self: &Arc<Self>, me: usize) -> Sequences {
        self.gated(Way::Fork(me, AtomicBool::new(false)))
    }

    /// A fork is not drawn from any more: what it came to is left with the world's own.
    pub fn hand_in(&self) {
        let Some(Gate { way: Way::Fork(me, passed), real }) = &self.gate else { return };
        if passed.swap(true, Ordering::Relaxed) {
            return;
        }
        let mine = std::mem::take(&mut self.state.lock().list);
        if mine.is_empty() {
            return;
        }
        let mine = mine.into_iter().map(|(id, s)| {
            let s = s.lock().clone();
            let drawn = s.xoroshiro_state() != real.as_it_began(&id).xoroshiro_state();
            (id, s, drawn)
        });
        let mine: Vec<_> = mine.collect();
        if let Some(split) = &mut real.state.lock().split {
            split.forks[*me] = mine;
        }
    }

    /// Take over what the first `n` forks came to. (In their order, whoever is through first.)
    pub fn take_over(&self, n: usize) {
        let mut st = self.state.lock();
        for i in 0..n {
            let Some(split) = &mut st.split else { return };
            for (id, s, drawn) in std::mem::take(&mut split.forks[i]) {
                self.dirty.store(true, Ordering::Relaxed);
                if !drawn {
                    st.list.entry(id).or_insert_with(|| Arc::new(Mutex::new(s)));
                    continue;
                }
                let s = if st.changes(&id) { s } else { mix(st.list.get(&id).and_then(|s| s.lock().xoroshiro_state()), s) };
                st.list.insert(id, Arc::new(Mutex::new(s)));
            }
        }
    }

    /// All forks are handed in.
    pub fn join(&self) {
        let n = self.state.lock().split.as_ref().map_or(0, |s| s.forks.len());
        self.take_over(n);
        self.state.lock().split = None;
    }

    /// The sequence of that full name as it was when the split began.
    fn as_it_began(&self, id: &str) -> Random {
        let st = self.state.lock();
        let first = st.split.as_ref().and_then(|s| s.first.get(id));
        let there = first.map_or_else(|| st.list.get(id).map(|s| s.lock().clone()), Clone::clone);
        there.unwrap_or_else(|| self.random(id, st.split.as_ref().map_or(st.how, |s| s.how)))
    }

    pub fn load(dir: &Path, world_seed: i64) -> Sequences {
        let s = Sequences::new(world_seed);
        let Ok(root) = crate::world::read_gzip_nbt(&dir.join("data/minecraft/random_sequences.dat")) else { return s };
        if let Some(data) = root.compound("data") {
            let int = |k: &str| data.int(k);
            // Worlds from before 1.20.2 have no salt: vanilla can't read those, and all sequences
            // begin anew.
            let Some(salt) = int("salt") else { return s };
            let mut st = s.state.lock();
            st.how = How { salt: salt as i32, world_seed: int("include_world_seed") != Some(0), sequence_id: int("include_sequence_id") != Some(0) };
            for (k, v) in data.compound("sequences").iter().flat_map(|c| c.0.iter()) {
                let Tag::Compound(c) = v else { continue };
                if let Some(&[lo, hi]) = c.long_array("source") {
                    st.list.insert(full_name(k), Arc::new(Mutex::new(Random::xoroshiro128(lo, hi))));
                }
            }
        }
        s
    }

    /// Write the file if anything was drawn since the last time.
    pub fn save(&self, dir: &Path) {
        if !self.dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        let mut data = Compound::new();
        {
            let st = self.state.lock();
            data.insert("salt", Tag::Int(st.how.salt));
            for (key, on) in [("include_world_seed", st.how.world_seed), ("include_sequence_id", st.how.sequence_id)] {
                // What is usual is not written down.
                if !on {
                    data.insert(key, Tag::Byte(0));
                }
            }
            let mut list = Compound::new();
            for (k, s) in &st.list {
                let Some((lo, hi)) = s.lock().xoroshiro_state() else { continue };
                let mut c = Compound::new();
                c.insert("source", Tag::LongArray(vec![lo, hi]));
                list.insert(k.clone(), Tag::Compound(c));
            }
            data.insert("sequences", Tag::Compound(list));
        }
        if let Err(e) = crate::world::write_saved_data(dir, "random_sequences", data) {
            log::warn!("could not save the random sequences: {e}");
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn create(&self, id: &str, how: How) -> Sequence {
        Arc::new(Mutex::new(self.random(id, how)))
    }

    fn random(&self, id: &str, how: How) -> Random {
        let seed = (if how.world_seed { self.world_seed } else { 0 }) ^ how.salt as i64;
        let (lo, hi) = sequence_seed(seed, how.sequence_id.then_some(id));
        Random::xoroshiro128(lo, hi)
    }

    /// The sequence of that name, begun if nothing has drawn from it yet.
    pub fn get(&self, id: &str) -> Sequence {
        let id = full_name(id);
        if let Some(g) = &self.gate {
            match &g.way {
                Way::Wait(wait) => wait(),
                Way::Fork(_, passed) if !passed.load(Ordering::Relaxed) => {
                    let mut st = self.state.lock();
                    return st.list.entry(id).or_insert_with_key(|id| Arc::new(Mutex::new(g.real.as_it_began(id)))).clone();
                }
                Way::Fork(..) => {}
            }
            return g.real.get(&id);
        }
        self.dirty.store(true, Ordering::Relaxed);
        let mut st = self.state.lock();
        st.changes(&id);
        let how = st.how;
        st.list.entry(id).or_insert_with_key(|id| self.create(id, how)).clone()
    }

    /// The same for something that may not draw at all: None if others have to have their turn first.
    /// It counts as begun either way.
    pub fn begin(&self, id: &str) -> Option<Sequence> {
        match &self.gate {
            Some(Gate { way: Way::Wait(_), real }) => {
                real.get(id);
                None
            }
            _ => Some(self.get(id)),
        }
    }

    /// `/random reset <sequence>`: start it over, by the world's rule or one of its own.
    pub fn reset(&self, id: &str, how: Option<How>) {
        let id = full_name(id);
        let mut st = self.state.lock();
        st.changes(&id);
        let s = self.create(&id, how.unwrap_or(st.how));
        st.list.insert(id, s);
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// `/random reset *`: start all over, from now on by the rule given. Returns how many
    /// there were.
    pub fn clear(&self, how: Option<How>) -> usize {
        let mut st = self.state.lock();
        if st.split.is_some() {
            st.list.keys().cloned().collect::<Vec<_>>().iter().for_each(|id| _ = st.changes(id));
        }
        if let Some(how) = how {
            st.how = how;
        }
        self.dirty.store(true, Ordering::Relaxed);
        std::mem::take(&mut st.list).len()
    }

    pub fn names(&self) -> Vec<String> {
        self.state.lock().list.keys().cloned().collect()
    }

    /// Dice for a loot roll: each table draws from its own sequence.
    pub fn dice(self: &Arc<Self>) -> Rand {
        Rand::world(self.clone())
    }

    /// Dice with a seed of their own (`withOptionalRandomSeed`: 0 means none).
    pub fn seeded(self: &Arc<Self>, seed: i64) -> Rand {
        if seed == 0 { self.dice() } else { Rand::seeded(seed) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loot;

    /// `/random reset * 7`.
    const SEVEN: How = How { salt: 7, world_seed: true, sequence_id: true };

    fn world() -> Sequences {
        let s = Sequences::new(12345);
        assert_eq!(s.clear(Some(SEVEN)), 0);
        s
    }

    fn dice(s: &Sequences, n: usize) -> Vec<i32> {
        (0..n).map(|_| s.get("t:dice").lock().next_int_bound(100) + 1).collect()
    }

    /// The numbers a vanilla 26.4.1 server gives for `/random value 1..100 t:dice` in a world
    /// with the seed 12345 after `/random reset * 7`, also after
    /// `/random reset t:dice 5 [false false]`.
    #[test]
    fn sequences_give_vanillas_numbers() {
        let s = world();
        assert_eq!(dice(&s, 8), [75, 9, 11, 4, 27, 68, 74, 67]);
        s.reset("t:dice", Some(How { salt: 5, ..How::default() }));
        assert_eq!(dice(&s, 4), [43, 71, 48, 99]);
        s.reset("t:dice", Some(How { salt: 5, world_seed: false, sequence_id: false }));
        assert_eq!(dice(&s, 4), [61, 84, 31, 27]);
        s.reset("t:dice", None);
        assert_eq!(dice(&s, 2), [75, 9]);
    }

    /// Areas that tick side by side: a sequence goes on where the only one who drew from it left it,
    /// and it does not matter who is through first.
    #[test]
    fn forks_come_together_the_same_way() {
        let after = |order: [usize; 3]| {
            let s = Arc::new(world());
            assert_eq!(dice(&s, 2), [75, 9]);
            s.split(3);
            let forks: Vec<Sequences> = (0..3).map(|i| s.fork(i)).collect();
            assert_eq!(dice(&forks[1], 2), [11, 4]);
            for f in [&forks[0], &forks[2]] {
                f.get("t:both").lock().next_int_bound(100);
            }
            forks[2].get("t:begun");
            for i in order {
                forks[i].hand_in();
            }
            s.join();
            assert_eq!(dice(&s, 2), [27, 68], "as if nobody had been apart");
            assert_eq!(s.names(), ["t:begun", "t:both", "t:dice"]);
            // (Somebody who still has a fork draws from the world's own now.)
            let both: Vec<i32> = (0..4).map(|i| if i % 2 == 0 { &*s } else { &forks[0] }.get("t:both").lock().next_int_bound(1000)).collect();
            both
        };
        assert_eq!(after([0, 1, 2]), after([2, 0, 1]));
    }

    /// Loot of the same world on the vanilla server, table by table.
    #[test]
    fn loot_comes_as_in_vanilla() {
        let s = Arc::new(world());
        let mut roll = |table: &str| -> Vec<(u8, &'static str)> {
            let ctx = loot::Ctx { origin: Some([0.5, 100.5, 0.5]), random: s.dice(), ..Default::default() };
            loot::roll(table, &ctx).iter().map(|i| (i.count, i.info().name)).collect()
        };
        let barter: Vec<_> = (0..6).flat_map(|_| roll("gameplay/piglin_bartering")).collect();
        assert_eq!(barter, [(1, "iron_boots"), (3, "leather"), (12, "spectral_arrow"), (26, "iron_nugget"), (1, "obsidian"), (1, "fire_charge")]);
        assert_eq!(roll("chests/simple_dungeon"), [(1, "name_tag"), (3, "melon_seeds"), (3, "melon_seeds"), (2, "bone"), (7, "rotten_flesh"), (4, "string")]);
        let gravel: Vec<_> = (0..6).flat_map(|_| roll("blocks/gravel")).map(|d| d.1).collect();
        assert_eq!(gravel, ["gravel", "gravel", "flint", "gravel", "gravel", "gravel"]);
    }

    #[test]
    fn sequences_go_on_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("flint-sequences-{}", std::process::id()));
        let s = world();
        dice(&s, 3);
        s.save(&dir);
        let s = Sequences::load(&dir, 12345);
        assert_eq!(s.names(), ["t:dice"]);
        assert_eq!(dice(&s, 5), [4, 27, 68, 74, 67]);
        assert_eq!(s.clear(Some(How { salt: 5, ..How::default() })), 1);
        s.save(&dir);
        let s = Sequences::load(&dir, 12345);
        assert_eq!(dice(&s, 4), [43, 71, 48, 99]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
