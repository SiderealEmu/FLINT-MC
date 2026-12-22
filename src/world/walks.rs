//! What path finding makes of the blocks, kept from one search to the next.
//!
//! What a place is to a walking mob (`WalkNodeEvaluator.getPathTypeStatic`) follows from up to
//! 26 blocks: its own, the one below, and the ones around that burn, hurt or are wet. Hundreds
//! of mobs that look for a way over the same ground ask for the same places again and again,
//! so a chunk keeps the answers, a byte a place, in slabs of 16 x 8 x 16 that are made when a
//! search first comes there. `World::set_block` forgets the places around a block that becomes
//! another thing to walk on; chunks no search has come to for a minute drop theirs.
//!
//! (Vanilla keeps the kind of single blocks only, in a table of 4,096 places.)

use super::chunk::Chunk;
use super::{ChunkPos, LiveChunk, World};
use crate::game::mob::blocks::path_type;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

const SLAB: usize = 16 * 8 * 16;
/// Seconds after which a chunk no search came to forgets.
const KEEP: u32 = 60;

type Slab = [AtomicU8; SLAB];

/// A chunk's places. A byte holds two answers of the same place, each 0 while unknown: five
/// bits and three.
pub struct Walks {
    slabs: Box<[OnceLock<Box<Slab>>]>,
    /// When a search last came here (`World::now`).
    used: AtomicU32,
}

/// Where in a chunk a place is: `y` from the world's lowest block.
#[inline]
fn place(x: i32, y: i32, z: i32) -> (usize, usize) {
    ((y >> 3) as usize, (((y & 7) << 8) | ((z & 15) << 4) | (x & 15)) as usize)
}

impl Walks {
    fn new(height: i32, now: u32) -> Walks {
        Walks { slabs: (0..height >> 3).map(|_| OnceLock::new()).collect(), used: AtomicU32::new(now) }
    }

    /// Both answers of a place inside the world, as `put` left them.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        let (s, i) = place(x, y, z);
        self.slabs[s].get().map_or(0, |s| s[i].load(Ordering::Relaxed))
    }

    /// Add an answer: bits that were 0.
    pub fn put(&self, x: i32, y: i32, z: i32, bits: u8) {
        let (s, i) = place(x, y, z);
        self.slabs[s].get_or_init(|| Box::new([const { AtomicU8::new(0) }; SLAB]))[i].fetch_or(bits, Ordering::Relaxed);
    }

    fn forget(&self, x: i32, y: i32, z: i32) {
        let (s, i) = place(x, y, z);
        if let Some(s) = self.slabs.get(s).and_then(|s| s.get()) {
            s[i].store(0, Ordering::Relaxed);
        }
    }
}

impl World {
    /// The answers kept in a loaded chunk.
    pub fn walks(&self, pos: ChunkPos) -> Option<Arc<Walks>> {
        let l = self.shards[pos.shard()].read().get(&pos)?.clone();
        let now = self.now();
        if let Some(w) = &*l.walks.read() {
            w.used.store(now, Ordering::Relaxed);
            return Some(w.clone());
        }
        Some(l.walks.write().get_or_insert_with(|| Arc::new(Walks::new(self.dim.height(), now))).clone())
    }

    /// Whether `chunk` is still what a loaded chunk holds. An answer worked out from copies of
    /// chunks may stay only if they still are, asked after it was put down: a block that
    /// changes later finds it there and forgets it.
    pub fn is_now(&self, pos: ChunkPos, chunk: &Arc<Chunk>) -> bool {
        self.shards[pos.shard()].read().get(&pos).is_some_and(|l| Arc::ptr_eq(&l.chunk.read(), chunk))
    }

    /// An answer that must not stay after all.
    pub fn forget_walk(&self, x: i32, y: i32, z: i32) {
        self.forget_walks([x, x], [y, y], [z, z]);
    }

