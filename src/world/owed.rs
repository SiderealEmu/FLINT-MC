//! Light ends where no chunk is loaded. When one is loaded later, its light is that of its file or of its making: it knows
//! nothing of a lamp that was put up next door meanwhile, and still has the light of one that is gone. (Vanilla never
//! gets there: a chunk whose blocks can change has the chunks around it in memory, as far as light goes.)
//!
//! A chunk that is away stays as it is. So the light on both sides of its border goes together until it changes on this
//! side. Where it does is kept (`Edge`, `World::owe_light`), and once both chunks are there, light is worked out anew
//! in those places (`World::settle_light`), before anybody reads it. That may take light from a third chunk that is
//! away: then that is a change like any other, and is kept as well.

use super::chunk::Chunk;
use super::due::{Due, cell};
use super::flood::levels_of;
use super::{ChunkPos, World};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

/// The side of a chunk towards the east or the south.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Border {
    of: ChunkPos,
    east: bool,
}

/// West, east, north and south.
const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

impl Border {
    /// That of a chunk on one of `SIDES`.
    fn on(p: ChunkPos, side: usize) -> Border {
        let (dx, dz) = SIDES[side];
        Border { of: ChunkPos { x: p.x + dx.min(0), z: p.z + dz.min(0) }, east: dx != 0 }
    }

    /// The chunk on the other side.
    fn beyond(&self) -> ChunkPos {
        if self.east { ChunkPos { x: self.of.x + 1, ..self.of } } else { ChunkPos { z: self.of.z + 1, ..self.of } }
    }
}

/// A part of a border, from one place to another, both of them in it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    /// 0 to 15, towards the south or the east.
    along: [i32; 2],
    /// In light's count.
    up: [i32; 2],
}

impl Part {
    fn join(&mut self, o: &Part) {
        for (a, b) in [(&mut self.along, o.along), (&mut self.up, o.up)] {
            *a = [a[0].min(b[0]), a[1].max(b[1])];
        }
    }

    fn add(to: &mut Option<Part>, along: i32, up: i32) {
        let o = Part { along: [along; 2], up: [up; 2] };
        to.get_or_insert(o).join(&o);
    }
}

/// A chunk's light along the border to one that is away.
pub(super) struct Edge {
    /// The chunk's slot, its position, and the side.
    pub slot: usize,
    of: ChunkPos,
    side: usize,
    /// Of sky and block light, layer by layer.
    was: Vec<[u64; 2]>,
    changed: Option<Part>,
}

impl Edge {
    fn levels(c: &Chunk, side: usize, lys: &Range<i32>) -> impl Iterator<Item = [u64; 2]> {
        let face = [4, 5, 2, 3][side];
        (lys.start >> 4..lys.end >> 4).flat_map(move |li| {
            let of = [true, false].map(|sky| levels_of(c, sky, li as usize).side(face));
            (0..16).map(move |y| [of[0][y], of[1][y]])
        })
    }

    /// The edges of a chunk, which is there, towards those that are `away`.
    pub fn all<'a>(slot: usize, of: ChunkPos, c: &'a Chunk, away: impl Fn(ChunkPos) -> bool + 'a) -> impl Iterator<Item = Edge> + 'a {
        let there = move |side: usize| ChunkPos { x: of.x + SIDES[side].0, z: of.z + SIDES[side].1 };
        (0..4).filter(move |&side| away(there(side))).map(move |side| Edge { slot, of, side, was: Edge::levels(c, side, &c.dim.light_ly()).collect(), changed: None })
    }

    /// The block there shines or shades otherwise than before.
    pub fn block(&mut self, x: i32, ly: i32, z: i32) {
        let (across, along) = if self.side < 2 { (x, z) } else { (z, x) };
        if across == [0, 15, 0, 15][self.side] {
            Part::add(&mut self.changed, along, ly);
        }
    }

