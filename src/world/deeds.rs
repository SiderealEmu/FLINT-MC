//! Land of a world that runs on several machines (`crate::cluster`): which of it is this machine's.
//!
//! For the rest of the program land of another machine is land that is not there yet: whoever needs it asks
//! for it, and waits as for the generator. It is there once this machine has been given the land, or never, if
//! whoever asked goes to the machine that has it. Chunks that are in memory are always of our own land, so that
//! only asking for one that is not costs anything; and without other machines there is no such list at all.

use super::{ChunkPos, LiveChunk, World};
use super::dim::Dim;
use crate::cluster::owners::{TILE, Tile};
use parking_lot::{Condvar, Mutex};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Where land is asked for: the lead. Nothing here waits for an answer.
pub trait Office: Send + Sync {
    /// These are needed. Returns those that are ours already; others come with `World::given`. `now`: the game
    /// stands still until then. `from`: where the one is who needs them, if that is somewhere else.
    fn ask(&self, tiles: &[Tile], from: Option<Tile>, now: bool) -> Vec<Tile>;
    /// They are not waited for any more.
    fn never_mind(&self, tiles: &[Tile]);
    /// They are free: everything is saved, and nothing of them is in memory.
    fn back(&self, tiles: &[Tile]);
}

/// So long the game stands still for land that another machine has. That one gives it up if it can.
const PATIENCE: Duration = Duration::from_secs(5);

type At = (i32, i32);

#[derive(Default)]
struct State {
    /// With each how often it was found idle in a row.
    ours: FxHashMap<At, u8>,
    /// On its way to another machine: nothing is loaded there any more.
    leaving: FxHashSet<At>,
    asked: FxHashSet<At>,
    /// Chunks that are asked of the generator or the disk once the land is ours, and whether the game itself
    /// needs them.
    waits: FxHashMap<ChunkPos, bool>,
    /// Chunks another machine kept although the game stood still for them, as they were saved last, and
    /// since when.
    borrowed: FxHashMap<ChunkPos, (Arc<LiveChunk>, u32)>,
}

pub struct Deeds {
    office: Arc<dyn Office>,
    state: Mutex<State>,
    came: Condvar,
}

thread_local! {
    static BEHALF: Cell<Option<Tile>> = const { Cell::new(None) };
}

/// The land that `f` asks for is for somebody who stands here (in front of a portal to it, say). If another
/// machine keeps it, this is the place that moves there.
pub fn on_behalf<R>(d: Dim, pos: [f64; 3], f: impl FnOnce() -> R) -> R {
    let p = ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32);
    let was = BEHALF.replace(Some(Tile::of_chunk(d.index() as u16, p.x, p.z)));
    let r = f();
    BEHALF.set(was);
    r
}

fn tile(p: ChunkPos) -> At {
    (p.x.div_euclid(TILE), p.z.div_euclid(TILE))
}

fn around((x, z): At) -> impl Iterator<Item = At> {
    (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| (x + dx, z + dz)))
}

impl State {
    /// These are ours. (Before the lock is let go of: whoever takes them away again finds them here.)
    fn marked(&mut self, tiles: &[Tile]) {
        for t in tiles {
            self.ours.insert((t.x, t.z), 0);
            self.asked.remove(&(t.x, t.z));
        }
    }

    /// Whether a chunk of this tile may be loaded.
    fn may(&self, t: At) -> bool {
        around(t).all(|n| self.ours.contains_key(&n) && (self.leaving.is_empty() || !self.leaving.contains(&n)))
    }
}

impl World {
    /// From now on only land that `office` gives is this machine's. Before anything is loaded.
    pub fn share(&self, office: Arc<dyn Office>) {
        let _ = self.deeds.set(Deeds { office, state: Default::default(), came: Condvar::new() });
    }

    /// The same for another dimension of a world.
    pub(super) fn share_like(&self, overworld: &World) {
        if let Some(d) = overworld.deeds.get() {
            self.share(d.office.clone());
        }
    }

    /// Whether other machines have land of it, or may have.
    pub fn is_shared(&self) -> bool {
        self.deeds.get().is_some()
    }

