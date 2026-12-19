//! Chunk generation on worker threads, staged like vanilla's chunk pyramid:
//!
//! 1. terrain: biomes and the terrain step for one chunk (`worldgen::terrain`), no neighbours;
//! 2. features: needs the terrain of the 3x3 chunks around it and may write into all of them,
//!    so two feature steps closer than 5 chunks never run at once;
//! 3. full: once every chunk in the 5x5 around a chunk has its features, the blocks of its
//!    3x3 can no longer change. Its light is then computed exactly (light reaches 15 blocks)
//!    and it is handed to the world.
//!
//! Requests come from the world (players' view areas); workers always take the most urgent
//! runnable step, preferring the later stages so that finished chunks flow out early.

use super::chunk::{BIOME_MIN_BITS, BLOCK_MIN_BITS, Blocks, Chunk, SECTIONS};
use super::light::{self, LightView};
use super::worldgen::terrain::{Generator, Proto};
use super::{ChunkPos, MIN_Y};
use crate::nbt::Tag;
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Stage {
    /// A terrain step is queued or running; no chunk yet.
    Pending,
    Terrain,
    Featured,
    Full,
}

struct Slot {
    stage: Stage,
    chunk: Option<Arc<Mutex<Chunk>>>,
    /// A step is using this chunk (as its own chunk or as a neighbour it writes).
    busy: bool,
    /// Standalone light computed (done once its blocks are final).
    lit: bool,
    /// Most urgent request that needs this chunk (lower is sooner).
    prio: u64,
}

enum Job {
    /// Find which chunks a request needs and queue their steps.
    Plan(ChunkPos, u64),
    Terrain(ChunkPos),
    Features(ChunkPos),
    Full(ChunkPos),
}

#[derive(Default)]
struct Inner {
    slots: HashMap<ChunkPos, Slot>,
    /// Chunks asked for as full chunks, by priority.
    wanted: HashMap<ChunkPos, u64>,
    /// Ready-to-run steps, ordered by (priority, position).
    terrain_q: BTreeSet<(u64, i32, i32)>,
    features_q: BTreeSet<(u64, i32, i32)>,
    full_q: BTreeSet<(u64, i32, i32)>,
    plan_q: VecDeque<(ChunkPos, u64)>,
    /// Full chunks whose slots were dropped: they count as done for their neighbours.
    full_gone: HashSet<ChunkPos>,
    stop: bool,
}

/// The world the pipeline works for.
pub trait Host: Send + Sync {
    /// A full chunk that already exists (loaded or saved), so it is never generated over.
    fn existing(&self, pos: ChunkPos) -> Option<Chunk>;
    /// A requested chunk is finished: it becomes part of the world.
    fn deliver(&self, pos: ChunkPos, chunk: Chunk);
}

pub struct Pipeline {
    pub generator: Generator,
    host: std::sync::OnceLock<std::sync::Weak<dyn Host>>,
    inner: Mutex<Inner>,
    work: Condvar,
    done: Condvar,
    seq: AtomicU64,
    /// Positions of chunks as they are delivered.
    pub ready: tokio::sync::broadcast::Sender<ChunkPos>,
}

#[inline]
fn key(prio: u64, p: ChunkPos) -> (u64, i32, i32) {
    (prio, p.x, p.z)
}

fn around(p: ChunkPos, r: i32) -> impl Iterator<Item = ChunkPos> {
    (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| ChunkPos { x: p.x + dx, z: p.z + dz }))
}

impl Pipeline {
    pub fn new(generator: Generator, threads: usize) -> Arc<Self> {
        let (ready, _) = tokio::sync::broadcast::channel(1024);
        let p = Arc::new(Pipeline { generator, host: std::sync::OnceLock::new(), inner: Mutex::new(Inner::default()), work: Condvar::new(), done: Condvar::new(), seq: AtomicU64::new(0), ready });
        for i in 0..threads.max(1) {
            let p = p.clone();
            std::thread::Builder::new().name(format!("worldgen-{i}")).spawn(move || p.worker()).expect("spawn worldgen thread");
        }
        p
    }

    /// Set once, before the first request.
    pub fn set_host(&self, host: std::sync::Weak<dyn Host>) {
        let _ = self.host.set(host);
    }

    fn host(&self) -> Option<Arc<dyn Host>> {
        self.host.get()?.upgrade()
    }

    fn existing(&self, pos: ChunkPos) -> Option<Chunk> {
        self.host()?.existing(pos)
    }