    /// Where its light is another now.
    pub fn compare(&mut self, c: &Chunk) {
        let lys = c.dim.light_ly();
        for (y, (was, is)) in (lys.start..).zip(self.was.iter().zip(Edge::levels(c, self.side, &lys))) {
            let differ = was[0] ^ is[0] | was[1] ^ is[1];
            if differ != 0 {
                Part::add(&mut self.changed, differ.trailing_zeros() as i32 / 4, y);
                Part::add(&mut self.changed, 15 - differ.leading_zeros() as i32 / 4, y);
            }
        }
    }
}

/// The borders light has to go across when both sides are there, and where.
#[derive(Default)]
pub(super) struct Owed {
    any: AtomicBool,
    borders: Mutex<FxHashMap<Border, Part>>,
}

impl Owed {
    /// Whether something waits for a chunk.
    pub fn to(&self, pos: ChunkPos) -> bool {
        self.any.load(Ordering::Acquire) && {
            let all = self.borders.lock();
            (0..4).any(|side| all.contains_key(&Border::on(pos, side)))
        }
    }

    fn take(&self, b: Border) -> Option<Part> {
        let mut all = self.borders.lock();
        let part = all.remove(&b);
        self.any.store(!all.is_empty(), Ordering::Release);
        part
    }
}

impl World {
    /// Light has changed at the edge towards a chunk that was away.
    pub(super) fn owe_light(&self, due: &Due, e: &Edge) {
        let Some(part) = e.changed else { return };
        {
            let mut all = self.owed.borders.lock();
            all.entry(Border::on(e.of, e.side)).and_modify(|p| p.join(&part)).or_insert(part);
            self.owed.any.store(true, Ordering::Release);
        }
        // (It may have come at this very moment.)
        let to = ChunkPos { x: e.of.x + SIDES[e.side].0, z: e.of.z + SIDES[e.side].1 };
        if self.look_in(to).is_some() {
            due.came(to);
        }
    }

