//! The world's random sequences (vanilla `RandomSequences`): every loot table draws from a
//! sequence of its own, made from the world's seed and the sequence's name, so a world gives
//! the same drops in the same order as in vanilla. Kept in
//! `data/minecraft/random_sequences.dat`. `/random` draws from them and starts them over.

use std::collections::BTreeMap;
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

/// While levels tick side by side (`sim/apart.rs`), each has to wait for its turn before it draws.
struct Gate {
    wait: Box<dyn Fn() + Send + Sync>,
    real: Arc<Sequences>,
}

struct State {
    how: How,
    /// By full name (`minecraft:blocks/gravel`).
    list: BTreeMap<String, Sequence>,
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

fn full_name(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

impl Sequences {
    pub fn new(world_seed: i64) -> Sequences {
        Sequences { world_seed, state: Mutex::new(State { how: How::default(), list: BTreeMap::new() }), dirty: AtomicBool::new(false), gate: None }
    }

    /// The same ones, but `wait` is called before anything is drawn.
    pub fn behind(self: &Arc<Self>, wait: impl Fn() + Send + Sync + 'static) -> Sequences {
        Sequences { gate: Some(Gate { wait: Box::new(wait), real: self.clone() }), ..Sequences::new(self.world_seed) }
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
        let seed = (if how.world_seed { self.world_seed } else { 0 }) ^ how.salt as i64;
        let (lo, hi) = sequence_seed(seed, how.sequence_id.then_some(id));
        Arc::new(Mutex::new(Random::xoroshiro128(lo, hi)))
    }

    /// The sequence of that name, begun if nothing has drawn from it yet.
    pub fn get(&self, id: &str) -> Sequence {
        if let Some(g) = &self.gate {
            (g.wait)();
            return g.real.get(id);
        }
        let id = full_name(id);
        self.dirty.store(true, Ordering::Relaxed);
        let mut st = self.state.lock();
        let how = st.how;
        st.list.entry(id).or_insert_with_key(|id| self.create(id, how)).clone()
    }

    /// `/random reset <sequence>`: start it over, by the world's rule or one of its own.
    pub fn reset(&self, id: &str, how: Option<How>) {
        let id = full_name(id);
        let mut st = self.state.lock();
        let s = self.create(&id, how.unwrap_or(st.how));
        st.list.insert(id, s);
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// `/random reset *`: start all over, from now on by the rule given. Returns how many
    /// there were.
    pub fn clear(&self, how: Option<How>) -> usize {
        let mut st = self.state.lock();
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
