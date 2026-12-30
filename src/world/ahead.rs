//! Land made ahead: while the server has little to do, one thread makes the land around the
//! world's spawn that nobody has been to yet, the nearest first, and saves it (`[idle_terrain]`).
//! Whoever comes there later finds it ready.
//!
//! It is made to be out of the way. The thread gives way to all others, works only a part of the
//! time, and stops within one step of a chunk (some milliseconds) when a player waits for land or
//! the game's ticks get longer. A chunk goes straight to its file: it never comes into the loaded
//! world, so the game does nothing with it, and it is the same that would be made for a player.
//!
//! Plugins do not hear of it: a map of the world is to show what players have explored. Until a
//! player or the game itself needs such a chunk (`World::come_to`), they are told that it is not
//! made; then it counts as new.

use super::border::Edges;
use super::pipeline::MISSING;
use super::{Chunk, ChunkPos, LiveChunk, World, Worlds, disk, old, region, ticks};
use crate::game::Control;
use crate::nbt::Tag;
use crate::net::deflate::{keep_buffer, take_buffer};
use serde::Deserialize;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// `[idle_terrain]` in flint.toml.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// How far from the spawn, in blocks.
    pub radius: u32,
    /// How much of one core may be used for it.
    pub cpu_percent: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: false, radius: 1000, cpu_percent: 20 }
    }
}

/// Marks a chunk that was made ahead and that nobody has come to.
pub const UNSEEN: &str = "flint:unseen";

/// The furthest that makes sense: it would take weeks.
const MAX_RADIUS: u32 = 50_000;

/// Chunks are made by squares of so many: neighbours share most of the work.
const SQUARE: i32 = 8;

/// The game has little to do while its ticks take less of their time than this, in percent.
const LITTLE: u32 = 25;

/// It must have had little to do for so long.
const CALM: Duration = Duration::from_secs(3);

/// This much of the disk stays free.
const KEEP_FREE: u64 = 2 << 30;

/// The squares around a chunk that are at least partly within `radius` chunks, the nearest first.
fn squares(center: ChunkPos, radius: i32) -> Vec<ChunkPos> {
    let n = radius / SQUARE + 1;
    let far = |s: &ChunkPos| {
        // (Twice the distance of its middle, so that it is a whole number.)
        let of = |v: i32| (2 * v * SQUARE + SQUARE - 1) as i64;
        of(s.x) * of(s.x) + of(s.z) * of(s.z)
    };
    let mut all: Vec<ChunkPos> = (-n..=n).flat_map(|z| (-n..=n).map(move |x| ChunkPos { x, z })).collect();
    all.sort_by_cached_key(far);
    all.iter().map(|s| ChunkPos { x: center.x + s.x * SQUARE, z: center.z + s.z * SQUARE }).filter(|s| within(*s, center, radius).next().is_some()).collect()
}

/// The chunks of a square that are within the radius, each beside the one before.
fn within(square: ChunkPos, center: ChunkPos, radius: i32) -> impl Iterator<Item = ChunkPos> {
    let all = (0..SQUARE).flat_map(move |z| (0..SQUARE).map(move |x| ChunkPos { x: square.x + if z % 2 == 0 { x } else { SQUARE - 1 - x }, z: square.z + z }));
    let r = radius as i64;
    all.filter(move |p| {
        let (dx, dz) = ((p.x - center.x) as i64, (p.z - center.z) as i64);
        dx * dx + dz * dz <= r * r
    })
}

/// Whether some of a chunk is inside the border.
fn inside(b: &Edges, p: ChunkPos) -> bool {
    let (x, z) = ((p.x * 16) as f64, (p.z * 16) as f64);
    x + 16.0 > b.min[0] && x < b.max[0] && z + 16.0 > b.min[1] && z < b.max[1]
}

impl World {
    /// Whether a chunk is made already, up to the end. (One that cannot be read counts as well:
    /// that is for whoever needs it.)
    fn is_made(&self, pos: ChunkPos) -> bool {
        if self.in_memory(pos).is_some() {
            return true;
        }
        let raw = self.store.lock().read_raw(pos.x, pos.z);
        match raw {
            Ok(None) => false,
            Ok(Some(raw)) => raw.unpack().ok().and_then(|b| old::how_far(&b)).is_none_or(|d| d == old::Done::Full),
            Err(_) => true,
        }
    }