    /// A block has changed: what is around it may be something else to walk on.
    pub(super) fn walks_changed(&self, x: i32, y: i32, z: i32, prev: u16, state: u16) {
        if path_type(prev) != path_type(state) {
            self.forget_walks([x - 1, x + 1], [y - 1, y + 1], [z - 1, z + 1]);
        }
    }

    /// The data packs' tags have changed, and with them what blocks are to walk on.
    pub fn forget_all_walks(&self) {
        for shard in &self.shards {
            for l in shard.read().values() {
                // (Emptied, not dropped: a search may hold them.)
                let walks = l.walks.read();
                let slabs = walks.iter().flat_map(|w| w.slabs.iter()).filter_map(|s| s.get());
                slabs.flat_map(|s| s.iter()).for_each(|b| b.store(0, Ordering::Relaxed));
            }
        }
    }

    fn forget_walks(&self, [x0, x1]: [i32; 2], [y0, y1]: [i32; 2], [z0, z1]: [i32; 2]) {
        let low = self.dim.min_y();
        let (y0, y1) = (y0.max(low), y1.min(low + self.dim.height() - 1));
        for cx in x0 >> 4..=x1 >> 4 {
            for cz in z0 >> 4..=z1 >> 4 {
                let pos = ChunkPos { x: cx, z: cz };
                let shard = self.shards[pos.shard()].read();
                let Some(l) = shard.get(&pos) else { continue };
                let walks = l.walks.read();
                let Some(w) = &*walks else { continue };
                for x in x0.max(cx * 16)..=x1.min(cx * 16 + 15) {
                    for z in z0.max(cz * 16)..=z1.min(cz * 16 + 15) {
                        (y0..=y1).for_each(|y| w.forget(x, y - low, z));
                    }
                }
            }
        }
    }
}

impl LiveChunk {
    /// Drop answers nobody has asked for in a while (never while a search holds them: it would
    /// not hear of blocks that change).
    pub(super) fn tidy_walks(&self, now: u32) {
        let old = |w: &Arc<Walks>| Arc::strong_count(w) == 1 && now.saturating_sub(w.used.load(Ordering::Relaxed)) >= KEEP;
        if self.walks.read().as_ref().is_some_and(old) {
            let mut w = self.walks.write();
            if w.as_ref().is_some_and(old) {
                *w = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::game::mob::path;
    use crate::game::mob::view::{BlockView, Region};
    use std::path::PathBuf;

    const LOW: i32 = -64;

    /// The same blocks, but nothing remembered.
    struct Plain<'a>(&'a Region<'a>);

    impl BlockView for Plain<'_> {
        fn block(&self, x: i32, y: i32, z: i32) -> u16 {
            self.0.block(x, y, z)
        }
        fn loaded(&self, x: i32, z: i32) -> bool {
            self.0.loaded(x, z)
        }
        fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
            self.0.light(x, y, z)
        }
        fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
            self.0.height(kind, x, z)
        }
    }

