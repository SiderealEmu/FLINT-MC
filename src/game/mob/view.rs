//! Reading the world from mob code: chunk snapshots taken once per tick, so block, light
//! and collision lookups take no locks.

use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::game::collide::{self, Who};
use crate::game::physics::{Aabb, Whole};
use super::blocks::PathType;
use super::{notes, path};
use crate::world::border::Edges;
use crate::world::chunk::Chunk;
use crate::world::walks::Walks;
use crate::world::{ChunkPos, World};
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// Read access to blocks for mobs. Unloaded chunks read as air and are reported by `loaded`.
pub trait BlockView {
    fn block(&self, x: i32, y: i32, z: i32) -> u16;
    /// What `f` says of a block. It may be asked about others too: `Chunk::tell`.
    fn tell(&self, x: i32, y: i32, z: i32, f: &dyn Fn(u16) -> bool) -> bool {
        f(self.block(x, y, z))
    }
    fn loaded(&self, x: i32, z: i32) -> bool;
    /// (sky light, block light) at a position.
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8);
    /// Height of the first block above the column's top match of a heightmap
    /// (0 world surface, 1 motion blocking, 2 motion blocking no leaves, 3 ocean floor).
    fn height(&self, kind: usize, x: i32, z: i32) -> i32;
    /// Biome registry index at a block (plains in views without biomes).
    fn biome(&self, _x: i32, _y: i32, _z: i32) -> u8 {
        0
    }
    /// Calls `f` with the box of every open shulker box (`World::lids`).
    fn lids(&self, _f: &mut dyn FnMut(Aabb)) {}
    /// Calls `f` with the boxes of the blocks around `area` that pistons are moving, and where
    /// they will be (`World::movers`).
    fn movers(&self, _area: &Aabb, _f: &mut dyn FnMut([i32; 3], Aabb)) {}
    /// Whether a block in the box (corners included) may pass the test: false only when
    /// none does. Chunks answer from their sections' palettes, without reading blocks.
    fn may_have(&self, _min: [i32; 3], _max: [i32; 3], _f: &dyn Fn(u16) -> bool) -> bool {
        true
    }
    /// From which height on there is nothing but air over the columns between two (x and z, both
    /// included), if the view knows.
    fn above_all(&self, _min: [i32; 2], _max: [i32; 2]) -> Option<i32> {
        None
    }
    /// The world's border (none in views without one).
    fn border(&self) -> Edges {
        Edges::NONE
    }
    /// Whether a piece of one of these structures (places in the structure registry) holds the
    /// block (never in views without structures).
    fn structure_piece_at(&self, _p: [i32; 3], _defs: &[usize]) -> bool {
        false
    }
    /// For how many ticks players have been near the chunk (`getInhabitedTime`).
    fn inhabited(&self, _x: i32, _z: i32) -> i64 {
        0
    }
    /// `WalkNodeEvaluator.getPathTypeStatic`: what a place is to a mob on foot.
    fn walk_type(&self, x: i32, y: i32, z: i32, min_y: i32) -> PathType {
        path::walk_type_of(self, x, y, z, min_y)
    }
    /// `WalkNodeEvaluator.checkNeighbourBlocks`: what the blocks around a place make of it, if
    /// one of them burns, hurts or is wet.
    fn danger_around(&self, x: i32, y: i32, z: i32) -> Option<PathType> {
        path::danger_around_of(self, x, y, z)
    }
}

/// Heightmap indices (as chunks store them).
pub const HM_WORLD_SURFACE: usize = 0;
pub const HM_MOTION_BLOCKING: usize = 1;
pub const HM_MOTION_BLOCKING_NO_LEAVES: usize = 2;
pub const HM_OCEAN_FLOOR: usize = 3;

/// Chunk snapshots for one tick.
pub struct Region<'w> {
    world: &'w World,
    chunks: RefCell<rustc_hash::FxHashMap<(i32, i32), Option<Rc<Seen>>>>,
    /// The chunk read last of every other row and column, so that what walks along the border
    /// of two or four finds them all here.
    last: [RefCell<Option<Last>>; 4],
}

type Last = ((i32, i32), Option<Rc<Seen>>);

struct Seen {
    chunk: Arc<Chunk>,
    /// The one to read light from, if that was still due when the other was looked up.
    lit: OnceCell<Arc<Chunk>>,
    /// What path finding knows of its places (`World::walks`), once some mob looks for a way.
    walks: OnceCell<Option<Arc<Walks>>>,
}