    /// Whether nobody waits for land, of any kind.
    fn no_land_wanted(&self) -> bool {
        self.pending.iter().all(|p| p.lock().is_empty()) && !self.packing.busy() && self.fars().all(|f| !f.busy())
    }

    /// Save a chunk that is not in the world and nobody waits for, unless there is one by now.
    pub(super) fn put_by(&self, pos: ChunkPos, chunk: &Chunk) {
        let _one = self.saving.lock();
        if chunk.extra.see().get(MISSING).is_some() || self.is_made(pos) {
            return;
        }
        // (As `insert` and `save_chunk` would do it.)
        let now = self.game_time();
        let mut due = ticks::Ticks::default();
        due.load_chunk(pos, &chunk.extra.see());
        if let Some(fresh) = &chunk.fresh {
            due.add_fresh(pos, fresh, self.dim);
        }
        let mut chunk = chunk.clone();
        chunk.extra.open().insert(UNSEEN, Tag::Byte(1));
        let mut buf = take_buffer();
        self.saved_form(pos, &chunk, 0, &mut buf, |buf| due.write_chunk(pos, buf, now));
        let saved = region::Raw::pack(&buf).and_then(|r| self.store.lock().write_raw(pos.x, pos.z, r));
        keep_buffer(buf);
        if let Err(e) = saved {
            log::error!("saving chunk {} {} failed: {e}", pos.x, pos.z);
            return;
        }
        // (What it looks like from afar is known now.)
        self.fars().for_each(|f| f.forget(pos));
    }
}

impl World {
    /// A player is sent this chunk, or the game needs it: if it was made ahead, it counts as made
    /// now.
    #[inline]
    pub(super) fn come_to(&self, pos: ChunkPos, l: &LiveChunk) {
        if l.unseen.load(Ordering::Relaxed) && l.unseen.swap(false, Ordering::AcqRel) {
            Arc::make_mut(&mut *l.chunk.write()).extra.open().remove(UNSEEN);
            l.dirty.store(true, Ordering::Release);
            self.changes.mark(pos);
        }
    }
}

/// The thread that makes it.
struct Maker {
    worlds: Arc<Worlds>,
    control: Arc<Control>,
    io: Arc<tokio::sync::Mutex<()>>,
    cpu_percent: u32,
}

/// Begin with it, in a thread that ends once there is nothing left to make. While `io` is held by
/// others the world is not to be written to.
pub fn start(set: &Settings, worlds: Arc<Worlds>, control: Arc<Control>, io: Arc<tokio::sync::Mutex<()>>) {
    let w = &worlds.overworld;
    if !set.enabled || set.radius == 0 || set.cpu_percent == 0 {
        return;
    }
    if w.pipeline.is_none() || w.is_debug() {
        log::info!("[idle_terrain]: this world's land is the same everywhere, so none is made ahead");
        return;
    }
    let radius = set.radius.min(MAX_RADIUS) as i32;
    let maker = Maker { worlds, control, io, cpu_percent: set.cpu_percent.min(100) };
    let work = move || {
        crate::plugin::jobs::step_back();
        maker.work(radius);
    };
    if let Err(e) = std::thread::Builder::new().name("land-ahead".into()).spawn(work) {
        log::warn!("no land is made ahead: there is no thread for it: {e}");
    }
}

impl Maker {
    /// Whether there is so little to do that land can be made.
    fn is_calm(&self) -> bool {
        self.control.load.load(Ordering::Relaxed) < LITTLE
            // (/save-off: somebody may be copying the files.)
            && !self.control.no_autosave.load(Ordering::Relaxed)
            && self.worlds.open().iter().all(|w| w.no_land_wanted())
    }

