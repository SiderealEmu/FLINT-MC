//! Light that is due. A block that changes does not light the world at once: it is put on a
//! list, and all of a tick's changes are lit together at its end, or as soon as anything asks
//! for light near one of them. Whoever asks therefore always gets the light of the blocks as
//! they are, but a wall of a thousand blocks, an explosion or a lamp that flickers cost one
//! pass over the places they light and not one for every block. (Vanilla puts light off as
//! well: its light engine is a thread that comes after the game's.)
//!
//! What reads stored light has to call `World::light_up_around` first, and must not hold a
//! chunk while it does.

use super::chunk::Chunk;
use super::light::{self, LightView, Queues};
use super::{ChunkPos, LiveChunk, World, chunk};
use crate::data::generated as ids;
use parking_lot::{MappedRwLockWriteGuard, Mutex};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct Due {
    /// Whether there is anything in the list.
    waits: AtomicBool,
    list: Mutex<List>,
    /// Held by whoever is lighting; who comes second waits for them.
    working: Mutex<Queues>,
}

#[derive(Default)]
struct List {
    /// The changed blocks of each chunk.
    cells: rustc_hash::FxHashMap<ChunkPos, Cells>,
    /// The chunk being worked on, no longer in `cells`.
    now: Option<ChunkPos>,
}

#[derive(Default)]
struct Cells {
    /// Each place with the state it had when it was last lit. (That of its first entry: it may
    /// be in there many times.)
    list: Vec<(u32, u16)>,
    /// So many entries were there when light from next door last came through this chunk.
    seen: usize,
}

/// In place of a state: light from next door has come through the block as it was in between,
/// so the place has to be lit whatever stands there in the end.
const PASSED: u16 = u16::MAX;

/// A place in a chunk as one number: those of a column follow each other.
#[inline]
fn cell(x: i32, ly: i32, z: i32) -> u32 {
    ((z & 15) << 20 | (x & 15) << 16 | ly) as u32
}

#[inline]
fn place(c: u32) -> (i32, i32, i32) {
    ((c >> 16 & 15) as i32, (c & 0xffff) as i32, (c >> 20) as i32)
}

/// Whether a place that had one state and has another needs light.
#[inline]
fn differs(old: u16, new: u16) -> bool {
    old == PASSED || super::light_differs(old, new)
}

impl Cells {
    /// Keep the first entry of every place.
    fn tidy(&mut self) {
        self.list.sort_by_key(|c| c.0);
        self.list.dedup_by_key(|c| c.0);
        self.seen = 0;
    }

    /// Light from next door is about to come through the chunk, with its blocks as they are now.
    fn pass(&mut self, c: &Chunk) {
        if self.seen == self.list.len() {
            return;
        }
        self.tidy();
        for (at, old) in &mut self.list {
            let (x, ly, z) = place(*at);
            if differs(*old, c.block(x, ly, z).unwrap_or(ids::AIR)) {
                *old = PASSED;
            }
        }
        self.seen = self.list.len();
    }
}

/// One of the 3x3 chunks around one, which is number 4.
#[inline]
fn beside(pos: ChunkPos, i: usize) -> ChunkPos {
    ChunkPos { x: pos.x + i as i32 % 3 - 1, z: pos.z + i as i32 / 3 - 1 }
}

impl Due {
    /// The block at a place (its height in light's count) was `old` and no longer is. Called
    /// with the chunk locked for writing.
    pub(super) fn add(&self, x: i32, ly: i32, z: i32, old: u16) {
        let mut l = self.list.lock();
        let cells = l.cells.entry(ChunkPos::of_block(x, z)).or_default();
        // (Something may flicker very often in one tick.)
        if cells.list.len() >= 4096 && cells.list.len() == cells.list.capacity() {
            cells.tidy();
            if cells.list.len() > cells.list.capacity() / 2 {
                cells.list.reserve(cells.list.capacity());
            }
        }
        cells.list.push((cell(x, ly, z), old));
        self.waits.store(true, Ordering::Release);
    }

