//! Light ends where no chunk is loaded. When one is loaded later, its light is that of its file or of its making: it knows
//! nothing of a lamp that was put up next door meanwhile, and still has the light of one that is gone. (Vanilla never
//! gets there: a chunk whose blocks can change has the chunks around it in memory, as far as light goes.)
//!
//! So it is kept across which borders light had to go (`World::owe_light`), and once the chunks on both sides of one are
//! there, light is worked out anew along it (`World::settle_light`), before anybody reads it.

use super::chunk::Chunk;
use super::due::{Due, cell};
use super::light::{LightView, opacity};
use super::{ChunkPos, World};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Light goes no further than so many blocks.
const FAR: i32 = 15;

/// The side of a chunk towards the east or the south.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Border {
    of: ChunkPos,
    east: bool,
}

impl Border {
    /// All four of a chunk.
    fn all(p: ChunkPos) -> [Border; 4] {
        let (west, north) = (ChunkPos { x: p.x - 1, ..p }, ChunkPos { z: p.z - 1, ..p });
        [Border { of: p, east: true }, Border { of: p, east: false }, Border { of: west, east: true }, Border { of: north, east: false }]
    }

    /// The chunk on the other side.
    fn beyond(&self) -> ChunkPos {
        if self.east { ChunkPos { x: self.of.x + 1, ..self.of } } else { ChunkPos { z: self.of.z + 1, ..self.of } }
    }

    /// The part of it that is in a box, if the box goes to both sides of it: the places along it, 0 to 15, and the heights.
    fn part(&self, b: &Reach) -> Option<Part> {
        let (x, z) = (self.of.x * 16, self.of.z * 16);
        let (across, along, from) = if self.east { (x + 15, [b.low[2], b.high[2]], z) } else { (z + 15, [b.low[0], b.high[0]], x) };
        let (low, high) = if self.east { (b.low[0], b.high[0]) } else { (b.low[2], b.high[2]) };
        let along = [(along[0] - from).max(0), (along[1] - from).min(15)];
        (low <= across && high > across && along[0] <= along[1]).then_some(Part { along, up: [b.low[1], b.high[1]] })
    }
}

/// From one place to another, both of them in it.
struct Part {
    along: [i32; 2],
    /// In light's count.
    up: [i32; 2],
}

/// Where light may be another after some changes: a box, both corners in it. (Heights in light's count.)
#[derive(Clone, Copy)]
pub(super) struct Reach {
    low: [i32; 3],
    high: [i32; 3],
}

impl Reach {
    fn join(&mut self, o: &Reach) {
        for i in 0..3 {
            (self.low[i], self.high[i]) = (self.low[i].min(o.low[i]), self.high[i].max(o.high[i]));
        }
    }

    fn chunks(&self) -> impl Iterator<Item = ChunkPos> {
        let [x, z] = [0, 2].map(|i| self.low[i] >> 4..=self.high[i] >> 4);
        z.flat_map(move |z| x.clone().map(move |x| ChunkPos { x, z }))
    }
}

/// The borders light has to go across when both sides are there, each with where it may be another then.
#[derive(Default)]
pub(super) struct Owed {
    any: AtomicBool,
    borders: Mutex<FxHashMap<Border, Reach>>,
}

impl Owed {
    /// Whether something waits for a chunk.
    pub fn to(&self, pos: ChunkPos) -> bool {
        self.any.load(Ordering::Acquire) && {
            let all = self.borders.lock();
            Border::all(pos).iter().any(|b| all.contains_key(b))
        }
    }

    fn take(&self, b: Border) -> Option<Reach> {
        let mut all = self.borders.lock();
        let reach = all.remove(&b);
        self.any.store(!all.is_empty(), Ordering::Release);
        reach
    }
}

/// How far the light of changed blocks goes into chunks that are not there, if it does. The blocks (x, height, z) come
/// column by column, upwards; `chunk` has the chunks.
pub(super) fn beyond<'a>(cells: &[(i32, i32, i32)], sky: bool, chunk: impl Fn(ChunkPos) -> Option<&'a Chunk>) -> Vec<(ChunkPos, Reach)> {
    let mut out: Vec<(ChunkPos, Reach)> = Vec::new();
    // The last one, and how far down the sky shines from it.
    let mut last = ((i32::MIN, 0, 0), 0);
    for &(x, y, z) in cells {
        let own = ChunkPos::of_block(x, z);
        let near = |v: i32| v - FAR >> 4..=v + FAR >> 4;
        let away = near(z).flat_map(|z| near(x).map(move |x| ChunkPos { x, z })).filter(|&p| p != own && chunk(p).is_none());
        let mut down = y;
        for (i, p) in away.enumerate() {
            if i == 0 && sky && let Some(c) = chunk(own) {
                while down > 0 && c.block(x & 15, down - 1, z & 15).is_none_or(|s| opacity(s) == 0) {
                    down -= 1;
                    if (x, down, z) == last.0 {
                        down = last.1;
                        break;
                    }
                }
                last = ((x, y, z), down);
            }
            let r = Reach { low: [x - FAR, down - FAR, z - FAR], high: [x + FAR, y + FAR, z + FAR] };
            match out.iter_mut().find(|o| o.0 == p) {
                Some(o) => o.1.join(&r),
                None => out.push((p, r)),
            }
        }
    }
    out
}

impl World {
    /// Light has changed there while a chunk was away.
    pub(super) fn owe_light(&self, due: &Due, to: ChunkPos, r: &Reach) {
        {
            let mut all = self.owed.borders.lock();
            for b in Border::all(to) {
                if b.part(r).is_some() {
                    all.entry(b).and_modify(|o| o.join(r)).or_insert(*r);
                    self.owed.any.store(true, Ordering::Release);
                }
            }
        }
        // (It may have come at this very moment.)
        if self.look_in(to).is_some() {
            due.came(to);
        }
    }

    /// A chunk has come: light goes across its borders where it had to wait for that, as soon as the chunk on the other
    /// side is there too.
    pub(super) fn settle_light(&self, due: &Due, pos: ChunkPos) {
        let lys = self.dim.light_ly();
        for b in Border::all(pos) {
            let sides = [b.of, b.beyond()];
            // (Who puts a chunk in asks for the list: nobody looks for a chunk and holds that.)
            if sides.iter().any(|&p| self.look_in(p).is_none()) {
                continue;
            }
            let Some(reach) = self.owed.take(b) else { continue };
            let Some(part) = b.part(&reach) else { continue };
            let (low, high) = (part.up[0].max(lys.start), part.up[1].min(lys.end - 1));
            for (p, across) in sides.into_iter().zip([15, 0]) {
                due.anew(p, (part.along[0]..=part.along[1]).flat_map(|i| {
                    let (x, z) = if b.east { (across, i) } else { (i, across) };
                    (low..=high).map(move |y| cell(x, y, z))
                }));
            }
            // (Others that were there then may have gone meanwhile.)
            reach.chunks().filter(|&p| self.look_in(p).is_none()).for_each(|p| self.owe_light(due, p, &reach));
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
        assert!(!w.owed.borders.lock().contains_key(&Border { of: ChunkPos { x: 0, z: 0 }, east: true }), "that is done");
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
}
