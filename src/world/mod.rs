//! World storage: vanilla (Anvil) worlds on disk, chunks in memory.
//!
//! Chunks are loaded lazily from region files the first time anything asks for them and
//! unloaded again once idle (saved first if they changed). Chunks that do not exist on
//! disk share one immutable generated "template" chunk (copy-on-write), so roaming into
//! new terrain costs almost no RAM, and the template's network encoding is built once.
//! Saves use vanilla's 26.x format so the same world opens in vanilla and in Flint.

pub mod chunk;
pub mod encode;
pub mod worldgen;
pub mod light;
pub mod region;

use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::nbt::{self, Compound, Tag};
use chunk::Chunk;
use encode::{BedrockChunk, JavaChunk};
use light::LightView;
use parking_lot::{Mutex, RwLock};
use region::RegionStore;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

pub const MIN_Y: i32 = -64;
pub const HEIGHT: i32 = 384;

const SHARDS: usize = 64;

static NEW_LEVEL_DAT: &[u8] = include_bytes!("../../assets/new_world/level.dat");
static NEW_WORLD_GEN: &[u8] = include_bytes!("../../assets/new_world/world_gen_settings.dat");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    #[inline]
    pub fn of_block(x: i32, z: i32) -> Self {
        Self { x: x >> 4, z: z >> 4 }
    }
    #[inline]
    fn shard(self) -> usize {
        // Cheap integer hash spreading neighbours across shards.
        let h = (self.x as u32).wrapping_mul(0x9E37_79B1) ^ (self.z as u32).wrapping_mul(0x85EB_CA77);
        (h >> 26) as usize % SHARDS
    }
}

/// A loaded chunk plus its lazily built network encodings (one per edition).
pub struct LiveChunk {
    chunk: RwLock<Arc<Chunk>>,
    java: RwLock<Option<Arc<JavaChunk>>>,
    bedrock: RwLock<Option<Arc<BedrockChunk>>>,
    /// Shares the template's encodings (never modified since it was generated).
    generated: AtomicBool,
    dirty: AtomicBool,
    last_used: AtomicU32,
}

pub struct World {
    template: Arc<Chunk>,
    template_java: OnceLock<Arc<JavaChunk>>,
    template_bedrock: OnceLock<Arc<BedrockChunk>>,
    java_raw_below: usize,
    shards: Vec<RwLock<HashMap<ChunkPos, Arc<LiveChunk>>>>,
    store: Mutex<RegionStore>,
    #[allow(dead_code)]
    pub dir: PathBuf,
    pub spawn: (f64, f64, f64),
    compression_level: u32,
    started: Instant,
    /// Block entities that work on their own (furnaces, brewing stands...) in loaded chunks.
    tickers: Mutex<HashMap<ChunkPos, Vec<[i32; 3]>>>,
    /// Bumped whenever `tickers` changes.
    tickers_version: AtomicU32,
    _lock: Option<std::fs::File>,
}

/// Ticking block entities in a chunk, by position.
fn find_tickers(c: &Chunk) -> Vec<[i32; 3]> {
    c.block_entities
        .values()
        .filter(|be| be.str("id").is_some_and(|id| crate::game::container::ticks(id.strip_prefix("minecraft:").unwrap_or(id))))
        .filter_map(|be| Some([be.int("x")? as i32, be.int("y")? as i32, be.int("z")? as i32]))
        .collect()
}

fn read_gzip_nbt(path: &Path) -> io::Result<Compound> {
    let raw = std::fs::read(path)?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out)?;
    nbt::read_root(&out).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn write_gzip_nbt(path: &Path, c: &Compound) -> io::Result<()> {
    let mut raw = Vec::new();
    nbt::write_root(c, &mut raw);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&raw)?;
    let tmp = path.with_extension("dat_new");
    std::fs::write(&tmp, gz.finish()?)?;
    std::fs::rename(tmp, path)
}