    /// A chunk has come: light goes across its borders where it had to wait for that, as soon as the chunk on the other
    /// side is there too.
    pub(super) fn settle_light(&self, due: &Due, pos: ChunkPos) {
        for side in 0..4 {
            let b = Border::on(pos, side);
            let both = [b.of, b.beyond()];
            // (Who puts a chunk in asks for the list: nobody looks for a chunk and holds that.)
            if both.iter().any(|&p| self.look_in(p).is_none()) {
                continue;
            }
            let Some(part) = self.owed.take(b) else { continue };
            for (p, across) in both.into_iter().zip([15, 0]) {
                due.anew(p, (part.along[0]..=part.along[1]).flat_map(|i| {
                    let (x, z) = if b.east { (across, i) } else { (i, across) };
                    (part.up[0]..=part.up[1]).map(move |y| cell(x, y, z))
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::data::generated as ids;
    use std::sync::Arc;

    fn around(from: i32, to: i32) -> impl Iterator<Item = ChunkPos> {
        (from..to).flat_map(move |z| (from..to).map(move |x| ChunkPos { x, z }))
    }

    fn world(name: &str) -> (Arc<World>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("flint-owed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (World::open(&dir, 1, 256).unwrap(), dir)
    }

    fn state(name: &str, props: &[(&str, &str)]) -> u16 {
        registry().state(name, |p| props.iter().find(|(k, _)| *k == p).map(|(_, v)| *v)).unwrap()
    }

    /// Of the dice, for more runs than one.
    fn seed() -> u64 {
        std::env::var("OWED").map_or(60, |s| s.parse().unwrap())
    }

    /// What shines, what shades, and what does so on some sides only.
    fn blocks() -> [u16; 10] {
        [
            ids::AIR,
            ids::AIR,
            ids::STONE,
            ids::STONE,
            state("glowstone", &[]),
            state("torch", &[]),
            state("water", &[("level", "0")]),
            state("oak_leaves", &[("distance", "7")]),
            state("stone_slab", &[("type", "top")]),
            state("oak_stairs", &[("facing", "east"), ("half", "bottom")]),
        ]
    }

    /// A chunk is saved and goes, unless light is still to come into it.
    fn unload(w: &World, p: ChunkPos) -> bool {
        w.save_all();
        let goes = !w.light_waits(p);
        if goes {
            assert!(w.shards[p.shard()].write().remove(&p).is_some());
            w.at(p).ticks.lock().unload_chunk(p);
            w.ready.unloaded(p);
        }
        goes
    }

    /// A lamp is put up, and one goes, before the chunk next door is there.
    #[test]
    fn light_goes_into_a_chunk_that_comes_later() {
        let (w, dir) = world("later");
        let lamp = state("glowstone", &[]);
        w.live(ChunkPos { x: 0, z: 0 });
        w.set_block(15, -50, 8, lamp);
        assert_eq!(w.block_light(15, -50, 8), 15);
        w.live(ChunkPos { x: 1, z: 0 });
        assert_eq!((w.block_light(16, -50, 8), w.block_light(28, -50, 8)), (14, 2));
        assert!(!w.owed.borders.lock().contains_key(&Border::on(ChunkPos { x: 0, z: 0 }, 1)), "that is done");
        // It is away while the lamp goes.
        assert!(unload(&w, ChunkPos { x: 1, z: 0 }));
        w.set_block(15, -50, 8, ids::AIR);
        assert_eq!(w.block_light(14, -50, 8), 0);
        w.live(ChunkPos { x: 1, z: 0 });
        assert_eq!((w.block_light(16, -50, 8), w.block_light(28, -50, 8)), (0, 0));
        // The sky: a roof's last hole is closed while the chunk beside it is away.
        for (x, z) in (0..32).flat_map(|x| (0..16).map(move |z| (x, z))) {
            w.set_block(x, -50, z, ids::STONE);
        }
        w.set_block(15, -50, 8, ids::AIR);
        let seen = w.sky_light(16, -60, 8);
        assert!(seen == 14, "{seen}");
        assert!(unload(&w, ChunkPos { x: 1, z: 0 }));
        w.set_block(15, -50, 8, ids::STONE);
        assert!(w.sky_light(15, -60, 8) < 10);
        w.live(ChunkPos { x: 1, z: 0 });
        assert!(w.sky_light(16, -60, 8) < 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Chunks come and go while blocks change and somebody asks for light: once all are there, it is the light the
    /// blocks have.
    #[test]
    fn chunks_that_come_and_go_have_the_light_of_their_blocks() {
        let (w, dir) = world("come-and-go");
        let blocks = blocks();
        let mut rng = fastrand::Rng::with_seed(seed());
        let (mut waited, mut gone) = (0, 0);
        for round in 0..30 {
            for _ in 0..rng.usize(20..120) {
                // (Blocks change only in chunks that are there.)
                let (x, z) = (rng.i32(-16..32), rng.i32(-16..32));
                let here = w.look_in(ChunkPos::of_block(x, z)).is_some();
                match rng.u8(0..12) {
                    0 => {
                        w.live(ChunkPos::of_block(x, z));
                    }
                    1 if here => {
                        gone += unload(&w, ChunkPos::of_block(x, z)) as u32;
                    }
                    2 if here => drop(w.raw_brightness(x, -55, z, 0)),
                    _ if here => drop(w.set_block(x, -61 + rng.i32(0..14), z, blocks[rng.usize(..blocks.len())])),
                    _ => {}
                }
            }
            w.light_up();
            waited += w.owed.borders.lock().len();
            around(-2, 3).for_each(|p| drop(w.live(p)));
            around(-1, 2).for_each(|p| w.assert_lit(p));
            if round % 5 == 4 {
                around(-3, 4).for_each(|p| drop(w.live(p)));
                w.light_up();
                assert!(w.owed.borders.lock().is_empty() && !w.owed.any.load(Ordering::Relaxed), "all of them are there");
            }
        }
        assert!(waited > 30 && gone > 30, "{waited} borders waited, {gone} chunks went");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocks change and light is asked for while others put chunks in.
    #[test]
    fn chunks_come_from_other_threads_while_blocks_change() {
        let (w, dir) = world("others");
        let blocks = blocks();
        let mut rng = fastrand::Rng::with_seed(seed());
        for round in 0..40 {
            around(0, 2).for_each(|p| drop(w.live(p)));
            let mut others: Vec<ChunkPos> = around(-3, 5).filter(|p| !(0..2).contains(&p.x) || !(0..2).contains(&p.z)).collect();
            rng.shuffle(&mut others);
            std::thread::scope(|s| {
                for some in others.chunks(others.len().div_ceil(2)) {
                    s.spawn(|| some.iter().for_each(|&p| drop(w.live(p))));
                }
                for _ in 0..200 {
                    let at = [rng.i32(0..32), -61 + rng.i32(0..14), rng.i32(0..32)];
                    w.set_block(at[0], at[1], at[2], blocks[rng.usize(..blocks.len())]);
                    if rng.u8(0..8) == 0 {
                        w.raw_brightness(at[0], at[1], at[2], 0);
                    }
                }
            });
            around(-1, 3).for_each(|p| w.assert_lit(p));
            assert!(w.owed.borders.lock().is_empty(), "round {round}: all of them are there");
            others.iter().for_each(|&p| assert!(unload(&w, p)));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A place has its light from a chunk that is away, while light is worked out anew along the border to another one
    /// that has come: beside the corner of both.
    #[test]
    fn a_corner_keeps_the_light_of_a_chunk_that_is_away() {
        let (w, dir) = world("corner");
        let [here, east, south] = [(0, 0), (1, 0), (0, 1)].map(|(x, z)| ChunkPos { x, z });
        around(-1, 3).for_each(|p| drop(w.live(p)));
        // (The sky shines in from the south only.)
        for at in [[15, -56, 15], [14, -57, 15], [15, -57, 14], [16, -57, 15]] {
            w.set_block(at[0], at[1], at[2], ids::STONE);
        }
        assert_eq!(w.sky_light(15, -57, 15), 14);
        assert!(unload(&w, east) && unload(&w, south));
        // Its light goes as far as the corner, and not into the chunk in the south.
        w.set_block(15, -57, 0, state("glowstone", &[]));
        assert_eq!(w.block_light(15, -57, 1), 14);
        w.live(east);
        assert_eq!(w.block_light(16, -57, 0), 14);
        w.live(south);
        assert_eq!(w.sky_light(15, -57, 15), 14);
        around(0, 2).chain([here]).for_each(|p| w.assert_lit(p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Little changes at a time, so that what has to be lit anew ends anywhere, and the chunks come one by one.
    #[test]
    fn chunks_that_come_one_by_one_have_the_light_of_their_blocks() {
        let (w, dir) = world("one-by-one");
        let blocks = blocks();
        let mut rng = fastrand::Rng::with_seed(seed());
        for round in 0..60 {
            let mut all: Vec<ChunkPos> = around(-2, 4).collect();
            rng.shuffle(&mut all);
            for &p in &all {
                w.live(p);
                for _ in 0..rng.usize(0..3) {
                    let at = [rng.i32(0..32), -61 + rng.i32(0..8), rng.i32(0..32)];
                    if w.look_in(ChunkPos::of_block(at[0], at[2])).is_some() {
                        w.set_block(at[0], at[1], at[2], blocks[rng.usize(..blocks.len())]);
                    }
                }
                if rng.bool() {
                    w.light_up();
                }
            }
            around(-1, 3).for_each(|p| w.assert_lit(p));
            assert!(w.owed.borders.lock().is_empty(), "round {round}: all of them are there");
            for &p in &all {
                if rng.u8(0..4) > 0 {
                    unload(&w, p);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
