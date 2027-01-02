//! Chunks that are there, and chunks that are not there yet.
//!
//! The game loop must not stand still because one player went where there is no land yet. So
//! it asks first: `ready` asks for the chunks something needs and says whether all of them
//! are there, `surrounded` whether a chunk has its neighbours (only then things in it move),
//! and `without_waiting` runs a search through land that may not be there, and gives it up at
//! the first chunk that is missing. Whoever needs the chunks tries again a tick later.
//!
//! Code that just reads a block (`World::get_block` and the like) still gets the right answer
//! wherever that is: in the rare case that the chunk is not there it waits for it.

use super::{ChunkPos, LiveChunk, World};
use parking_lot::Mutex;
use std::cell::Cell;
use std::sync::{Arc, OnceLock};

/// How far a missing chunk may be from the first one a search missed to be asked for along
/// with it. (Past that one the search reads air, and may go anywhere.)
const ALONG: i32 = 2;

/// How many chunks the land goes in each direction: past the edge of the world (at thirty million
/// blocks) as far as a player there may see, and a little more.
const EDGE: u32 = 1_876_000;

/// Whether there is no land at all here, and never will be. (Commands and players do not come here,
/// but a plugin may ask for any place there is a number for, and land is not made with those.)
pub(super) fn past_the_edge(pos: ChunkPos) -> bool {
    pos.x.unsigned_abs() > EDGE || pos.z.unsigned_abs() > EDGE
}

thread_local! {
    /// The search this thread is in the middle of (`without_waiting`).
    static SEARCH: Cell<Search> = const { Cell::new(Search::None) };
}

#[derive(Clone, Copy)]
enum Search {
    /// Not searching: missing chunks are waited for.
    None,
    /// All was there so far.
    Fine,
    /// This one was not.
    Missed(ChunkPos),
}

/// The chunks known to have their neighbours, and what stands in for a missing one.
#[derive(Default)]
pub(super) struct Ready {
    surrounded: Mutex<rustc_hash::FxHashSet<ChunkPos>>,
    nothing: OnceLock<Arc<LiveChunk>>,
    /// How often something had to wait for a chunk.
    pub waits: std::sync::atomic::AtomicU32,
}

impl Ready {
    /// Chunks went, and may have neighbours elsewhere.
    pub fn forget(&self, of: impl Fn(ChunkPos) -> bool) {
        self.surrounded.lock().retain(|p| !of(*p));
    }

    /// A chunk was unloaded: those around it lack a neighbour.
    pub fn unloaded(&self, pos: ChunkPos) {
        let mut s = self.surrounded.lock();
        if !s.is_empty() {
            around(pos, 1).for_each(|p| {
                s.remove(&p);
            });
        }
    }
}

/// The square of chunks up to `r` away from `pos`.
pub fn around(pos: ChunkPos, r: i32) -> impl Iterator<Item = ChunkPos> {
    (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| ChunkPos { x: pos.x + dx, z: pos.z + dz }))
}

/// The chunks within `r` blocks of a column.
pub fn near_column(x: i32, z: i32, r: i32) -> impl Iterator<Item = ChunkPos> {
    ((z - r) >> 4..=(z + r) >> 4).flat_map(move |cz| ((x - r) >> 4..=(x + r) >> 4).map(move |cx| ChunkPos { x: cx, z: cz }))
}

/// What `f` finds, or None if it came to a chunk that is not there yet: that one is on its
/// way then, and it is worth trying again in a moment. `f` must only look: it goes on through
/// air where the chunk is missing, and what it finds then does not count.
pub fn without_waiting<R>(f: impl FnOnce() -> R) -> Option<R> {
    /// (Also when `f` panics, which a test may catch.)
    struct Restore(Search);
    impl Drop for Restore {
        fn drop(&mut self) {
            SEARCH.set(self.0);
        }
    }
    let outer = Restore(SEARCH.replace(Search::Fine));
    let found = f();
    let missed = missed();
    drop(outer);
    (!missed).then_some(found)
}