impl World {
    /// Open the world in `dir`, creating a new superflat world there if none exists.
    /// `java_threshold`: the Java compression threshold (-1 = compression off).
    pub fn open(dir: &Path, compression_level: u32, java_threshold: i32) -> io::Result<Self> {
        let level_path = dir.join("level.dat");
        let template = Arc::new(chunk::flat_template());
        let mut created = false;
        if !level_path.exists() {
            std::fs::create_dir_all(dir.join("data/minecraft"))?;
            let mut level = {
                let mut out = Vec::new();
                flate2::read::GzDecoder::new(NEW_LEVEL_DAT).read_to_end(&mut out)?;
                nbt::read_root(&out).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            };
            if let Some(Tag::Compound(data)) = level.get_mut("Data") {
                let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "world".into());
                data.insert("LevelName", Tag::String(name));
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                data.insert("LastPlayed", Tag::Long(now));
                let top = template.top_y() + 1;
                if let Some(Tag::Compound(sp)) = data.get_mut("spawn") {
                    sp.insert("pos", Tag::IntArray(vec![0, top, 0]));
                }
            }
            write_gzip_nbt(&level_path, &level)?;
            std::fs::write(dir.join("data/minecraft/world_gen_settings.dat"), NEW_WORLD_GEN)?;
            created = true;
        }
        let level = read_gzip_nbt(&level_path)?;
        let data = level.compound("Data").cloned().unwrap_or_default();
        let spawn = match data.compound("spawn").and_then(|s| s.get("pos")) {
            Some(Tag::IntArray(p)) if p.len() == 3 => (p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5),
            _ => match (data.int("SpawnX"), data.int("SpawnY"), data.int("SpawnZ")) {
                (Some(x), Some(y), Some(z)) => (x as f64 + 0.5, y as f64, z as f64 + 0.5),
                _ => (0.5, (template.top_y() + 1) as f64, 0.5),
            },
        };
        let modern = dir.join("dimensions/minecraft/overworld");
        let region_dir = if !modern.exists() && dir.join("region").exists() { dir.join("region") } else { modern.join("region") };

