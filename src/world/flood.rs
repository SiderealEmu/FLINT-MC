//! The flood fill under the light engine.
//!
//! Light moves to the six neighbours of a block, so nearly all of its steps stay inside one
//! section of 16 by 16 by 16 blocks. `Flood` works on whole sections: it looks one up when light
//! first comes to it, keeps a copy of its levels at hand and writes back those it changed. A
//! step looks at the neighbour's level first, and at what the neighbour is made of only if its
//! level is low enough to matter.

use super::chunk::{Blocks, Chunk, Light};
use super::light::{self, DOWN, LightView, UP};
use crate::data::blocks::registry;
use std::ops::Range;

/// The six neighbours by the face light leaves through (vanilla's Direction order), in the
/// order they are looked at.
pub const DIRS: [usize; 6] = [5, 4, UP, DOWN, 3, 2];

/// What a state takes from light that goes into it.
const TAKES: u8 = 15;
/// Its shape covers a face, or a part of one.
const SHAPED: u8 = 16;

/// `TAKES` and `SHAPED` of every state.
fn marks() -> &'static [u8] {
    static M: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    M.get_or_init(|| (0..registry().state_count()).map(|s| light::opacity(s as u16).min(15) | if light::shaped(s as u16) { SHAPED } else { 0 }).collect())
}

type Levels = [u8; 2048];

#[inline]
fn level(a: &Levels, i: usize) -> u8 {
    a[i >> 1] >> ((i & 1) * 4) & 15
}

#[derive(Clone, Copy)]
enum Look {
    /// Light has not come here yet.
    Not,
    /// There is no chunk.
    Wall,
    At,
}

#[derive(Clone, Copy)]
struct Sec<'a> {
    look: Look,
    dirty: bool,
    /// Which of `levels` are this section's.
    levels: u16,
    blocks: &'a Blocks,
}

static AIR: Blocks = Blocks::Single(crate::data::generated::AIR);

/// A place: the section (its layer times 9 plus the chunk's slot), and the block in it.
#[derive(Clone, Copy, PartialEq)]
pub struct At {
    sec: u32,
    i: u32,
}

pub struct Flood<'a, V: ?Sized> {
    v: &'a V,
    sky: bool,
    /// The lowest layer of sections light may come to.
    low: usize,
    secs: Vec<Sec<'a>>,
    marks: &'static [u8],
    of: Buffers,
}

/// What a flood fills, kept from one to the next.
#[derive(Default)]
pub struct Buffers {
    /// The levels of the sections light came to.
    levels: Vec<Levels>,
    /// Places whose light goes on to their neighbours, by its level: from the brightest down,
    /// each place gets its light once, however many sources there are.
    spread: [Vec<u32>; 16],
    /// Places put out and how bright they were: what they lit goes out too.
    out: Vec<u32>,
}

impl Buffers {
    pub const fn new() -> Buffers {
        Buffers { levels: Vec::new(), spread: [const { Vec::new() }; 16], out: Vec::new() }
    }
}

/// The levels a flood came to, and which of them it changed: of which chunk (its slot) and
/// layer, and where they are.
pub struct Changed {
    these: Vec<(usize, usize, usize)>,
    of: Buffers,
}

#[inline]
fn entry(at: At, level: u8) -> u32 {
    at.sec << 16 | at.i << 4 | level as u32
}

#[inline]
fn of_entry(e: u32) -> (At, u8) {
    (At { sec: e >> 16, i: e >> 4 & 0xfff }, (e & 15) as u8)
}

impl<'a, V: LightView + ?Sized> Flood<'a, V> {
    /// For sky light or block light between two heights (`ly`).
    pub fn new(v: &'a V, sky: bool, lys: Range<i32>, of: Buffers) -> Self {
        let all = v.lys();
        let (low, high) = (lys.start.max(all.start) as usize >> 4, (lys.end.min(all.end) as usize).div_ceil(16));
        let sec = Sec { look: Look::Not, dirty: false, levels: 0, blocks: &AIR };
        Flood { v, sky, low, secs: vec![sec; high.saturating_sub(low) * 9], marks: marks(), of }
    }

    /// The place of a block, if it is in reach.
    #[inline]
    pub fn at(&mut self, x: i32, ly: i32, z: i32) -> Option<At> {
        let (x0, z0) = self.v.corner();
        let (dx, dz) = (x - x0 + 16, z - z0 + 16);
        let layer = (ly >> 4) - self.low as i32;
        if !(0..48).contains(&dx) || !(0..48).contains(&dz) || layer < 0 || layer as usize * 9 >= self.secs.len() {
            return None;
        }
        let at = At { sec: (layer * 9 + (dz >> 4) * 3 + (dx >> 4)) as u32, i: ((ly & 15) << 8 | (dz & 15) << 4 | dx & 15) as u32 };
        self.enter(at.sec).then_some(at)
    }