    /// Hand a finished chunk to the world, then let waiters and listeners know.
    fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
        if let Some(h) = self.host() {
            h.deliver(pos, chunk);
        }
        self.inner.lock().wanted.remove(&pos);
        self.done.notify_all();
        let _ = self.ready.send(pos);
    }

    pub fn stop(&self) {
        self.inner.lock().stop = true;
        self.work.notify_all();
    }

    /// Ask for a full chunk (nothing happens if it was asked for already).
    pub fn request(&self, pos: ChunkPos) {
        let mut g = self.inner.lock();
        if g.wanted.contains_key(&pos) {
            return;
        }
        let prio = self.seq.fetch_add(1, Ordering::Relaxed);
        g.wanted.insert(pos, prio);
        g.plan_q.push_back((pos, prio));
        drop(g);
        self.work.notify_all();
    }

    /// Wait until a requested chunk has been delivered.
    pub fn wait_ready(&self, pos: ChunkPos) {
        let mut g = self.inner.lock();
        while g.wanted.contains_key(&pos) {
            self.done.wait(&mut g);
        }
    }

    /// Whether a request for this chunk is outstanding.
    pub fn is_wanted(&self, pos: ChunkPos) -> bool {
        self.inner.lock().wanted.contains_key(&pos)
    }

    /// The chunks a request still lacks: the 7x7 around it (terrain for the features of
    /// its 5x5). Placeholders are inserted busy so nothing uses them while they are looked up.
    fn missing(&self, g: &mut Inner, pos: ChunkPos, prio: u64) -> Vec<ChunkPos> {
        let mut out = Vec::new();
        for q in around(pos, 3) {
            if g.full_gone.contains(&q) {
                continue;
            }
            match g.slots.get_mut(&q) {
                None => {
                    g.slots.insert(q, Slot { stage: Stage::Pending, chunk: None, busy: true, lit: false, prio });
                    out.push(q);
                }
                Some(s) if s.prio > prio => {
                    let old = s.prio;
                    s.prio = prio;
                    if g.terrain_q.remove(&key(old, q)) {
                        g.terrain_q.insert(key(prio, q));
                    }
                    if g.features_q.remove(&key(old, q)) {
                        g.features_q.insert(key(prio, q));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Finish planning once the missing chunks were looked up. Returns the chunk itself if
    /// it is already full, for delivery.
    fn plan(&self, g: &mut Inner, pos: ChunkPos, prio: u64, found: Vec<(ChunkPos, Option<Chunk>)>) -> Option<Chunk> {
        for (q, c) in found {
            let s = g.slots.get_mut(&q).unwrap();
            s.busy = false;
            match c {
                Some(c) => {
                    s.stage = Stage::Full;
                    s.lit = true;
                    s.chunk = Some(Arc::new(Mutex::new(c)));
                }
                None => {
                    g.terrain_q.insert(key(s.prio.min(prio), q));
                }
            }
        }
        if g.slots.get(&pos).is_some_and(|s| s.stage == Stage::Full) {
            // Already a full chunk (it existed, or was generated before): hand it over.
            return Some(g.slots[&pos].chunk.as_ref().unwrap().lock().clone());
        }
        for p in around(pos, 2) {
            self.check_features(g, p);
        }
        self.check_full(g, pos);
        None
    }

    fn done_enough(g: &Inner, q: ChunkPos, stage: Stage) -> bool {
        g.full_gone.contains(&q) || g.slots.get(&q).is_some_and(|s| s.stage >= stage)
    }

    /// Queue the features step of `p` if all its 3x3 have terrain.
    fn check_features(&self, g: &mut Inner, p: ChunkPos) {
        let Some(s) = g.slots.get(&p) else { return };
        if s.stage != Stage::Terrain {
            return;
        }
        let prio = s.prio;
        if around(p, 1).all(|q| Self::done_enough(g, q, Stage::Terrain)) {
            g.features_q.insert(key(prio, p));
        }
    }

    /// Queue the full step of a wanted chunk once its 5x5 have features.
    fn check_full(&self, g: &mut Inner, pos: ChunkPos) {
        let Some(&prio) = g.wanted.get(&pos) else { return };
        if g.slots.get(&pos).is_none_or(|s| s.stage == Stage::Full) {
            return;
        }
        if around(pos, 2).all(|q| Self::done_enough(g, q, Stage::Featured)) {
            g.full_q.insert(key(prio, pos));
        }
    }

    /// The most urgent step that can run now, marking the chunks it uses busy.
    fn next_job(g: &mut Inner) -> Option<Job> {
        if let Some((p, prio)) = g.plan_q.pop_front() {
            return Some(Job::Plan(p, prio));
        }
        let free = |g: &Inner, p: ChunkPos, r: i32| around(p, r).all(|q| g.slots.get(&q).is_some_and(|s| !s.busy));
        let take = |g: &mut Inner, which: u8| -> Option<ChunkPos> {
            let q = match which {
                0 => &g.full_q,
                1 => &g.features_q,
                _ => &g.terrain_q,
            };
            let found = q.iter().copied().find(|&(_, x, z)| {
                let p = ChunkPos { x, z };
                match which {
                    0 | 1 => free(g, p, 1),
                    _ => true,
                }
            })?;
            match which {
                0 => g.full_q.remove(&found),
                1 => g.features_q.remove(&found),
                _ => g.terrain_q.remove(&found),
            };
            Some(ChunkPos { x: found.1, z: found.2 })
        };
        if let Some(p) = take(g, 0) {
            around(p, 1).for_each(|q| g.slots.get_mut(&q).unwrap().busy = true);
            return Some(Job::Full(p));
        }
        if let Some(p) = take(g, 1) {
            around(p, 1).for_each(|q| g.slots.get_mut(&q).unwrap().busy = true);
            return Some(Job::Features(p));
        }
        if let Some(p) = take(g, 2) {
            g.slots.get_mut(&p).unwrap().busy = true;
            return Some(Job::Terrain(p));
        }
        None
    }

    fn worker(self: Arc<Self>) {
        loop {
            let job = {
                let mut g = self.inner.lock();
                loop {
                    if g.stop {
                        return;
                    }
                    if let Some(j) = Self::next_job(&mut g) {
                        break j;
                    }
                    self.work.wait(&mut g);
                }
            };
            match job {
                Job::Plan(pos, prio) => {
                    // Generated before and dropped here: the world has it (memory or disk).
                    if self.inner.lock().full_gone.contains(&pos) {
                        match self.existing(pos) {
                            Some(c) => self.deliver(pos, c),
                            None => {
                                let mut g = self.inner.lock();
                                g.full_gone.remove(&pos);
                                g.plan_q.push_back((pos, prio));
                            }
                        }
                        self.work.notify_all();
                        continue;
                    }
                    let missing = {
                        let mut g = self.inner.lock();
                        self.missing(&mut g, pos, prio)
                    };
                    let found: Vec<(ChunkPos, Option<Chunk>)> = missing.into_iter().map(|q| (q, self.existing(q))).collect();
                    let full = {
                        let mut g = self.inner.lock();
                        self.plan(&mut g, pos, prio, found)
                    };
                    if let Some(c) = full {
                        self.deliver(pos, c);
                    }
                }
                Job::Terrain(p) => {
                    let proto = self.generator.generate(p.x, p.z);
                    let chunk = to_chunk(&proto);
                    let mut g = self.inner.lock();
                    let s = g.slots.get_mut(&p).unwrap();
                    s.chunk = Some(Arc::new(Mutex::new(chunk)));
                    s.stage = Stage::Terrain;
                    s.busy = false;
                    for q in around(p, 1) {
                        self.check_features(&mut g, q);
                    }
                }
                Job::Features(p) => {
                    // Features are not ported yet: the step only orders the pipeline.
                    let mut g = self.inner.lock();
                    around(p, 1).for_each(|q| g.slots.get_mut(&q).unwrap().busy = false);
                    g.slots.get_mut(&p).unwrap().stage = Stage::Featured;
                    let wanted: Vec<ChunkPos> = around(p, 2).filter(|q| g.wanted.contains_key(q)).collect();
                    for q in wanted {
                        self.check_full(&mut g, q);
                    }
                }
                Job::Full(p) => {
                    let (chunks, unlit): (Vec<Arc<Mutex<Chunk>>>, Vec<bool>) = {
                        let g = self.inner.lock();
                        around(p, 1).map(|q| (g.slots[&q].chunk.clone().unwrap(), !g.slots[&q].lit)).unzip()
                    };
                    let finished = {
                        let mut guards: Vec<_> = chunks.iter().map(|c| c.lock()).collect();
                        for (gd, unlit) in guards.iter_mut().zip(&unlit) {
                            if *unlit {
                                gd.recompute_heightmaps();
                                light::relight_chunk_standalone(gd);
                            }
                        }
                        let mut area = Area { cx: p.x, cz: p.z, chunks: guards.iter_mut().map(|g| &mut **g).collect() };
                        light::relight_borders(&mut area, p.x, p.z);
                        let c = &mut *area.chunks[4];
                        for l in c.sky.iter_mut().chain(c.block_light.iter_mut()) {
                            l.normalize();
                        }
                        c.clone()
                    };
                    let mut g = self.inner.lock();
                    for (q, unlit) in around(p, 1).zip(unlit) {
                        let s = g.slots.get_mut(&q).unwrap();
                        s.busy = false;
                        s.lit |= unlit;
                    }
                    g.slots.get_mut(&p).unwrap().stage = Stage::Full;
                    let wanted = g.wanted.contains_key(&p);
                    Self::collect(&mut g, p);
                    drop(g);
                    if wanted {
                        self.deliver(p, finished);
                    }
                }
            }
            self.work.notify_all();
        }
    }

    /// Drop chunks nothing will read again: full chunks whose 3x3 are all full.
    fn collect(g: &mut Inner, p: ChunkPos) {
        for q in around(p, 1) {
            let done = around(q, 1).all(|r| g.full_gone.contains(&r) || g.slots.get(&r).is_some_and(|s| s.stage == Stage::Full && !s.busy));
            if done && g.slots.remove(&q).is_some() {
                g.full_gone.insert(q);
            }
        }
    }

    /// (chunks in the pipeline, chunks asked for) for diagnostics.
    pub fn stats(&self) -> (usize, usize) {
        let g = self.inner.lock();
        (g.slots.len(), g.wanted.len())
    }
}

/// The chunks of a 3x3 area during the full step (index dz * 3 + dx).
struct Area<'a> {
    cx: i32,
    cz: i32,
    chunks: Vec<&'a mut Chunk>,
}

impl Area<'_> {
    #[inline]
    fn slot(&self, x: i32, z: i32) -> Option<usize> {
        let (dx, dz) = ((x >> 4) - self.cx + 1, (z >> 4) - self.cz + 1);
        if (0..3).contains(&dx) && (0..3).contains(&dz) { Some((dz * 3 + dx) as usize) } else { None }
    }
}

impl LightView for Area<'_> {
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16> {
        self.chunks[self.slot(x, z)?].block(x & 15, ly, z & 15)
    }
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8 {
        self.slot(x, z).map_or(0, |i| self.chunks[i].light(sky, x & 15, ly, z & 15))
    }
    fn set_light(&mut self, sky: bool, x: i32, ly: i32, z: i32, v: u8) {
        if let Some(i) = self.slot(x, z) {
            self.chunks[i].set_light(sky, x & 15, ly, z & 15, v);
        }
    }
    fn column_top(&self, x: i32, z: i32) -> i32 {
        self.slot(x, z).map_or(light::LY_MAX, |i| self.chunks[i].column_top(x & 15, z & 15))
    }
}

/// Paletted values for one section, palette in first-seen order like vanilla.
fn pack(vals: impl Iterator<Item = u16>, min_bits: u8) -> Blocks {
    let mut pal: Vec<u16> = Vec::new();
    let mut idx = Vec::with_capacity(4096);
    let mut last = (u16::MAX, 0u16);
    for v in vals {
        let i = if v == last.0 {
            last.1
        } else {
            let i = match pal.iter().position(|&p| p == v) {
                Some(i) => i as u16,
                None => {
                    pal.push(v);
                    (pal.len() - 1) as u16
                }
            };
            last = (v, i);
            i
        };
        idx.push(i);
    }
    if pal.len() == 1 { Blocks::Single(pal[0]) } else { Blocks::from_compact(pal, Some(idx), min_bits) }
}

/// A generated proto chunk as a world chunk (overworld height only for now).
pub fn to_chunk(p: &Proto) -> Chunk {
    assert_eq!((p.min_y, p.height), (MIN_Y, super::HEIGHT), "only overworld-sized chunks are stored yet");
    let mut c = Chunk::empty(0);
    for s in 0..SECTIONS {
        let r = s * 4096..(s + 1) * 4096;
        let sec = &mut c.sections[s];
        sec.blocks = pack(p.blocks[r.clone()].iter().copied(), BLOCK_MIN_BITS);
        sec.biomes = pack(p.biomes[r].iter().map(|&b| b as u16), BIOME_MIN_BITS);
        sec.recount();
    }
    c.recompute_heightmaps();
    c.extra.insert("status", Tag::String("minecraft:full".into()));
    if !p.post.is_empty() {
        // Vanilla's PostProcessing: per section, packed x | y << 4 | z << 8.
        let mut lists: Vec<Vec<Tag>> = vec![Vec::new(); SECTIONS];
        for &i in &p.post {
            let i = i as usize;
            let (sec, rem) = (i / 4096, i % 4096);
            let (y, z, x) = (rem >> 8, (rem >> 4) & 15, rem & 15);
            lists[sec].push(Tag::Short((x | y << 4 | z << 8) as i16));
        }
        c.extra.insert("PostProcessing", Tag::List(9, lists.into_iter().map(|l| Tag::List(if l.is_empty() { 0 } else { 2 }, l)).collect()));
    }
    c
}
