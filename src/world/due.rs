//! Light that is due. A block that changes does not light the world at once: it is put on a
//! list, and all of a tick's changes are lit together at its end, or as soon as anything asks
//! for light near one of them. Whoever asks therefore always gets the light of the blocks as
//! they are, but a wall of a thousand blocks, an explosion or a lamp that flickers cost one
//! pass over the places they light and not one for every block. (Vanilla puts light off as
//! well: its light engine is a thread that comes after the game's.)
//!
//! Clients work out light themselves when a block changes, so mostly nobody asks: then it waits
//! for some ticks (`light_up_in_time`). A machine has the same blocks in the same places again and
//! again, and all of it costs one pass, or none if it is just as it was.
//!
//! What reads stored light has to call `World::light_up_around` first, and must not hold a
//! chunk while it does.

use super::chunk::Chunk;
use super::light::{self, LightView, Queues};
use super::{ChunkPos, LiveChunk, World, chunk, min_y, owed, registry, relight};
use crate::data::generated as ids;
use parking_lot::{MappedRwLockWriteGuard, Mutex};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// What nobody asks for is lit after so many ticks,
const PATIENCE: u32 = 5;
/// or when so many changes wait: one tick must not have the work of many big ones.
const MANY: u32 = 40_000;
/// So many are worth another thread's time.
const ASIDE: u32 = 1_000;

#[derive(Default)]
pub(super) struct Due {
    /// Whether there is anything in the list.
    waits: AtomicBool,
    /// For so many ticks something has been.
    ticks: AtomicU32,
    /// So many changes went onto the list since it was empty.
    many: AtomicU32,
    /// A bit for each chunk near one with something due, for the places of 64 x 64 chunks (all
    /// that lie 64 apart share it): most who ask are told so without a look at the list.
    marks: Marks,
    list: Mutex<List>,
    /// Held by whoever is lighting; who comes second waits for them.
    working: Mutex<Queues>,
    /// The light that crops had before something beside them changed in this tick (`light_before`).
    before: Mutex<rustc_hash::FxHashMap<[i32; 3], u8>>,
    /// Whether there is anything in it.
    knows: AtomicBool,
}

struct Marks([AtomicU64; 64]);

impl Default for Marks {
    fn default() -> Marks {
        Marks([const { AtomicU64::new(0) }; 64])
    }
}

impl Marks {
    fn around(&self, pos: ChunkPos) {
        for z in -1..=1 {
            let bits = (-1..=1).fold(0, |b, x| b | 1 << (pos.x + x & 63));
            self.0[(pos.z + z & 63) as usize].fetch_or(bits, Ordering::Release);
        }
    }

    #[inline]
    fn has(&self, pos: ChunkPos) -> bool {
        self.0[(pos.z & 63) as usize].load(Ordering::Acquire) >> (pos.x & 63) & 1 != 0
    }

    fn clear(&self) {
        self.0.iter().for_each(|m| m.store(0, Ordering::Release));
    }
}

#[derive(Default)]
struct List {
    /// The changed blocks of each chunk.
    cells: rustc_hash::FxHashMap<ChunkPos, Cells>,
    /// The chunks being worked on, no longer in `cells`.
    now: Vec<ChunkPos>,
    /// Chunks that have just come, and light from next door waited for them (`owed`).
    came: Vec<ChunkPos>,
}

#[derive(Default)]
struct Cells {
    /// Each place with the state it had when it was last lit. (That of its first entry: it may
    /// be in there many times.)
    list: Vec<(u32, u16)>,
    /// So many entries were there when light from next door last came through this chunk.
    seen: usize,
    /// The sections (of light, a bit each) with places that changed more than once.
    often: u64,
}

/// In place of a state: light from next door has come through the block as it was in between,
/// so the place has to be lit whatever stands there in the end.
const PASSED: u16 = u16::MAX;
/// The same where nothing has changed: light has to come in, or go, across the border of a chunk that has just come.
const ANEW: u16 = u16::MAX - 1;

/// A place in a chunk as one number: those of a column follow each other.
#[inline]
pub(super) fn cell(x: i32, ly: i32, z: i32) -> u32 {
    ((z & 15) << 20 | (x & 15) << 16 | ly) as u32
}