impl<'w> Region<'w> {
    pub fn new(world: &'w World) -> Self {
        Region { world, chunks: RefCell::new(Default::default()), last: [const { RefCell::new(None) }; 4] }
    }

    #[inline]
    fn last(&self, cx: i32, cz: i32) -> &RefCell<Option<Last>> {
        &self.last[((cx & 1) << 1 | cz & 1) as usize]
    }

    #[inline]
    fn seen<R>(&self, cx: i32, cz: i32, f: impl FnOnce(Option<&Seen>) -> R) -> R {
        {
            let last = self.last(cx, cz).borrow();
            if let Some((k, c)) = last.as_ref() {
                if *k == (cx, cz) {
                    return f(c.as_deref());
                }
            }
        }
        let c = self.look_up(cx, cz);
        let r = f(c.as_deref());
        *self.last(cx, cz).borrow_mut() = Some(((cx, cz), c));
        r
    }

    fn look_up(&self, cx: i32, cz: i32) -> Option<Rc<Seen>> {
        let load = || {
            let pos = ChunkPos { x: cx, z: cz };
            // (Whoever thinks ahead has to be told of light that changes later as of a block.)
            let (chunk, lit) = if notes::taking() { (self.world.chunk_if_loaded(pos)?, true) } else { self.world.blocks_if_loaded(pos)? };
            let known = if lit { OnceCell::from(chunk.clone()) } else { OnceCell::new() };
            Some(Rc::new(Seen { chunk, lit: known, walks: OnceCell::new() }))
        };
        let seen = self.chunks.borrow_mut().entry((cx, cz)).or_insert_with(load).clone();
        // (`last` answers for the rest of a mob's turn: `another`.)
        notes::chunk(cx, cz, seen.is_some());
        seen
    }

    /// What `walks` keeps of a place goes by the blocks around it, also those of the next chunk.
    #[inline]
    fn note_around(&self, x: i32, z: i32) {
        if notes::taking() && ((x & 15) % 15 == 0 || (z & 15) % 15 == 0) {
            for cx in (x - 1) >> 4..=(x + 1) >> 4 {
                for cz in (z - 1) >> 4..=(z + 1) >> 4 {
                    self.seen(cx, cz, |_| ());
                }
            }
        }
    }

    /// Another mob is thought ahead: what it reads has to be noted for it.
    pub fn another(&self) {
        self.last.iter().for_each(|l| *l.borrow_mut() = None);
    }

    #[inline]
    fn with<R>(&self, cx: i32, cz: i32, f: impl FnOnce(Option<&Chunk>) -> R) -> R {
        self.seen(cx, cz, |s| f(s.map(|s| &*s.chunk)))
    }

    /// Calls `f` with the answers path finding keeps of the chunk of a place, and how high the
    /// place is above the world's floor; None outside the world and in chunks not loaded.
    #[inline]
    fn walks<R>(&self, x: i32, y: i32, z: i32, f: impl FnOnce(&Walks, i32) -> R) -> Option<R> {
        let up = y - self.world.dim.min_y();
        if !(0..self.world.dim.height()).contains(&up) {
            return None;
        }
        let (cx, cz) = (x >> 4, z >> 4);
        self.seen(cx, cz, |s| s?.walks.get_or_init(|| self.world.walks(ChunkPos { x: cx, z: cz })).as_ref().map(|w| f(w, up)))
    }

    /// Keep an answer about a place for the next searches, if the chunks it was read from are
    /// still what the world has.
    fn keep(&self, x: i32, y: i32, z: i32, bits: u8) {
        self.walks(x, y, z, |w, up| w.put(x, up, z, bits));
        let same = |cx, cz| self.seen(cx, cz, |s| s.is_some_and(|s| self.world.is_now(ChunkPos { x: cx, z: cz }, &s.chunk)));
        if !((x - 1) >> 4..=(x + 1) >> 4).all(|cx| ((z - 1) >> 4..=(z + 1) >> 4).all(|cz| same(cx, cz))) {
            self.world.forget_walk(x, y, z);
        }
    }

    /// Forget everything: blocks anywhere may have changed.
    pub fn forget(&self) {
        self.chunks.borrow_mut().clear();
        self.another();
    }

    /// Forget a chunk's snapshot (after a mob changed a block in it).
    pub fn invalidate(&self, x: i32, z: i32) {
        let k = (x >> 4, z >> 4);
        self.chunks.borrow_mut().remove(&k);
        let mut last = self.last(k.0, k.1).borrow_mut();
        if last.as_ref().is_some_and(|(lk, _)| *lk == k) {
            *last = None;
        }
    }

