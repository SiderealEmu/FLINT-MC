//! Block light and sky light.
//!
//! Classic flood-fill engine: light moves to the six neighbours losing `max(1, opacity)`
//! per step; sky light additionally travels straight down at full strength through
//! columns of fully transparent blocks. Changes are applied incrementally with a
//! removal pass followed by a re-propagation pass, so a block edit touches only the cells
//! whose light actually changes. Coordinates here use `ly`, the y offset from the bottom
//! of the stored light (one section below the lowest a chunk has room for, `world::min_y`).

use super::chunk::{Chunk, Light};
use crate::data::blocks::registry;
use crate::data::generated as ids;
use std::collections::VecDeque;
use std::ops::Range;

/// Light-level storage the engine works on (one chunk, or a 3x3 area of the world).
pub trait LightView {
    /// Block at absolute x/z; `None` if that chunk is not available.
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16>;
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8;
    fn set_light(&mut self, sky: bool, x: i32, ly: i32, z: i32, v: u8);
    /// First `ly` above which the column is known to be all air.
    fn column_top(&self, x: i32, z: i32) -> i32;
    /// Whether the dimension has sky light (the Nether has none: it stays 0).
    fn has_sky(&self) -> bool;
    /// Where the dimension has light: its build range and a section more below and above.
    fn lys(&self) -> Range<i32>;
}

#[inline]
pub fn opacity(s: u16) -> u8 {
    registry().info(s).dampening
}
#[inline]
pub fn emission(s: u16) -> u8 {
    registry().info(s).emission
}

// Faces, in vanilla's Direction order.
pub const DOWN: usize = 0;
pub const UP: usize = 1;

/// The faces vanilla's light engine sees on each block state (`LightEngine.getOcclusionShape`),
/// from assets/light_faces.bin (tools/extractor/LightDump.java): per state and face 0 when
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
        static RAW: &[u8] = include_bytes!("../../assets/light_faces.bin");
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

/// The six neighbours, each with the face light leaves by.
const DIRS: [(i32, i32, i32, usize); 6] = [(1, 0, 0, 5), (-1, 0, 0, 4), (0, 1, 0, UP), (0, -1, 0, DOWN), (0, 0, 1, 3), (0, 0, -1, 2)];

fn propagate<V: LightView + ?Sized>(v: &mut V, sky: bool, q: &mut VecDeque<(i32, i32, i32)>) {
    let lys = v.lys();
    while let Some((x, y, z)) = q.pop_front() {
        let lvl = v.light(sky, x, y, z);
        if lvl <= 1 {
            continue;
        }
        let mut from = None;
        for (dx, dy, dz, d) in DIRS {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !lys.contains(&ny) {
                continue;
            }
            let Some(s) = v.block(nx, ny, nz) else { continue };
            let nl = lvl.saturating_sub(opacity(s).max(1));
            if nl > v.light(sky, nx, ny, nz) {
                let f = *from.get_or_insert_with(|| v.block(x, y, z).unwrap_or(ids::AIR));
                if shape_occludes(f, s, d) {
                    continue;
                }
                v.set_light(sky, nx, ny, nz, nl);
                q.push_back((nx, ny, nz));
            }
        }
    }
}

fn remove<V: LightView + ?Sized>(v: &mut V, sky: bool, rem: &mut VecDeque<(i32, i32, i32, u8)>, prop: &mut VecDeque<(i32, i32, i32)>) {
    let lys = v.lys();
    while let Some((x, y, z, lvl)) = rem.pop_front() {
        for (dx, dy, dz, _) in DIRS {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !lys.contains(&ny) {
                continue;
            }
            let Some(s) = v.block(nx, ny, nz) else { continue };
            let nl = v.light(sky, nx, ny, nz);
            if nl == 0 {
                continue;
            }
            if nl < lvl {
                v.set_light(sky, nx, ny, nz, 0);
                rem.push_back((nx, ny, nz, nl));
                if !sky {
                    let e = emission(s);
                    if e > 0 {
                        v.set_light(false, nx, ny, nz, e);
                        prop.push_back((nx, ny, nz));
                    }
                }
            } else {
                prop.push_back((nx, ny, nz));
            }
        }
    }
}