    /// Wait until it has been calm for a while. False: the server stops.
    fn wait_for_calm(&self) -> bool {
        let mut since = Instant::now();
        let mut rested = false;
        while since.elapsed() < CALM {
            if self.stopped() {
                return false;
            }
            if !self.is_calm() {
                since = Instant::now();
                if !std::mem::replace(&mut rested, true) {
                    self.rest();
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        true
    }

    fn stopped(&self) -> bool {
        self.worlds.overworld.pipeline.as_ref().is_none_or(|p| p.stopped())
    }

    /// Give back the memory that was needed.
    fn rest(&self) {
        super::worldgen::sampler::keep_buffers(true);
        crate::memory::give_up_pages();
    }

    /// Leave the processor alone for as long as the settings ask for after work of this length.
    fn pause(&self, worked: Duration) {
        std::thread::sleep(worked * (100 - self.cpu_percent) / self.cpu_percent);
    }

    fn work(&self, radius: i32) {
        super::worldgen::sampler::keep_buffers(true);
        let w = &self.worlds.overworld;
        let Some(pipeline) = &w.pipeline else { return };
        // (A new world's spawn is still being looked for.)
        let (x, _, z) = w.spawn();
        let center = ChunkPos::of_block(x.floor() as i32, z.floor() as i32);
        let (mut made, mut told) = (0u32, false);
        for square in squares(center, radius / 16) {
            let t = Instant::now();
            let missing: Vec<ChunkPos> = within(square, center, radius / 16).filter(|p| !w.is_made(*p)).collect();
            self.pause(t.elapsed());
            for pos in missing {
                loop {
                    if !self.is_calm() && !self.wait_for_calm() || self.stopped() {
                        return;
                    }
                    if !disk::has(&w.dir, KEEP_FREE) {
                        log::warn!("[idle_terrain]: less than {} GB are free on the disk, so no more land is made ahead", KEEP_FREE >> 30);
                        return;
                    }
                    // (Or somebody was there meanwhile.)
                    if !inside(&w.border(), pos) || w.is_made(pos) {
                        break;
                    }
                    if !told {
                        told = true;
                        log::info!("Making the land within {radius} blocks of the spawn while there is little else to do ([idle_terrain])");
                    }
                    // (Nobody else writes the world's files meanwhile, or takes them over.)
                    let io = self.io.blocking_lock();
                    let t = Instant::now();
                    let frozen = w.store.lock().is_frozen();
                    let done = !frozen && pipeline.make_ahead(pos, || self.is_calm());
                    drop(io);
                    self.pause(t.elapsed());
                    if done {
                        made += 1;
                        break;
                    }
                    if frozen {
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            }
        }
        if made > 0 {
            w.flush_regions();
            log::info!("The land within {radius} blocks of the spawn is made: {made} chunks were new");
        }
        self.rest();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt;
    use crate::world::GenOptions;
    use std::collections::HashSet;

    #[test]
    fn squares_cover_the_circle_from_the_middle() {
        let c = ChunkPos { x: -3, z: 11 };
        let far = |p: &ChunkPos| ((p.x - c.x).pow(2) + (p.z - c.z).pow(2)) as f64;
        for r in [0, 1, 7, 8, 30, 62] {
            let all: Vec<ChunkPos> = squares(c, r).into_iter().flat_map(|s| within(s, c, r)).collect();
            let set: HashSet<ChunkPos> = all.iter().copied().collect();
            assert_eq!(set.len(), all.len(), "radius {r}: a chunk comes twice");
            let circle = (-r..=r).flat_map(|z| (-r..=r).map(move |x| (x, z))).filter(|(x, z)| x * x + z * z <= r * r).count();
            assert_eq!(set.len(), circle, "radius {r}");
            // None comes long before one that is much nearer.
            let mut furthest = 0f64;
            for p in &all {
                furthest = furthest.max(far(p).sqrt());
                assert!(far(p).sqrt() + 3.0 * SQUARE as f64 > furthest);
            }
        }
    }

    #[test]
    fn a_chunk_partly_inside_the_border_is_made() {
        let b = Edges { min: [-20.0, -20.0], max: [20.0, 20.0] };
        for (x, z, is) in [(0, 0, true), (1, -2, true), (-2, 1, true), (2, 0, false), (0, -3, false)] {
            assert_eq!(inside(&b, ChunkPos { x, z }), is, "{x} {z}");
        }
    }

    fn open(name: &str, threads: usize) -> (std::path::PathBuf, Arc<World>) {
        let dir = std::env::temp_dir().join(format!("flint-ahead-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { level_type: "normal".into(), seed: "12345".into(), threads, structures: true, ..GenOptions::flat() };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        (dir, w)
    }

    fn square(c: ChunkPos, r: i32) -> Vec<ChunkPos> {
        (-r..=r).flat_map(|z| (-r..=r).map(move |x| ChunkPos { x: c.x + x, z: c.z + z })).collect()
    }

    /// Land made ahead is saved, is not in the world until somebody comes, and has all that land
    /// made for a player has.
    #[test]
    fn land_made_ahead_is_what_a_player_would_get() {
        let c = ChunkPos { x: 40, z: -25 };
        let (dir, w) = open("same", 1);
        let p = w.pipeline.as_ref().unwrap();
        for pos in square(c, 2) {
            assert!(!w.is_made(pos));
            assert!(p.make_ahead(pos, || true));
            assert!(w.is_made(pos) && w.in_memory(pos).is_none(), "{pos:?}");
        }
        assert_eq!(p.stats().1, 0);
        // The same, asked for as the game does. (With one worker the steps come in the same order:
        // where two chunks' trees meet, the first one stands.)
        let (dir2, w2) = open("asked", 1);
        for pos in square(c, 2) {
            w2.read_chunk(pos, |_| ());
        }
        w2.save_all();
        for pos in square(c, 2) {
            let saved = |w: &World| nbt::read_root(&w.load_raw(pos).unwrap().unpack().unwrap()).unwrap();
            let mut c = saved(&w);
            assert!(c.remove(UNSEEN).is_some());
            let want = saved(&w2);
            let unlike: Vec<&String> = c.0.iter().filter(|(k, v)| want.get(k) != Some(v)).map(|(k, _)| k).collect();
            assert!(unlike.is_empty() && c.0.len() == want.0.len(), "{pos:?} is not the same: {unlike:?}");
        }
        // Plugins hear of it when somebody comes, and not when the game only looks for something
        // in land that is there.
        let there = |w: &World| (w.changed_chunks(0).1, w.peek_chunk(c).is_some());
        w.changed_chunks(0);
        assert!(w.with_existing_chunk(c, |_| ()).is_some());
        w.load_existing(&square(c, 1));
        assert_eq!(there(&w), (Vec::new(), false));
        w.unload_idle(0);
        assert_eq!(there(&w), (Vec::new(), false));
        assert_ne!(w.get_block(c.x * 16, -64, c.z * 16), 0);
        assert_eq!((w.changed_chunks(0).1, w.peek_chunk(c).is_some()), (vec![c], true));
        // It stays so.
        w.unload_idle(0);
        assert!(w.in_memory(c).is_none() && w.peek_chunk(c).is_some());
        assert!(w.peek_chunk(ChunkPos { x: c.x + 1, z: c.z }).is_none());
        for (w, dir) in [(w, dir), (w2, dir2)] {
            w.stop_generation();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Whoever comes while land is being made ahead gets all of it, whole and at once, and what
    /// was given up is made later.
    #[test]
    fn players_come_first() {
        use std::sync::atomic::AtomicBool;
        let c = ChunkPos { x: -60, z: 33 };
        let (dir, w) = open("first", 2);
        let p = w.pipeline.clone().unwrap();
        // Given up after some steps: nothing is left waiting.
        for steps in [0, 1, 5, 40] {
            let left = std::cell::Cell::new(steps);
            let go = || left.replace(left.get() - 1) > 0;
            assert!(!p.make_ahead(c, go), "{steps} steps are not enough");
            assert!(!p.is_wanted(c) && !w.is_made(c));
        }
        // Who waited for a chunk that was handed over does not wait for the same one made ahead
        // right after that: nobody would tell them of it.
        assert!(!p.make_ahead(c, || {
            p.wait_ready(c);
            false
        }));
        let over = Arc::new(AtomicBool::new(false));
        let maker = {
            let (p, over) = (p.clone(), over.clone());
            std::thread::spawn(move || {
                let mut n = 0;
                for pos in square(c, 5) {
                    while !over.load(Ordering::Relaxed) && !p.make_ahead(pos, || true) {
                        std::thread::yield_now();
                    }
                    n += 1;
                }
                n
            })
        };
        // From the other end, with housekeeping in between.
        for (n, pos) in square(c, 5).into_iter().rev().enumerate() {
            w.read_chunk(pos, |c| assert!(c.sections.iter().any(|s| s.blocks.get(0) != 0)));
            if n % 7 == 0 {
                w.unload_idle(0);
            }
        }
        assert_eq!(maker.join().unwrap(), 121);
        over.store(true, Ordering::Relaxed);
        w.save_all();
        assert_eq!(p.stats().1, 0, "a request is left");
        assert!(square(c, 5).into_iter().all(|p| w.is_made(p)));
        w.stop_generation();
        let _ = std::fs::remove_dir_all(dir);
    }
}