    pub fn world(&self) -> &'w World {
        self.world
    }

    /// Whether a lid or something a piston moves is in the way in `area`.
    pub fn moves_in(&self, area: &Aabb) -> bool {
        has_collision_but_for_blocks(self, &Who::NONE, area)
    }
}

impl BlockView for Region<'_> {
    #[inline]
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..crate::world::height()).contains(&(y - crate::world::min_y())) {
            return ids::AIR;
        }
        self.with(x >> 4, z >> 4, |c| c.map_or(ids::AIR, |c| c.at(x, y, z)))
    }
    fn tell(&self, x: i32, y: i32, z: i32, f: &dyn Fn(u16) -> bool) -> bool {
        self.with(x >> 4, z >> 4, |c| c.map_or_else(|| f(ids::AIR), |c| c.tell(x, y, z, f)))
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        self.with(x >> 4, z >> 4, |c| c.is_some())
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let ly = y - crate::world::min_y() + 16;
        let lys = self.world.dim.light_ly();
        if ly < lys.start {
            return (0, 0);
        }
        if ly >= lys.end {
            return (if self.world.dim.has_skylight() { 15 } else { 0 }, 0);
        }
        let (cx, cz) = (x >> 4, z >> 4);
        self.seen(cx, cz, |s| {
            let Some(s) = s else { return (0, 0) };
            let c = s.lit.get_or_init(|| self.world.chunk_if_loaded(ChunkPos { x: cx, z: cz }).unwrap_or_else(|| s.chunk.clone()));
            let i = (((ly & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize;
            (c.sky[(ly >> 4) as usize].get(i), c.block_light[(ly >> 4) as usize].get(i))
        })
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        self.with(x >> 4, z >> 4, |c| c.map_or(self.world.dim.min_y(), |c| c.top(kind, x, z)))
    }
    fn biome(&self, x: i32, y: i32, z: i32) -> u8 {
        self.with(x >> 4, z >> 4, |c| c.map_or(0, |c| c.biome(x, y, z)))
    }
    fn lids(&self, f: &mut dyn FnMut(Aabb)) {
        self.world.each_lid(|min, max| f(Aabb { min, max }));
    }
    fn movers(&self, area: &Aabb, f: &mut dyn FnMut([i32; 3], Aabb)) {
        self.world.moved_near(area.min, area.max, |p, min, max| f(p, Aabb { min, max }));
    }
    fn may_have(&self, min: [i32; 3], max: [i32; 3], f: &dyn Fn(u16) -> bool) -> bool {
        let low = crate::world::min_y();
        let (y0, y1) = ((min[1] - low).max(0) >> 4, (max[1] - low).min(crate::world::height() - 1) >> 4);
        (min[0] >> 4..=max[0] >> 4).any(|cx| {
            (min[2] >> 4..=max[2] >> 4).any(|cz| self.with(cx, cz, |c| c.is_some_and(|c| (y0..=y1).any(|s| c.sections[s as usize].blocks.may_have(f)))))
        })
    }
    fn above_all(&self, min: [i32; 2], max: [i32; 2]) -> Option<i32> {
        (min[0]..=max[0]).flat_map(|x| (min[1]..=max[1]).map(move |z| (x, z))).map(|(x, z)| self.height(HM_WORLD_SURFACE, x, z)).max()
    }
    fn border(&self) -> Edges {
        self.world.border()
    }
    fn structure_piece_at(&self, p: [i32; 3], defs: &[usize]) -> bool {
        // (It may have to load the chunk.)
        notes::spoil();
        self.world.structure_piece_at(p, |d| defs.contains(&d))
    }
    fn inhabited(&self, x: i32, z: i32) -> i64 {
        self.world.inhabited(ChunkPos::of_block(x, z))
    }
    // The two answers kept of a place: the walk type in the low five bits, the danger around
    // in the high three, each one more than its number.
    fn walk_type(&self, x: i32, y: i32, z: i32, min_y: i32) -> PathType {
        let known = self.walks(x, y, z, |w, up| w.get(x, up, z) & 31);
        if let Some(t @ 1..) = known {
            self.note_around(x, z);
            return PathType::from_u8(t - 1);
        }
        let t = path::walk_type_of(self, x, y, z, min_y);
        if known.is_some() {
            self.keep(x, y, z, t as u8 + 1);
        }
        t
    }
    fn danger_around(&self, x: i32, y: i32, z: i32) -> Option<PathType> {
        let known = self.walks(x, y, z, |w, up| w.get(x, up, z) >> 5);
        if let Some(d @ 1..) = known {
            self.note_around(x, z);
            return path::DANGERS[d as usize - 1];
        }
        let d = path::danger_around_of(self, x, y, z);
        if known.is_some() {
            let n = path::DANGERS.iter().position(|&o| o == d).unwrap();
            self.keep(x, y, z, (n as u8 + 1) << 5);
        }
        d
    }
}

/// Collision boxes of the blocks a box touches, for nobody in particular.
#[cfg(test)]
pub fn block_boxes<V: BlockView + ?Sized>(v: &V, area: &Aabb, out: &mut Vec<Aabb>) {
    block_boxes_for(v, &Who::NONE, area, out)
}

/// The blocks whose shapes may reach into a box: the first, and those behind the last. (A fence
/// reaches into the block above.)
pub fn cells_of(area: &Aabb) -> ([i32; 3], [i32; 3]) {
    let lo = area.min.map(|c| c.below());
    ([lo[0], lo[1].saturating_sub(1), lo[2]], area.max.map(|c| c.above()))
}

/// Whether somebody is so large, or goes so far in a tick, that empty parts of the world are
/// better passed over as a whole.
pub fn is_vast(lo: [i32; 3], hi: [i32; 3]) -> bool {
    (0..3).map(|a| (hi[a] as i64 - lo[a] as i64).max(0)).fold(1i64, i64::saturating_mul) > 8192
}

/// Calls `f` with the corners of what is to be looked at of the blocks from `lo` to before `hi`,
/// until it says no: all of them at once, or if they are many, section by section of the chunks
/// what is not all air. Whether it wanted them all.
#[inline]
pub fn in_parts<V: BlockView + ?Sized>(v: &V, lo: [i32; 3], hi: [i32; 3], mut f: impl FnMut([i32; 3], [i32; 3]) -> bool) -> bool {
    if is_vast(lo, hi) { filled_parts(v, lo, hi, &mut f) } else { f(lo, hi) }
}

/// (Who goes thousands of chunks in a tick meets nothing: vanilla would look at them for hours.)
#[cold]
fn filled_parts<V: BlockView + ?Sized>(v: &V, lo: [i32; 3], hi: [i32; 3], f: &mut dyn FnMut([i32; 3], [i32; 3]) -> bool) -> bool {
    let low = crate::world::min_y();
    let (y0, y1) = (lo[1].max(low), hi[1].min(low + crate::world::height()));
    let chunks = |a: usize| (lo[a] >> 4, (hi[a] - 1) >> 4);
    let ((cx0, cx1), (cz0, cz1)) = (chunks(0), chunks(2));
    if y0 >= y1 || (cx1 as i64 - cx0 as i64 + 1) * (cz1 as i64 - cz0 as i64 + 1) > 1 << 16 {
        return true;
    }
    let filled = |s: u16| !registry().info(s).has(flag::AIR);
    (cx0..=cx1).flat_map(|cx| (cz0..=cz1).map(move |cz| (cx, cz))).all(|(cx, cz)| {
        let (x, z) = (cx << 4, cz << 4);
        (y0 >> 4..=(y1 - 1) >> 4).map(|s| s << 4).all(|y| {
            let from = [lo[0].max(x), y0.max(y), lo[2].max(z)];
            let to = [hi[0].min(x + 16), y1.min(y + 16), hi[2].min(z + 16)];
            !v.may_have(from, to.map(|c| c - 1), &filled) || f(from, to)
        })
    })
}

/// Which sections of the chunks in a vast box may hold a block that counts, for whoever goes through
/// it block by block in an order that matters.
pub struct Worth {
    lo: [i32; 3],
    n: [i32; 3],
    some: Vec<bool>,
}

impl Worth {
    /// None: the box from `lo` to `hi` (corners included) is not so large that it is worth it.
    #[inline]
    pub fn of<V: BlockView + ?Sized>(v: &V, lo: [i32; 3], hi: [i32; 3], counts: &dyn Fn(u16) -> bool) -> Option<Worth> {
        is_vast(lo, hi).then(|| Worth::look(v, lo, hi, counts)).flatten()
    }

    #[cold]
    fn look<V: BlockView + ?Sized>(v: &V, lo: [i32; 3], hi: [i32; 3], counts: &dyn Fn(u16) -> bool) -> Option<Worth> {
        let (lo, hi) = (lo.map(|c| c >> 4), hi.map(|c| c >> 4));
        let n: [i32; 3] = std::array::from_fn(|a| hi[a] - lo[a] + 1);
        if n.iter().any(|&n| n > 64) {
            return None;
        }
        let mut some = Vec::with_capacity((n[0] * n[1] * n[2]) as usize);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let from = [x << 4, y << 4, z << 4];
                    some.push(v.may_have(from, from.map(|c| c + 15), counts));
                }
            }
        }
        Some(Worth { lo, n, some })
    }

    /// How many blocks from `p` on, up or down `axis`, lie in a section without anything.
    #[inline]
    pub fn idle(&self, p: [i32; 3], axis: usize, up: bool) -> i32 {
        let at: [i32; 3] = std::array::from_fn(|a| (p[a] >> 4) - self.lo[a]);
        if self.some[((at[0] * self.n[1] + at[1]) * self.n[2] + at[2]) as usize] {
            return 0;
        }
        let within = p[axis] & 15;
        if up { 16 - within } else { within + 1 }
    }
}

