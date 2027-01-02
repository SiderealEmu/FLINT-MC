//! How chunks come and go while the game is written down (`crate::journal`), or played again from that.
//!
//! Whatever else makes or reads a chunk (the generator, connections that want to send it) leaves it in
//! the hall. The game lets in all that wait there as its next turn begins, and lets go of chunks only
//! then. What it needs at once in the middle of a turn it gets itself; whether it was there is settled
//! the first time it asks in a turn.

use super::sites::Site;
use super::{Chunk, ChunkPos, LiveChunk, World, ready};
use crate::journal::{Entry, Journal, Land};
use crate::replay::codec::Bytes;
use parking_lot::{Mutex, RwLock};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub struct Gate {
    journal: Arc<Journal>,
    hall: Mutex<Hall>,
    /// Chunks that are saved and nobody has looked at for so many seconds.
    leaving: Mutex<Vec<(ChunkPos, u32)>>,
    /// The turn, and the chunks that were asked for in it and were not there.
    asked: Mutex<(u64, FxHashSet<ChunkPos>)>,
    /// Played again: the structures of chunks (`sites`), as the journal has them.
    sites: RwLock<FxHashMap<ChunkPos, Arc<[Site]>>>,
}

#[derive(Default)]
struct Hall {
    came: u64,
    waits: FxHashMap<ChunkPos, (u64, Arrival)>,
}

/// A chunk on its way in, and the same for the journal.
struct Arrival {
    chunk: Arc<Chunk>,
    land: Land,
}

/// How the game asks for a chunk in the middle of a turn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum How {
    /// If it is there; it is on its way otherwise.
    Ask,
    /// If it was ever made.
    Saved,
    /// It waits for it.
    Force,
}

impl Gate {
    /// Whether this thread is the game, or helps it.
    pub(super) fn is_the_game(&self) -> bool {
        crate::journal::here().is_some_and(|j| Arc::ptr_eq(&j, &self.journal))
    }

    /// Whether the journal is written, not played again.
    pub(super) fn writes(&self) -> bool {
        self.journal.writes()
    }

    /// What was found out of a chunk's structures. (By any thread, at any time: it is the same whenever
    /// somebody looks.)
    pub(super) fn found_sites(&self, dim: super::dim::Dim, pos: ChunkPos, all: &[Site]) {
        self.journal.put(&Entry::<()>::Sites { dim, x: pos.x, z: pos.z, all: all.to_vec() });
    }

    pub(super) fn sites(&self, pos: ChunkPos) -> Option<Arc<[Site]>> {
        self.sites.read().get(&pos).cloned()
    }

    /// A chunk that waits to be let in.
    pub(super) fn waits(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.hall.lock().waits.get(&pos).map(|w| w.1.chunk.clone())
    }

    /// The game may let go of it.
    pub(super) fn may_leave(&self, pos: ChunkPos, idle_secs: u32) {
        if self.journal.writes() {
            self.leaving.lock().push((pos, idle_secs));
        }
    }
}

impl World {
    /// From now on chunks come and go as the journal says. Called by the game before its first turn:
    /// what is in memory already leaves, and comes in again.
    pub fn keep_gate(&self, journal: &Arc<Journal>) {
        let mut all: Vec<_> = self.shards.iter().map(|s| s.write()).collect();
        let gate = Gate { journal: journal.clone(), hall: Default::default(), leaving: Default::default(), asked: Default::default(), sites: Default::default() };
        if self.gate.set(gate).is_err() {
            return;
        }
        let mut there: Vec<(ChunkPos, Arc<LiveChunk>)> = all.iter_mut().flat_map(|s| std::mem::take(&mut **s)).collect();
        drop(all);
        there.sort_by_key(|(p, _)| (p.x, p.z));
        let g = self.gate.get().expect("it was just set");
        for (pos, l) in there {
            if l.dirty.load(Ordering::Relaxed) || !l.generated.load(Ordering::Relaxed) {
                let mut nbt = Vec::new();
                self.saved_form(pos, &l.chunk.glance().unveiled(), l.inhabited.load(Ordering::Relaxed), &mut nbt, |buf| {
                    self.at(pos).ticks.lock().write_chunk(pos, buf, self.game_time());
                });
                if let Some(a) = self.arrival_of(pos, nbt, l.dirty.load(Ordering::Relaxed)) {
                    self.stand(g, pos, a);
                }
            }
            let tracks = self.at(pos);
            tracks.ticks.lock().unload_chunk(pos);
            tracks.tickers.lock().remove(&pos);
            self.portals.lock().remove(&pos);
            self.ready.unloaded(pos);
        }
        self.at(ChunkPos { x: 0, z: 0 }).post_pending.lock().clear();
        self.portals_known.lock().clear();
    }