    /// The same for many blocks of one chunk.
    pub(super) fn add_many(&self, pos: ChunkPos, changed: impl Iterator<Item = ((i32, i32, i32), u16)>) {
        let mut changed = changed.peekable();
        if changed.peek().is_none() {
            return;
        }
        let mut l = self.list.lock();
        l.cells.entry(pos).or_default().list.extend(changed.map(|((x, ly, z), old)| (cell(x, ly, z), old)));
        self.waits.store(true, Ordering::Release);
    }

    /// Whether light in the chunk may be out of date: something is due there or next to it.
    /// (It goes no further than 15 blocks.)
    #[inline]
    pub(super) fn around(&self, pos: ChunkPos) -> bool {
        self.waits.load(Ordering::Acquire) && self.is_near(pos)
    }

    fn is_near(&self, pos: ChunkPos) -> bool {
        let near = |p: &ChunkPos| (p.x - pos.x).abs() <= 1 && (p.z - pos.z).abs() <= 1;
        let l = self.list.lock();
        l.now.as_ref().is_some_and(near)
            || match l.cells.len() {
                0..9 => l.cells.keys().any(near),
                _ => (0..9).any(|i| l.cells.contains_key(&beside(pos, i))),
            }
    }
}

impl World {
    /// Light everything that is due.
    #[inline]
    pub fn light_up(&self) {
        if self.due.waits.load(Ordering::Acquire) {
            self.light_what_is_due();
        }
    }

    /// Bring the light of a chunk up to date before it is read.
    #[inline]
    pub fn light_up_around(&self, pos: ChunkPos) {
        if self.due.around(pos) {
            self.light_what_is_due();
        }
    }

    #[cold]
    fn light_what_is_due(&self) {
        let mut q = self.due.working.lock();
        loop {
            let mut todo: Vec<ChunkPos> = {
                let l = self.due.list.lock();
                if l.cells.is_empty() {
                    self.due.waits.store(false, Ordering::Release);
                    return;
                }
                l.cells.keys().copied().collect()
            };
            todo.sort_unstable_by_key(|p| (p.z, p.x));
            for pos in todo {
                self.light_chunk(pos, &mut q);
            }
        }
    }

