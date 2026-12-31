//! Block light and sky light.
//!
//! Classic flood-fill engine: light moves to the six neighbours losing `max(1, opacity)`
//! per step; sky light additionally travels straight down at full strength through
//! columns of fully transparent blocks. Changes are applied incrementally with a
//! removal pass followed by a re-propagation pass, so a block edit touches only the cells
//! whose light actually changes (`flood.rs` does the filling), and any number of edits are lit together (`blocks_changed`;
//! when is in due.rs). Coordinates here use `ly`, the y offset from the bottom
//! of the stored light (one section below the lowest a chunk has room for, `world::min_y`).

use super::chunk::{Blocks, Chunk, Light};
use super::dim::Dim;
use super::flood::{Buffers, Flood, levels_of};
use crate::data::blocks::registry;
use crate::data::generated as ids;
use crate::memory::Kept;
use std::ops::Range;

/// The chunks the engine works on: one, or a rectangle of the world's.
pub trait LightView {
    /// A chunk by its slot (from west to east, then from north to south), if it is there.
    fn chunk(&self, slot: usize) -> Option<&Chunk>;
    /// The same to change its light. (Only for a slot with a chunk.)
    fn chunk_mut(&mut self, slot: usize) -> &mut Chunk;
    /// Section `li` of its sky or block light is another now, or went out and came back in the same places: who
    /// works that out without all the chunks around (a client) may find less.
    fn relit(&mut self, _slot: usize, _sky: bool, _li: usize) {}
    /// The lowest x and z.
    fn origin(&self) -> (i32, i32);
    /// How many chunks from west to east and from north to south.
    fn size(&self) -> (usize, usize) {
        (3, 3)
    }
    fn dim(&self) -> Dim;
    /// First `ly` above which the column is known to be all air.
    fn column_top(&self, x: i32, z: i32) -> i32;