    /// Looks a section up the first time. False: there is no chunk.
    #[inline]
    fn enter(&mut self, sec: u32) -> bool {
        match self.secs[sec as usize].look {
            Look::At => true,
            Look::Wall => false,
            Look::Not => self.look_up(sec as usize),
        }
    }

    #[cold]
    fn look_up(&mut self, sec: usize) -> bool {
        let Some(c) = self.v.chunk(sec % 9) else {
            self.secs[sec].look = Look::Wall;
            return false;
        };
        let li = sec / 9 + self.low;
        let blocks = li.checked_sub(1).and_then(|i| c.sections.get(i)).map_or(&AIR, |s| &s.blocks);
        self.secs[sec] = Sec { look: Look::At, dirty: false, levels: self.of.levels.len() as u16, blocks };
        self.of.levels.push(match levels_of(c, self.sky, li) {
            Light::Uniform(v) => [v << 4 | v; 2048],
            Light::Array(a) => **a,
        });
        true
    }

    #[inline]
    pub fn level(&self, at: At) -> u8 {
        level(&self.of.levels[self.secs[at.sec as usize].levels as usize], at.i as usize)
    }

    #[inline]
    pub fn state(&self, at: At) -> u16 {
        self.secs[at.sec as usize].blocks.get(at.i as usize)
    }

    #[inline]
    pub fn set(&mut self, at: At, v: u8) {
        let sec = &mut self.secs[at.sec as usize];
        sec.dirty = true;
        let b = &mut self.of.levels[sec.levels as usize][at.i as usize >> 1];
        let sh = (at.i & 1) * 4;
        *b = *b & !(15 << sh) | v << sh;
    }

    /// The light of a place goes on from there (`go`).
    #[inline]
    pub fn spread_from(&mut self, at: At) {
        let l = self.level(at);
        if l > 1 {
            self.of.spread[l as usize].push(entry(at, l));
        }
    }

    /// Takes the light away at a place. What came from there goes with it (`follow`).
    pub fn put_out(&mut self, at: At) {
        let l = self.level(at);
        if l > 0 {
            self.set(at, 0);
            self.of.out.push(entry(at, l));
        }
    }

    /// The neighbour of a place on face `d`, if light may come to it.
    #[inline(always)]
    fn next(&mut self, At { sec, i }: At, d: usize) -> Option<At> {
        let (inside, i, next) = match d {
            5 => (i & 15 != 15, i.wrapping_add(1), (i.wrapping_sub(15), sec + 1, sec % 3 != 2)),
            4 => (i & 15 != 0, i.wrapping_sub(1), (i + 15, sec.wrapping_sub(1), sec % 3 != 0)),
            3 => (i & 0xf0 != 0xf0, i + 16, (i.wrapping_sub(0xf0), sec + 3, sec % 9 < 6)),
            2 => (i & 0xf0 != 0, i.wrapping_sub(16), (i + 0xf0, sec.wrapping_sub(3), sec % 9 >= 3)),
            UP => (i < 0xf00, i + 0x100, (i.wrapping_sub(0xf00), sec + 9, sec as usize + 9 < self.secs.len())),
            _ => (i >= 0x100, i.wrapping_sub(0x100), (i + 0xf00, sec.wrapping_sub(9), sec >= 9)),
        };
        if inside {
            return Some(At { sec, i });
        }
        let (i, sec, is) = next;
        (is && self.enter(sec)).then_some(At { sec, i })
    }

    /// The place next to this one on face `d`, if light may come to it.
    pub fn neighbour(&mut self, at: At, d: usize) -> Option<At> {
        self.next(at, d)
    }

    /// Lets all light spread that is to.
    pub fn go(&mut self) {
        for lvl in (2..16u8).rev() {
            while let Some(e) = self.of.spread[lvl as usize].pop() {
                let (at, _) = of_entry(e);
                // (Darker: it was put out after all. Brighter: it had its turn as that.)
                if self.level(at) != lvl {
                    continue;
                }
                for d in DIRS {
                    let Some(to) = self.next(at, d) else { continue };
                    // (Most neighbours are as bright already, whatever stands there.)
                    let there = self.level(to);
                    if there + 1 >= lvl {
                        continue;
                    }
                    let state = self.state(to);
                    let mark = self.marks[state as usize];
                    let l = lvl.saturating_sub((mark & TAKES).max(1));
                    if l <= there {
                        continue;
                    }
                    let from = self.state(at);
                    if (mark | self.marks[from as usize]) & SHAPED != 0 && light::shape_occludes(from, state, d) {
                        continue;
                    }
                    self.set(to, l);
                    if l > 1 {
                        self.of.spread[l as usize].push(entry(to, l));
                    }
                }
            }
        }
    }