#[inline]
fn place(c: u32) -> (i32, i32, i32) {
    ((c >> 16 & 15) as i32, (c & 0xffff) as i32, (c >> 20) as i32)
}

/// Whether a place that had one state and has another needs light.
#[inline]
fn differs(old: u16, new: u16) -> bool {
    old >= ANEW || super::light_differs(old, new)
}

impl Cells {
    /// Keep the first entry of every place.
    fn tidy(&mut self) {
        self.list.sort_by_key(|c| c.0);
        let often = &mut self.often;
        self.list.dedup_by(|c, before| {
            let same = c.0 == before.0;
            if same && (c.1 == ANEW) != (before.1 == ANEW) {
                before.1 = PASSED;
            } else if same {
                *often |= 1 << (place(c.0).1 >> 4).min(63);
            }
            same
        });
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
            if *old != ANEW && differs(*old, c.block(x, ly, z).unwrap_or(ids::AIR)) {
                *old = PASSED;
            }
        }
        self.seen = self.list.len();
    }
}

/// Whether a block asks for light as soon as something beside it changes: crops, which go without it.
pub(super) fn needs_light_to_stay(state: u16) -> bool {
    static CROPS: OnceLock<Vec<bool>> = OnceLock::new();
    let crops = CROPS.get_or_init(|| {
        let of = |b: usize| crate::data::items::block_extra(b as u16).class;
        (0..registry().blocks.len()).map(|b| matches!(of(b), "CropBlock" | "CarrotBlock" | "PotatoBlock" | "BeetrootBlock" | "TorchflowerCropBlock" | "PitcherCropBlock")).collect()
    });
    crops.get(crate::game::kind::block(state) as usize).is_some_and(|&c| c)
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
        let pos = ChunkPos::of_block(x, z);
        let cells = l.cells.entry(pos).or_insert_with(|| {
            self.marks.around(pos);
            Cells::default()
        });
        // (Something may flicker very often in one tick.)
        if cells.list.len() >= 4096 && cells.list.len() == cells.list.capacity() {
            cells.tidy();
            if cells.list.len() > cells.list.capacity() / 2 {
                cells.list.reserve(cells.list.capacity());
            }
        }
        cells.list.push((cell(x, ly, z), old));
        self.many.fetch_add(1, Ordering::Relaxed);
        self.waits.store(true, Ordering::Release);
    }

    /// The same for many blocks of one chunk.
    pub(super) fn add_many(&self, pos: ChunkPos, changed: impl Iterator<Item = ((i32, i32, i32), u16)>) {
        let mut changed = changed.peekable();
        if changed.peek().is_none() {
            return;
        }
        let mut l = self.list.lock();
        self.marks.around(pos);
        let cells = l.cells.entry(pos).or_default();
        let before = cells.list.len();
        cells.list.extend(changed.map(|((x, ly, z), old)| (cell(x, ly, z), old)));
        self.many.fetch_add((cells.list.len() - before) as u32, Ordering::Relaxed);
        self.waits.store(true, Ordering::Release);
    }

    /// Light has to be worked out anew at places of a chunk, whatever stands there.
    pub(super) fn anew(&self, pos: ChunkPos, places: impl Iterator<Item = u32>) {
        let mut l = self.list.lock();
        self.marks.around(pos);
        let cells = l.cells.entry(pos).or_default();
        let before = cells.list.len();
        cells.list.extend(places.map(|at| (at, ANEW)));
        self.many.fetch_add((cells.list.len() - before) as u32, Ordering::Relaxed);
        self.waits.store(true, Ordering::Release);
    }

    /// A chunk is there now that light waited for.
    pub(super) fn came(&self, pos: ChunkPos) {
        let mut l = self.list.lock();
        self.marks.around(pos);
        l.came.push(pos);
        self.waits.store(true, Ordering::Release);
    }

    /// Whether light in the chunk may be out of date: something is due there or next to it.
    /// (It goes no further than 15 blocks.)
    #[inline]
    pub(super) fn around(&self, pos: ChunkPos) -> bool {
        self.waits.load(Ordering::Acquire) && self.marks.has(pos) && self.is_near(pos)
    }

    fn is_near(&self, pos: ChunkPos) -> bool {
        let near = |p: &ChunkPos| (p.x - pos.x).abs() <= 1 && (p.z - pos.z).abs() <= 1;
        let l = self.list.lock();
        l.now.iter().chain(&l.came).any(near)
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
        self.each(|t| {
            if t.due.waits.load(Ordering::Acquire) {
                self.light_what_is_due(&t.due);
            }
        });
    }

    /// At the end of a tick: light what has been due for some time, or if it is very much. True: there is
    /// so much of that that it is left to a thread that has time, for `light_up_aside`.
    #[must_use]
    pub fn light_up_in_time(&self) -> bool {
        let mut much = false;
        self.each(|t| {
            let due = &t.due;
            if due.waits.load(Ordering::Acquire) {
                let many = due.many.load(Ordering::Relaxed);
                if due.ticks.fetch_add(1, Ordering::Relaxed) + 1 >= PATIENCE || many >= MANY {
                    if many >= ASIDE { much = true } else { self.light_what_is_due(due) }
                }
            }
        });
        much
    }

    /// A block that shines or shades is about to change: vanilla works light out between the ticks, so
    /// a crop beside it is asked whether it can stay while the light is as it was. (It stays where a torch
    /// is taken away, until something beside it changes again.)
    /// (`live`: the chunk it is in. Nearly everywhere no crop is near, and the chunks know that.)
    pub(super) fn keep_light_of_crops(&self, live: &LiveChunk, [x, y, z]: [i32; 3]) {
        let bit = |y: i32| 1u64 << ((y - min_y()).max(0) >> 4).min(63);
        let beside = |v: i32| match v & 15 {
            0 => -1,
            15 => 1,
            _ => 0,
        };
        let sown = |dx: i32, dz: i32| self.loaded(ChunkPos::of_block(x + dx, z + dz)).is_some_and(|l| l.may_be_sown(bit(y)));
        let (dx, dz) = (beside(x), beside(z));
        if !(live.may_be_sown(bit(y - 1) | bit(y) | bit(y + 1)) || dx != 0 && sown(dx, 0) || dz != 0 && sown(0, dz)) {
            return;
        }
        for [dx, dy, dz] in [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]] {
            let p = [x + dx, y + dy, z + dz];
            if !self.loaded_block(p[0], p[1], p[2]).is_some_and(needs_light_to_stay) {
                continue;
            }
            let due = &self.at(ChunkPos::of_block(p[0], p[2])).due;
            if !due.before.lock().contains_key(&p) {
                let light = self.raw_brightness(p[0], p[1], p[2], 0) as u8;
                due.before.lock().insert(p, light);
                due.knows.store(true, Ordering::Release);
            }
        }
    }

    /// `getRawBrightness(pos, 0)` for a crop that is asked whether it can stay: as it was before what has
    /// changed beside it in this tick.
    pub fn light_before(&self, x: i32, y: i32, z: i32) -> i32 {
        let due = &self.at(ChunkPos::of_block(x, z)).due;
        let known = if due.knows.load(Ordering::Acquire) { due.before.lock().get(&[x, y, z]).copied() } else { None };
        known.map_or_else(|| self.raw_brightness(x, y, z, 0), i32::from)
    }

    /// A tick is over: what light was before it nobody asks any more.
    pub fn light_of_the_next_tick(&self) {
        self.each(|t| {
            if t.due.knows.swap(false, Ordering::AcqRel) {
                t.due.before.lock().clear();
            }
        });
    }

    /// Light everything that is due, on a thread that has time between the ticks, as vanilla's light engine has
    /// its own. Who asks for light meanwhile waits for it, as always.
    pub fn light_up_aside(&self) {
        let _still = self.stays_split();
        self.light_up();
    }

    /// Bring the light of a chunk up to date before it is read.
    #[inline]
    pub fn light_up_around(&self, pos: ChunkPos) {
        self.each(|t| {
            if t.due.around(pos) {
                self.light_what_is_due(&t.due);
            }
        });
    }

    /// Whether light in the chunk may be out of date.
    #[inline]
    pub(super) fn light_waits(&self, pos: ChunkPos) -> bool {
        self.any(|t| t.due.around(pos).then_some(())).is_some()
    }

    #[cold]
    fn light_what_is_due(&self, due: &Due) {
        // (It is owed by whoever changed a block before.)
        #[cfg(test)]
        let _here = {
            struct Back(u64);
            impl Drop for Back {
                fn drop(&mut self) {
                    super::EDITS_HERE.set(self.0);
                }
            }
            Back(super::EDITS_HERE.get())
        };
        let mut q = due.working.lock();
        loop {
            let came = {
                let mut l = due.list.lock();
                let came = std::mem::take(&mut l.came);
                l.now.extend(&came);
                came
            };
            if !came.is_empty() {
                came.iter().for_each(|&p| self.settle_light(due, p));
                due.list.lock().now.clear();
            }
            let mut todo: Vec<ChunkPos> = {
                let l = due.list.lock();
                if l.cells.is_empty() && l.came.is_empty() {
                    due.waits.store(false, Ordering::Release);
                    due.ticks.store(0, Ordering::Relaxed);
                    due.many.store(0, Ordering::Relaxed);
                    due.marks.clear();
                    return;
                }
                l.cells.keys().copied().collect()
            };
            todo.retain(|p| self.needs_light(due, *p));
            // Lamps and machines often fill many chunks that lie side by side. Lit together, each
            // place gets its light once, and not once for every chunk near it.
            todo.sort_unstable_by_key(|p| (p.z.div_euclid(TOGETHER), p.x.div_euclid(TOGETHER), p.z, p.x));
            for some in todo.chunk_by(|a, b| (a.x.div_euclid(TOGETHER), a.z.div_euclid(TOGETHER)) == (b.x.div_euclid(TOGETHER), b.z.div_euclid(TOGETHER))) {
                self.light_chunks(due, some, &mut q);
            }
        }
    }

    /// Whether anything in a chunk shines or shades otherwise than when it was last lit. If not,
    /// it is taken off the list (and the chunks around it are left alone).
    fn needs_light(&self, due: &Due, pos: ChunkPos) -> bool {
        let live = self.loaded(pos);
        // (Its blocks cannot change while it is held.)
        let c = live.as_ref().map(|l| l.chunk.read());
        let mut l = due.list.lock();
        let Some(cells) = l.cells.get_mut(&pos) else { return false };
        let mut often = 0;
        if let Some(c) = &c {
            cells.tidy();
            often = cells.often;
            if cells.list.iter().any(|&(at, old)| {
                let (x, ly, z) = place(at);
                differs(old, c.block(x, ly, z).unwrap_or(ids::AIR))
            }) {
                return true;
            }
        }
        l.cells.remove(&pos);
        drop((l, c));
        self.flickered(pos, often);
        false
    }

    /// In these sections of a chunk's light something came and went before it was lit. Here nobody saw that, but a client
    /// has worked it out step by step, and may have lost light that comes from a chunk it does not have.
    fn flickered(&self, pos: ChunkPos, often: u64) {
        if often == 0 {
            return;
        }
        // (Light goes no further than one section and one chunk.)
        let of = often | often << 1 | often >> 1;
        let edit = self.next_edit();
        for live in (0..9).filter_map(|i| self.loaded(beside(pos, i))) {
            live.relit.note(edit, [of, of]);
        }
    }

    /// Light what changed in some chunks, there and in the ones around them.
    fn light_chunks(&self, due: &Due, those: &[ChunkPos], q: &mut Queues) {
        let near = |a: &ChunkPos, b: &ChunkPos| (a.x - b.x).abs() <= 1 && (a.z - b.z).abs() <= 1;
        let low = ChunkPos { x: those.iter().map(|p| p.x).min().unwrap_or(0) - 1, z: those.iter().map(|p| p.z).min().unwrap_or(0) - 1 };
        let wide = (those.iter().map(|p| p.x).max().unwrap_or(0) + 2 - low.x) as usize;
        let deep = (those.iter().map(|p| p.z).max().unwrap_or(0) + 2 - low.z) as usize;
        let at: Vec<ChunkPos> = (0..wide * deep).map(|i| ChunkPos { x: low.x + (i % wide) as i32, z: low.z + (i / wide) as i32 }).collect();
        // (Light goes no further than one chunk from where something changed.)
        let mut away = false;
        let mut there = |p: &ChunkPos| {
            let live = self.loaded(*p);
            away |= live.is_none();
            live
        };
        let lives: Vec<Option<Arc<LiveChunk>>> = at.iter().map(|p| if those.iter().any(|d| near(d, p)) { there(p) } else { None }).collect();
        let mut guards: Vec<Option<MappedRwLockWriteGuard<'_, Arc<Chunk>>>> = lives.iter().map(|l| l.as_ref().map(|l| l.chunk.write())).collect();
        // (No block here can change now, so the list and the blocks are of the same moment.)
        let mut changed: Vec<(usize, Cells)> = Vec::with_capacity(those.len());
        {
            let mut l = due.list.lock();
            for (i, p) in at.iter().enumerate() {
                if those.contains(p) {
                    if let Some(cells) = l.cells.remove(p) && guards[i].is_some() {
                        changed.push((i, cells));
                        l.now.push(*p);
                    }
                }
            }
        }
        // (Light ends where nothing is loaded. It goes on when something comes there.)
        let lost = |p: ChunkPos| {
            let (x, z) = ((p.x - low.x) as usize, (p.z - low.z) as usize);
            x < wide && z < deep && lives[z * wide + x].is_none() && those.iter().any(|d| near(d, &p))
        };
        let mut edges: Vec<owed::Edge> = match away {
            true => guards.iter().enumerate().filter_map(|(i, g)| Some((i, g.as_ref()?))).flat_map(|(i, g)| owed::Edge::all(i, at[i], g, lost)).collect(),
            false => Vec::new(),
        };
        let mut cells: Vec<(i32, i32, i32)> = Vec::new();
        let mut often = Vec::new();
        changed.retain_mut(|(i, of)| {
            let (c, p, before) = (guards[*i].as_ref().expect("it is loaded"), at[*i], cells.len());
            of.tidy();
            often.push((p, of.often));
            // What is as it was, or shines and shades as it did, needs nothing.
            let these = of.list.iter().map(|&(c, old)| (place(c), old)).filter(|&((x, ly, z), old)| differs(old, c.block(x, ly, z).unwrap_or(ids::AIR)));
            cells.extend(these.map(|((x, ly, z), old)| {
                if old != ANEW {
                    edges.iter_mut().filter(|e| e.slot == *i).for_each(|e| e.block(x, ly, z));
                }
                (p.x * 16 + x, ly, p.z * 16 + z)
            }));
            cells.len() > before
        });
        if !changed.is_empty() {
            {
                let mut l = due.list.lock();
                for (g, p) in guards.iter().zip(&at) {
                    if let (Some(g), Some(c)) = (g, l.cells.get_mut(p)) {
                        c.pass(g);
                    }
                }
            }
            let slots = guards.iter_mut().map(|g| g.as_mut().map_or(Slot::Away, |g| Slot::Read(&mut *g))).collect();
            let mut area = Area { low, wide, dim: self.dim, slots, relit: vec![relight::NONE; lives.len()] };
            light::blocks_changed(&mut area, &cells, q);
            edges.iter_mut().for_each(|e| e.compare(area.chunk(e.slot).expect("it is loaded")));
            let written: Vec<usize> = (0..area.slots.len()).filter(|&i| matches!(area.slots[i], Slot::Written(_))).collect();
            let relit = area.relit;
            drop(guards);
            let edit = self.next_edit();
            for (i, live) in lives.iter().enumerate().filter_map(|(i, l)| Some((i, l.as_ref()?))) {
                let written = written.contains(&i);
                // (First: who sees that the chunk has changed finds what of its light did.)
                if written || relit[i] != relight::NONE {
                    live.relit.note(edit, relit[i]);
                }
                if written {
                    self.changed(live);
                }
            }
            edges.iter().for_each(|e| self.owe_light(due, e));
        } else {
            drop(guards);
        }
        for (pos, often) in often {
            self.flickered(pos, often);
        }
        due.list.lock().now.clear();
    }
}

