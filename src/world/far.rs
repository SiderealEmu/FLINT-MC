//! Surface chunks for players' far view (`worldgen::far`).
//!
//! Past `real_distance` chunks from a player nothing needs to tick or be touched, so a
//! player is sent what such a chunk looks like from above instead of the real chunk: far
//! cheaper to make, never saved and never ticked. This cache holds them while a player can
//! see them. The world itself never reads them: when a player comes near, the real chunk
//! is made as always and replaces the surface chunk on that player's screen.
//!
//! A chunk that exists for real (loaded, or saved by an earlier visit) is shown as it is,
//! so what players built is seen from afar too.

use super::encode::{BedrockChunk, JavaChunk};
use super::pipeline::{self, Pipeline};
use super::{Chunk, ChunkPos, World, packing};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// How far real chunks and surface chunks reach (the `[far_terrain]` settings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarOptions {
    /// Chunks around a player that are real.
    pub real_distance: i32,
    /// How far a player sees at most, surface chunks included.
    pub view_distance: i32,
}

/// What a player beyond `real_distance` is sent for one chunk.
struct FarChunk {
    chunk: Arc<Chunk>,
    java: OnceLock<Arc<JavaChunk>>,
    bedrock: OnceLock<Arc<BedrockChunk>>,
}

#[derive(Default)]
struct State {
    chunks: Mutex<HashMap<ChunkPos, Arc<FarChunk>>>,
    /// Asked of the far pipeline and not delivered yet.
    pending: Mutex<HashSet<ChunkPos>>,
}

impl pipeline::Host for State {
    fn existing(&self, pos: ChunkPos) -> Option<Chunk> {
        self.chunks.lock().get(&pos).map(|f| (*f.chunk).clone())
    }

    fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
        self.chunks.lock().insert(pos, Arc::new(FarChunk { chunk: Arc::new(chunk), java: OnceLock::new(), bedrock: OnceLock::new() }));
        self.pending.lock().remove(&pos);
    }
}

pub(super) struct Far {
    pub opts: FarOptions,
    pipeline: Arc<Pipeline>,
    state: Arc<State>,
    /// Where players were lately (chunk and the time in seconds), to know what to keep.
    viewers: Mutex<Vec<(ChunkPos, u32)>>,
}

impl Far {
    /// `real`: the pipeline that makes the world's real chunks.
    pub fn new(generator: super::worldgen::terrain::Generator, threads: usize, real: &Arc<Pipeline>, opts: FarOptions) -> Self {
        let state = Arc::new(State::default());
        let pipeline = Pipeline::far(generator, threads, real);
        let host: Arc<dyn pipeline::Host> = state.clone();
        pipeline.set_host(Arc::downgrade(&host));
        Far { opts, pipeline, state, viewers: Mutex::new(Vec::new()) }
    }

    pub fn stop(&self) {
        self.pipeline.stop();
    }

    /// A player is at `center` now.
    pub fn viewer(&self, center: ChunkPos, now: u32) {
        let mut v = self.viewers.lock();
        v.retain(|(c, _)| *c != center);
        v.push((center, now));
    }

    /// The real chunk at `pos` changed on disk: what the cache holds of it is out of date.
    pub fn forget(&self, pos: ChunkPos) {
        self.state.chunks.lock().remove(&pos);
    }

    /// Drop what no player can see any more. Returns how many chunks went.
    pub fn evict(&self, now: u32) -> usize {
        let centers: Vec<ChunkPos> = {
            let mut v = self.viewers.lock();
            v.retain(|(_, t)| now.saturating_sub(*t) < 30);
            v.iter().map(|(c, _)| *c).collect()
        };
        let r = self.opts.view_distance;
        let near = |p: ChunkPos, extra: i32| centers.iter().any(|c| (p.x - c.x).abs() <= r + extra && (p.z - c.z).abs() <= r + extra);
        let n = {
            let mut chunks = self.state.chunks.lock();
            let before = chunks.len();
            chunks.retain(|p, _| near(*p, 2));
            before - chunks.len()
        };
        // The pipeline keeps a margin: the steps of a chunk at the edge need its neighbours.
        let gone = self.pipeline.trim(|p| near(p, 5));
        let mut pending = self.state.pending.lock();
        for p in gone {
            pending.remove(&p);
        }
        n
    }

    /// (surface chunks held, chunks in the far pipeline, chunks asked for).
    pub fn stats(&self) -> (usize, usize, usize) {
        let (slots, wanted) = self.pipeline.stats();
        (self.state.chunks.lock().len(), slots, wanted)
    }
}

impl World {
    /// The far view settings, when this world sends surface chunks.
    pub fn far_options(&self) -> Option<FarOptions> {
        self.far.as_ref().map(|f| f.opts)
    }