/// Update light after the block at (x, ly, z) changed. `old_src`/`new_src` are the
/// column's sky sources before and after the change.
pub fn on_block_changed<V: LightView + ?Sized>(v: &mut V, x: i32, ly: i32, z: i32, old_src: i32, new_src: i32) {
    let Some(state) = v.block(x, ly, z) else { return };
    let lys = v.lys();
    let mut rem = VecDeque::new();
    let mut prop = VecDeque::new();

    // Block light.
    let old = v.light(false, x, ly, z);
    if old > 0 {
        v.set_light(false, x, ly, z, 0);
        rem.push_back((x, ly, z, old));
    }
    remove(v, false, &mut rem, &mut prop);
    let e = emission(state);
    if e > v.light(false, x, ly, z) {
        v.set_light(false, x, ly, z, e);
    }
    prop.push_back((x, ly, z));
    for (dx, dy, dz, _) in DIRS {
        if lys.contains(&(ly + dy)) && v.light(false, x + dx, ly + dy, z + dz) > 1 {
            prop.push_back((x + dx, ly + dy, z + dz));
        }
    }
    propagate(v, false, &mut prop);
    if !v.has_sky() {
        return;
    }

    // Sky light: cells that lost direct sky, then the changed cell itself.
    for y in old_src..new_src {
        let l = v.light(true, x, y, z);
        if l > 0 {
            v.set_light(true, x, y, z, 0);
            rem.push_back((x, y, z, l));
        }
    }
    let old = v.light(true, x, ly, z);
    if old > 0 {
        v.set_light(true, x, ly, z, 0);
        rem.push_back((x, ly, z, old));
    }
    remove(v, true, &mut rem, &mut prop);
    for y in new_src..old_src.max(new_src) {
        v.set_light(true, x, y, z, 15);
        prop.push_back((x, y, z));
    }
    if ly >= new_src {
        v.set_light(true, x, ly, z, 15);
    }
    prop.push_back((x, ly, z));
    for (dx, dy, dz, _) in DIRS {
        if lys.contains(&(ly + dy)) && v.light(true, x + dx, ly + dy, z + dz) > 1 {
            prop.push_back((x + dx, ly + dy, z + dz));
        }
    }
    propagate(v, true, &mut prop);
}

// ---------------------------------------------------------------- single chunk

impl LightView for Chunk {
    fn block(&self, x: i32, ly: i32, z: i32) -> Option<u16> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return None;
        }
        // One look for the section and for whether there is one (this is what light does most).
        let y = ly - 16;
        Some(self.sections.get((y >> 4) as usize).map_or(ids::AIR, |s| s.blocks.get((((y & 15) << 8) | (z << 4) | x) as usize)))
    }
    fn light(&self, sky: bool, x: i32, ly: i32, z: i32) -> u8 {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return 0;
        }
        let l = if sky { &self.sky } else { &self.block_light };
        l[(ly >> 4) as usize].get((((ly & 15) << 8) | (z << 4) | x) as usize)
    }
    fn set_light(&mut self, sky: bool, x: i32, ly: i32, z: i32, v: u8) {
        let l = if sky { &mut self.sky } else { &mut self.block_light };
        l[(ly >> 4) as usize].set((((ly & 15) << 8) | (z << 4) | x) as usize, v);
    }
    fn column_top(&self, _x: i32, _z: i32) -> i32 {
        self.highest_non_empty_section().map_or_else(|| self.dim.light_ly().start, |s| (s as i32 + 2) * 16)
    }
    fn has_sky(&self) -> bool {
        self.dim.has_skylight()
    }
    fn lys(&self) -> Range<i32> {
        self.dim.light_ly()
    }
}

/// Compute all light of a chunk from scratch, ignoring its neighbours.
pub fn relight_chunk_standalone(c: &mut Chunk) {
    let top = c.column_top(0, 0);
    let sky = c.dim.has_skylight();
    for li in 0..c.sky.len() {
        c.sky[li] = Light::Uniform(if sky && li as i32 * 16 >= top { 15 } else { 0 });
        c.block_light[li] = Light::Uniform(0);
    }
    let v = c;
    let mut q = VecDeque::new();
    if sky {
        sky_light_standalone(v, top, &mut q);
    }
    block_light_standalone(v, &mut q);
}