    fn flat(name: &str) -> (Arc<World>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("flint-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (World::open(&dir, 1, 256).unwrap(), dir)
    }

    fn blocks() -> Vec<u16> {
        let names = "air air air stone stone oak_fence fire water lava cactus magma_block sweet_berry_bush powder_snow honey_block oak_leaves rail redstone_wire cocoa wither_rose";
        let mut all: Vec<u16> = names.split(' ').map(|n| registry().state(n, |_| None).unwrap()).collect();
        all.push(registry().with_prop(registry().state("redstone_wire", |_| None).unwrap(), "power", "9"));
        all
    }

    /// A place near the corner of four chunks, on, in or above the ground.
    fn somewhere(rng: &mut fastrand::Rng) -> [i32; 3] {
        [rng.i32(-4..4), rng.i32(-62..-56), rng.i32(-4..4)]
    }

    fn ask(view: &Region, [x, y, z]: [i32; 3]) {
        view.walk_type(x, y, z, LOW);
        view.danger_around(x, y, z);
    }

    fn check(w: &World, at: impl Iterator<Item = [i32; 3]>) {
        let view = Region::new(w);
        for [x, y, z] in at {
            // Asked twice: worked out, and remembered.
            for _ in 0..2 {
                assert_eq!(view.walk_type(x, y, z, LOW), path::walk_type_of(&Plain(&view), x, y, z, LOW), "at {x} {y} {z}");
                assert_eq!(view.danger_around(x, y, z), path::danger_around_of(&Plain(&view), x, y, z), "around {x} {y} {z}");
            }
        }
    }

    fn everywhere() -> impl Iterator<Item = [i32; 3]> {
        (-6..6).flat_map(|x| (-6..6).flat_map(move |z| (-64..-54).map(move |y| [x, y, z])))
    }

    #[test]
    fn what_is_remembered_follows_the_blocks() {
        let (w, dir) = flat("walks-follow");
        let (blocks, mut rng) = (blocks(), fastrand::Rng::with_seed(7));
        for i in 0..2500 {
            // Somebody still holds copies from before, and asks once the blocks have changed.
            let before = Region::new(&w);
            (0..4).for_each(|_| ask(&before, somewhere(&mut rng)));
            for _ in 0..rng.i32(1..4) {
                let [x, y, z] = somewhere(&mut rng);
                w.set_block(x, y, z, blocks[rng.usize(..blocks.len())]);
            }
            (0..8).for_each(|_| ask(&before, somewhere(&mut rng)));
            check(&w, (0..40).map(|_| somewhere(&mut rng)));
            if i % 250 == 0 {
                check(&w, everywhere());
            }
        }
        // The lowest and the highest places, and what is outside.
        w.set_block(0, 319, 0, blocks[3]);
        w.set_block(1, -64, 0, blocks[8]);
        check(&w, [-66, -65, -64, -63, 318, 319, 320, 321].into_iter().map(|y| [0, y, 0]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocks_that_change_during_a_search_are_heard_of() {
        let (w, dir) = flat("walks-threads");
        let blocks = blocks();
        let done = std::sync::atomic::AtomicBool::new(false);
        check(&w, everywhere());
        std::thread::scope(|s| {
            for seed in 0..2 {
                let (w, done) = (&w, &done);
                s.spawn(move || {
                    let mut rng = fastrand::Rng::with_seed(seed);
                    while !done.load(Ordering::Relaxed) {
                        let view = Region::new(w);
                        (0..30).for_each(|_| ask(&view, somewhere(&mut rng)));
                    }
                });
            }
            let mut rng = fastrand::Rng::with_seed(9);
            for _ in 0..10 {
                for _ in 0..1000 {
                    let [x, y, z] = somewhere(&mut rng);
                    w.set_block(x, y, z, blocks[rng.usize(..blocks.len())]);
                }
            }
            done.store(true, Ordering::Relaxed);
        });
        check(&w, everywhere());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunks_that_come_and_go() {
        let (w, dir) = flat("walks-unload");
        let lava = registry().state("lava", |_| None).unwrap();
        let (here, there) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 1, z: 0 });
        w.set_block(16, -60, 5, lava);
        w.live(here);
        w.save_all();
        w.unload_idle(0);
        assert!(w.walks(here).is_none(), "gone with the chunk");
        // With the neighbour away its lava is not seen, and nothing is remembered of that.
        w.live(here);
        assert!(w.chunk_if_loaded(there).is_none());
        check(&w, std::iter::once([15, -60, 5]));
        w.live(there);
        assert_eq!(Region::new(&w).walk_type(15, -60, 5, LOW), crate::game::mob::blocks::PathType::FireInNeighbor);
        check(&w, std::iter::once([15, -60, 5]));
        // After a minute without a search a chunk forgets, but not while one is at it.
        let l = w.live(here);
        let now = w.now() + KEEP;
        let held = w.walks(here);
        l.tidy_walks(now);
        assert!(l.walks.read().is_some());
        drop(held);
        l.tidy_walks(now - 1);
        assert!(l.walks.read().is_some());
        l.tidy_walks(now);
        assert!(l.walks.read().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