        // Hold vanilla's session lock so two servers never write the same world.
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("session.lock"))?;
        if lock.try_lock().is_err() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("{} is in use by another server", dir.display())));
        }
        (&lock).write_all("☃".as_bytes())?;

        log::info!(
            "{} world \"{}\" ({}), spawn {:.0} {:.0} {:.0}",
            if created { "Created" } else { "Opened" },
            data.str("LevelName").unwrap_or("world"),
            dir.display(),
            spawn.0,
            spawn.1,
            spawn.2
        );
        Ok(Self {
            template,
            template_java: OnceLock::new(),
            template_bedrock: OnceLock::new(),
            java_raw_below: if java_threshold < 0 { usize::MAX } else { java_threshold as usize },
            shards: (0..SHARDS).map(|_| RwLock::new(HashMap::new())).collect(),
            store: Mutex::new(RegionStore::new(region_dir)),
            dir: dir.to_path_buf(),
            spawn,
            compression_level,
            started: Instant::now(),
            tickers: Mutex::new(HashMap::new()),
            tickers_version: AtomicU32::new(0),
            _lock: Some(lock),
        })
    }

    #[inline]
    fn now(&self) -> u32 {
        self.started.elapsed().as_secs() as u32
    }

    fn load(&self, pos: ChunkPos) -> Option<Chunk> {
        let bytes = match self.store.lock().read(pos.x, pos.z) {
            Ok(b) => b?,
            Err(e) => {
                log::warn!("chunk {} {}: {e}", pos.x, pos.z);
                return None;
            }
        };
        let parsed = nbt::read_root(&bytes).map_err(|e| e.0).and_then(|c| Chunk::from_nbt(&c).map(|ch| (ch, c)));
        match parsed {
            Ok((ch, c)) => {
                // Chunks vanilla only partly generated (no blocks yet) are treated as absent.
                if ch.highest_non_empty_section().is_none() && c.str("status").is_some_and(|s| s != "minecraft:full" && s != "full") {
                    return None;
                }
                Some(ch)
            }
            Err(e) => {
                log::warn!("chunk {} {} is unreadable ({e}); using generated terrain", pos.x, pos.z);
                None
            }
        }
    }

    fn live(&self, pos: ChunkPos) -> Arc<LiveChunk> {
        let shard = &self.shards[pos.shard()];
        if let Some(l) = shard.read().get(&pos) {
            l.last_used.store(self.now(), Ordering::Relaxed);
            return l.clone();
        }
        let loaded = self.load(pos);
        let found = loaded.as_ref().map(find_tickers).unwrap_or_default();
        let mut inserted = false;
        let live = shard
            .write()
            .entry(pos)
            .or_insert_with(|| {
                inserted = true;
                let generated = loaded.is_none();
                let chunk = loaded.map(Arc::new).unwrap_or_else(|| self.template.clone());
                Arc::new(LiveChunk {
                    chunk: RwLock::new(chunk),
                    java: RwLock::new(None),
                    bedrock: RwLock::new(None),
                    generated: AtomicBool::new(generated),
                    dirty: AtomicBool::new(false),
                    last_used: AtomicU32::new(self.now()),
                })
            })
            .clone();
        if inserted && !found.is_empty() {
            self.tickers.lock().insert(pos, found);
            self.tickers_version.fetch_add(1, Ordering::Relaxed);
        }
        live
    }

    /// Changes whenever a ticking block entity appears or goes away.
    pub fn tickers_version(&self) -> u32 {
        self.tickers_version.load(Ordering::Relaxed)
    }

    /// Ticking block entities in loaded chunks.
    pub fn tickers(&self) -> Vec<(ChunkPos, Vec<[i32; 3]>)> {
        self.tickers.lock().iter().map(|(p, v)| (*p, v.clone())).collect()
    }

    fn set_ticker(&self, x: i32, y: i32, z: i32, on: bool) {
        let mut t = self.tickers.lock();
        let list = t.entry(ChunkPos::of_block(x, z)).or_default();
        let had = list.iter().position(|p| *p == [x, y, z]);
        match (had, on) {
            (None, true) => list.push([x, y, z]),
            (Some(i), false) => {
                list.swap_remove(i);
            }
            _ => return,
        }
        if list.is_empty() {
            t.remove(&ChunkPos::of_block(x, z));
        }
        self.tickers_version.fetch_add(1, Ordering::Relaxed);
    }

    fn loaded(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        self.shards[pos.shard()].read().get(&pos).cloned()
    }

    /// Java chunk packet tail for `pos` (shared, cheap to clone).
    pub fn java_chunk(&self, pos: ChunkPos) -> Arc<JavaChunk> {
        let live = self.live(pos);
        if live.generated.load(Ordering::Acquire) {
            return self.template_java.get_or_init(|| Arc::new(JavaChunk::build(&self.template, self.compression_level, self.java_raw_below))).clone();
        }
        if let Some(e) = live.java.read().as_ref() {
            return e.clone();
        }
        let chunk = live.chunk.read().clone();
        let e = Arc::new(JavaChunk::build(&chunk, self.compression_level, self.java_raw_below));
        *live.java.write() = Some(e.clone());
        e
    }

    /// Bedrock chunk packet tail for `pos` (shared, cheap to clone).
    pub fn bedrock_chunk(&self, pos: ChunkPos) -> Arc<BedrockChunk> {
        let live = self.live(pos);
        if live.generated.load(Ordering::Acquire) {
            return self.template_bedrock.get_or_init(|| Arc::new(BedrockChunk::build(&self.template, self.compression_level, pos))).clone();
        }
        if let Some(e) = live.bedrock.read().as_ref() {
            return e.clone();
        }
        let chunk = live.chunk.read().clone();
        let e = Arc::new(BedrockChunk::build(&chunk, self.compression_level, pos));
        *live.bedrock.write() = Some(e.clone());
        e
    }

    /// Mark the chunks around a player as in use so they stay loaded.
    pub fn keep_loaded(&self, center: ChunkPos, radius: i32) {
        let now = self.now();
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let p = ChunkPos { x: center.x + dx, z: center.z + dz };
                if let Some(l) = self.shards[p.shard()].read().get(&p) {
                    l.last_used.store(now, Ordering::Relaxed);
                }
            }
        }
    }

    /// Look at a whole chunk (loading it if needed) under one read lock.
    pub fn read_chunk<R>(&self, pos: ChunkPos, f: impl FnOnce(&Chunk) -> R) -> R {
        let live = self.live(pos);
        let c = live.chunk.read();
        f(&c)
    }

    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) {
            return ids::AIR;
        }
        self.live(ChunkPos::of_block(x, z)).chunk.read().get(x & 15, y - MIN_Y, z & 15)
    }

    /// Set a block and update light; returns the previous state, or None if out of
    /// range or unchanged.
    pub fn set_block(&self, x: i32, y: i32, z: i32, state: u16) -> Option<u16> {
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) || state as usize >= ids::JAVA_STATE_COUNT {
            return None;
        }
        let center = ChunkPos::of_block(x, z);
        let center_live = self.live(center);
        let lives: Vec<Option<Arc<LiveChunk>>> = (0..9)
            .map(|i| {
                let p = ChunkPos { x: center.x + i % 3 - 1, z: center.z + i / 3 - 1 };
                if i == 4 { Some(center_live.clone()) } else { self.loaded(p) }
            })
            .collect();
        let mut guards: Vec<Option<parking_lot::RwLockWriteGuard<'_, Arc<Chunk>>>> = lives.iter().map(|l| l.as_ref().map(|l| l.chunk.write())).collect();
        let mut area = Area { cx: center.x, cz: center.z, slots: guards.iter_mut().map(|g| g.as_deref_mut()).collect(), touched: [false; 9] };

        let ly = y - MIN_Y + 16;
        let old_src = light::sky_source(&area, x, z);
        let c = area.chunk_mut(4);
        let prev = c.set(x & 15, y - MIN_Y, z & 15, state);
        if prev == state {
            return None;
        }
        let r = registry();
        let key = chunk::be_key(x, y, z);
        let name = r.block_of(state).name;
        if r.block_of(prev).name != name || !r.info(state).has(flag::BLOCK_ENTITY) {
            c.block_entities.remove(&key);
        }
        // A new block entity starts empty; clients need its entry in chunk data to draw
        // chests, signs, banners and the like.
        if r.info(state).has(flag::BLOCK_ENTITY) && !c.block_entities.contains_key(&key) {
            if let Some(ty) = crate::data::block_entities::of_block(name) {
                use crate::nbt::Tag;
                let mut be = crate::nbt::Compound::new();
                be.insert("id", Tag::String(format!("minecraft:{ty}")));
                be.insert("x", Tag::Int(x));
                be.insert("y", Tag::Int(y));
                be.insert("z", Tag::Int(z));
                c.block_entities.insert(key, be);
            }
        }
        let new_src = light::sky_source(&area, x, z);
        light::on_block_changed(&mut area, x, ly, z, old_src, new_src);
        area.touched[4] = true;
        let touched = area.touched;
        drop(area);
        drop(guards);
        for (i, l) in lives.iter().enumerate() {
            if let (true, Some(l)) = (touched[i], l) {
                l.dirty.store(true, Ordering::Relaxed);
                l.generated.store(false, Ordering::Release);
                *l.java.write() = None;
                *l.bedrock.write() = None;
            }
        }
        let ticking = |s: u16| crate::data::block_entities::of_block(r.block_of(s).name).is_some_and(crate::game::container::ticks);
        let (was, is) = (ticking(prev), ticking(state));
        if was != is {
            self.set_ticker(x, y, z, is);
        }
        Some(prev)
    }

    /// A block entity's saved data (vanilla form, with id and position), if any.
    pub fn block_entity(&self, x: i32, y: i32, z: i32) -> Option<crate::nbt::Compound> {
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) {
            return None;
        }
        self.live(ChunkPos::of_block(x, z)).chunk.read().block_entities.get(&chunk::be_key(x, y, z)).cloned()
    }

    /// Store a block entity's data; `id`, `x`, `y` and `z` are filled in.
    pub fn set_block_entity(&self, x: i32, y: i32, z: i32, id: &str, mut c: crate::nbt::Compound) {
        use crate::nbt::Tag;
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) {
            return;
        }
        c.insert("id", Tag::String(format!("minecraft:{id}")));
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        let l = self.live(ChunkPos::of_block(x, z));
        Arc::make_mut(&mut *l.chunk.write()).block_entities.insert(chunk::be_key(x, y, z), c);
        l.dirty.store(true, Ordering::Relaxed);
        l.generated.store(false, Ordering::Release);
        *l.java.write() = None;
        *l.bedrock.write() = None;
    }

    pub fn loaded_chunks(&self) -> usize {
        self.shards.iter().map(|s| s.read().len()).sum()
    }

    fn save_chunk(&self, pos: ChunkPos, l: &LiveChunk) {
        if !l.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let chunk = l.chunk.read().clone();
        let mut buf = Vec::with_capacity(16 * 1024);
        nbt::write_root(&chunk.to_nbt(pos.x, pos.z), &mut buf);
        if let Err(e) = self.store.lock().write(pos.x, pos.z, &buf) {
            log::error!("saving chunk {} {} failed: {e}", pos.x, pos.z);
            l.dirty.store(true, Ordering::Relaxed);
        }
    }

    /// Save every changed chunk. Returns how many were written.
    pub fn save_all(&self) -> usize {
        let mut n = 0;
        for shard in &self.shards {
            let entries: Vec<(ChunkPos, Arc<LiveChunk>)> = shard.read().iter().filter(|(_, l)| l.dirty.load(Ordering::Relaxed)).map(|(p, l)| (*p, l.clone())).collect();
            for (p, l) in entries {
                self.save_chunk(p, &l);
                n += 1;
            }
        }
        if let Err(e) = self.store.lock().flush() {
            log::error!("flushing region files failed: {e}");
        }
        n
    }

    /// Save and drop chunks nobody has touched for `idle_secs`.
    pub fn unload_idle(&self, idle_secs: u32) -> usize {
        let now = self.now();
        let mut n = 0;
        for shard in &self.shards {
            let idle: Vec<(ChunkPos, Arc<LiveChunk>)> =
                shard.read().iter().filter(|(_, l)| now.saturating_sub(l.last_used.load(Ordering::Relaxed)) >= idle_secs).map(|(p, l)| (*p, l.clone())).collect();
            for (p, l) in idle {
                self.save_chunk(p, &l);
                let mut w = shard.write();
                // Only drop it if nobody started using it again meanwhile.
                if Arc::strong_count(&l) == 2 && !l.dirty.load(Ordering::Relaxed) && now.saturating_sub(l.last_used.load(Ordering::Relaxed)) >= idle_secs {
                    w.remove(&p);
                    n += 1;
                    if self.tickers.lock().remove(&p).is_some() {
                        self.tickers_version.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        n
    }
}

/// The 3x3 chunks around an edit, for light updates that cross chunk borders.
struct Area<'a> {
    cx: i32,
    cz: i32,
    slots: Vec<Option<&'a mut Arc<Chunk>>>,
    touched: [bool; 9],
}

impl Area<'_> {
    #[inline]
    fn slot(&self, x: i32, z: i32) -> Option<usize> {
        let (dx, dz) = ((x >> 4) - self.cx + 1, (z >> 4) - self.cz + 1);
        if (0..3).contains(&dx) && (0..3).contains(&dz) { Some((dz * 3 + dx) as usize) } else { None }
    }
    #[inline]
    fn chunk(&self, x: i32, z: i32) -> Option<&Chunk> {
        self.slot(x, z).and_then(|i| self.slots[i].as_deref()).map(|a| &**a)
    }
    fn chunk_mut(&mut self, i: usize) -> &mut Chunk {
        self.touched[i] = true;
        Arc::make_mut(self.slots[i].as_deref_mut().expect("loaded"))
    }
}

impl LightView for Area<'_> {
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16> {
        self.chunk(x, z)?.block(x & 15, ly, z & 15)
    }
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8 {
        self.chunk(x, z).map_or(0, |c| c.light(sky, x & 15, ly, z & 15))
    }
    fn set_light(&mut self, sky: bool, x: i32, ly: i32, z: i32, v: u8) {
        if let Some(i) = self.slot(x, z) {
            if self.slots[i].is_some() {
                self.chunk_mut(i).set_light(sky, x & 15, ly, z & 15, v);
            }
        }
    }
    fn column_top(&self, x: i32, z: i32) -> i32 {
        self.chunk(x, z).map_or(light::LY_MAX, |c| c.column_top(x & 15, z & 15))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_edit_save_reload() {
        let dir = std::env::temp_dir().join(format!("flint-world-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let torch = registry().state("torch", |_| None).unwrap();
        {
            let w = World::open(&dir, 1, 256).unwrap();
            assert_eq!(w.get_block(5, -61, 5), ids::GRASS_BLOCK);
            assert_eq!(w.set_block(5, -60, 5, torch), Some(ids::AIR));
            assert_eq!(w.set_block(15, -60, 15, ids::STONE), Some(ids::AIR));
            // Light crossed into the loaded neighbour chunk.
            w.get_block(16, -60, 16);
            w.set_block(16, -60, 15, ids::STONE);
            assert_eq!(w.save_all(), 2);
        }
        let w = World::open(&dir, 1, 256).unwrap();
        assert_eq!(w.get_block(5, -60, 5), torch);
        assert_eq!(w.get_block(15, -60, 15), ids::STONE);
        assert_eq!(w.get_block(16, -60, 15), ids::STONE);
        assert_eq!(w.get_block(100, -61, 100), ids::GRASS_BLOCK);
        let l = w.live(ChunkPos { x: 0, z: 0 });
        let c = l.chunk.read();
        assert_eq!(c.light(false, 5, -60 - MIN_Y + 16, 5), 14);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Round trip through vanilla: `FLINT_TEST_WORLD=<dir> FLINT_TEST_PHASE=edit|check`.
    /// Run "edit", open and stop the world in vanilla, then run "check".
    #[test]
    #[ignore]
    fn vanilla_roundtrip() {
        let dir = PathBuf::from(std::env::var("FLINT_TEST_WORLD").expect("FLINT_TEST_WORLD"));
        let phase = std::env::var("FLINT_TEST_PHASE").expect("FLINT_TEST_PHASE");
        let r = registry();
        let gold = r.state("gold_block", |_| None).unwrap();
        let glow = r.state("glowstone", |_| None).unwrap();
        let stairs = r.state("oak_stairs", |k| match k {
            "facing" => Some("east"),
            "half" => Some("top"),
            _ => None,
        })
        .unwrap();
        let edits: Vec<(i32, i32, i32, u16)> = (0..12).map(|i| (-16, 75 + i, 16, gold)).chain([(-1, 90, 15, glow), (0, 90, 16, stairs), (-20, 80, 20, ids::AIR)]).collect();
        let w = World::open(&dir, 1, 256).unwrap();
        if phase == "edit" {
            for &(x, y, z, s) in &edits {
                w.set_block(x, y, z, s);
            }
            println!("saved {} chunks", w.save_all());
        } else {
            for &(x, y, z, s) in &edits {
                assert_eq!(w.get_block(x, y, z), s, "at {x} {y} {z}: {}", r.block_of(w.get_block(x, y, z)).name);
            }
            println!("all {} edits survived vanilla", edits.len());
        }
    }
}