/// Collision boxes `who` meets of the blocks a box touches.
pub fn block_boxes_for<V: BlockView + ?Sized>(v: &V, who: &Who, area: &Aabb, out: &mut Vec<Aabb>) {
    let (lo, hi) = cells_of(area);
    in_parts(v, lo, hi, |lo, hi| {
        for x in lo[0]..hi[0] {
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    for b in collide::boxes(v.block(x, y, z), [x, y, z], who) {
                        let bb = Aabb {
                            min: [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64],
                            max: [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64],
                        };
                        if bb.intersects(area) {
                            out.push(bb);
                        }
                    }
                }
            }
        }
        true
    });
    v.lids(&mut |b| out.extend(Some(b).filter(|b| b.intersects(area))));
    v.movers(area, &mut |_, b| out.extend(Some(b).filter(|b| b.intersects(area))));
}

/// `block_boxes_for` for something that moves out of the box `from`: what it is caught inside
/// of stops it at its cells (`collide::cells_around`).
pub fn boxes_in_way<V: BlockView + ?Sized>(v: &V, who: &Who, from: &Aabb, area: &Aabb, out: &mut Vec<Aabb>) {
    let first = out.len();
    block_boxes_for(v, who, area, out);
    if !out[first..].iter().any(|b| (0..3).all(|a| from.min[a] + 1.0e-7 < b.max[a] && from.max[a] - 1.0e-7 > b.min[a])) {
        return;
    }
    let (lo, hi) = cells_of(from);
    in_parts(v, lo, hi, |lo, hi| {
        for x in lo[0]..hi[0] {
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    collide::cells_around(v.block(x, y, z), [x, y, z], from, area, out);
                }
            }
        }
        true
    });
    // What a piston moves, block by block.
    let mut moved: Vec<([i32; 3], Vec<[f32; 6]>)> = Vec::new();
    v.movers(area, &mut |p, b| {
        let b = std::array::from_fn(|i| ([b.min, b.max][i / 3][i % 3] - p[i % 3] as f64) as f32);
        match moved.iter_mut().find(|m| m.0 == p) {
            Some(m) => m.1.push(b),
            None => moved.push((p, vec![b])),
        }
    });
    for (p, shape) in moved {
        collide::cells_around_boxes(&shape, p, from, area, out);
    }
}