    /// Puts out everything that may have had its light from what was put out. What lights the
    /// hole again from around it spreads with the next `go`.
    pub fn follow(&mut self) {
        while let Some(e) = self.of.out.pop() {
            let (at, lvl) = of_entry(e);
            for d in DIRS {
                let Some(to) = self.next(at, d) else { continue };
                let there = self.level(to);
                if there == 0 {
                    continue;
                }
                if there >= lvl {
                    self.spread_from(to);
                    continue;
                }
                // (What shines by itself goes on doing so.)
                let own = if self.sky { 0 } else { light::emission(self.state(to)) };
                self.set(to, own);
                self.of.out.push(entry(to, there));
                self.spread_from(to);
            }
        }
    }

    pub fn changed(self) -> Changed {
        let these = self.secs.iter().enumerate().filter(|(_, s)| s.dirty).map(|(i, s)| (i % 9, i / 9 + self.low, s.levels as usize)).collect();
        Changed { these, of: self.of }
    }
}

impl Changed {
    /// Writes them back, and gives back what the next flood can use.
    pub fn write<V: LightView + ?Sized>(self, v: &mut V, sky: bool) -> Buffers {
        let Changed { these, mut of } = self;
        for (slot, li, at) in these {
            let levels = &of.levels[at];
            // (Light that went and came back leaves the chunk as it was.)
            let same = v.chunk(slot).is_none_or(|c| match levels_of(c, sky, li) {
                Light::Uniform(v) => *levels == [v << 4 | v; 2048],
                Light::Array(a) => *levels == **a,
            });
            if same {
                continue;
            }
            let c = v.chunk_mut(slot);
            match if sky { &mut c.sky[li] } else { &mut c.block_light[li] } {
                Light::Array(a) => **a = *levels,
                l => *l = Light::Array(Box::new(*levels)),
            }
        }
        of.levels.clear();
        of
    }
}