    /// The same for a dimension that opens while `of` is written down.
    pub(super) fn keep_gate_like(&self, of: &World) {
        if let Some(g) = of.gate.get() {
            self.keep_gate(&g.journal);
        }
    }

    /// Between two turns: what nobody needs goes, and what waits in the hall comes in.
    pub fn come_and_go(&self) {
        let Some(g) = self.gate.get() else { return };
        let leaving = std::mem::take(&mut *g.leaving.lock());
        if !leaving.is_empty() {
            let now = self.look_at_clock();
            let goes = |p: ChunkPos, secs| self.in_memory(p).is_some_and(|l| self.let_go_if(p, l, now, secs));
            let all: Vec<(i32, i32)> = leaving.into_iter().filter(|&(p, secs)| goes(p, secs)).map(|(p, _)| (p.x, p.z)).collect();
            if !all.is_empty() {
                g.journal.put(&Entry::<()>::Left { dim: self.dim, all });
            }
        }
        let mut came: Vec<(ChunkPos, (u64, Arrival))> = g.hall.lock().waits.drain().collect();
        came.sort_unstable_by_key(|c| c.1.0);
        for (pos, (_, a)) in came {
            if !self.is_loaded(pos) {
                g.journal.put(&Entry::<()>::Came { dim: self.dim, x: pos.x, z: pos.z, land: a.land.again() });
                self.let_in(pos, a);
            } else {
                self.pending[pos.shard()].lock().remove(&pos);
            }
        }
    }

    /// The journal says that it came in now.
    pub fn comes(&self, pos: ChunkPos, land: Land) -> Result<(), String> {
        let a = self.arrival_from(pos, land).ok_or_else(|| format!("the chunk {} {} cannot be read", pos.x, pos.z))?;
        self.let_in(pos, a);
        Ok(())
    }

    /// The journal has these structures of a chunk.
    pub fn knows_sites(&self, pos: ChunkPos, all: Vec<Site>) {
        if let Some(g) = self.gate.get() {
            g.sites.write().insert(pos, all.into());
        }
    }

    /// A chunk that was ever made, as it is now, without letting it in.
    pub(super) fn peek_at(&self, g: &Gate, pos: ChunkPos) -> Option<Arc<Chunk>> {
        if let Some(l) = self.in_memory(pos) {
            return Some(l.chunk.read().clone().into());
        }
        g.waits(pos).or_else(|| {
            let comes = self.pending[pos.shard()].lock().contains_key(&pos);
            if comes { None } else { self.load(pos).map(Arc::new) }
        })
    }

    /// The journal says that these were let go of now.
    pub fn leave(&self, all: &[(i32, i32)]) {
        for &(x, z) in all {
            let p = ChunkPos { x, z };
            self.light_up_around(p);
            self.drop_chunk(self.shards[p.shard()].write(), p);
        }
    }

    /// The game asks for a chunk that is not in memory.
    pub(super) fn fetch(&self, g: &Gate, pos: ChunkPos, how: How) -> Option<Arc<LiveChunk>> {
        // (Work that is done ahead while the game waits has to do with what there is: nobody could tell
        // later when the chunk came.)
        if !g.journal.in_turn() && how != How::Force {
            log::debug!("the chunk {} {} of {} was asked for between two turns", pos.x, pos.z, self.dim.key());
            debug_assert!(!cfg!(test), "a chunk was asked for between two turns");
            return None;
        }
        // (Held all the while: if several of its threads ask for the same chunk, one gets it.)
        let mut asked = g.asked.lock();
        let turn = g.journal.turn();
        if asked.0 != turn {
            *asked = (turn, Default::default());
        }
        if let Some(l) = self.in_memory(pos) {
            return Some(l);
        }
        if ready::past_the_edge(pos) {
            let nothing = || Arrival { chunk: Arc::new(Chunk::empty_in(0, self.dim)), land: Land::Nothing };
            return (how != How::Saved).then(|| self.let_in(pos, nothing()));
        }
        if !g.journal.writes() {
            let found = g.journal.found(self.dim, pos.x, pos.z, how == How::Force, how != How::Saved);
            assert!(found.is_some() || how != How::Force, "the game needs the chunk {} {} of {}, which the journal does not have here", pos.x, pos.z, self.dim.key());
            return Some(self.let_in(pos, self.arrival_from(pos, found?).expect("a chunk that can be read")));
        }
        let late = asked.1.contains(&pos);
        if late && how != How::Force {
            return None;
        }
        let waits = match g.hall.lock().waits.entry(pos) {
            std::collections::hash_map::Entry::Occupied(e) if how != How::Saved || !matches!(e.get().1.land, Land::Template) => Some(e.remove().1),
            _ => None,
        };
        let pending = &self.pending[pos.shard()];
        let made_elsewhere = match (&self.pipeline, &self.flat_pipeline) {
            (Some(_), _) => true,
            (None, Some(fp)) => pending.lock().contains_key(&pos) || self.flat_needs(fp, pos),
            (None, None) => false,
        };
        let found = waits.or_else(|| {
            if made_elsewhere && pending.lock().contains_key(&pos) {
                return None;
            }
            let saved = self.load(pos).map(|c| self.arrival(pos, c, false));
            saved.or_else(|| (!made_elsewhere && how != How::Saved).then(|| Arrival { chunk: self.template.clone(), land: Land::Template }))
        });
        let Some(a) = found else {
            if made_elsewhere {
                asked.1.insert(pos);
                if how != How::Saved {
                    self.request(pos, true);
                }
            }
            return None;
        };
        g.journal.put(&Entry::<()>::Found { dim: self.dim, x: pos.x, z: pos.z, land: a.land.again(), late });
        Some(self.let_in(pos, a))
    }