/// The whole collision shape of each block that `who` meets in `area` (vanilla
/// `getBlockCollisions`).
pub fn shapes_for<V: BlockView + ?Sized>(v: &V, who: &Who, area: &Aabb, f: &mut dyn FnMut(&[Aabb])) {
    let (lo, hi) = cells_of(area);
    let mut shape = Vec::new();
    in_parts(v, lo, hi, |lo, hi| {
        for x in lo[0]..hi[0] {
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    shape.clear();
                    shape.extend(collide::boxes(v.block(x, y, z), [x, y, z], who).iter().map(|b| Aabb {
                        min: [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64],
                        max: [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64],
                    }));
                    if shape.iter().any(|b| b.intersects(area)) {
                        f(&shape);
                    }
                }
            }
        }
        true
    });
    v.lids(&mut |b| {
        if b.intersects(area) {
            f(&[b]);
        }
    });
    v.movers(area, &mut |_, b| {
        if b.intersects(area) {
            f(&[b]);
        }
    });
}

/// Whether a box overlaps any block's collision shape (vanilla `noCollision`, blocks only).
pub fn has_collision<V: BlockView + ?Sized>(v: &V, area: &Aabb) -> bool {
    has_collision_for(v, &Who::NONE, area)
}

/// Whether a box overlaps a block `who` collides with, or the world border where it is near
/// it (vanilla `noCollision(entity, box)`, without other entities).
pub fn has_collision_for<V: BlockView + ?Sized>(v: &V, who: &Who, area: &Aabb) -> bool {
    if has_collision_but_for_blocks(v, who, area) {
        return true;
    }
    let (lo, hi) = cells_of(area);
    let free = in_parts(v, lo, hi, |lo, hi| {
        for x in lo[0]..hi[0] {
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    let shape = collide::boxes(v.block(x, y, z), [x, y, z], who);
                    // What is not a whole block has to be overlapped by more than rounding
                    // (`Shapes.joinIsNotEmpty`).
                    let least = if matches!(shape, [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]) { 0.0 } else { 1.0e-7 };
                    for b in shape {
                        let min = [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64];
                        let max = [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64];
                        if (0..3).all(|a| min[a] + least < area.max[a] && max[a] - least > area.min[a]) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    });
    !free
}

/// The same where there are no blocks that stay in their place.
pub fn has_collision_but_for_blocks<V: BlockView + ?Sized>(v: &V, who: &Who, area: &Aabb) -> bool {
    if who.at.is_some_and(|[x, z]| v.border().in_wall(x, z, area)) {
        return true;
    }
    let mut hit = false;
    v.lids(&mut |b| hit |= b.intersects(area));
    v.movers(area, &mut |_, b| hit |= b.intersects(area));
    hit
}

/// Where a ray from `from` to `to` first hits a block's collision shape (or a fluid's
/// surface with `fluids`): the hit point and the block (vanilla `Level.clip` with
/// `ClipContext.Block.COLLIDER`).
pub fn clip<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3], fluids: bool) -> Option<([f64; 3], [i32; 3])> {
    clip_shapes(v, &Who::NONE, from, to, fluids, Shapes::Solid)
}