fn sky_light_standalone(v: &mut Chunk, top: i32, q: &mut VecDeque<(i32, i32, i32)>) {
    let mut src = [0i32; 256];
    let lys = v.lys();
    for z in 0..16 {
        for x in 0..16 {
            let s = sky_source(&*v, x, z);
            src[(z * 16 + x) as usize] = s;
            for y in s..top {
                v.set_light(true, x, y, z, 15);
            }
        }
    }
    for z in 0..16i32 {
        for x in 0..16i32 {
            let s = src[(z * 16 + x) as usize];
            let mut hi = s;
            for (dx, _, dz, _) in DIRS {
                let (nx, nz) = (x + dx, z + dz);
                if (0..16).contains(&nx) && (0..16).contains(&nz) {
                    hi = hi.max(src[(nz * 16 + nx) as usize]);
                }
            }
            for y in s..=hi.min(lys.end - 1) {
                q.push_back((x, y, z));
            }
        }
    }
    propagate(&mut *v, true, q);
}

fn block_light_standalone(v: &mut Chunk, q: &mut VecDeque<(i32, i32, i32)>) {
    let r = registry();
    for si in 0..v.sections.len() {
        let (pal, _) = v.sections[si].blocks.compact();
        if pal.iter().all(|&s| r.info(s).emission == 0) {
            continue;
        }
        for i in 0..4096i32 {
            let (x, y, z) = (i & 15, i >> 8, (i >> 4) & 15);
            let e = emission(v.sections[si].blocks.get(i as usize));
            if e > 0 {
                let ly = (si as i32 + 1) * 16 + y;
                v.set_light(false, x, ly, z, e);
                q.push_back((x, ly, z));
            }
        }
    }
    propagate(&mut *v, false, q);
    for l in v.sky.iter_mut().chain(v.block_light.iter_mut()) {
        l.normalize();
    }
}

/// Finish the light of the centre chunk of a 3x3 area whose chunks each hold their
/// standalone light (`relight_chunk_standalone`): light flows across every border inside
/// the area. Light only travels 15 blocks, so the centre ends up exactly as if the whole
/// world had been lit; the neighbours only gain light, never more than their true value.
pub fn relight_borders<V: LightView + ?Sized>(v: &mut V, cx: i32, cz: i32) {
    let (x0, z0) = ((cx - 1) * 16, (cz - 1) * 16);
    let lys = v.lys();
    for sky in [true, false] {
        if sky && !v.has_sky() {
            continue;
        }
        let mut q = BORDER_QUEUE.take();
        for b in [16, 32] {
            for t in 0..48 {
                // Each pair of columns facing each other across a border. Above both
                // columns' tops everything is open sky on both sides, so nothing changes.
                for (ax, az, bx, bz) in [(x0 + b - 1, z0 + t, x0 + b, z0 + t), (x0 + t, z0 + b - 1, x0 + t, z0 + b)] {
                    let top = if sky { v.column_top(ax, az).max(v.column_top(bx, bz)).min(lys.end) } else { lys.end };
                    for ly in lys.start..top {
                        for (x, z) in [(ax, az), (bx, bz)] {
                            if v.light(sky, x, ly, z) > 1 {
                                q.push_back((x, ly, z));
                            }
                        }
                    }
                }
            }
        }
        propagate(v, sky, &mut q);
        BORDER_QUEUE.set(q);
    }
}

thread_local! {
    /// Grows large with every chunk, so it is kept from one to the next.
    static BORDER_QUEUE: std::cell::Cell<VecDeque<(i32, i32, i32)>> = const { std::cell::Cell::new(VecDeque::new()) };
}

/// This thread will not light chunks for a while.
pub fn drop_buffers() {
    BORDER_QUEUE.take();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::flat_template;

    fn edit(c: &mut Chunk, x: i32, ly: i32, z: i32, s: u16) {
        let old = sky_source(c, x, z);
        c.set(x, ly - 16, z, s);
        let new = sky_source(c, x, z);
        on_block_changed(c, x, ly, z, old, new);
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