    /// `live` of a chunk that is not there.
    pub(super) fn wait_at(&self, g: &Gate, pos: ChunkPos) -> Arc<LiveChunk> {
        let game = g.is_the_game();
        loop {
            if game && let Some(l) = self.fetch(g, pos, How::Force) {
                return l;
            }
            // (Whoever else it is only reads it: a copy will do.)
            if !game {
                if let Some(c) = self.in_memory(pos) {
                    return c;
                }
                if let Some(c) = g.waits(pos) {
                    return Arc::new(LiveChunk::new(c, self.now()));
                }
                self.ask_outside(g, pos, true);
                if g.waits(pos).is_some() {
                    continue;
                }
            }
            if let Some(pl) = self.gen_pipeline() {
                self.ready.waits.fetch_add(1, Ordering::Relaxed);
                pl.expedite(pos);
                pl.wait_ready(pos);
            }
        }
    }

    /// Somebody who is not the game wants a chunk: it waits in the hall once it is there.
    pub(super) fn ask_outside(&self, g: &Gate, pos: ChunkPos, game: bool) -> Option<Arc<LiveChunk>> {
        if !g.journal.writes() {
            return None;
        }
        if ready::past_the_edge(pos) {
            self.stand(g, pos, Arrival { chunk: Arc::new(Chunk::empty_in(0, self.dim)), land: Land::Nothing });
            return None;
        }
        if let Some(asked) = self.pending[pos.shard()].lock().get_mut(&pos) {
            if game {
                *asked = Some(self.look_at_clock());
            }
            return None;
        }
        if let Some(l) = self.look_outside(g, pos) {
            return Some(l);
        }
        if g.waits(pos).is_some() {
            return None;
        }
        let made = self.pipeline.is_some() || self.flat_pipeline.as_ref().is_some_and(|fp| self.flat_needs(fp, pos));
        if made {
            self.request(pos, game);
        } else {
            self.stand(g, pos, Arrival { chunk: self.template.clone(), land: Land::Template });
        }
        None
    }

    /// The same for one that was saved.
    pub(super) fn look_outside(&self, g: &Gate, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        if !self.pending[pos.shard()].lock().contains_key(&pos)
            && let Some(c) = self.load(pos)
        {
            self.stand(g, pos, self.arrival(pos, c, false));
        }
        self.in_memory(pos)
    }

    /// `load_existing`: what portals the chunks have that were ever made.
    pub(super) fn know_portals(&self, g: &Gate, chunks: &[ChunkPos]) {
        let game = g.is_the_game();
        for &p in chunks {
            if !game {
                self.look_outside(g, p);
                continue;
            }
            // (Without a generator every chunk exists.)
            let how = if self.pipeline.is_none() { How::Ask } else { How::Saved };
            if !self.is_loaded(p) {
                self.fetch(g, p, how);
            }
            // (One that is on its way tells of its portals as it comes in.)
            self.portals_known.lock().insert(p);
        }
    }