/// `clip` as `who` sees it (`ClipContext` with an entity): through scaffolding from below.
pub fn clip_for<V: BlockView + ?Sized>(v: &V, who: &Who, from: [f64; 3], to: [f64; 3], fluids: bool) -> Option<([f64; 3], [i32; 3])> {
    clip_shapes(v, who, from, to, fluids, Shapes::Solid)
}

/// `Level.clip` with `ClipContext.Block.OUTLINE` and no fluids: the first block outline
/// (`getShape`, crate::data::outlines) along the ray.
pub fn clip_outline<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3]) -> Option<([f64; 3], [i32; 3])> {
    clip_shapes(v, &Who::NONE, from, to, false, Shapes::Outline)
}

/// `Level.clip` with `ClipContext.Block.VISUAL` and no fluids: the first block along the ray
/// that can't be seen through (glass, bars and powder snow can).
pub fn clip_visual<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3]) -> Option<([f64; 3], [i32; 3])> {
    clip_shapes(v, &Who::NONE, from, to, false, Shapes::Visual)
}

/// `Level.clip` with `ClipContext.Block.OUTLINE` and `Fluid.ANY`: the first block outline
/// or fluid surface along the ray (boats and lily pads are placed there).
pub fn clip_outline_fluids<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3]) -> Option<([f64; 3], [i32; 3])> {
    clip_shapes(v, &Who::NONE, from, to, true, Shapes::Outline)
}

/// Which shape of a block stops a ray (`ClipContext.Block`).
#[derive(Clone, Copy, PartialEq)]
enum Shapes {
    Solid,
    Outline,
    Visual,
}

/// `getVisualShape` where it is not the collision shape.
#[derive(Clone, Copy, PartialEq)]
enum Visual {
    Solid,
    Clear,
    Full,
    Outline,
}

fn visual(state: u16) -> Visual {
    static T: std::sync::OnceLock<Vec<Visual>> = std::sync::OnceLock::new();
    let r = crate::data::blocks::registry();
    let t = T.get_or_init(|| {
        (0..r.blocks.len())
            .map(|i| match crate::data::items::block_extra(i as u16).class {
                "TransparentBlock" | "StainedGlassBlock" | "WaterloggedTransparentBlock" | "TintedGlassBlock" | "IronBarsBlock" | "StainedGlassPaneBlock"
                | "WeatheringCopperBarsBlock" | "WeatheringCopperGrateBlock" | "PowderSnowBlock" => Visual::Clear,
                "SoulSandBlock" | "MudBlock" => Visual::Full,
                "FenceBlock" | "SnowLayerBlock" => Visual::Outline,
                _ => Visual::Solid,
            })
            .collect()
    });
    t[r.block_index(state) as usize]
}