/// Whether the search this thread is in the middle of came to land that is not there: whatever
/// it finds from now on does not count.
#[inline]
pub fn missed() -> bool {
    matches!(SEARCH.get(), Search::Missed(_))
}

impl World {
    /// Whether the chunk can be read at once: it is in memory, or it is one that takes no
    /// generator. Nothing is loaded or asked for.
    fn at_hand(&self, pos: ChunkPos) -> bool {
        self.is_loaded(pos)
            || !self.elsewhere(pos)
                && match (&self.pipeline, &self.flat_pipeline) {
                (Some(_), _) => false,
                (None, Some(fp)) => (self.gate.get().is_some() || !self.pending[pos.shard()].lock().contains_key(&pos)) && !self.flat_needs(fp, pos),
                (None, None) => true,
            }
    }

    /// Whether a chunk and the eight around it are there. Entities, blocks and block entities
    /// only tick in such chunks, as in vanilla: what they reach for is there too.
    pub fn surrounded(&self, pos: ChunkPos) -> bool {
        // (Held while looking: a chunk that is unloaded meanwhile is taken out right after.)
        let mut known = self.ready.surrounded.lock();
        if known.contains(&pos) {
            return true;
        }
        let all = around(pos, 1).all(|p| self.at_hand(p));
        if all {
            known.insert(pos);
        }
        all
    }

    /// Whether all these chunks are there, without waiting. Those that are not are on their
    /// way from now on, ahead of what players only want to see.
    pub fn ready(&self, chunks: impl IntoIterator<Item = ChunkPos>) -> bool {
        let mut all = true;
        for p in chunks {
            if self.try_live(p).is_none() {
                all = false;
                if let Some(pl) = self.gen_pipeline() {
                    pl.expedite(p);
                }
            }
        }
        all
    }

    /// Which chunks within `r` of `center` are missing, the nearest first.
    pub fn missing(&self, center: ChunkPos, r: i32) -> Vec<ChunkPos> {
        if self.gen_pipeline().is_none() && !self.is_shared() {
            return Vec::new();
        }
        let mut list: Vec<ChunkPos> = around(center, r).filter(|&p| !self.at_hand(p)).collect();
        list.sort_by_key(|p| (p.x - center.x).abs().max((p.z - center.z).abs()));
        list
    }

    /// Ask for chunks that a player's surroundings should have, as if to show them: the
    /// requests stand while the chunks are in someone's view.
    pub fn ask(&self, chunks: &[ChunkPos]) {
        for &p in chunks {
            if let Some(l) = self.try_live_viewed(p) {
                // (Thousands may be read long before the first of them is sent to anyone.)
                l.settle_new(self.spot(p));
            }
        }
    }

    /// How often something had to wait for a chunk so far.
    #[cfg(test)]
    pub fn waits(&self) -> u32 {
        self.ready.waits.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// `live` in the middle of a search: air for a chunk that is not there, and the search is
    /// over with that.
    pub(super) fn look_for(&self, pos: ChunkPos) -> Arc<LiveChunk> {
        let first = match SEARCH.get() {
            Search::Missed(first) => Some(first),
            _ => None,
        };
        let far = first.is_some_and(|f| (pos.x - f.x).abs().max((pos.z - f.z).abs()) > ALONG);
        if let Some(l) = if far { self.loaded(pos) } else { self.try_live(pos) } {
            return l;
        }
        if first.is_none() {
            SEARCH.set(Search::Missed(pos));
        }
        if let Some(pl) = self.gen_pipeline().filter(|_| !far) {
            pl.expedite(pos);
        }
        self.nothing()
    }

    /// What stands in for a chunk that is not there.
    pub(super) fn nothing(&self) -> Arc<LiveChunk> {
        self.ready.nothing.get_or_init(|| Arc::new(LiveChunk::new(Arc::new(super::chunk::Chunk::empty_in(0, self.dim)), self.now()))).clone()
    }

    /// Whether this thread is in the middle of a search (`without_waiting`).
    #[inline]
    pub(super) fn searching() -> bool {
        !matches!(SEARCH.get(), Search::None)
    }
}