    /// Whether any land of it is ours, or about to be.
    pub fn has_land(&self) -> bool {
        self.deeds.get().is_some_and(|d| {
            let s = d.state.lock();
            !s.ours.is_empty() || !s.asked.is_empty()
        })
    }

    fn named(&self, t: At) -> Tile {
        Tile { dim: self.dim().index() as u16, x: t.0, z: t.1 }
    }

    /// Whether the chunk is in land of another machine, or may be.
    #[inline]
    pub(super) fn elsewhere(&self, pos: ChunkPos) -> bool {
        self.deeds.get().is_some_and(|d| !d.state.lock().may(tile(pos)))
    }

    /// Whether all land that far around a chunk is ours. It is asked for otherwise.
    pub fn has_land_around(&self, pos: ChunkPos, r: i32) -> bool {
        let Some(d) = self.deeds.get() else { return true };
        let mut s = d.state.lock();
        let (lo, hi) = (tile(ChunkPos { x: pos.x - r, z: pos.z - r }), tile(ChunkPos { x: pos.x + r, z: pos.z + r }));
        let all = (lo.0 - 1..=hi.0 + 1).flat_map(|x| (lo.1 - 1..=hi.1 + 1).map(move |z| (x, z)));
        let missing: Vec<At> = all.filter(|t| !s.ours.contains_key(t) || s.leaving.contains(t)).collect();
        let new: Vec<Tile> = missing.iter().filter(|t| !s.ours.contains_key(t) && !s.asked.contains(t)).map(|t| self.named(*t)).collect();
        if !new.is_empty() {
            s.asked.extend(new.iter().map(|t| (t.x, t.z)));
            let ours = d.office.ask(&new, BEHALF.get(), false);
            s.marked(&ours);
            drop(s);
            if !ours.is_empty() {
                d.came.notify_all();
                self.land_came();
            }
            return ours.len() == missing.len();
        }
        missing.is_empty()
    }

    /// The chunk is asked for once its land is ours.
    pub(super) fn wait_for_land(&self, pos: ChunkPos, game: bool, now: bool) {
        let Some(d) = self.deeds.get() else { return };
        let mut s = d.state.lock();
        // (Somebody is interested in it: see `Host::interest`.)
        {
            let mut all = self.pending[pos.shard()].lock();
            let asked = all.entry(pos).or_insert(None);
            if game {
                *asked = Some(self.look_at_clock());
            }
        }
        *s.waits.entry(pos).or_insert(false) |= game;
        let new: Vec<Tile> = around(tile(pos)).filter(|t| !s.ours.contains_key(t) && (now || !s.asked.contains(t))).map(|t| self.named(t)).collect();
        if new.is_empty() {
            drop(s);
            return self.land_came();
        }
        s.asked.extend(new.iter().map(|t| (t.x, t.z)));
        // (With the lock held, so that what is asked for and given back is heard of in the order it is so here.)
        let ours = d.office.ask(&new, BEHALF.get(), now);
        s.marked(&ours);
        drop(s);
        if !ours.is_empty() {
            d.came.notify_all();
            self.land_came();
        }
    }

    /// Land is ours from now on.
    pub fn given(&self, tiles: &[Tile]) {
        let Some(d) = self.deeds.get() else { return };
        d.state.lock().marked(tiles);
        d.came.notify_all();
        self.land_came();
    }

    /// Asks for the chunks whose land is there now.
    fn land_came(&self) {
        let Some(d) = self.deeds.get() else { return };
        let mut go: Vec<(ChunkPos, bool)> = {
            let mut s = d.state.lock();
            let all: Vec<ChunkPos> = s.waits.keys().copied().filter(|p| s.may(tile(*p))).collect();
            all.into_iter().filter_map(|p| s.waits.remove_entry(&p)).collect()
        };
        go.sort_unstable_by_key(|(p, game)| (!game, p.x, p.z));
        for (p, game) in go {
            self.pending[p.shard()].lock().remove(&p);
            self.ask_live(p, game);
        }
    }