pub fn levels_of(c: &Chunk, sky: bool, li: usize) -> &Light {
    if sky { &c.sky[li] } else { &c.block_light[li] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::generated as ids;
    use crate::world::chunk::flat_template;
    use crate::world::light::{Queues, blocks_changed, emission, opacity, relight_borders, relight_chunk_standalone, shape_occludes, sky_source};

    /// Three by three chunks (perhaps not all there) around the origin.
    #[derive(Clone)]
    struct Nine(Vec<Option<Chunk>>);

    impl LightView for Nine {
        fn chunk(&self, slot: usize) -> Option<&Chunk> {
            self.0[slot].as_ref()
        }
        fn chunk_mut(&mut self, slot: usize) -> &mut Chunk {
            self.0[slot].as_mut().unwrap()
        }
        fn corner(&self) -> (i32, i32) {
            (0, 0)
        }
        fn column_top(&self, x: i32, z: i32) -> i32 {
            self.chunk(self.slot(x, z).unwrap()).map_or(0, |c| c.column_top(x & 15, z & 15))
        }
    }

    impl Nine {
        fn set(&mut self, x: i32, ly: i32, z: i32, s: u16) {
            let slot = self.slot(x, z).unwrap();
            if let Some(c) = &mut self.0[slot] {
                c.set(x & 15, ly - 16, z & 15, s);
            }
        }

        /// What the light ought to be, by its rules alone: every place as bright as itself or
        /// its brightest neighbour makes it.
        fn plain(&self, sky: bool) -> Vec<u8> {
            let lys = self.lys();
            let at = |x: i32, y: i32, z: i32| (((y - lys.start) * 48 + z + 16) * 48 + x + 16) as usize;
            let mut l = vec![0u8; lys.len() * 48 * 48];
            let mut q = std::collections::VecDeque::new();
            for z in -16..32 {
                for x in -16..32 {
                    if self.chunk(self.slot(x, z).unwrap()).is_none() {
                        continue;
                    }
                    let from = sky_source(self, x, z);
                    for y in lys.clone() {
                        let v = if sky { if y >= from { 15 } else { 0 } } else { emission(self.block(x, y, z).unwrap()) };
                        if v > 0 {
                            l[at(x, y, z)] = v;
                            q.push_back((x, y, z));
                        }
                    }
                }
            }
            while let Some((x, y, z)) = q.pop_front() {
                let v = l[at(x, y, z)];
                for (dx, dy, dz, d) in [(1, 0, 0, 5), (-1, 0, 0, 4), (0, 1, 0, UP), (0, -1, 0, DOWN), (0, 0, 1, 3), (0, 0, -1, 2)] {
                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                    let Some(s) = lys.contains(&ny).then(|| self.block(nx, ny, nz)).flatten() else { continue };
                    let nl = v.saturating_sub(opacity(s).max(1));
                    if nl > l[at(nx, ny, nz)] && !shape_occludes(self.block(x, y, z).unwrap(), s, d) {
                        l[at(nx, ny, nz)] = nl;
                        q.push_back((nx, ny, nz));
                    }
                }
            }
            l
        }

        /// Checks the light of these chunks.
        fn check(&self, slots: &[usize], when: &str) {
            for sky in [true, false] {
                let want = self.plain(sky);
                let lys = self.lys();
                for &slot in slots {
                    let Some(c) = self.chunk(slot) else { continue };
                    for y in lys.clone() {
                        for i in 0..256usize {
                            let (x, z) = (slot % 3 * 16 + (i & 15), slot / 3 * 16 + (i >> 4));
                            let is = levels_of(c, sky, y as usize >> 4).get((y as usize & 15) << 8 | i);
                            assert_eq!(is, want[((y - lys.start) as usize * 48 + z) * 48 + x], "{when}: sky {sky}, {x} {y} {z}");
                        }
                    }
                }
            }
        }
    }

    fn dice(seed: u64) -> impl FnMut(i32) -> i32 {
        let mut s = seed;
        move |n| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) % n as u64) as i32
        }
    }

    fn blocks() -> Vec<u16> {
        let st = |name: &str, props: &[(&str, &str)]| registry().state(name, |p| props.iter().find(|(k, _)| *k == p).map(|(_, v)| *v)).unwrap();
        vec![
            ids::AIR,
            ids::AIR,
            ids::AIR,
            st("stone", &[]),
            st("glass", &[]),
            st("torch", &[]),
            st("glowstone", &[]),
            st("redstone_lamp", &[("lit", "true")]),
            st("redstone_lamp", &[("lit", "false")]),
            st("oak_leaves", &[]),
            st("water", &[]),
            st("stone_slab", &[("type", "top")]),
            st("stone_slab", &[("type", "bottom")]),
            st("oak_stairs", &[("half", "bottom"), ("facing", "east")]),
            st("oak_stairs", &[("half", "top"), ("facing", "north")]),
            st("lava", &[]),
        ]
    }

    /// Land with holes, roofs and lamps from ly 16 to 58, over the flat ground.
    fn land(seed: u64, missing: Option<usize>) -> Nine {
        let mut roll = dice(seed);
        let kinds = blocks();
        let mut n = Nine((0..9).map(|i| (Some(i) != missing).then(flat_template)).collect());
        for _ in 0..60 {
            let (x, y, z) = (roll(48) - 16, 16 + roll(31), roll(48) - 16);
            let (w, h, d) = [(1 + roll(14), 1, 1 + roll(14)), (1, 1 + roll(12), 1 + roll(9)), (1 + roll(3), 1 + roll(3), 1 + roll(3))][roll(3) as usize];
            let s = kinds[roll(kinds.len() as i32) as usize];
            for x in x..(x + w).min(32) {
                for z in z..(z + d).min(32) {
                    for y in y..y + h {
                        n.set(x, y, z, s);
                    }
                }
            }
        }
        n
    }

    #[test]
    fn new_land_is_lit_by_the_rules() {
        for (seed, missing) in [(1, None), (2, None), (3, None), (4, None)] {
            let mut n = land(seed, missing);
            for c in n.0.iter_mut().flatten() {
                relight_chunk_standalone(c);
            }
            relight_borders(&mut n);
            n.check(&(0..9).collect::<Vec<_>>(), &format!("land {seed}"));
        }
    }

    #[test]
    fn changed_blocks_are_lit_by_the_rules() {
        let kinds = blocks();
        for (seed, missing) in [(11, None), (12, None), (13, Some(5)), (14, Some(0))] {
            let mut n = land(seed, missing);
            for c in n.0.iter_mut().flatten() {
                relight_chunk_standalone(c);
            }
            relight_borders(&mut n);
            let mut roll = dice(seed);
            let (mut changed, mut q) = (Vec::new(), Queues::default());
            for step in 0..360 {
                // Now and then far above everything, and often at a border of the chunk.
                let mut side = || [roll(16), 0, 15][roll(3) as usize];
                let (x, z) = (side(), side());
                let y = if roll(12) == 0 { 60 + roll(80) } else { 16 + roll(32) };
                n.set(x, y, z, kinds[roll(kinds.len() as i32) as usize]);
                changed.push((x, y, z));
                // One by one at first, then more and more together.
                if roll(1 + step / 30) == 0 || step % 30 == 29 {
                    changed.sort_by_key(|&(x, y, z)| (z, x, y));
                    changed.dedup();
                    blocks_changed(&mut n, &changed, &mut q);
                    changed.clear();
                }
                if step % 30 == 29 {
                    n.check(&(0..9).collect::<Vec<_>>(), &format!("land {seed}, step {step}"));
                }
            }
        }
    }
}
