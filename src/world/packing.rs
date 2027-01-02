//! Chunks made ready to be sent: read from the world's files where they are not in memory, and
//! put into the form an edition's clients read, compressed.
//!
//! That takes a millisecond or so for each, and a player who joins sees thousands. A
//! connection never does it itself, or it would say nothing else meanwhile: it asks for a
//! chunk (`java_chunk_ready` and the others) and hears of it from `chunks_ready`, as with
//! chunks that have to be generated. The work waits in one queue for each world. As many tasks
//! as there are threads but one take it from there, one chunk after another, and let the
//! connections of their thread have their turn after each.
//!
//! What waits stands only while the chunk is in some player's view (`Viewer`).

use super::encode::{BedrockChunk, JavaChunk};
use super::far::FarChunk;
use super::{ChunkPos, LiveChunk, World};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::broadcast;

/// What a chunk is asked for: an edition's form of the chunk itself, or of what it looks like
/// from afar (`far`).
pub(super) const JAVA: u8 = 1;
pub(super) const BEDROCK: u8 = 2;
pub(super) const JAVA_FAR: u8 = 4;
pub(super) const BEDROCK_FAR: u8 = 8;
/// The real chunk, to compare it with what was shown from afar (`reveal`).
pub(super) const REAL: u8 = 16;
const FAR: u8 = JAVA_FAR | BEDROCK_FAR;

pub(super) struct Packing {
    /// Tells of chunks that are ready, generated ones too.
    pub ready: broadcast::Sender<ChunkPos>,
    todo: Mutex<Todo>,
    /// What was shown from afar of the chunks asked for as `REAL`.
    pub unlike: Mutex<rustc_hash::FxHashMap<ChunkPos, Vec<Arc<FarChunk>>>>,
}

#[derive(Default)]
struct Todo {
    /// What each chunk that waits or is being worked on is asked for.
    asked: rustc_hash::FxHashMap<ChunkPos, u8>,
    queue: VecDeque<ChunkPos>,
    /// How many tasks are at work.
    tasks: usize,
}

impl Packing {
    /// `ready`: the generator's, if the world has one.
    pub fn new(ready: Option<broadcast::Sender<ChunkPos>>) -> Self {
        Self { ready: ready.unwrap_or_else(|| broadcast::channel(1024).0), todo: Default::default(), unlike: Default::default() }
    }

    /// Whether chunks wait for their turn.
    pub fn busy(&self) -> bool {
        !self.todo.lock().asked.is_empty()
    }

    /// Whether the chunk waits for its turn already; it is asked for this as well now.
    pub fn has(&self, pos: ChunkPos, what: u8) -> bool {
        self.todo.lock().asked.get_mut(&pos).map(|w| *w |= what).is_some()
    }
}