    /// A chunk that the game cannot wait for as it was saved last. What is done to it is lost.
    pub(super) fn as_it_was(&self, pos: ChunkPos) -> Arc<LiveChunk> {
        let Some(d) = self.deeds.get() else { return self.nothing() };
        log::warn!("The game needed the chunk {} {} of {} at once, which another machine keeps: it was given the one that was saved last, and what it does there is lost", pos.x, pos.z, self.dim().key());
        let l = self.load(pos).map_or_else(|| self.nothing(), |c| Arc::new(LiveChunk::new(Arc::new(c), self.now())));
        d.state.lock().borrowed.insert(pos, (l.clone(), self.look_at_clock()));
        l
    }

    /// The same one again, for a while.
    pub(super) fn borrowed(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        let s = self.deeds.get()?.state.lock();
        s.borrowed.get(&pos).map(|b| b.0.clone())
    }

    /// The game stands still until the land of this chunk is ours. False: another machine keeps it.
    pub(super) fn land_now(&self, pos: ChunkPos) -> bool {
        let Some(d) = self.deeds.get() else { return true };
        let till = Instant::now() + PATIENCE;
        self.wait_for_land(pos, true, true);
        let mut s = d.state.lock();
        while !s.may(tile(pos)) {
            if d.came.wait_until(&mut s, till).timed_out() {
                return false;
            }
        }
        true
    }

    /// Gives back land that nobody needs any more: nothing of it or beside it is in memory. `also`: chunks of
    /// which the game has something itself.
    pub fn free_land(&self, also: impl Iterator<Item = (i32, i32)>) -> usize {
        let Some(d) = self.deeds.get() else { return 0 };
        self.forget_waiting(d);
        let mut s = d.state.lock();
        // (Whoever asks for a chunk waits for the lock, or has it in one of these.)
        let used = self.used(also);
        let views = self.views.all();
        let seen = |t: At| views.iter().any(|v| v.has(ChunkPos { x: t.0 * TILE + TILE / 2, z: t.1 * TILE + TILE / 2 }, TILE * 2));
        let State { ours, leaving, asked, .. } = &mut *s;
        let mut idle: Vec<At> = Vec::new();
        for (&t, n) in ours.iter_mut() {
            let needed = leaving.contains(&t) || around(t).any(|n| used.contains(&n) || asked.contains(&n)) || seen(t);
            *n = if needed { 0 } else { *n + 1 };
            // (Once: somebody may be about to load something there.)
            if *n >= 2 {
                idle.push(t);
            }
        }
        idle.iter().for_each(|t| _ = s.ours.remove(t));
        if !idle.is_empty() {
            self.forget_land(&idle.iter().copied().collect());
            d.office.back(&idle.iter().map(|t| self.named(*t)).collect::<Vec<_>>());
        }
        idle.len()
    }

    /// The tiles of everything that is in memory or about to be.
    fn used(&self, also: impl Iterator<Item = (i32, i32)>) -> FxHashSet<At> {
        let mut used: FxHashSet<At> = also.map(|(x, z)| tile(ChunkPos { x, z })).collect();
        for (all, asked) in self.shards.iter().zip(&self.pending) {
            used.extend(all.read().keys().map(|p| tile(*p)));
            used.extend(asked.lock().keys().map(|p| tile(*p)));
        }
        if let Some(p) = self.gen_pipeline() {
            p.each_begun(&mut |p| _ = used.insert(tile(p)));
        }
        used
    }

