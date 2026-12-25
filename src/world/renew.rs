//! Land made once more as it was the first time, for who puts it back into the world
//! (`game/sim/plugin_renew.rs`). It is made beside the world's own chunks, which are neither asked
//! nor changed here, by workers that give way to all others.

use super::chunk::Chunk;
use super::pipeline::{Found, Host, MISSING, Pipeline};
use super::{ChunkPos, World};
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

const THREADS: usize = 2;
/// A chunk that is made is still asked for until all within so many chunks are made as well: what
/// grows in one reaches into its neighbours, and must do so only once.
const REACH: i32 = 4;

/// Some chunks of a dimension that are being made anew. Dropped, no more of them are.
pub struct Renewal(Arc<State>);

struct State {
    area: FxHashSet<ChunkPos>,
    land: Mutex<Land>,
    /// Once it is there. (None in a dimension whose chunks are all alike.)
    pipeline: OnceLock<Arc<Pipeline>>,
    failed: OnceLock<String>,
    over: AtomicBool,
}

#[derive(Default)]
struct Land {
    made: FxHashMap<ChunkPos, Arc<Chunk>>,
    taken: FxHashSet<ChunkPos>,
}

impl Host for State {
    fn existing(&self, pos: ChunkPos) -> Option<Found> {
        self.land.lock().made.get(&pos).map(|c| Found::Full(Chunk::clone(c)))
    }

    fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
        if chunk.extra.see().get(MISSING).is_some() {
            let _ = self.failed.set(format!("the plugin that makes this land did not make chunk {} {}", pos.x, pos.z));
        }
        self.land.lock().made.insert(pos, Arc::new(chunk));
    }
}

fn around(p: ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (-REACH..=REACH).flat_map(move |z| (-REACH..=REACH).map(move |x| ChunkPos { x: p.x + x, z: p.z + z }))
}

impl Renewal {
    /// These chunks of `world`, the first ones first.
    pub fn start(world: &Arc<World>, chunks: Vec<ChunkPos>) -> Renewal {
        let state = Arc::new(State {
            area: chunks.iter().copied().collect(),
            land: Mutex::default(),
            pipeline: OnceLock::new(),
            failed: OnceLock::new(),
            over: AtomicBool::new(false),
        });
        let (of, world) = (state.clone(), world.clone());
        // (A generator takes a moment to be ready.)
        let work = move || {
            crate::plugin::jobs::step_back();
            if let Err(e) = of.make(&world, chunks) {
                let _ = of.failed.set(e);
            }
        };
        if let Err(e) = std::thread::Builder::new().name("renew".into()).spawn(work) {
            let _ = state.failed.set(format!("there is no thread for it: {e}"));
        }
        Renewal(state)
    }

    /// Why nothing will come of it.
    pub fn failed(&self) -> Option<&str> {
        self.0.failed.get().map(String::as_str)
    }

    /// Whether a chunk is made, and not given out yet.
    pub fn has(&self, pos: ChunkPos) -> bool {
        let land = self.0.land.lock();
        land.made.contains_key(&pos) && !land.taken.contains(&pos)
    }

    /// A chunk, once it is made. Each is given out once.
    pub fn take(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        let mut land = self.0.land.lock();
        let chunk = land.made.get(&pos)?.clone();
        land.taken.insert(pos);
        let Land { made, taken } = &mut *land;
        // (Who still waits for a neighbour is not there yet, so nobody asks for these again.)
        for p in around(pos).filter(|p| taken.contains(p)) {
            if around(p).all(|n| !self.0.area.contains(&n) || made.contains_key(&n) || taken.contains(&n)) {
                made.remove(&p);
            }
        }
        Some(chunk)
    }
}

impl Drop for Renewal {
    fn drop(&mut self) {
        self.0.over.store(true, Ordering::SeqCst);
        if let Some(p) = self.0.pipeline.get() {
            p.stop();
        }
    }
}

impl State {
    fn make(self: &Arc<Self>, world: &World, chunks: Vec<ChunkPos>) -> Result<(), String> {
        let (pipeline, template) = world.made_again(THREADS)?;
        let Some(pipeline) = pipeline else {
            self.land.lock().made.extend(chunks.into_iter().map(|p| (p, template.clone())));
            return Ok(());
        };
        let host: Arc<dyn Host> = self.clone();
        pipeline.set_host(Arc::downgrade(&host));
        let _ = self.pipeline.set(pipeline.clone());
        for (n, pos) in chunks.into_iter().enumerate() {
            pipeline.request_at(pos, n as u64);
        }
        // (Given up before there was anything to stop.)
        if self.over.load(Ordering::SeqCst) {
            pipeline.stop();
        }
        Ok(())
    }
}