    /// Whether the dimension has sky light (the Nether has none: it stays 0).
    fn has_sky(&self) -> bool {
        self.dim().has_skylight()
    }
    /// Where the dimension has light: its build range and a section more below and above.
    fn lys(&self) -> Range<i32> {
        self.dim().light_ly()
    }
    /// The slot of the chunk a block is in, if that is one of them.
    #[inline]
    fn slot(&self, x: i32, z: i32) -> Option<usize> {
        let ((x0, z0), (wide, deep)) = (self.origin(), self.size());
        let (cx, cz) = ((x - x0 >> 4) as usize, (z - z0 >> 4) as usize);
        (cx < wide && cz < deep).then(|| cz * wide + cx)
    }
    /// Block at absolute x/z; `None` if that chunk is not available.
    #[inline]
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16> {
        let c = self.chunk(self.slot(x, z)?)?;
        // One look for the section and for whether there is one.
        let y = ly - 16;
        Some(c.sections.get((y >> 4) as usize).map_or(ids::AIR, |s| s.blocks.get((((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize)))
    }
    /// Light at absolute x/z (0 where there is no chunk).
    #[inline]
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8 {
        self.slot(x, z).and_then(|s| self.chunk(s)).map_or(0, |c| levels_of(c, sky, (ly >> 4) as usize).get((((ly & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize))
    }
}

#[inline]
pub fn opacity(s: u16) -> u8 {
    registry().info(s).dampening
}
#[inline]
pub fn emission(s: u16) -> u8 {
    registry().info(s).emission
}

/// What is where a chunk has no section.
static NONE: Blocks = Blocks::one(ids::AIR);

// Faces, in vanilla's Direction order.
pub const DOWN: usize = 0;
pub const UP: usize = 1;

/// The faces vanilla's light engine sees on each block state (`LightEngine.getOcclusionShape`),
/// from src/assets/light_faces.bin (tools/extractor/LightDump.java): per state and face 0 when
/// light passes freely, 1 when the face is covered whole, 2 + i for partial face i, with a
/// table saying which pairs of partial faces close the gap together.
struct Faces {
    face: Vec<[u16; 6]>,
    partial: usize,
    pairs: Vec<u8>,
}

fn faces() -> &'static Faces {
    static F: std::sync::OnceLock<Faces> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../assets/light_faces.bin");
        let mut out = Vec::new();
        assert!(crate::net::deflate::inflate(false, RAW, &mut out, 1 << 20), "light_faces.bin");
        let u16_at = |o: usize| u16::from_le_bytes([out[o], out[o + 1]]);
        let u32_at = |o: usize| u32::from_le_bytes(out[o..o + 4].try_into().unwrap()) as usize;
        let n = u32_at(0);
        let mut face: Vec<[u16; 6]> = (0..n).map(|i| std::array::from_fn(|d| u16_at(4 + i * 12 + d * 2))).collect();
        let o = 4 + n * 12;
        let partial = u32_at(o);
        let pairs = out[o + 4..o + 4 + partial * partial.div_ceil(8)].to_vec();
        // Blocks plugins add have the faces of the block they have the form of.
        registry().extend_forms(&mut face);
        Faces { face, partial, pairs }
    })
}

/// Vanilla `LightEngine.shapeOccludes`: whether light moving from a block in `from` to its
/// neighbour on face `dir` is stopped by the two blocks' shapes (a bottom slab's or a snow
/// layer's underside, the back of stairs).
#[inline]
pub fn shape_occludes(from: u16, to: u16, dir: usize) -> bool {
    let f = faces();
    let (a, b) = (f.face[from as usize][dir], f.face[to as usize][dir ^ 1]);
    if a == 1 || b == 1 {
        return true;
    }
    if a == 0 || b == 0 {
        return false;
    }
    let (i, j) = ((a - 2) as usize, (b - 2) as usize);
    f.pairs[i * f.partial.div_ceil(8) + (j >> 3)] >> (j & 7) & 1 != 0
}

/// Whether two states cover the same of each face.
pub fn same_faces(a: u16, b: u16) -> bool {
    let f = &faces().face;
    f[a as usize] == f[b as usize]
}

/// Whether a state covers a face, or a part of one.
pub fn shaped(s: u16) -> bool {
    faces().face[s as usize].iter().any(|&f| f != 0)
}

/// Whether sky light falls on from `above` into `below` undiminished (vanilla
/// `ChunkSkyLightSources.isEdgeOccluded`, negated).
#[inline]
fn passes_sky(above: u16, below: u16) -> bool {
    registry().info(below).dampening == 0 && !shape_occludes(above, below, DOWN)
}

/// Lowest `ly` that receives undiminished sky light.
pub fn sky_source<V: LightView + ?Sized>(v: &V, x: i32, z: i32) -> i32 {
    // Above the column's top there is only air.
    let lys = v.lys();
    let mut ly = v.column_top(x, z).min(lys.end);
    let mut above = ids::AIR;
    while ly > lys.start {
        match v.block(x, ly - 1, z) {
            Some(s) if passes_sky(above, s) => {
                above = s;
                ly -= 1;
            }
            _ => break,
        }
    }
    ly
}

/// The same of all columns of a chunk (z times 16 plus x).
fn sky_sources(c: &Chunk) -> [i32; 256] {
    let lys = c.lys();
    let top = c.column_top(0, 0).min(lys.end);
    let mut src = [top; 256];
    // The columns the sky is still open over, and the last block it fell through in each.
    let mut open: Vec<u8> = (0..=255).collect();
    let mut above = [ids::AIR; 256];
    let mut room = [0; 320];
    let mut ly = top;
    while !open.is_empty() {
        // What the light falls into at the bottom of the world lets it out below, whatever its
        // lower side is like (`findLowestSourceY` looks at pairs of blocks). Only what is
        // placed there later is looked at with the void below it (`sky_source`).
        if ly <= lys.start + 16 {
            open.iter().for_each(|&i| src[i as usize] = lys.start);
            break;
        }
        ly -= 1;
        let blocks = usize::try_from(ly - 16 >> 4).ok().and_then(|si| c.sections.get(si)).map_or(&NONE, |s| &s.blocks);
        let mut one = 0;
        let (layer, states) = blocks.layer((ly & 15) as usize, &mut room, &mut one);
        open.retain(|&i| {
            let i = i as usize;
            let s = states[layer[i] as usize];
            let falls = (s == ids::AIR && above[i] == ids::AIR) || passes_sky(above[i], s);
            if falls {
                (src[i], above[i]) = (ly, s);
            }
            falls
        });
    }
    src
}

/// What lighting changed blocks takes, kept from one time to the next.
#[derive(Default)]
pub struct Queues {
    flood: Buffers,
    /// The columns with changed blocks: x, z, where the open sky ended and where it does now.
    columns: Vec<(i32, i32, i32, i32)>,
}

/// Whether no block light is near, between two heights.
fn dark<V: LightView + ?Sized>(v: &V, lys: &Range<i32>) -> bool {
    let all = v.lys();
    let layers = lys.start.max(all.start) >> 4..(lys.end.min(all.end) + 15) >> 4;
    (0..v.size().0 * v.size().1).filter_map(|slot| v.chunk(slot)).all(|c| layers.clone().all(|li| levels_of(c, false, li as usize).uniform() == Some(0)))
}

/// Update light after the blocks at `cells` (x, `ly`, z) changed, all of them in one go. They
/// come column by column. Blocks elsewhere may have changed too without having been lit yet:
/// they are when their turn comes.
pub fn blocks_changed<V: LightView + ?Sized>(v: &mut V, cells: &[(i32, i32, i32)], q: &mut Queues) {
    let (Some(low), Some(high)) = (cells.iter().map(|c| c.1).min(), cells.iter().map(|c| c.1).max()) else { return };
    // Block light. (It goes no further than 15 blocks, and where it was dark before a change it
    // still is, unless something shines there now.)
    let lys = low - 16..high + 17;
    if !dark(v, &lys) || cells.iter().any(|&(x, y, z)| v.block(x, y, z).is_some_and(|s| emission(s) > 0)) {
        let mut f = Flood::new(&*v, false, lys, std::mem::take(&mut q.flood));
        for &(x, y, z) in cells {
            if let Some(at) = f.at(x, y, z) {
                f.put_out(at);
            }
        }
        f.follow();
        for &(x, y, z) in cells {
            if let Some(at) = f.at(x, y, z) {
                let e = emission(f.state(at));
                if e > f.level(at) {
                    f.set(at, e);
                }
                f.open(at);
            }
        }
        f.go();
        q.flood = f.changed().write(v, false);
    }
    if !v.has_sky() {
        return;
    }

    // Sky light. Under the open sky it is 15, and nowhere else: the light there still says
    // where the sky ended before.
    let lys = v.lys();
    q.columns.clear();
    let (mut low, mut high) = (low, high);
    for &(x, _, z) in cells {
        if q.columns.last().is_some_and(|c| (c.0, c.1) == (x, z)) {
            continue;
        }
        let new = sky_source(v, x, z);
        let mut old = new;
        while old > lys.start && v.light(true, x, old - 1, z) == 15 {
            old -= 1;
        }
        if old == new {
            while old < lys.end && v.light(true, x, old, z) < 15 {
                old += 1;
            }
        }
        (low, high) = (low.min(old).min(new), high.max(old).max(new));
        q.columns.push((x, z, old, new));
    }
    let mut f = Flood::new(&*v, true, low - 16..high + 17, std::mem::take(&mut q.flood));
    for &(x, z, old, new) in &q.columns {
        for y in old..new {
            if let Some(at) = f.at(x, y, z) {
                f.put_out(at);
            }
        }
    }
    for &(x, y, z) in cells {
        if let Some(at) = f.at(x, y, z) {
            f.put_out(at);
        }
    }
    f.follow();
    for &(x, z, old, new) in &q.columns {
        for y in new..old {
            if let Some(at) = f.at(x, y, z) {
                f.set(at, 15);
                f.spread_from(at);
            }
        }
    }
    let mut of = q.columns.iter();
    let mut column = (i32::MIN, 0, 0, 0);
    for &(x, y, z) in cells {
        if (column.0, column.1) != (x, z) {
            column = *of.next().expect("each has a column");
        }
        if y < column.3 {
            if let Some(at) = f.at(x, y, z) {
                f.open(at);
            }
        } else if let Some(at) = f.at(x, y, z)
            && f.level(at) < 15
        {
            // (Under the open sky nothing around makes it any brighter.)
            f.set(at, 15);
            f.spread_from(at);
        }
    }
    f.go();
    q.flood = f.changed().write(v, true);
}

// ---------------------------------------------------------------- single chunk

impl LightView for Chunk {
    fn chunk(&self, slot: usize) -> Option<&Chunk> {
        (slot == 0).then_some(self)
    }
    fn chunk_mut(&mut self, _slot: usize) -> &mut Chunk {
        self
    }
    fn origin(&self) -> (i32, i32) {
        (0, 0)
    }
    fn size(&self) -> (usize, usize) {
        (1, 1)
    }
    fn dim(&self) -> Dim {
        self.dim
    }
    fn column_top(&self, _x: i32, _z: i32) -> i32 {
        self.highest_non_empty_section().map_or_else(|| self.dim.light_ly().start, |s| (s as i32 + 2) * 16)
    }
}

/// Compute all light of a chunk from scratch, ignoring its neighbours.
#[inline(never)]
pub fn relight_chunk_standalone(c: &mut Chunk) {
    for li in 0..c.sky.len() {
        c.sky[li] = Light::one(0);
        c.block_light[li] = Light::one(0);
    }
    let mut buffers = BUFFERS.take().unwrap_or_default();
    if c.dim.has_skylight() {
        buffers = sky_light_standalone(c, buffers);
    }
    BUFFERS.put(block_light_standalone(c, buffers));
    for l in c.sky.iter_mut().chain(c.block_light.iter_mut()) {
        l.normalize();
    }
}

fn sky_light_standalone(c: &mut Chunk, buffers: Buffers) -> Buffers {
    let lys = c.lys();
    let src = sky_sources(c);
    let (low, high) = (src.iter().copied().min().unwrap_or(0), src.iter().copied().max().unwrap_or(0));
    for li in 0..c.sky.len() {
        let y0 = li as i32 * 16;
        c.sky[li] = if y0 >= high {
            Light::one(15)
        } else if y0 + 16 <= low {
            Light::one(0)
        } else {
            let mut levels = [0; 2048];
            for (y, layer) in (y0..).zip(levels.as_chunks_mut::<128>().0) {
                for (two, src) in layer.iter_mut().zip(src.as_chunks::<2>().0) {
                    *two = (y >= src[0]) as u8 * 15 | (y >= src[1]) as u8 * 240;
                }
            }
            Light::array(levels)
        };
    }
    let mut f = Flood::new(&*c, true, lys.clone(), buffers);
    for z in 0..16i32 {
        for x in 0..16i32 {
            let s = src[(z * 16 + x) as usize];
            let mut hi = s;
            for (nx, nz) in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                if (0..16).contains(&nx) && (0..16).contains(&nz) {
                    hi = hi.max(src[(nz * 16 + nx) as usize]);
                }
            }
            for y in s..=hi.min(lys.end - 1) {
                if let Some(at) = f.at(x, y, z) {
                    f.spread_from(at);
                }
            }
        }
    }
    f.go();
    f.changed().write(c, true)
}

fn block_light_standalone(c: &mut Chunk, buffers: Buffers) -> Buffers {
    let mut f = Flood::new(&*c, false, c.lys(), buffers);
    for (si, s) in c.sections.iter().enumerate() {
        if !s.blocks.may_have(|s| emission(s) > 0) {
            continue;
        }
        for i in 0..4096i32 {
            let e = emission(s.blocks.get(i as usize));
            if e > 0
                && let Some(at) = f.at(i & 15, (si as i32 + 1) * 16 + (i >> 8), i >> 4 & 15)
            {
                f.set(at, e);
                f.spread_from(at);
            }
        }
    }
    f.go();
    f.changed().write(c, false)
}

/// Of sixteen levels each, in four bits: a bit for each `a` that is brighter than its `b` by
/// more than one level.
#[inline]
fn brighter_by_two(a: u64, b: u64) -> u64 {
    // Every other one, in eight bits: the highest stays if nothing had to be borrowed from it.
    const LOW: u64 = 0x0f0f_0f0f_0f0f_0f0f;
    let of = |a: u64, b: u64| ((a & LOW | 0x8080_8080_8080_8080) - ((b & LOW) + 0x0202_0202_0202_0202)) >> 7 & 0x0101_0101_0101_0101;
    of(a, b) | of(a >> 4, b >> 4) << 4
}

/// Finish the light of the centre chunk of a 3x3 area whose chunks each hold their
/// standalone light (`relight_chunk_standalone`): light flows across every border inside
/// the area. Light only travels 15 blocks, so the centre ends up exactly as if the whole
/// world had been lit; the neighbours only gain light, never more than their true value.
#[inline(never)]
pub fn relight_borders<V: LightView + ?Sized>(v: &mut V) {
    let lys = v.lys();
    let (x0, z0) = v.origin();
    for sky in [true, false] {
        if sky && !v.has_sky() {
            continue;
        }
        let mut f = Flood::new(&*v, sky, lys.clone(), BUFFERS.take().unwrap_or_default());
        // Each pair of chunks side by side. Within a chunk light has gone where it goes. It
        // crosses over where the other side is darker by more than the step takes.
        for slot in 0..9 {
            for (other, east) in [(slot + 1, true), (slot + 3, false)] {
                if (east && slot % 3 == 2) || (!east && slot >= 6) {
                    continue;
                }
                let (Some(a), Some(b)) = (v.chunk(slot), v.chunk(other)) else { continue };
                let (cx, cz) = (x0 + slot as i32 % 3 * 16, z0 + slot as i32 / 3 * 16);
                for li in lys.start >> 4..lys.end >> 4 {
                    let (la, lb) = (levels_of(a, sky, li as usize), levels_of(b, sky, li as usize));
                    // (Deep down and high up it is all dark or all bright.)
                    if let (Some(a), Some(b)) = (la.uniform(), lb.uniform())
                        && a.abs_diff(b) <= 1
                    {
                        continue;
                    }
                    for y in 0..16 {
                        let (a, b) = (la.edge(y as usize, if east { 5 } else { 3 }), lb.edge(y as usize, if east { 4 } else { 2 }));
                        if a == b {
                            continue;
                        }
                        // (The last of one chunk's rows, or the first of the other's.)
                        for (brighter, near) in [(brighter_by_two(a, b), 15), (brighter_by_two(b, a), 16)] {
                            let mut left = brighter;
                            while left != 0 {
                                let t = left.trailing_zeros() as i32 / 4;
                                left &= left - 1;
                                let (x, z) = if east { (cx + near, cz + t) } else { (cx + t, cz + near) };
                                if let Some(at) = f.at(x, li * 16 + y, z) {
                                    f.spread_from(at);
                                }
                            }
                        }
                    }
                }
            }
        }
        f.go();
        BUFFERS.put(f.changed().write(v, sky));
    }
}

/// They grow large with every chunk, so they are kept from one to the next.
static BUFFERS: Kept<Buffers> = Kept::new();

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::flat_template;

    fn edit(c: &mut Chunk, x: i32, ly: i32, z: i32, s: u16) {
        c.set(x, ly - 16, z, s);
        blocks_changed(c, &[(x, ly, z)], &mut Queues::default());
    }

    fn sky(c: &Chunk, x: i32, ly: i32, z: i32) -> u8 {
        c.light(true, x, ly, z)
    }

    /// A chunk-wide layer of one block at `ly` 24 over the flat ground (grass at 19).
    fn layer_of(s: u16) -> Chunk {
        let mut c = flat_template();
        for x in 0..16 {
            for z in 0..16 {
                c.set(x, 24 - 16, z, s);
            }
        }
        relight_chunk_standalone(&mut c);
        c
    }

    #[test]
    fn brighter_levels_are_found() {
        for (a, b) in (0..16u64).flat_map(|a| (0..16).map(move |b| (a, b))) {
            for i in 0..16 {
                // (Among others that would borrow the most and the least.)
                for (x, y) in [(0, 15), (15, 0), (7, 6)] {
                    let of = |v: u64, other: u64| (0..16).fold(0, |all, j| all | (if j == i { v } else { other }) << (j * 4));
                    let want = (0..16).fold(0, |all, j| all | ((if j == i { a > b + 1 } else { x > y + 1 }) as u64) << (j * 4));
                    assert_eq!(brighter_by_two(of(a, x), of(b, y)), want, "{a} and {b} at {i}, {x} and {y} around");
                }
            }
        }
    }

    #[test]
    fn the_open_sky_ends_where_it_does_in_each_column() {
        let r = registry();
        let mut rng = fastrand::Rng::with_seed(3);
        let kinds: Vec<u16> = ["stone", "glass", "oak_leaves", "stone_slab", "oak_stairs", "snow", "water", "torch"].iter().map(|n| r.state(n, |_| None).unwrap()).collect();
        for round in 0..12 {
            let mut c = if round == 0 { Chunk::empty(0) } else { flat_template() };
            for _ in 0..round * 60 {
                c.set(rng.i32(0..16), rng.i32(0..70), rng.i32(0..16), kinds[rng.usize(..kinds.len())]);
            }
            let all = sky_sources(&c);
            (0..256).for_each(|i| assert_eq!(all[i as usize], sky_source(&c, i & 15, i >> 4), "round {round}, column {i}"));
        }
        // At the bottom of the world: vanilla 26.4.1 lights the void under a slab in land that is
        // made so, and not under a slab somebody puts there.
        let slab = r.state("stone_slab", |p| (p == "type").then_some("bottom")).unwrap();
        let bottom = Chunk::empty(0).lys().start + 16;
        let mut c = Chunk::empty(0);
        c.set(4, bottom - 16, 4, slab);
        relight_chunk_standalone(&mut c);
        assert_eq!((sky(&c, 4, bottom, 4), sky(&c, 4, bottom - 1, 4), sky(&c, 4, bottom - 16, 4)), (15, 15, 15));
        let mut c = Chunk::empty(0);
        relight_chunk_standalone(&mut c);
        edit(&mut c, 4, bottom, 4, slab);
        assert_eq!((sky(&c, 4, bottom, 4), sky(&c, 4, bottom - 1, 4), sky(&c, 4, bottom - 16, 4)), (15, 14, 14));
    }

    #[test]
    fn covered_faces_stop_sky_light() {
        // Vanilla 26.4.1 on a superflat layer of each: sky light 0 under snow layers, slabs and
        // stairs (they cover a face whole), 15 under a chest (its shape is not used for light).
        let r = registry();
        let st = |name: &str, props: &[(&str, &str)]| r.state(name, |p| props.iter().find(|(k, _)| *k == p).map(|(_, v)| *v)).unwrap();
        for (what, s, below) in [
            ("snow layer", st("snow", &[("layers", "1")]), 0),
            ("bottom slab", st("stone_slab", &[("type", "bottom")]), 0),
            ("top slab", st("stone_slab", &[("type", "top")]), 0),
            ("bottom stairs", st("oak_stairs", &[("half", "bottom")]), 0),
            ("top stairs", st("oak_stairs", &[("half", "top")]), 0),
            ("chest", st("chest", &[]), 15),
            ("glass", r.state("glass", |_| None).unwrap(), 15),
        ] {
            let c = layer_of(s);
            assert_eq!(sky(&c, 5, 25, 5), 15, "{what}: above");
            assert_eq!(sky(&c, 5, 23, 5), below, "{what}: just below");
            assert_eq!(sky(&c, 5, 20, 5), below, "{what}: on the ground");
        }
        // The layer itself: light falls into a bottom slab and a snow layer, not into a top slab.
        assert_eq!(sky(&layer_of(st("stone_slab", &[("type", "bottom")])), 5, 24, 5), 15);
        assert_eq!(sky(&layer_of(st("snow", &[("layers", "1")])), 5, 24, 5), 15);
        assert_eq!(sky(&layer_of(st("stone_slab", &[("type", "top")])), 5, 24, 5), 0);
    }

    #[test]
    fn light_goes_round_covered_faces() {
        let r = registry();
        let slab = r.state("stone_slab", |p| (p == "type").then_some("bottom")).unwrap();
        let mut c = layer_of(slab);
        edit(&mut c, 8, 24, 8, ids::AIR);
        assert_eq!(sky(&c, 8, 20, 8), 15, "straight down the hole");
        assert_eq!(sky(&c, 9, 23, 8), 14, "one step aside under the slabs");
        assert_eq!(sky(&c, 11, 23, 8), 12);
        assert_eq!(sky(&c, 9, 24, 8), 15, "the slab itself is open to the sky");
        // Light inside a slab does not leak down through its floor either: a torch on top of
        // the slabs lights the slab cell, not the room below it.
        let torch = r.state("torch", |_| None).unwrap();
        let mut c = layer_of(slab);
        edit(&mut c, 3, 25, 3, torch);
        assert_eq!(c.light(false, 3, 24, 3), 13);
        assert_eq!(c.light(false, 3, 23, 3), 0);
        let mut full = c.clone();
        relight_chunk_standalone(&mut full);
        for li in 0..c.sky.len() {
            for i in 0..4096 {
                assert_eq!(c.block_light[li].get(i), full.block_light[li].get(i), "block li {li} i {i}");
                assert_eq!(c.sky[li].get(i), full.sky[li].get(i), "sky li {li} i {i}");
            }
        }
    }

    #[test]
    fn partial_faces_close_together() {
        // Stairs show their tall back on the side they face, and their steps (the lower half,
        // or the upper half on upside-down stairs) on the other.
        let r = registry();
        let st = |f: &str, h: &str| r.state("oak_stairs", |p| match p {
            "facing" => Some(f),
            "half" => Some(h),
            _ => None,
        }).unwrap();
        assert!(shape_occludes(st("east", "bottom"), ids::AIR, 5), "the back of a stair is covered whole");
        assert!(!shape_occludes(st("west", "bottom"), ids::AIR, 5), "the steps side alone is not");
        // A lower half and an upper half meeting on one face close it between them (vanilla
        // Shapes.faceShapeOccludes joins both faces); two lower halves do not.
        assert!(shape_occludes(st("west", "bottom"), st("east", "top"), 5));
        assert!(!shape_occludes(st("west", "bottom"), st("east", "bottom"), 5));
        assert!(shape_occludes(st("north", "bottom"), ids::AIR, DOWN));
        assert!(!shape_occludes(ids::AIR, st("north", "bottom"), DOWN), "the top of a bottom stair is partly open");
        assert!(shape_occludes(ids::AIR, st("north", "top"), DOWN), "a top stair's upper face is whole");
    }

    #[test]
    fn incremental_matches_full_relight() {
        let r = registry();
        let torch = r.state("torch", |_| None).unwrap();
        let mut c = flat_template();
        // Roof over a room, a torch inside, then knock a hole in the roof.
        for x in 2..12 {
            for z in 2..12 {
                edit(&mut c, x, 26, z, ids::STONE);
            }
        }
        edit(&mut c, 6, 20, 6, torch);
        edit(&mut c, 7, 26, 7, ids::AIR);
        edit(&mut c, 3, 26, 3, ids::AIR);
        edit(&mut c, 3, 26, 3, ids::STONE);
        let mut full = c.clone();
        relight_chunk_standalone(&mut full);
        for li in 0..c.sky.len() {
            for i in 0..4096 {
                assert_eq!(c.sky[li].get(i), full.sky[li].get(i), "sky li {li} i {i}");
                assert_eq!(c.block_light[li].get(i), full.block_light[li].get(i), "block li {li} i {i}");
            }
        }
        assert_eq!(c.block_light[1].get((4 << 8) | (6 << 4) | 6), 14);
        assert_eq!(c.sky[1].get((5 << 8) | (2 << 4) | 4), 14); // one step in from open sky
        assert_eq!(c.sky[1].get((5 << 8) | (5 << 4) | 5), 11); // 4 steps from the sky shaft at 7,7
    }
}