    /// Chunks that are waited for in vain: whoever wanted them has gone.
    fn forget_waiting(&self, d: &Deeds) {
        let now = self.look_at_clock();
        let mut s = d.state.lock();
        s.borrowed.retain(|_, b| now.saturating_sub(b.1) < super::ASKED_SECS);
        let over: Vec<ChunkPos> = s
            .waits
            .keys()
            .copied()
            .filter(|p| {
                let mut all = self.pending[p.shard()].lock();
                let out = !self.views.contain(*p) && !super::asked_lately(all.get(p).copied().flatten(), now);
                if out {
                    all.remove(p);
                }
                out
            })
            .collect();
        if over.is_empty() {
            return;
        }
        over.iter().for_each(|p| _ = s.waits.remove(p));
        let need: FxHashSet<At> = s.waits.keys().flat_map(|p| around(tile(*p))).collect();
        let idle: Vec<At> = s.asked.iter().filter(|t| !need.contains(t)).copied().collect();
        idle.iter().for_each(|t| _ = s.asked.remove(t));
        if !idle.is_empty() {
            d.office.never_mind(&idle.iter().map(|t| self.named(*t)).collect::<Vec<_>>());
        }
    }

    /// Nothing more is loaded in this land, which another machine gets.
    pub fn land_leaves(&self, land: &[Tile], wished: &[Tile]) {
        let Some(d) = self.deeds.get() else { return };
        let mut s = d.state.lock();
        s.leaving.extend(land.iter().map(|t| (t.x, t.z)));
        let gone: FxHashSet<At> = land.iter().chain(wished).map(|t| (t.x, t.z)).collect();
        // (Said with the lock held: whoever asks for it again is heard after that.)
        for t in wished {
            s.asked.remove(&(t.x, t.z));
        }
        if !wished.is_empty() {
            d.office.never_mind(wished);
        }
        let over: Vec<ChunkPos> = s.waits.keys().copied().filter(|p| around(tile(*p)).any(|n| gone.contains(&n))).collect();
        for p in over {
            s.waits.remove(&p);
            self.pending[p.shard()].lock().remove(&p);
        }
    }

    /// Saves and forgets what is in memory of land that leaves. True: nothing is left. Until then it has to
    /// be tried again, as the generator takes a moment to finish what it has in hand. Nobody is there any more.
    pub fn land_goes(&self, land: &BTreeSet<Tile>) -> bool {
        let of = |p: ChunkPos| {
            let (x, z) = tile(p);
            land.contains(&self.named((x, z)))
        };
        let pipeline = self.gen_pipeline();
        for asked in &self.pending {
            // (What is asked of the generator already comes, or is called off by `tidy`.)
            asked.lock().retain(|p, asked| {
                if of(*p) {
                    *asked = None;
                }
                !of(*p) || pipeline.is_some()
            });
        }
        if let Some(p) = pipeline {
            p.tidy();
            {
                let _one = self.saving.lock();
                self.save_begun_too(true, &|_, _| {});
            }
            p.tidy();
        }
        for shard in &self.shards {
            let all: Vec<(ChunkPos, Arc<LiveChunk>)> = shard.read().iter().filter(|(p, _)| of(**p)).map(|(p, l)| (*p, l.clone())).collect();
            for (p, l) in all {
                self.light_up_around(p);
                self.save_chunk(p, &l);
                let w = self.shards[p.shard()].write();
                if !l.dirty.load(Ordering::Acquire) {
                    self.drop_chunk(w, p);
                }
            }
        }
        let mut left = self.shards.iter().any(|s| s.read().keys().any(|p| of(*p)));
        if let Some(p) = pipeline {
            p.each_begun(&mut |p| left |= of(p));
        }
        // (Somebody may still want to see some of it. That waits until it comes back.)
        let waits: FxHashSet<ChunkPos> = self.deeds.get().map(|d| d.state.lock().waits.keys().copied().collect()).unwrap_or_default();
        !left && self.pending.iter().all(|s| !s.lock().keys().any(|p| of(*p) && !waits.contains(p)))
    }

    /// The land is another machine's from now on. (Whoever asks for it from here on asks that it comes back.)
    pub fn land_left(&self, land: &[Tile]) {
        let Some(d) = self.deeds.get() else { return };
        let mut s = d.state.lock();
        for t in land {
            s.leaving.remove(&(t.x, t.z));
            s.ours.remove(&(t.x, t.z));
        }
        self.forget_land(&land.iter().map(|t| (t.x, t.z)).collect());
    }