fn clip_shapes<V: BlockView + ?Sized>(v: &V, who: &Who, from: [f64; 3], to: [f64; 3], fluids: bool, shapes: Shapes) -> Option<([f64; 3], [i32; 3])> {
    let test = |x: i32, y: i32, z: i32| -> Option<([f64; 3], [i32; 3])> {
        let s = v.block(x, y, z);
        let mut best: Option<(f64, [f64; 3])> = None;
        let mut try_box = |b: [f64; 6]| {
            if let Some(t) = ray_box(from, to, [x as f64 + b[0], y as f64 + b[1], z as f64 + b[2]], [x as f64 + b[3], y as f64 + b[4], z as f64 + b[5]]) {
                if best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, from[2] + (to[2] - from[2]) * t]));
                }
            }
        };
        let shape = match shapes {
            Shapes::Solid => Visual::Solid,
            Shapes::Outline => Visual::Outline,
            Shapes::Visual => visual(s),
        };
        match shape {
            Visual::Outline => crate::data::outlines::boxes(s, [x, y, z]).for_each(&mut try_box),
            Visual::Solid => {
                for b in collide::boxes(s, [x, y, z], who) {
                    try_box([b[0] as f64, b[1] as f64, b[2] as f64, b[3] as f64, b[4] as f64, b[5] as f64]);
                }
            }
            Visual::Full => try_box([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]),
            Visual::Clear => {}
        }
        if fluids {
            let f = super::fluid::of(s);
            if !f.is_empty() {
                let h = if f.is_source() && super::fluid::of(v.block(x, y + 1, z)).kind == f.kind { 1.0 } else { f.own_height() as f64 };
                try_box([0.0, 0.0, 0.0, 1.0, h, 1.0]);
            }
        }
        best.map(|b| (b.1, [x, y, z]))
    };
    walk_ray(from, to, test)
}

/// The cells a line passes, one after another as `BlockGetter.traverseBlocks` visits them, until `f`
/// finds something in one.
#[inline(always)]
fn walk_ray<T>(from: [f64; 3], to: [f64; 3], mut f: impl FnMut(i32, i32, i32) -> Option<T>) -> Option<T> {
    if from == to {
        return None;
    }
    // Vanilla nudges both ends by -1e-7 (`Mth.lerp(-1.0E-7, ...)`).
    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
    let (tx, ty, tz) = (lerp(-1.0e-7, to[0], from[0]), lerp(-1.0e-7, to[1], from[1]), lerp(-1.0e-7, to[2], from[2]));
    let (fx, fy, fz) = (lerp(-1.0e-7, from[0], to[0]), lerp(-1.0e-7, from[1], to[1]), lerp(-1.0e-7, from[2], to[2]));
    let (mut x, mut y, mut z) = (fx.below(), fy.below(), fz.below());
    if let Some(t) = f(x, y, z) {
        return Some(t);
    }
    let (dx, dy, dz) = (tx - fx, ty - fy, tz - fz);
    let (sx, sy, sz) = (dx.signum() as i32, dy.signum() as i32, dz.signum() as i32);
    let ddx = if sx == 0 { f64::MAX } else { sx as f64 / dx };
    let ddy = if sy == 0 { f64::MAX } else { sy as f64 / dy };
    let ddz = if sz == 0 { f64::MAX } else { sz as f64 / dz };
    // (The same as `v - v.floor()`, which is a call for every number on older processors.)
    let frac = |v: f64| if v.abs() < 1.0e9 { v - v.below() as f64 } else { v - v.floor() };
    let mut tmx = ddx * if sx > 0 { 1.0 - frac(fx) } else { frac(fx) };
    let mut tmy = ddy * if sy > 0 { 1.0 - frac(fy) } else { frac(fy) };
    let mut tmz = ddz * if sz > 0 { 1.0 - frac(fz) } else { frac(fz) };
    let mut steps = 0;
    while tmx <= 1.0 || tmy <= 1.0 || tmz <= 1.0 {
        steps += 1;
        if steps > 1024 {
            break;
        }
        if tmx < tmy {
            if tmx < tmz {
                x += sx;
                tmx += ddx;
            } else {
                z += sz;
                tmz += ddz;
            }
        } else if tmy < tmz {
            y += sy;
            tmy += ddy;
        } else {
            z += sz;
            tmz += ddz;
        }
        if let Some(t) = f(x, y, z) {
            return Some(t);
        }
    }
    None
}