    /// Light what changed in one chunk, there and in the ones around it.
    fn light_chunk(&self, pos: ChunkPos, q: &mut Queues) {
        let Some(live) = self.loaded(pos) else {
            self.due.list.lock().cells.remove(&pos);
            return;
        };
        let mut mid = live.chunk.write();
        // (Its blocks cannot change now, so the list and the blocks are of the same moment.)
        let mut cells = {
            let mut l = self.due.list.lock();
            let Some(cells) = l.cells.remove(&pos) else { return };
            l.now = Some(pos);
            cells
        };
        cells.tidy();
        let mut cells = cells.list;
        // What is as it was, or shines and shades as it did, needs nothing.
        cells.retain(|&(c, old)| {
            let (x, ly, z) = place(c);
            differs(old, mid.block(x, ly, z).unwrap_or(ids::AIR))
        });
        if !cells.is_empty() {
            let lives: [Option<Arc<LiveChunk>>; 9] = std::array::from_fn(|i| match i {
                4 => None,
                _ => self.loaded(beside(pos, i)),
            });
            let mut guards: [Option<MappedRwLockWriteGuard<'_, Arc<Chunk>>>; 9] = std::array::from_fn(|i| lives[i].as_ref().map(|l| l.chunk.write()));
            {
                let mut l = self.due.list.lock();
                for (i, g) in guards.iter().enumerate() {
                    if let (Some(g), Some(c)) = (g, l.cells.get_mut(&beside(pos, i))) {
                        c.pass(g);
                    }
                }
            }
            let mut area = Area { cx: pos.x, cz: pos.z, slots: [const { Slot::Away }; 9] };
            for (i, g) in guards.iter_mut().enumerate() {
                if let Some(g) = g {
                    area.slots[i] = Slot::Read(&mut *g);
                }
            }
            area.slots[4] = Slot::Read(&mut mid);
            let at: Vec<(i32, i32, i32)> = cells.iter().map(|&(c, _)| place(c)).map(|(x, ly, z)| (pos.x * 16 + x, ly, pos.z * 16 + z)).collect();
            light::blocks_changed(&mut area, &at, q);
            let written: [bool; 9] = std::array::from_fn(|i| matches!(area.slots[i], Slot::Written(_)));
            drop(area);
            drop(guards);
            drop(mid);
            for (i, _) in written.iter().enumerate().filter(|(_, w)| **w) {
                self.changed(if i == 4 { &live } else { lives[i].as_ref().expect("it was written") });
            }
        }
        self.due.list.lock().now = None;
    }
}

/// The 3x3 chunks around changed blocks: their light crosses chunk borders.
struct Area<'a> {
    cx: i32,
    cz: i32,
    slots: [Slot<'a>; 9],
}

enum Slot<'a> {
    /// Not loaded: light ends there.
    Away,
    Read(&'a mut Arc<Chunk>),
    /// Its light has changed: it is nobody else's now.
    Written(&'a mut Chunk),
}

impl LightView for Area<'_> {
    #[inline]
    fn chunk(&self, slot: usize) -> Option<&Chunk> {
        match &self.slots[slot] {
            Slot::Away => None,
            Slot::Read(c) => Some(c),
            Slot::Written(c) => Some(c),
        }
    }
    fn chunk_mut(&mut self, slot: usize) -> &mut Chunk {
        let slot = &mut self.slots[slot];
        if let Slot::Read(_) = slot {
            let Slot::Read(c) = std::mem::replace(slot, Slot::Away) else { unreachable!() };
            *slot = Slot::Written(Arc::make_mut(c));
        }
        let Slot::Written(c) = slot else { panic!("no chunk there") };
        c
    }
    fn corner(&self) -> (i32, i32) {
        (self.cx * 16, self.cz * 16)
    }
    fn column_top(&self, x: i32, z: i32) -> i32 {
        self.slot(x, z).and_then(|i| self.chunk(i)).map_or(i32::MAX, |c| {
            // (`Chunk::set` keeps the heights; what stands elsewhere in the chunk costs nothing.)
            let top = c.heightmaps.get(chunk::HM_WORLD_SURFACE, ((z & 15) << 4 | x & 15) as usize) as i32 + 16;
            #[cfg(test)]
            {
                use crate::data::blocks::{flag, registry};
                assert!((top..c.column_top(x & 15, z & 15)).all(|ly| c.block(x & 15, ly, z & 15).is_none_or(|s| registry().info(s).has(flag::AIR))), "something above the height of {x} {z}");
            }
            top
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;

    /// A flat world with the chunks from -1 to 2 loaded.
    fn world(name: &str) -> (Arc<World>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("flint-due-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = World::open(&dir, 1, 256).unwrap();
        for at in around(-2..4) {
            w.live(at);
        }
        (w, dir)
    }

    fn around(r: Range<i32>) -> impl Iterator<Item = ChunkPos> {
        r.clone().flat_map(move |z| r.clone().map(move |x| ChunkPos { x, z }))
    }

    /// What shines, what shades, and what does so on some sides only.
    fn blocks() -> Vec<u16> {
        let r = registry();
        let st = |name: &str, props: &[(&str, &str)]| r.state(name, |p| props.iter().find(|(k, _)| *k == p).map(|(_, v)| *v)).unwrap();
        vec![
            ids::AIR,
            ids::AIR,
            ids::STONE,
            ids::STONE,
            st("torch", &[]),
            st("glowstone", &[]),
            st("water", &[("level", "0")]),
            st("oak_leaves", &[]),
            st("glass", &[]),
            st("tinted_glass", &[]),
            st("snow", &[("layers", "2")]),
            st("stone_slab", &[("type", "bottom")]),
            st("stone_slab", &[("type", "top")]),
            st("oak_stairs", &[("facing", "east"), ("half", "bottom")]),
            st("oak_stairs", &[("facing", "north"), ("half", "top")]),
            st("redstone_lamp", &[("lit", "true")]),
        ]
    }

    /// The light of the chunks 0 and 1 is that of the same blocks lit from nothing.
    fn check(w: &World) {
        let fresh = |p: ChunkPos| {
            let mut c = w.chunk_if_loaded(p).unwrap();
            light::relight_chunk_standalone(Arc::make_mut(&mut c));
            c
        };
        for at in around(0..2) {
            let mut chunks: Vec<Arc<Chunk>> = (0..9).map(|i| fresh(ChunkPos { x: at.x + i % 3 - 1, z: at.z + i / 3 - 1 })).collect();
            let mut area = Area { cx: at.x, cz: at.z, slots: [const { Slot::Away }; 9] };
            area.slots.iter_mut().zip(&mut chunks).for_each(|(s, c)| *s = Slot::Read(c));
            light::relight_borders(&mut area);
            drop(area);
            let (want, have) = (&chunks[4], w.chunk_if_loaded(at).unwrap());
            for ly in want.dim.light_ly() {
                for i in 0..256 {
                    let (x, z) = (i & 15, i >> 4);
                    let of = |c: &Chunk| (c.light(true, x, ly, z), c.light(false, x, ly, z));
                    assert_eq!(of(&have), of(want), "sky and block light at {} {} {}, {:?}", at.x * 16 + x, ly - 16 + super::super::min_y(), at.z * 16 + z, registry().block_of(have.block(x, ly, z).unwrap()).name);
                }
            }
        }
    }

    #[test]
    fn blocks_lit_together_are_lit_as_from_nothing() {
        let (w, dir) = world("together");
        let blocks = blocks();
        let mut rng = fastrand::Rng::with_seed(7);
        for round in 0..40 {
            // From a few changes to a few thousand, in a small space so that many meet.
            let (n, up) = (1 << rng.i32(0..12), rng.i32(2..24));
            for _ in 0..n {
                let at = [rng.i32(0..32), -61 + rng.i32(0..up), rng.i32(0..32)];
                let old = w.get_block(at[0], at[1], at[2]);
                w.set_block(at[0], at[1], at[2], blocks[rng.usize(..blocks.len())]);
                match rng.i32(0..100) {
                    // As it was: nothing has to be lit.
                    0..20 => drop(w.set_block(at[0], at[1], at[2], old)),
                    // Somebody asks in between, for light in one chunk or another.
                    20 => drop(w.raw_brightness(rng.i32(-10..42), -60 + rng.i32(0..up), rng.i32(-10..42), 0)),
                    _ => {}
                }
            }
            if round % 4 == 3 {
                check(&w);
            }
        }
        assert!(!w.due.around(ChunkPos { x: 0, z: 0 }), "all is lit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn others_ask_while_blocks_change() {
        let (w, dir) = world("others");
        let blocks = blocks();
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            for t in 0..3 {
                let (w, done) = (&w, &done);
                s.spawn(move || {
                    let mut rng = fastrand::Rng::with_seed(t);
                    while !done.load(Ordering::Relaxed) {
                        let at = ChunkPos { x: rng.i32(-1..3), z: rng.i32(-1..3) };
                        match rng.i32(0..4) {
                            0 => drop(w.java_chunk(at)),
                            1 => drop(w.sky_light(at.x * 16, -60, at.z * 16)),
                            2 => drop(w.save_all()),
                            _ => drop(w.chunk_if_loaded(at)),
                        }
                    }
                });
            }
            let mut rng = fastrand::Rng::with_seed(11);
            for _ in 0..6000 {
                w.set_block(rng.i32(0..32), -61 + rng.i32(0..12), rng.i32(0..32), blocks[rng.usize(..blocks.len())]);
            }
            done.store(true, Ordering::Relaxed);
        });
        check(&w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One chunk is lit while next door a block is another for a moment.
    #[test]
    fn light_does_not_stay_from_what_was_there_for_a_moment() {
        let (w, dir) = world("moment");
        let (a, b) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 1, z: 0 });
        let lamp = registry().state("glowstone", |_| None).unwrap();
        // A lamp comes and goes, light comes through a hole that is closed again.
        w.set_block(15, -61, 8, ids::STONE);
        w.set_block(17, -61, 8, ids::STONE);
        w.light_up();
        for state in [lamp, ids::AIR] {
            let was = w.set_block(16, -61, 8, state).unwrap();
            w.set_block(15, -60, 8, lamp);
            w.set_block(15, -61, 8, ids::AIR);
            w.light_chunk(a, &mut w.due.working.lock());
            assert!(w.due.list.lock().cells.contains_key(&b), "still to be lit");
            w.set_block(16, -61, 8, was);
            check(&w);
            w.set_block(15, -60, 8, ids::AIR);
            w.set_block(15, -61, 8, ids::STONE);
            check(&w);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flicker_does_not_pile_up() {
        let (w, dir) = world("flicker");
        let lamp = registry().state("glowstone", |_| None).unwrap();
        for _ in 0..50_000 {
            w.set_block(5, -58, 5, lamp);
            w.set_block(5, -58, 5, ids::AIR);
        }
        let waiting = w.due.list.lock().cells.values().map(|c| c.list.len()).sum::<usize>();
        assert!((1..=4096).contains(&waiting), "{waiting}");
        assert_eq!(w.block_light(5, -57, 5), 0);
        w.set_block(5, -58, 5, lamp);
        assert_eq!((w.block_light(5, -58, 5), w.block_light(5, -56, 5)), (15, 13));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How long blocks and their light take: `cargo test --release how_long_light_takes -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn how_long_light_takes() {
        let (w, dir) = world("speed");
        let st = |n: &str| registry().state(n, |_| None).unwrap();
        let (stone, lamp, water, air) = (ids::STONE, st("glowstone"), st("water"), ids::AIR);
        let full = |a: [i32; 3], b: [i32; 3]| -> Vec<[i32; 3]> { (a[1]..=b[1]).flat_map(|y| (a[2]..=b[2]).flat_map(move |z| (a[0]..=b[0]).map(move |x| [x, y, z]))).collect() };
        let ball = |c: [i32; 3], r: i32, top: i32| -> Vec<[i32; 3]> {
            let near = |p: &[i32; 3]| (0..3).map(|i| (p[i] - c[i]).pow(2)).sum::<i32>() <= r * r && p[1] <= top;
            full(c.map(|v| v - r), c.map(|v| v + r)).into_iter().filter(near).collect()
        };
        let run = |what: &str, cells: &[[i32; 3]], on: u16, off: u16, ask_each: bool| {
            let mut best = [f64::MAX; 2];
            for i in 0..60 {
                let t = std::time::Instant::now();
                for p in cells {
                    w.set_block(p[0], p[1], p[2], [on, off][i & 1]);
                    if ask_each {
                        w.raw_brightness(p[0], p[1], p[2], 0);
                    }
                }
                w.light_up();
                best[i & 1] = best[i & 1].min(t.elapsed().as_secs_f64() * 1e6);
            }
            println!("{what:28} {:5} blocks: {:9.1} us there, {:9.1} us away", cells.len(), best[0], best[1]);
        };
        run("a stone on the ground", &[[5, -60, 5]], stone, air, false);
        run("a lamp on the ground", &[[5, -60, 5]], lamp, air, false);
        run("a lamp in the air", &[[5, -30, 5]], lamp, air, false);
        run("a stone 20 up", &[[5, -40, 5]], stone, air, false);
        run("a block of 16x4x16", &full([0, -57, 0], [15, -54, 15]), stone, air, false);
        run("a roof of 32x32, 10 up", &full([0, -50, 0], [31, -50, 31]), stone, air, false);
        run("water of 9x1x9", &full([0, -60, 0], [8, -60, 8]), water, air, false);
        run("water of 9x1x9, asked each", &full([0, -60, 0], [8, -60, 8]), water, air, true);
        run("a layer of lamps 16x16", &full([0, -59, 0], [15, -59, 15]), lamp, air, false);
        // A hill, and holes in it as explosions leave them.
        for p in full([-8, -60, -8], [40, -40, 40]) {
            w.set_block(p[0], p[1], p[2], stone);
        }
        run("a crater at the surface", &ball([16, -40, 16], 4, -40), air, stone, false);
        run("a hole deep down", &ball([16, -50, 16], 4, 0), air, stone, false);
        run("a tunnel of 3x3x30", &full([0, -52, 10], [29, -50, 12]), air, stone, false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