    fn request(&self, pos: ChunkPos, game: bool) {
        let asked = game.then(|| self.look_at_clock());
        let new = match self.pending[pos.shard()].lock().entry(pos) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(asked);
                true
            }
            std::collections::hash_map::Entry::Occupied(mut e) => {
                if asked.is_some() {
                    e.insert(asked);
                }
                false
            }
        };
        if new && let Some(pl) = self.gen_pipeline() {
            pl.request(pos);
        }
    }

    /// The generator, or somebody who read it, has a chunk.
    pub(super) fn wait_in_the_hall(&self, g: &Gate, pos: ChunkPos, chunk: Chunk, dirty: bool) {
        if g.journal.writes() {
            self.stand(g, pos, self.arrival(pos, chunk, dirty));
        }
    }

    fn stand(&self, g: &Gate, pos: ChunkPos, a: Arrival) {
        let mut hall = g.hall.lock();
        if self.is_loaded(pos) {
            return;
        }
        // (It is not to be asked for again meanwhile.)
        self.pending[pos.shard()].lock().entry(pos).or_insert(None);
        hall.came += 1;
        let n = hall.came;
        hall.waits.entry(pos).or_insert((n, a));
    }

    /// It is in the world from now on.
    fn let_in(&self, pos: ChunkPos, a: Arrival) -> Arc<LiveChunk> {
        let dirty = matches!(a.land, Land::Chunk { dirty: true, .. });
        let l = self.insert(&mut self.shards[pos.shard()].write(), pos, a.chunk, matches!(a.land, Land::Template), dirty);
        self.pending[pos.shard()].lock().remove(&pos);
        if dirty {
            self.fars().for_each(|f| f.forget(pos));
        }
        // (An error only says that nobody listens.)
        let _ = self.packing.ready.send(pos);
        l
    }

    /// A chunk as it will be read from the journal: whoever writes it goes on with the same.
    fn arrival(&self, pos: ChunkPos, mut chunk: Chunk, dirty: bool) -> Arrival {
        // (Its light was worked out: that is saved.)
        let dirty = dirty | std::mem::take(&mut chunk.unlit);
        let mut nbt = Vec::new();
        chunk.write_nbt(&chunk.frame_nbt(pos.x, pos.z), &mut nbt, |_| {});
        self.arrival_of(pos, nbt, dirty).unwrap_or_else(|| panic!("the chunk {} {} was written and cannot be read", pos.x, pos.z))
    }

    fn arrival_of(&self, pos: ChunkPos, nbt: Vec<u8>, dirty: bool) -> Option<Arrival> {
        let chunk = Arc::new(self.read_part(pos, &nbt, true)?.0);
        let raw = super::region::Raw::quick(&nbt);
        let (kind, data) = raw.parts();
        Some(Arrival { chunk, land: Land::Chunk { kind, data: Bytes(data.to_vec()), dirty } })
    }

    fn arrival_from(&self, pos: ChunkPos, land: Land) -> Option<Arrival> {
        let chunk = match &land {
            Land::Template => self.template.clone(),
            Land::Nothing => Arc::new(Chunk::empty_in(0, self.dim)),
            Land::Chunk { kind, data, .. } => {
                let nbt = super::region::Raw::of(*kind, data.0.clone(), 0).unpack().ok()?;
                Arc::new(self.read_part(pos, &nbt, true)?.0)
            }
        };
        Some(Arrival { chunk, land })
    }
}

#[cfg(test)]
impl World {
    /// Every chunk in memory with a number for all it holds.
    pub fn told(&self) -> Vec<String> {
        // (Light that is due is lit whenever anybody asks for it, connections too: when that was, no journal knows.)
        self.light_up();
        let mut all: Vec<_> = self.shards.iter().flat_map(|s| s.read().iter().map(|(p, l)| (*p, l.clone())).collect::<Vec<_>>()).collect();
        all.sort_by_key(|(p, _)| (p.x, p.z));
        let number = |(pos, l): (ChunkPos, Arc<LiveChunk>)| {
            let mut nbt = Vec::new();
            self.saved_form(pos, &l.chunk.glance().unveiled(), 0, &mut nbt, |buf| self.at(pos).ticks.lock().write_chunk(pos, buf, self.game_time()));
            let mut h = rustc_hash::FxHasher::default();
            std::hash::Hasher::write(&mut h, &nbt);
            format!("{:?} chunk {} {} {:x} ({} bytes)", self.dim, pos.x, pos.z, std::hash::Hasher::finish(&h), nbt.len())
        };
        all.into_iter().map(number).collect()
    }
}

impl Land {
    /// The same once more, for the journal.
    fn again(&self) -> Land {
        match self {
            Land::Template => Land::Template,
            Land::Nothing => Land::Nothing,
            Land::Chunk { kind, data, dirty } => Land::Chunk { kind: *kind, data: Bytes(data.0.clone()), dirty: *dirty },
        }
    }
}