/// Whether something solid lies between two points (`clip_for` finds anything), for whoever knows of
/// many places that nothing is in the way there: only the blocks of those cells are asked for of which
/// `clear` does not say so.
#[inline]
pub fn is_blocked<V: BlockView + ?Sized>(v: &V, who: &Who, from: [f64; 3], to: [f64; 3], clear: impl Fn(i32, i32, i32) -> bool) -> bool {
    walk_ray(from, to, |x, y, z| {
        if clear(x, y, z) {
            return None;
        }
        is_in_way(v.block(x, y, z), [x, y, z], who, from, to).then_some(())
    })
    .is_some()
}

/// Whether a line meets something solid of a block (it comes through its cell).
#[inline]
pub fn is_in_way(state: u16, p: [i32; 3], who: &Who, from: [f64; 3], to: [f64; 3]) -> bool {
    let at = p.map(|c| c as f64);
    let hit = |b: &[f32; 6]| ray_box(from, to, std::array::from_fn(|a| at[a] + b[a] as f64), std::array::from_fn(|a| at[a] + b[a + 3] as f64)).is_some();
    collide::boxes(state, p, who).iter().any(hit)
}

/// Where along `from`..`to` (0..1) a segment enters a box, if it does. A segment that only
/// touches the box with its far end misses, as `AABB.clip` has it (`s < 1.0`): a line that
/// comes down to a point on the ground is clear. One that starts in or on the box hits only
/// if the point a thousandth of the way along is inside (`VoxelShape.clip`'s test point;
/// `AABB.clip` itself wants `0 < s`): a line that leaves the surface it starts on is clear
/// too.
fn ray_box(from: [f64; 3], to: [f64; 3], min: [f64; 3], max: [f64; 3]) -> Option<f64> {
    let mut t0: f64 = 0.0;
    let mut t1: f64 = 1.0;
    for a in 0..3 {
        let d = to[a] - from[a];
        if d.abs() < 1e-12 {
            if from[a] < min[a] || from[a] > max[a] {
                return None;
            }
        } else {
            let (mut ta, mut tb) = ((min[a] - from[a]) / d, (max[a] - from[a]) / d);
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            t0 = t0.max(ta);
            t1 = t1.min(tb);
            if t0 > t1 {
                return None;
            }
        }
    }
    if t0 >= 1.0 {
        return None;
    }
    if t0 > 0.0 {
        return Some(t0);
    }
    let inside = (0..3).all(|a| {
        let q = from[a] + (to[a] - from[a]) * 0.001;
        q >= min[a] && q < max[a]
    });
    inside.then_some(0.001)
}

/// Top of a block's collision shape relative to the block (0 if it has none).
pub fn shape_top(state: u16) -> f64 {
    let reg = registry();
    reg.shapes[reg.info(state).shape as usize].iter().map(|b| b[4] as f64).fold(0.0, f64::max)
}

/// Whether a block has any collision shape.
#[inline]
pub fn has_shape(state: u16) -> bool {
    let reg = registry();
    !reg.shapes[reg.info(state).shape as usize].is_empty()
}

/// A world for tests: a map of blocks over air, every chunk loaded, full sky light.
#[cfg(test)]
pub struct TestView {
    pub blocks: std::collections::HashMap<(i32, i32, i32), u16>,
}

#[cfg(test)]
impl TestView {
    pub fn new() -> Self {
        TestView { blocks: Default::default() }
    }
    pub fn set(&mut self, x: i32, y: i32, z: i32, name: &str) {
        self.blocks.insert((x, y, z), registry().block(name).unwrap().default);
    }
    /// A floor of `name` at height y over a square.
    pub fn floor(&mut self, y: i32, r: i32, name: &str) {
        for x in -r..=r {
            for z in -r..=r {
                self.set(x, y, z, name);
            }
        }
    }
}

#[cfg(test)]
impl BlockView for TestView {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.blocks.get(&(x, y, z)).copied().unwrap_or(ids::AIR)
    }
    fn loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
    fn light(&self, _x: i32, _y: i32, _z: i32) -> (u8, u8) {
        (15, 0)
    }
    fn height(&self, _kind: usize, x: i32, z: i32) -> i32 {
        (-64..320).rev().find(|&y| self.block(x, y, z) != ids::AIR).map_or(-64, |y| y + 1)
    }
}