impl World {
    /// Java chunk packet tail for `pos` if the chunk is ready (else it is queued).
    pub fn java_chunk_ready(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<JavaChunk>> {
        self.packed(pos, JAVA, |l| self.java_encoded(l, pos))
    }

    /// Bedrock chunk packet tail for `pos` if the chunk is ready (else it is queued).
    pub fn bedrock_chunk_ready(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<BedrockChunk>> {
        self.packed(pos, BEDROCK, |l| self.bedrock_encoded(l, pos))
    }

    pub(super) fn packed<T>(self: &Arc<Self>, pos: ChunkPos, what: u8, get: impl Fn(&LiveChunk) -> Option<T>) -> Option<T> {
        loop {
            if let Some(l) = self.loaded(pos) {
                l.last_used.store(self.now(), std::sync::atomic::Ordering::Relaxed);
                self.come_to(pos, &l);
                if let Some(e) = get(&l) {
                    return Some(e);
                }
            } else if self.pending[pos.shard()].lock().contains_key(&pos) || self.packing.has(pos, what) {
                return None;
            } else if !self.saved(pos) {
                // The template, or to be generated.
                let l = self.try_live_viewed(pos)?;
                if let Some(e) = get(&l) {
                    return Some(e);
                }
            }
            if !self.pack(pos, what) {
                return None;
            }
        }
    }

    /// Whether the world's files have the chunk.
    pub(super) fn saved(&self, pos: ChunkPos) -> bool {
        self.mirror.is_none() && self.store.lock().has(pos.x, pos.z)
    }

    /// Queue a chunk. (Without a runtime, as in tests, it is worked on at once: true.)
    pub(super) fn pack(self: &Arc<Self>, pos: ChunkPos, what: u8) -> bool {
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            self.pack_now(pos, what);
            return true;
        };
        let mut todo = self.packing.todo.lock();
        if let Some(w) = todo.asked.get_mut(&pos) {
            *w |= what;
            return false;
        }
        todo.asked.insert(pos, what);
        todo.queue.push_back(pos);
        if todo.tasks < (rt.metrics().num_workers() - 1).max(1) {
            todo.tasks += 1;
            let w = self.clone();
            rt.spawn(async move {
                while w.pack_next() {
                    tokio::task::yield_now().await;
                }
            });
        }
        false
    }

    /// The next chunk in the queue. False: there is none, and the task ends.
    fn pack_next(&self) -> bool {
        let (pos, mut what) = {
            let mut todo = self.packing.todo.lock();
            loop {
                let Some(pos) = todo.queue.pop_front() else {
                    todo.tasks -= 1;
                    return false;
                };
                let what = todo.asked[&pos];
                // (Whoever comes back to it asks again, and only then is it in a view again.)
                if if what & FAR == 0 { !self.views.contain(pos) } else { self.views.seen_at(pos).is_none() } {
                    todo.asked.remove(&pos);
                    continue;
                }
                break (pos, what);
            }
        };
        let mut done = 0;
        while what & !done != 0 {
            self.pack_now(pos, what & !done);
            done |= what;
            let mut todo = self.packing.todo.lock();
            what = todo.asked[&pos];
            if what & !done == 0 {
                todo.asked.remove(&pos);
            }
        }
        // (An error only says that nobody listens.)
        let _ = self.packing.ready.send(pos);
        true
    }

    fn pack_now(&self, pos: ChunkPos, what: u8) {
        if what & !FAR != 0 {
            // (Unreadable in the files: it is being generated now.)
            if let Some(l) = self.try_live_viewed(pos) {
                if what & JAVA != 0 {
                    self.java_encode(l.clone(), pos);
                }
                if what & BEDROCK != 0 {
                    self.bedrock_encode(l.clone(), pos);
                }
                if what & REAL != 0 {
                    self.find_unlike(pos, &l);
                }
                // Nothing will read it for as long as the player does not come nearer: it need
                // not lie there unpacked until `stow_idle` finds it.
                // One near players stays as it can be read, but not as it came from the file.
                if self.only_seen(pos) {
                    l.chunk.put_away();
                } else {
                    l.settle_new(self.spot(pos));
                }
            }
        }
        if what & FAR != 0 {
            self.pack_far(pos, what & JAVA_FAR != 0, what & BEDROCK_FAR != 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::view::Viewer;
    use std::time::{Duration, Instant};

    /// A connection hears of every chunk in its view that is only in the files, and does none
    /// of the work; what has left the view by its turn is called off.
    #[test]
    fn saved_chunks_are_packed_by_others() {
        let dir = std::env::temp_dir().join(format!("flint-packing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let square = |c: ChunkPos, r: i32| (-r..=r).flat_map(move |z| (-r..=r).map(move |x| ChunkPos { x: c.x + x, z: c.z + z }));
        let (here, there) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 100, z: 0 });
        {
            let w = World::open(&dir, 1, 256).unwrap();
            for p in square(here, 6).chain(square(there, 6)) {
                w.set_block(p.x * 16 + 3, 70, p.z * 16 + 5, crate::data::generated::STONE);
            }
            w.save_all();
        }
        let w = World::open(&dir, 1, 256).unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().unwrap();
        rt.block_on(async {
            let mut ready = w.chunks_ready();
            let mut v = Viewer::default();
            v.look(&w, here, 6);
            let t = Instant::now();
            assert!(square(here, 6).all(|p| w.java_chunk_ready(p).is_none()), "a saved chunk was read by the one who asked");
            eprintln!("asked for 169 chunks in {:?}", t.elapsed());
            // (A Bedrock player beside the first one wants some of them too.)
            square(here, 2).for_each(|p| drop(w.bedrock_chunk_ready(p)));
            // Terrain that was never saved is there at once.
            assert!(w.java_chunk_ready(ChunkPos { x: 7, z: 0 }).is_some());
            let mut left: std::collections::HashSet<ChunkPos> = square(here, 6).collect();
            while !left.is_empty() {
                let p = tokio::time::timeout(Duration::from_secs(60), ready.recv()).await.expect("a chunk never came").unwrap();
                assert!(w.java_chunk_ready(p).is_some(), "told of a chunk that is not ready");
                left.remove(&p);
            }
            for p in square(here, 2) {
                while w.bedrock_chunk_ready(p).is_none() {
                    ready.recv().await.unwrap();
                }
            }
            // What lies beyond where the game goes on is packed the moment it has been encoded.
            w.goes_on_within(2);
            v.look(&w, there, 6);
            let far: Vec<ChunkPos> = square(there, 6).collect();
            far.iter().for_each(|&p| drop(w.java_chunk_ready(p)));
            let mut left: std::collections::HashSet<ChunkPos> = far.iter().copied().collect();
            while !left.is_empty() {
                left.remove(&tokio::time::timeout(Duration::from_secs(60), ready.recv()).await.expect("a chunk never came").unwrap());
            }
            for &p in &far {
                let near = (p.x - there.x).abs().max((p.z - there.z).abs()) <= 3;
                assert_eq!(w.loaded(p).unwrap().chunk.is_stowed(), !near, "{p:?}");
                assert!(w.java_chunk_ready(p).is_some());
                assert_eq!(w.get_block(p.x * 16 + 3, 70, p.z * 16 + 5), crate::data::generated::STONE);
            }
            // What was made for the only player around goes once it was sent, and is made again for the
            // next. If others are near it stays for them.
            let kept = || far.iter().filter(|p| w.loaded(**p).unwrap().is_encoded()).count();
            assert_eq!(kept(), far.len());
            let mut others = [Viewer::default(), Viewer::default()];
            others.iter_mut().for_each(|o| o.look(&w, ChunkPos { x: there.x + 10, z: there.z }, 6));
            w.have_gone(far.iter().copied());
            let near_them = kept();
            assert!(near_them > 0 && near_them < far.len(), "{near_them}");
            drop(others);
            w.have_gone(far.iter().copied());
            assert_eq!(kept(), 0);
            // Gone again before anything was done: nothing is left over, and nothing is lost
            // for the one who comes back.
            for i in 0..40 {
                v.look(&w, there, 6);
                square(there, 6).for_each(|p| drop(w.java_chunk_ready(p)));
                v.look(&w, here, 6);
                tokio::time::sleep(Duration::from_micros(i * 50)).await;
            }
            v.look(&w, there, 6);
            square(there, 6).for_each(|p| drop(w.java_chunk_ready(p)));
            let t = Instant::now();
            // (A task sees that nothing is left, and ends, a moment after its last chunk is done.)
            let busy = |todo: &Todo| !todo.asked.is_empty() || todo.tasks > 0;
            while busy(&w.packing.todo.lock()) {
                assert!(t.elapsed() < Duration::from_secs(60), "the queue never ran dry");
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            assert!(square(there, 6).all(|p| w.java_chunk_ready(p).is_some()), "a chunk in view was forgotten");
            assert!(w.packing.todo.lock().queue.is_empty());
        });
        drop((rt, w));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