    /// (surface chunks held, chunks in the far pipeline, chunks asked for), for diagnostics.
    pub fn far_stats(&self) -> Option<(usize, usize, usize)> {
        self.far.as_ref().map(|f| f.stats())
    }

    /// What to show of the chunk at `pos` to a player who is far from it, if it is ready:
    /// the real chunk if there is one, else a surface chunk (queued if not made yet).
    fn far_source(&self, pos: ChunkPos) -> Option<Result<Arc<super::LiveChunk>, Arc<FarChunk>>> {
        if let Some(l) = self.loaded(pos) {
            return Some(Ok(l));
        }
        let Some(far) = &self.far else {
            return self.try_live_viewed(pos).map(Ok);
        };
        if let Some(f) = far.state.chunks.lock().get(&pos) {
            return Some(Err(f.clone()));
        }
        if far.state.pending.lock().contains(&pos) {
            return None;
        }
        // Saved by an earlier visit: show it as it was left, without loading it into the
        // world (it does not tick for someone who only sees it from afar).
        if let Some(c) = self.load(pos) {
            let f = Arc::new(FarChunk { chunk: Arc::new(c), java: OnceLock::new(), bedrock: OnceLock::new() });
            far.state.chunks.lock().insert(pos, f.clone());
            return Some(Err(f));
        }
        if far.state.pending.lock().insert(pos) {
            far.pipeline.request(pos);
        }
        None
    }