    /// What is known of land that somebody else may change from now on.
    fn forget_land(&self, land: &FxHashSet<At>) {
        let of = |p: &ChunkPos| land.contains(&tile(*p));
        self.portals_known.lock().retain(|p| !of(p));
        self.portals.lock().retain(|p, _| !of(p));
        self.ready.forget(|p| around(tile(p)).any(|n| land.contains(&n)));
    }

    #[cfg(test)]
    pub fn our_land(&self) -> usize {
        self.deeds.get().map_or(0, |d| d.state.lock().ours.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cluster::owners::{Machine, Owners};
    use crate::world::GenOptions;

    /// Two machines with one list, and no network between them.
    struct Desk(Machine, Arc<Mutex<Owners>>);

    impl Office for Desk {
        fn ask(&self, tiles: &[Tile], from: Option<Tile>, _: bool) -> Vec<Tile> {
            self.1.lock().ask(self.0, tiles, from)
        }
        fn never_mind(&self, tiles: &[Tile]) {
            self.1.lock().never_mind(self.0, tiles);
        }
        fn back(&self, tiles: &[Tile]) {
            self.1.lock().back(self.0, tiles);
        }
    }

    fn waited(what: &str, mut done: impl FnMut() -> bool) {
        let t = Instant::now();
        while !done() {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn land_goes_from_one_to_the_other_as_it_is() {
        for (name, opts) in [("flat", GenOptions::flat()), ("made", GenOptions { level_type: "normal".into(), seed: "7".into(), structures: true, threads: 2, ..GenOptions::flat() })] {
            let dir = std::env::temp_dir().join(format!("flint-deeds-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let owners = Arc::new(Mutex::new(Owners::default()));
            let open = |m: Machine| {
                owners.lock().join(m);
                let w = World::open_prepared(&dir.join(m.to_string()), 3, 256, &opts, None).unwrap();
                w.share(Arc::new(Desk(m, owners.clone())));
                w
            };
            let (a, b) = (open(0), open(1));
            // (One disk for both, as the lead's is.)
            *b.store.lock() = super::super::region::RegionStore::new(Dim::Overworld.folder(&dir.join("0")).join("region"));
            let at = ChunkPos { x: 40, z: 40 };
            waited("it is made", || a.ready([at]));
            a.set_block(at.x * 16 + 3, 90, at.z * 16 + 3, 1);
            assert!(!b.ready([at]) && !b.ready([ChunkPos { x: at.x + 4, z: at.z }]), "{name}: it is the other's");
            let far = ChunkPos { x: -40, z: 0 };
            waited("free land is anybody's", || b.ready([far]));
            assert!(!a.ready([far]), "{name}");
            // It moves.
            let v = {
                let mut o = owners.lock();
                let tile = Tile::of_chunk(0, at.x, at.z);
                o.about(1, vec![tile; 3], []);
                o.decide().into_iter().find(|v| v.from == 0 && v.land.contains(&tile)).expect("the lighter one moves")
            };
            a.land_leaves(&v.land, &v.wished);
            let land: BTreeSet<Tile> = v.land.iter().copied().collect();
            waited("it is put away", || a.land_goes(&land));
            a.store.lock().flush().unwrap();
            a.land_left(&v.land);
            let ours = owners.lock().moved(0, 1, &v.land);
            b.given(&ours);
            waited("it has come", || b.ready([at]));
            assert_eq!(b.get_block(at.x * 16 + 3, 90, at.z * 16 + 3), 1, "{name}");
            assert!(!a.ready([at]), "{name}: and only one has it");
            assert!(a.loaded_positions().iter().all(|p| !b.is_loaded(*p)), "{name}");
            // What nobody needs is given back.
            b.pending.iter().for_each(|p| p.lock().clear());
            waited("it is free again", || {
                if let Some(p) = b.gen_pipeline() {
                    p.tidy();
                }
                b.save_begun();
                b.unload_idle(0);
                b.free_land(std::iter::empty());
                b.our_land() == 0
            });
            assert_eq!(owners.lock().owner(Tile::of_chunk(0, at.x, at.z)).filter(|o| *o == 1), None, "{name}");
            drop((a, b));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