/// Chunks with changes are lit together if they are in the same square of so many by so many.
const TOGETHER: i32 = 8;

/// The chunks with changed blocks and those around them: their light crosses chunk borders.
struct Area<'a> {
    low: ChunkPos,
    wide: usize,
    dim: super::dim::Dim,
    slots: Vec<Slot<'a>>,
    /// Which sections of their light changed (`LightView::relit`).
    relit: Vec<relight::Sections>,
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
    fn relit(&mut self, slot: usize, sky: bool, li: usize) {
        relight::add(&mut self.relit[slot], sky, li);
    }
    fn origin(&self) -> (i32, i32) {
        (self.low.x * 16, self.low.z * 16)
    }
    fn size(&self) -> (usize, usize) {
        (self.wide, self.slots.len() / self.wide)
    }
    fn dim(&self) -> super::dim::Dim {
        self.dim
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
impl World {
    /// The light of a chunk is that of the same blocks lit from nothing. (The chunks around it are there.)
    pub fn assert_lit(&self, at: ChunkPos) {
        let fresh = |i| {
            let mut c = self.chunk_if_loaded(beside(at, i)).unwrap();
            light::relight_chunk_standalone(Arc::make_mut(&mut c));
            c
        };
        let mut chunks: Vec<Arc<Chunk>> = (0..9).map(fresh).collect();
        let mut area = Area { low: beside(at, 0), wide: 3, dim: self.dim, relit: vec![relight::NONE; 9], slots: chunks.iter_mut().map(Slot::Read).collect() };
        light::relight_borders(&mut area);
        drop(area);
        let (want, have) = (&chunks[4], self.chunk_if_loaded(at).unwrap());
        for ly in want.dim.light_ly() {
            for i in 0..256 {
                let (x, z) = (i & 15, i >> 4);
                let of = |c: &Chunk| (c.light(true, x, ly, z), c.light(false, x, ly, z));
                assert_eq!(of(&have), of(want), "sky and block light at {} {} {}, {:?}", at.x * 16 + x, ly - 16 + super::min_y(), at.z * 16 + z, registry().block_of(have.block(x, ly, z).unwrap_or(ids::AIR)).name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use std::ops::Range;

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

    /// A crop has the light from before a change beside it, on whichever side of a chunk or a section it stands and
    /// however it came there; and where none is near nobody looks for one.
    #[test]
    fn crops_are_found_wherever_they_stand() {
        let (w, dir) = world("sown");
        let st = |name: &str| registry().state(name, |_| None).unwrap();
        let (wheat, lamp) = (st("wheat"), st("glowstone"));
        let plain = vec![true; registry().state_count()];
        let mut rng = fastrand::Rng::with_seed(8);
        let sides = [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]];
        let knows = |p: [i32; 3]| w.at(ChunkPos::of_block(p[0], p[2])).due.before.lock().contains_key(&p);
        for round in 0..300 {
            // (Mostly at the edge of a chunk or a section.)
            let edge = |rng: &mut fastrand::Rng, of: Range<i32>| rng.i32(of) * 16 + *rng.choice(&[0, 15, 15, 0, 7]).unwrap();
            let p = [edge(&mut rng, -1..2), edge(&mut rng, -3..8), edge(&mut rng, -1..2)];
            if round % 3 == 0 {
                // (A whole section at once.)
                let mut new = [super::super::bulk::KEEP; 4096];
                new[((p[1] & 15) << 8 | (p[2] & 15) << 4 | p[0] & 15) as usize] = wheat;
                w.set_section(ChunkPos::of_block(p[0], p[2]), p[1] >> 4, &new, &plain);
            } else {
                w.set_block(p[0], p[1], p[2], wheat);
            }
            assert_eq!(w.get_block(p[0], p[1], p[2]), wheat);
            let d = sides[round % 6];
            let q = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
            w.set_block(q[0], q[1], q[2], ids::AIR);
            w.light_of_the_next_tick();
            let light = w.raw_brightness(p[0], p[1], p[2], 0);
            w.set_block(q[0], q[1], q[2], lamp);
            assert!(knows(p), "round {round}: {p:?} beside {q:?}");
            assert_eq!(w.light_before(p[0], p[1], p[2]), light, "round {round}");
            assert!(w.raw_brightness(p[0], p[1], p[2], 0) >= 14, "round {round}");
            w.set_block(q[0], q[1], q[2], ids::AIR);
            w.set_block(p[0], p[1], p[2], ids::AIR);
        }
        let live = w.live(ChunkPos { x: 3, z: 3 });
        assert!(!live.may_be_sown(u64::MAX));
        w.set_block(50, 20, 50, wheat);
        assert!(live.may_be_sown(1 << 5) && !live.may_be_sown(!(1 << 5)));
        drop((live, w));
        let _ = std::fs::remove_dir_all(dir);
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
        around(0..2).for_each(|at| w.assert_lit(at));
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
                let at = [rng.i32(-9..32), -61 + rng.i32(0..up), rng.i32(-9..32)];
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
        assert!(!w.here.due.around(ChunkPos { x: 0, z: 0 }), "all is lit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Clients that work out nothing themselves know all light when they are told what changed since they last heard.
    #[test]
    fn who_hears_of_changed_light_knows_all_of_it() {
        let (w, dir) = world("hears");
        let blocks = blocks();
        let mut rng = fastrand::Rng::with_seed(20);
        let places: Vec<ChunkPos> = around(-1..3).collect();
        let light = |p: ChunkPos| w.read_chunk(p, |c| (c.sky.iter().cloned().collect::<Vec<_>>(), c.block_light.iter().cloned().collect::<Vec<_>>()));
        // What each knows of each chunk's light, and from which change on.
        let mut clients = vec![places.iter().map(|&p| (w.edits_begun(), light(p))).collect::<Vec<_>>(); 5];
        let (mut told, mut left) = (0, 0);
        for _ in 0..200 {
            for _ in 0..1 << rng.i32(0..6) {
                let at = [rng.i32(-9..32), -61 + rng.i32(0..60), rng.i32(-9..32)];
                w.set_block(at[0], at[1], at[2], blocks[rng.usize(..blocks.len())]);
            }
            let client = rng.usize(..clients.len());
            for (&p, (known, has)) in places.iter().zip(&mut clients[client]) {
                let now = w.edits_begun();
                w.light_up_around(p);
                let of = w.loaded(p).unwrap().relit.since(*known);
                let is = light(p);
                for li in 0..is.0.len() {
                    for (sky, has, is) in [(true, &mut has.0[li], &is.0[li]), (false, &mut has.1[li], &is.1[li])] {
                        if relight::has(of, sky, li) {
                            *has = is.clone();
                            told += 1;
                        } else {
                            left += 1;
                        }
                        assert!(has.to_bytes() == is.to_bytes(), "light of section {li} in {p:?}, sky: {sky}");
                    }
                }
                *known = now;
            }
        }
        assert!(told > 500 && left > told, "told of {told} sections, not of {left}");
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
    /// The game looks at a chunk, and waits for a helper meanwhile who needs light there.
    #[test]
    fn who_looks_at_a_chunk_keeps_nobody_waiting() {
        let (w, dir) = world("looked");
        let pos = ChunkPos { x: 0, z: 0 };
        let mut lamp = -50;
        let mut others = |c: &Chunk| {
            lamp += 1;
            let was = c.at(8, lamp, 8);
            w.set_block(8, lamp, 8, blocks()[5]);
            assert_eq!(std::thread::scope(|s| s.spawn(|| w.block_light(8, lamp, 8)).join().unwrap()), 15);
            assert_eq!(c.at(8, lamp, 8), was, "it looks at the chunk as it was");
        };
        w.read_chunk(pos, &mut others);
        w.with_loaded_chunk(pos, &mut others).unwrap();
        w.with_existing_chunk(pos, &mut others).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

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
            w.light_chunks(&w.here.due, &[a], &mut w.here.due.working.lock());
            assert!(w.here.due.list.lock().cells.contains_key(&b), "still to be lit");
            w.set_block(16, -61, 8, was);
            check(&w);
            w.set_block(15, -60, 8, ids::AIR);
            w.set_block(15, -61, 8, ids::STONE);
            check(&w);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Light nobody asks for waits some ticks and comes all the same; who asks gets it at once.
    #[test]
    fn light_waits_until_somebody_asks_or_for_some_ticks() {
        let (w, dir) = world("patience");
        let lamp = registry().block("glowstone").unwrap().default;
        let waits = |w: &World| w.here.due.waits.load(Ordering::Acquire);
        w.set_block(8, 100, 8, lamp);
        for _ in 1..PATIENCE {
            assert!(!w.light_up_in_time() && waits(&w));
        }
        assert!(!w.light_up_in_time() && !waits(&w));
        w.set_block(8, 100, 8, ids::AIR);
        assert!(!w.light_up_in_time());
        // (Far away nothing is due.)
        assert_eq!(w.block_light(40, 100, 40), 0);
        assert!(waits(&w) && w.here.due.around(ChunkPos { x: 1, z: -1 }) && !w.here.due.around(ChunkPos { x: 2, z: 2 }));
        let (_, lit) = w.blocks_if_loaded(ChunkPos { x: 0, z: 0 }).unwrap();
        assert!(!lit);
        assert_eq!(w.block_light(17, 100, 8), 0);
        assert!(!waits(&w) && !w.here.due.around(ChunkPos { x: 0, z: 0 }));
        check(&w);
        // Very much is not lit there and then, but left to another thread; who asks while that is at it gets the same.
        for i in 0..ASIDE as i32 {
            w.set_block(i & 15, 80 + (i >> 8), i >> 4 & 15, if i % 7 == 0 { lamp } else { registry().block("stone").unwrap().default });
        }
        for _ in 1..PATIENCE {
            assert!(!w.light_up_in_time() && waits(&w));
        }
        assert!(w.light_up_in_time() && waits(&w));
        std::thread::scope(|s| {
            s.spawn(|| w.light_up_aside());
            assert_eq!(w.block_light(0, 80, 0), 15);
        });
        assert!(!waits(&w));
        check(&w);
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Farmland that dries or a detector that gives another signal need no light, a slab that turns
    /// round does; and what is left out would not have changed anything.
    #[test]
    fn blocks_that_light_can_not_tell_apart_need_none() {
        let (w, dir) = world("alike");
        let r = registry();
        let waits = |w: &World| w.here.due.waits.load(Ordering::Acquire);
        let st = |name: &str, prop: &str, v: &str| r.state(name, |p| (p == prop).then_some(v)).unwrap();
        for (name, prop, one, other, differs) in [
            ("farmland", "moisture", "7", "3", false),
            ("daylight_detector", "power", "2", "9", false),
            ("sculk_sensor", "power", "0", "5", false),
            ("stone_slab", "type", "top", "bottom", true),
            ("snow", "layers", "1", "8", true),
        ] {
            w.set_block(8, 100, 8, st(name, prop, one));
            w.light_up();
            w.set_block(8, 100, 8, st(name, prop, other));
            assert_eq!(waits(&w), differs, "{name}");
            check(&w);
        }
        // Anything in the place of anything that covers the same.
        let mut rng = fastrand::Rng::with_seed(9);
        let shaped: Vec<u16> = (0..r.state_count() as u16).filter(|&s| r.info(s).has(crate::data::blocks::flag::SHAPE_OCCLUSION)).collect();
        let mut left_out = 0;
        for _ in 0..12 {
            for _ in 0..40 {
                let p = [rng.i32(4..12), rng.i32(98..102), rng.i32(4..12)];
                w.set_block(p[0], p[1], p[2], shaped[rng.usize(..shaped.len())]);
            }
            w.set_block(rng.i32(4..12), 102, rng.i32(4..12), r.block("glowstone").unwrap().default);
            w.light_up();
            for _ in 0..200 {
                let p = [rng.i32(4..12), rng.i32(98..102), rng.i32(4..12)];
                let is = w.get_block(p[0], p[1], p[2]);
                let new = is.wrapping_add(rng.u16(..9)).wrapping_sub(4);
                if shaped.contains(&is) && shaped.contains(&new) && !crate::world::light_differs(is, new) {
                    left_out += (w.set_block(p[0], p[1], p[2], new).is_some()) as i32;
                }
            }
            assert!(!waits(&w));
            check(&w);
        }
        assert!(left_out > 50, "{left_out}");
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
        let waiting = w.here.due.list.lock().cells.values().map(|c| c.list.len()).sum::<usize>();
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
        let apart: Vec<_> = (0..121).map(|i| [i % 11 * 6 - 14, -60, i / 11 * 6 - 14]).collect();
        run("lamps six blocks apart", &apart, lamp, air, false);
        apart.iter().for_each(|p| _ = w.set_block(p[0], p[1], p[2], lamp));
        run("one of many lamps", &apart[60..61], air, lamp, false);
        apart.iter().for_each(|p| _ = w.set_block(p[0], p[1], p[2], air));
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