    /// Java chunk packet tail for a chunk far from the player, if it is ready.
    pub fn java_far_ready(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<JavaChunk>> {
        if self.far.is_none() {
            return self.java_chunk_ready(pos);
        }
        self.packed_far(pos, packing::JAVA_FAR, |l| self.java_encoded(l), |f| f.java.get().cloned())
    }

    /// Bedrock chunk packet tail for a chunk far from the player, if it is ready.
    pub fn bedrock_far_ready(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<BedrockChunk>> {
        if self.far.is_none() {
            return self.bedrock_chunk_ready(pos);
        }
        self.packed_far(pos, packing::BEDROCK_FAR, |l| self.bedrock_encoded(l, pos), |f| f.bedrock.get().cloned())
    }

    fn packed_far<T>(self: &Arc<Self>, pos: ChunkPos, what: u8, live: impl Fn(&super::LiveChunk) -> Option<T>, far: impl Fn(&FarChunk) -> Option<T>) -> Option<T> {
        let state = &self.far.as_ref()?.state;
        loop {
            let there = self.loaded(pos);
            let seen = if there.is_none() { state.chunks.lock().get(&pos).cloned() } else { None };
            if let Some(e) = there.as_ref().and_then(|l| live(l)).or_else(|| far(seen.as_ref()?)) {
                return Some(e);
            }
            if there.is_none() && seen.is_none() && !self.saved(pos) {
                // To be made; `chunks_ready` tells when it is.
                if state.pending.lock().contains(&pos) || self.far_source(pos).is_none() {
                    return None;
                }
            }
            if !self.pack(pos, what) {
                return None;
            }
        }
    }

    /// Put what the chunk looks like from afar into the form for either edition, if it is there.
    pub(super) fn pack_far(&self, pos: ChunkPos, java: bool, bedrock: bool) {
        match self.far_source(pos) {
            Some(Ok(live)) => {
                if java {
                    self.java_encode(live.clone());
                }
                if bedrock {
                    self.bedrock_encode(live, pos);
                }
            }
            Some(Err(f)) => {
                if java {
                    f.java.get_or_init(|| Arc::new(JavaChunk::build(&f.chunk, self.compression_level, self.java_raw_below)));
                }
                if bedrock {
                    f.bedrock.get_or_init(|| Arc::new(BedrockChunk::build(&f.chunk, self.compression_level, pos)));
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::GenOptions;
    use crate::world::chunk;
    use crate::world::light::LightView;
    use std::time::{Duration, Instant};

    /// Poll until every chunk of the square is ready (surface chunks arrive on threads).
    fn wait_far(w: &Arc<World>, center: ChunkPos, r: i32) -> Duration {
        let t = Instant::now();
        loop {
            let mut left = 0;
            for dz in -r..=r {
                for dx in -r..=r {
                    left += w.java_far_ready(ChunkPos { x: center.x + dx, z: center.z + dz }).is_none() as i32;
                }
            }
            if left == 0 {
                return t.elapsed();
            }
            assert!(t.elapsed() < Duration::from_secs(120), "{left} surface chunks never arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Surface chunks are made on request, lit, encoded for both editions, dropped when no
    /// player is near, made again on the next request, and give way to real chunks.
    #[test]
    fn far_cache_lifecycle() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: Some(FarOptions { real_distance: 3, view_distance: 6 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        assert_eq!(w.far_options(), Some(FarOptions { real_distance: 3, view_distance: 6 }));
        let center = ChunkPos { x: 40, z: -30 };
        let loaded = w.loaded_chunks();
        w.save_all();
        w.keep_loaded(center, 3);
        let took = wait_far(&w, center, 6);
        // (A worker hands its chunk in first and crosses it off the list right after.)
        let t = Instant::now();
        while w.far_stats().unwrap().2 > 0 && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let (held, slots, wanted) = w.far_stats().unwrap();
        eprintln!("169 surface chunks in {:.0} ms; cache {held}, pipeline slots {slots}", took.as_secs_f64() * 1e3);
        assert_eq!((held, wanted), (169, 0));
        // Nothing of it is in the world: no chunk is loaded, nothing is saved.
        assert_eq!(w.loaded_chunks(), loaded);
        assert_eq!(w.save_all(), 0);
        // A surface chunk has ground, sky light above it and none deep inside it.
        let f = w.far.as_ref().unwrap().state.chunks.lock().get(&center).unwrap().clone();
        let top = f.chunk.heightmaps[chunk::HM_WORLD_SURFACE][0] as i32;
        assert!(top > 64, "ground at {top}");
        assert_eq!(f.chunk.light(true, 0, top + 16 + 1, 0), 15);
        assert_eq!(f.chunk.light(true, 0, 16 + 8, 0), 0);
        assert!(w.bedrock_far_ready(center).is_some());
        // The player goes far away: at the next clean-up everything here is dropped.
        w.far.as_ref().unwrap().viewers.lock().clear();
        w.keep_loaded(ChunkPos { x: 500, z: 500 }, 3);
        w.unload_idle(1000);
        // (Chunks a worker is busy with stay until the clean-up after.)
        let t = Instant::now();
        while w.far_stats().unwrap() != (0, 0, 0) {
            assert!(t.elapsed() < Duration::from_secs(20), "left: {:?}", w.far_stats());
            std::thread::sleep(Duration::from_millis(20));
            w.unload_idle(1000);
        }
        // And comes back: it is all made again, the same.
        w.far.as_ref().unwrap().viewers.lock().clear();
        w.keep_loaded(center, 3);
        wait_far(&w, center, 6);
        let again = w.far.as_ref().unwrap().state.chunks.lock().get(&center).unwrap().clone();
        for (a, b) in f.chunk.sections.iter().zip(again.chunk.sections.iter()) {
            for i in 0..4096 {
                assert_eq!(a.blocks.get(i), b.blocks.get(i));
            }
        }
        // Part of it is dropped while the rest stays; the dropped part is made again.
        w.far.as_ref().unwrap().viewers.lock().clear();
        w.keep_loaded(ChunkPos { x: center.x + 10, z: center.z }, 3);
        w.unload_idle(1000);
        let (held, _, _) = w.far_stats().unwrap();
        assert!(held > 0 && held < 169, "{held} kept");
        w.keep_loaded(center, 3);
        wait_far(&w, center, 6);
        // The real chunk, once made, is what far viewers get too.
        let real = w.read_chunk(center, |c| c.clone());
        assert!(w.far.as_ref().unwrap().state.chunks.lock().get(&center).is_none());
        let shown = w.java_far_ready(center).unwrap();
        let direct = w.java_chunk_ready(center).unwrap();
        assert!(Arc::ptr_eq(&shown, &direct));
        // Saved and unloaded, it is shown from disk without being loaded again.
        assert!(w.save_all() >= 1);
        w.unload_idle(0);
        assert!(!w.is_loaded(center));
        w.keep_loaded(center, 3);
        assert!(w.java_far_ready(center).is_some());
        assert!(!w.is_loaded(center));
        let from_disk = w.far.as_ref().unwrap().state.chunks.lock().get(&center).unwrap().clone();
        assert_eq!(from_disk.chunk.heightmaps, real.heightmaps);
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A village shows from afar, where the real chunks have it (seed 12345 has one at
    /// chunk -134, 36): its paths and houses stand on the same ground in the surface chunks
    /// as in the real ones.
    #[test]
    fn villages_show_from_afar() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-village-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 3, far: Some(FarOptions { real_distance: 3, view_distance: 10 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let village = ChunkPos { x: -134, z: 36 };
        w.keep_loaded(ChunkPos { x: village.x + 8, z: village.z }, 3);
        wait_far(&w, village, 2);
        let reg = crate::data::blocks::registry();
        let path = crate::world::worldgen::feature::level::block_index("dirt_path");
        let around: Vec<ChunkPos> = (-2..=2).flat_map(|dz| (-2..=2).map(move |dx| ChunkPos { x: village.x + dx, z: village.z + dz })).collect();
        let far: Vec<Arc<Chunk>> = around.iter().map(|p| w.far.as_ref().unwrap().state.chunks.lock().get(p).expect("a surface chunk").chunk.clone()).collect();
        assert!(around.iter().all(|p| !w.is_loaded(*p)));
        let paths = |c: &Chunk| c.sections.iter().map(|s| (0..4096).filter(|&i| reg.block_index(s.blocks.get(i)) == path).count()).sum::<usize>();
        let far_paths: usize = far.iter().map(|c| paths(c)).sum();
        // The real chunks of the same place.
        let (mut real_paths, mut same, mut columns) = (0, 0, 0);
        for (p, f) in around.iter().zip(&far) {
            let real = w.read_chunk(*p, |c| c.clone());
            real_paths += paths(&real);
            for i in 0..256 {
                columns += 1;
                same += (f.heightmaps[chunk::HM_WORLD_SURFACE][i] == real.heightmaps[chunk::HM_WORLD_SURFACE][i]) as usize;
            }
        }
        eprintln!("village: {far_paths} path blocks from afar, {real_paths} in the real chunks; {same} of {columns} columns the same height");
        assert!(real_paths >= 20, "the real village has paths ({real_paths})");
        assert!(far_paths * 10 >= real_paths * 9 && far_paths * 9 <= real_paths * 10, "paths from afar {far_paths}, real {real_paths}");
        // (Trees differ in places, and by which neighbour's trees were planted first.)
        assert!(same * 100 >= columns * 80, "{same} of {columns} columns the same height");
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn rss_mb() -> f64 {
        let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
        statm.split(' ').nth(1).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1e6
    }

    /// Memory of a whole far view (run with --ignored --nocapture; FLINT_FAR_VIEW, default 32).
    #[test]
    #[ignore]
    fn far_memory() {
        let dir = std::env::temp_dir().join(format!("flint-farmem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r: i32 = std::env::var("FLINT_FAR_VIEW").ok().and_then(|v| v.parse().ok()).unwrap_or(32);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 3, far: Some(FarOptions { real_distance: 8, view_distance: r }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let center = ChunkPos { x: 40, z: -30 };
        w.keep_loaded(center, 3);
        let before = rss_mb();
        let took = wait_far(&w, center, r);
        let n = (2 * r + 1) * (2 * r + 1);
        eprintln!("{n} surface chunks in {:.1} s; memory {:.0} MB -> {:.0} MB; stats {:?}", took.as_secs_f64(), before, rss_mb(), w.far_stats());
        let far = w.far.as_ref().unwrap();
        let (mut blocks, mut light, mut java) = (0usize, 0usize, 0usize);
        for f in far.state.chunks.lock().values() {
            let heap = |b: &chunk::Blocks| match b {
                chunk::Blocks::Single(_) => 0,
                chunk::Blocks::Paletted { palette, idx } => palette.len() * 2 + idx.data.len() * 8,
            };
            blocks += f.chunk.sections.iter().map(|s| heap(&s.blocks) + heap(&s.biomes)).sum::<usize>();
            light += f.chunk.sky.iter().chain(f.chunk.block_light.iter()).filter(|l| !matches!(l, chunk::Light::Uniform(_))).count() * 2048;
            java += f.java.get().map_or(0, |j| j.raw.len() + j.spliced.deflated.len());
        }
        let mut extra = Vec::new();
        for f in far.state.chunks.lock().values() {
            crate::nbt::write_root(&f.chunk.extra, &mut extra);
        }
        eprintln!("extra per chunk as NBT: {} bytes; block entities {}", extra.len() / n as usize, far.state.chunks.lock().values().map(|f| f.chunk.block_entities.len()).sum::<usize>());
        eprintln!("per surface chunk: blocks and biomes {} bytes, light {} bytes, Java packet {} bytes", blocks / n as usize, light / n as usize, java / n as usize);
        std::thread::sleep(Duration::from_secs(3));
        crate::release_free_memory();
        eprintln!("after settling: {:.0} MB; stats {:?}", rss_mb(), w.far_stats());
        far.state.chunks.lock().clear();
        crate::release_free_memory();
        eprintln!("without the cache (pipeline only): {:.0} MB", rss_mb());
        far.viewers.lock().clear();
        w.keep_loaded(ChunkPos { x: 5000, z: 5000 }, 3);
        for _ in 0..5 {
            w.unload_idle(1000);
            std::thread::sleep(Duration::from_millis(200));
        }
        crate::release_free_memory();
        eprintln!("after dropping it all: {:.0} MB; stats {:?}", rss_mb(), w.far_stats());
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
