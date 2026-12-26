//! The biomes of a chunk being made.
//!
//! Noise gives a biome for every 4 x 4 x 4 blocks, and each block then has that of the nearest of the
//! eight cells around it, every one of which is moved a little by chance (`biome::block_biome`). Vanilla writes
//! the outcome down for all 98,304 blocks. Here a chunk keeps the cells. Most of them have only their
//! own kind around them, and there every block is of it. Between two biomes the blocks that lie
//! between the same eight cells (a room) keep which of the eight is the nearest, four bits for each: that is
//! all there is to work out, once, and whoever asks for a block, a stretch of a column or what a
//! section has in it reads it from there. The finished chunk gets the cells too (`zoomed`).
//!
//! That takes some 30 KB where borders run through a chunk, and hundreds of chunks wait for their neighbours.
//! Once the ground lies there, only a block here and there is asked for: a chunk that waits keeps the
//! cells and what each section has in it ([`Zoom::rest`]), and works such a block out by itself.

use super::biome::{BiomeId, NoiseBiomes, cell_moved, zoom_seed};
use super::layers::{Layers, Values};
use crate::world::chunk::{BIOME_MIN_BITS, Blocks, bits_for};
use crate::world::zoomed;
use std::ops::Index;
use std::sync::Arc;

/// Cells along x and z that have a say in a chunk: its four, and one beyond on each side.
const SIDE: usize = 6;
const LAYER: usize = SIDE * SIDE;
/// Rooms between them. The outermost are half outside.
const ROOMS: usize = 5;
/// In place of a number: all is one biome.
const EVEN: u16 = u16::MAX;

/// For each block of a room the nearest of its eight cells (numbered as in `corner`): a number for each
/// height, four bits for each block, x fastest.
type Nearest = [u64; 4];

/// The cells of a chunk, or of some of its layers.
#[derive(Clone)]
pub struct Zoom {
    /// `biome::zoom_seed`.
    seed: i64,
    /// The first cell: one outside at each side.
    first: [i32; 3],
    /// (y * 6 + z) * 6 + x.
    cells: Vec<BiomeId>,
    /// For each layer of rooms where in `rooms` it is.
    layers: Vec<u16>,
    /// For each room of these layers (z * 5 + x) where in `mixed` it is.
    rooms: Vec<[u16; ROOMS * ROOMS]>,
    mixed: Vec<Nearest>,
    /// At rest there are no `layers`, `rooms` and `mixed`, but the `kinds` of each section, one behind
    /// the other, and where they end.
    kinds: Vec<BiomeId>,
    ends: Vec<u16>,
}

/// One of the eight cells around a room.
#[inline(always)]
fn corner(room: usize, i: usize) -> usize {
    room + (i >> 2) + (i >> 1 & 1) * LAYER + (i & 1) * SIDE
}

/// The first of the cells around a room.
#[inline(always)]
fn at(x: usize, y: usize, z: usize) -> usize {
    (y * SIDE + z) * SIDE + x
}

/// For a cell, along each axis, the squares of the distances to the four places of a room: one that
/// begins at the cell, and one that ends there.
type Squares = [[[f64; 4]; 2]; 3];

fn squares(by: [f64; 3]) -> Squares {
    let mut all = [[[0.0; 4]; 2]; 3];
    for (by, all) in by.iter().zip(&mut all) {
        for (far, to) in all.iter_mut().enumerate() {
            for (at, to) in to.iter_mut().enumerate() {
                let d = at as f64 / 4.0 - far as f64 + by;
                *to = d * d;
            }
        }
    }
    all
}

/// Which of eight cells is the nearest.
fn nearest(cells: [&Squares; 8]) -> Nearest {
    #[inline(always)]
    fn run(cells: [&Squares; 8]) -> Nearest {
        let mut all = [0; 4];
        for (y, all) in all.iter_mut().enumerate() {
            for z in 0..4 {
                let (mut least, mut nearest) = ([f64::INFINITY; 4], [0u64; 4]);
                for i in 0..8 {
                    let of = cells[i];
                    // (In the order in which vanilla adds them up.)
                    let beside = of[2][i & 1][z] + of[1][i >> 1 & 1][y];
                    let along = &of[0][i >> 2];
                    for x in 0..4 {
                        let d = beside + along[x];
                        let nearer = d < least[x];
                        least[x] = if nearer { d } else { least[x] };
                        nearest[x] = if nearer { i as u64 } else { nearest[x] };
                    }
                }
                let four = nearest[0] | nearest[1] << 4 | nearest[2] << 8 | nearest[3] << 12;
                *all |= four << (z * 16);
            }
        }
        all
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        #[target_feature(enable = "avx2")]
        fn wide(cells: [&Squares; 8]) -> Nearest {
            run(cells)
        }
        // SAFETY: the processor can do it.
        return unsafe { wide(cells) };
    }
    run(cells)
}

/// The places of a room that are blocks of the chunk, as in `Nearest`.
fn inside(x: usize, z: usize) -> u64 {
    let half = |p: usize| if p == 0 { 2..4 } else if p == ROOMS - 1 { 0..2 } else { 0..4usize };
    let mut all = 0;
    for z in half(z) {
        for x in half(x) {
            all |= 0xf << (z * 4 + x) * 4;
        }
    }
    all
}

impl Zoom {
    /// The biomes from `min_y` on, `height` layers, from the noise biomes of the chunk and its 8
    /// neighbours (`CachedChunkBiomeResolver`). `nb(dx, dz)` gives the one at chunk offset dx, dz.
    /// An error: all of it is this one.
    pub fn new(cx: i32, cz: i32, min_y: i32, height: i32, seed: i64, nb: &dyn Fn(i32, i32) -> Arc<NoiseBiomes>) -> Result<Zoom, BiomeId> {
        debug_assert!(min_y % 4 == 0 && height % 4 == 0, "whole cells");
        let first = [(cx << 2) - 1, (min_y >> 2) - 1, (cz << 2) - 1];
        let high = (height >> 2) as usize + 2;
        let mut cells = vec![0; high * LAYER];
        for dz in -1..2 {
            for dx in -1..2 {
                let from = nb(dx, dz);
                // Which of its cells they are, and where they go.
                let part = |d: i32| [(3..4, 0), (0..4, 1), (0..1, 5)][(d + 1) as usize].clone();
                let ((xs, to_x), (zs, to_z)) = (part(dx), part(dz));
                for y in 0..high {
                    let layer = from.layer(first[1] + y as i32);
                    for z in zs.clone() {
                        let to = at(to_x, y, to_z + z - zs.start);
                        for x in xs.clone() {
                            cells[to + x - xs.start] = layer[z * 4 + x];
                        }
                    }
                }
            }
        }
        Self::of_cells(zoom_seed(seed), first, cells)
    }

    fn of_cells(seed: i64, first: [i32; 3], cells: Vec<BiomeId>) -> Result<Zoom, BiomeId> {
        // (Mostly there is only one biome far and wide.)
        if cells[1..] == cells[..cells.len() - 1] {
            return Err(cells[0]);
        }
        let high = cells.len() / LAYER - 1;
        let mut all = Zoom { seed, first, cells, layers: vec![EVEN; high], rooms: Vec::new(), mixed: Vec::new(), kinds: Vec::new(), ends: Vec::new() };
        // What is known of the cells of two layers, and of which.
        let mut known = [[[[[0.0; 4]; 2]; 3]; LAYER]; 2];
        let mut have = [(usize::MAX, 0u64); 2];
        for y in 0..high {
            let around = &all.cells[y * LAYER..][..2 * LAYER];
            if around[1..] == around[..2 * LAYER - 1] {
                continue;
            }
            let mut rooms = [EVEN; ROOMS * ROOMS];
            for (i, to) in rooms.iter_mut().enumerate() {
                let room = i / ROOMS * SIDE + i % ROOMS;
                let one = around[room];
                if (1..8).all(|i| around[corner(room, i)] == one) {
                    continue;
                }
                for i in 0..8 {
                    let c = corner(room, i);
                    let (layer, c) = (y + c / LAYER, c % LAYER);
                    let have = &mut have[layer & 1];
                    if have.0 != layer {
                        *have = (layer, 0);
                    }
                    if have.1 >> c & 1 == 0 {
                        have.1 |= 1 << c;
                        known[layer & 1][c] = squares(cell_moved(seed, first[0] + (c % SIDE) as i32, first[1] + layer as i32, first[2] + (c / SIDE) as i32));
                    }
                }
                let of = |i: usize| {
                    let c = corner(room, i);
                    &known[(y + c / LAYER) & 1][c % LAYER]
                };
                *to = all.mixed.len() as u16;
                all.mixed.push(nearest([of(0), of(1), of(2), of(3), of(4), of(5), of(6), of(7)]));
            }
            all.layers[y] = all.rooms.len() as u16;
            all.rooms.push(rooms);
        }
        Ok(all)
    }

    /// Its layers of blocks.
    fn height(&self) -> usize {
        (self.cells.len() / LAYER - 2) * 4
    }

    /// Lets go of what tells the nearest cell of each block.
    fn rest(&mut self) {
        if self.layers.is_empty() {
            return;
        }
        for section in 0..self.height() / 16 {
            let kinds = self.kinds(section);
            self.kinds.extend(kinds);
            self.ends.push(self.kinds.len() as u16);
        }
        self.kinds.shrink_to_fit();
        (self.layers, self.rooms, self.mixed) = Default::default();
    }

    /// The biome of block `i`, at rest.
    #[cold]
    fn ask(&self, i: usize) -> &BiomeId {
        let place = [(i & 15) + 2, (i >> 8) + 2, (i >> 4 & 15) + 2];
        let [x, y, z] = place.map(|p| p >> 2);
        let first = at(x, y, z);
        let cell = |i: usize| &self.cells[corner(first, i)];
        if (1..8).all(|i| cell(i) == cell(0)) {
            return cell(0);
        }
        let (mut least, mut nearest) = (f64::INFINITY, 0);
        for i in 0..8 {
            let far = [i >> 2, i >> 1 & 1, i & 1];
            let of = |axis: usize, p: usize| self.first[axis] + (p + far[axis]) as i32;
            let by = cell_moved(self.seed, of(0, x), of(1, y), of(2, z));
            let [dx, dy, dz] = std::array::from_fn(|a| {
                let d = (place[a] & 3) as f64 / 4.0 - far[a] as f64 + by[a];
                d * d
            });
            // (Added up as in `nearest`.)
            let d = dz + dy + dx;
            if d < least {
                (least, nearest) = (d, i);
            }
        }
        cell(nearest)
    }

    /// The room block `i` ((layer * 16 + z) * 16 + x) is in: its first cell, which is the nearest to each place in it if
    /// that makes a difference, and the place, as (height, bits up).
    #[inline]
    fn room(&self, i: usize) -> (usize, Option<&Nearest>, (usize, usize)) {
        let (x, y, z) = ((i & 15) + 2, (i >> 8) + 2, (i >> 4 & 15) + 2);
        let layer = self.layers[y >> 2];
        let near = if layer == EVEN { EVEN } else { self.rooms[layer as usize][(z >> 2) * ROOMS + (x >> 2)] };
        (at(x >> 2, y >> 2, z >> 2), self.mixed.get(near as usize), (y & 3, ((z & 3) * 4 + (x & 3)) * 4))
    }

    #[inline]
    fn get(&self, i: usize) -> &BiomeId {
        if self.layers.is_empty() {
            return self.ask(i);
        }
        match self.room(i) {
            (first, None, _) => &self.cells[first],
            (first, Some(near), (y, up)) => &self.cells[corner(first, (near[y] >> up & 7) as usize)],
        }
    }

    /// `Layers::same_below`.
    fn same_below(&self, i: usize, n: usize) -> usize {
        let v = *self.get(i);
        if self.layers.is_empty() {
            return (1..=n).take_while(|k| *self.ask(i - k * 256) == v).count();
        }
        let mut same = 0;
        while same < n {
            let (first, near, (y, up)) = self.room(i - (same + 1) * 256);
            let here = (y + 1).min(n - same);
            let alike = match near {
                None => if self.cells[first] == v { here } else { 0 },
                Some(near) => (0..here).take_while(|k| self.cells[corner(first, (near[y - k] >> up & 7) as usize)] == v).count(),
            };
            same += alike;
            if alike < here {
                break;
            }
        }
        same
    }

    /// The biomes that blocks of a section have.
    fn kinds(&self, section: usize) -> Vec<BiomeId> {
        if self.layers.is_empty() {
            let from = section.checked_sub(1).map_or(0, |s| self.ends[s]);
            return self.kinds[from as usize..self.ends[section] as usize].to_vec();
        }
        let mut kinds = Vec::with_capacity(4);
        let mut add = |b: BiomeId| {
            if !kinds.contains(&b) {
                kinds.push(b);
            }
        };
        let rooms = section * 4..section * 4 + ROOMS;
        // First where there is but one, which costs nothing: mostly there are no others.
        for y in rooms.clone() {
            match self.layers[y] {
                EVEN => add(self.cells[y * LAYER]),
                layer => {
                    let mut last = None;
                    for (i, room) in self.rooms[layer as usize].iter().enumerate() {
                        let one = self.cells[at(i % ROOMS, y, i / ROOMS)];
                        if *room == EVEN && last != Some(one) {
                            last = Some(one);
                            add(one);
                        }
                    }
                }
            }
        }
        for y in rooms.clone().filter(|&y| self.layers[y] != EVEN) {
            // (The heights of the first and the last that are in this section.)
            let ys = if y == rooms.start { 2..4 } else if y + 1 == rooms.end { 0..2 } else { 0..4 };
            for (i, room) in self.rooms[self.layers[y] as usize].iter().enumerate().filter(|(_, r)| **r != EVEN) {
                let first = at(i % ROOMS, y, i / ROOMS);
                for c in 0..8 {
                    let b = self.cells[corner(first, c)];
                    if kinds.contains(&b) {
                        continue;
                    }
                    let blocks = inside(i % ROOMS, i / ROOMS);
                    // (Four bits that are none: where the block's nearest is this.)
                    let is = |w: u64| (0..16).any(|p| blocks >> (p * 4) & 1 != 0 && w >> (p * 4) & 15 == c as u64);
                    if self.mixed[*room as usize][ys.clone()].iter().any(|w| is(*w)) {
                        kinds.push(b);
                    }
                }
            }
        }
        kinds
    }

    /// A section as finished chunks have it.
    fn section(&self, section: usize) -> Blocks {
        let kinds = self.kinds(section);
        if let [one] = kinds[..] {
            return Blocks::one(one as u16);
        }
        let palette: Vec<u16> = kinds.iter().map(|b| *b as u16).collect();
        let from = section * 4 * LAYER;
        let mut cells = [0; zoomed::CELLS];
        for (to, b) in cells.iter_mut().zip(&self.cells[from..]) {
            // (One that no block has: no block is nearest to that cell.)
            *to = kinds.iter().position(|k| k == b).unwrap_or(0) as u16;
        }
        let first = [self.first[0], self.first[1] + section as i32 * 4, self.first[2]];
        zoomed::of_cells(&cells, &palette, bits_for(palette.len()).max(BIOME_MIN_BITS), self.seed, first)
    }

    /// The biome of each block.
    pub fn lay(&self, out: &mut [BiomeId]) {
        debug_assert_eq!(out.len(), self.height() * 256);
        if self.layers.is_empty() {
            return out.iter_mut().enumerate().for_each(|(i, to)| *to = *self.ask(i));
        }
        for (y, &layer) in self.layers.iter().enumerate() {
            let ys = (y * 4).max(2) - 2..(y * 4 + 2).min(self.height());
            if layer == EVEN {
                out[ys.start * 256..ys.end * 256].fill(self.cells[y * LAYER]);
                continue;
            }
            let rooms = &self.rooms[layer as usize];
            for by in ys {
                for bz in 0..16 {
                    let z = (bz + 2) >> 2;
                    let (cells, rooms) = (&self.cells[at(0, y, z)..], &rooms[z * ROOMS..][..ROOMS]);
                    let row: &mut [BiomeId; 16] = out[(by * 16 + bz) * 16..].first_chunk_mut().expect("sixteen");
                    // (Which room a block is in.)
                    *row = [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4].map(|x: usize| cells[x]);
                    for (x, &room) in rooms.iter().enumerate().filter(|(_, r)| **r != EVEN) {
                        let near = self.mixed[room as usize][(by + 2) & 3] >> (((bz + 2) & 3) * 16);
                        for bx in (x * 4).max(2) - 2..(x * 4 + 2).min(16) {
                            row[bx] = cells[corner(x, (near >> (((bx + 2) & 3) * 4) & 7) as usize)];
                        }
                    }
                }
            }
        }
    }
}

/// The biome of each block of a chunk, index `(layer * 16 + z) * 16 + x`.
#[derive(Clone)]
pub enum Biomes {
    Laid(Layers<BiomeId>),
    Cells(Zoom),
}

impl From<Layers<BiomeId>> for Biomes {
    fn from(all: Layers<BiomeId>) -> Self {
        Biomes::Laid(all)
    }
}

impl Biomes {
    /// `height` layers of the same.
    pub fn new(height: i32, b: BiomeId) -> Self {
        Biomes::Laid(Layers::new(height, b))
    }

    /// As noise has them (`Zoom::new`).
    pub fn of_noise(cx: i32, cz: i32, min_y: i32, height: i32, seed: i64, nb: &dyn Fn(i32, i32) -> Arc<NoiseBiomes>) -> Self {
        match Zoom::new(cx, cz, min_y, height, seed, nb) {
            Ok(z) => Biomes::Cells(z),
            Err(one) => Biomes::new(height, one),
        }
    }

    pub fn fill(&mut self, b: BiomeId) {
        *self = Biomes::new(self.len() as i32 / 256, b);
    }

    #[cfg(test)]
    pub fn set(&mut self, i: usize, b: BiomeId) {
        if let Biomes::Cells(z) = self {
            let mut all = vec![0; z.height() * 256];
            z.lay(&mut all);
            *self = Biomes::Laid(Layers::from_slice(&all));
        }
        let Biomes::Laid(l) = self else { unreachable!() };
        l.set(i, b);
    }

    pub fn len(&self) -> usize {
        match self {
            Biomes::Laid(l) => l.len(),
            Biomes::Cells(z) => z.height() * 256,
        }
    }

    pub fn sections(&self) -> usize {
        self.len() / 4096
    }

    /// `Layers::same_below`.
    pub fn same_below(&self, i: usize, n: usize) -> usize {
        match self {
            Biomes::Laid(l) => l.same_below(i, n),
            Biomes::Cells(z) => z.same_below(i, n),
        }
    }

    /// `Layers::slim`.
    pub fn slim(&mut self) {
        if let Biomes::Laid(l) = self {
            l.slim();
        }
    }

    /// For a chunk whose ground is done and that waits for others: less memory, and slower to ask for every block.
    pub fn rest(&mut self) {
        if let Biomes::Cells(z) = self {
            z.rest();
        }
    }

    /// Calls for every biome a section's blocks have, more than once for some.
    pub fn each_of(&self, section: usize, mut f: impl FnMut(BiomeId)) {
        match self {
            Biomes::Laid(l) => match l.section(section) {
                Values::All(b) => f(b),
                Values::Few(s) => s.values().iter().for_each(|b| f(*b)),
                // (Most chunks have one or two, in large areas.)
                Values::Each(s) => s.chunk_by(|a, b| a == b).for_each(|run| f(run[0])),
            },
            Biomes::Cells(z) => z.kinds(section).into_iter().for_each(f),
        }
    }

    /// A section as finished chunks have it.
    pub fn section(&self, section: usize) -> Blocks {
        match self {
            Biomes::Laid(l) => crate::world::pipeline::pack_section(l.section(section), |b| b as u16, BIOME_MIN_BITS),
            Biomes::Cells(z) => z.section(section),
        }
    }

    /// The cells and the seed of their borders, if that is what there is, to be written down.
    pub fn cells(&self) -> Option<(i64, &[BiomeId])> {
        match self {
            Biomes::Laid(_) => None,
            Biomes::Cells(z) => Some((z.seed, &z.cells)),
        }
    }

    /// Of what `cells` gave, for the same chunk.
    pub fn of_cells(cx: i32, cz: i32, min_y: i32, seed: i64, cells: Vec<BiomeId>) -> Self {
        let height = (cells.len() / LAYER) as i32 * 4 - 8;
        match Zoom::of_cells(seed, [(cx << 2) - 1, (min_y >> 2) - 1, (cz << 2) - 1], cells) {
            Ok(z) => Biomes::Cells(z),
            Err(one) => Biomes::new(height, one),
        }
    }

    #[cfg(test)]
    pub fn iter(&self) -> impl Iterator<Item = &BiomeId> {
        (0..self.len()).map(|i| &self[i])
    }
}

impl Index<usize> for Biomes {
    type Output = BiomeId;
    #[inline]
    fn index(&self, i: usize) -> &BiomeId {
        match self {
            Biomes::Laid(l) => &l[i],
            Biomes::Cells(z) => z.get(i),
        }
    }
}

#[cfg(test)]
impl PartialEq for Biomes {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::super::biome::block_biome;
    use super::*;
    use std::collections::BTreeSet;

    /// In land of one biome, of a few, and with another one in every cell: whatever is asked, it is what
    /// `block_biome` finds for each block, as a chunk being made, a finished one, and one that was put away.
    #[test]
    fn cells_say_what_every_block_has() {
        let mut r = fastrand::Rng::with_seed(8);
        for round in 0..40 {
            let (cx, cz) = (r.i32(-2000..2000), r.i32(-2000..2000));
            let (min_y, height, seed) = ([-64, 0, 16][round % 3], [384, 16, 96][round % 3], r.i64(..));
            let often = [0, 40, 400, 1, 6][round % 5];
            // Borders that run straight up, here and there with a cell of something else.
            let (slope, at) = (r.i32(1..4), r.i32(-4..8));
            let mut chunks = Vec::new();
            for i in 0..9 {
                let of = |c: usize| {
                    let (x, z) = ((i % 3 * 4 + c % 4) as i32 - 4, (i / 3 * 4 + c / 4 % 4) as i32 - 4);
                    if often != 0 && r.usize(..often) == 0 { r.u8(..) } else { (x * slope + z > at) as u8 + (c / 480) as u8 * 7 }
                };
                chunks.push(Arc::new(NoiseBiomes::from_cells((0..height as usize * 4).map(of).collect(), min_y >> 2)));
            }
            let near = |dx: i32, dz: i32| chunks[((dz + 1) * 3 + dx + 1) as usize].clone();
            let zseed = zoom_seed(seed);
            let want: Vec<BiomeId> = (0..height * 256)
                .map(|i| {
                    let (x, y, z) = ((cx << 4) + (i & 15), min_y + (i >> 8), (cz << 4) + (i >> 4 & 15));
                    block_biome(zseed, x, y, z, &mut |qx, qy, qz| near((qx >> 2) - cx, (qz >> 2) - cz).get(qx, qy, qz))
                })
                .collect();
            let made = Biomes::of_noise(cx, cz, min_y, height, seed, &near);
            let mut rest = made.clone();
            (0..2).for_each(|_| rest.rest());
            let again = made.cells().map_or(made.clone(), |(seed, cells)| Biomes::of_cells(cx, cz, min_y, seed, cells.to_vec()));
            for b in [&made, &again, &rest] {
                assert_eq!(b.len(), want.len());
                assert!(b.iter().eq(want.iter()), "round {round}");
            }
            for z in [&made, &rest].into_iter().filter_map(|b| if let Biomes::Cells(z) = b { Some(z) } else { None }) {
                let mut all = vec![255; want.len()];
                z.lay(&mut all);
                assert!(all == want, "round {round}: laid out");
            }
            for b in [&made, &rest] {
                for _ in 0..2000 {
                    let i = r.usize(..want.len());
                    let n = r.usize(..=i / 256);
                    let same = (1..=n).take_while(|k| want[i - k * 256] == want[i]).count();
                    assert_eq!(b.same_below(i, n), same, "round {round}: below {i}");
                }
                for (s, want) in want.as_chunks::<4096>().0.iter().enumerate() {
                    let mut kinds = BTreeSet::new();
                    b.each_of(s, |b| drop(kinds.insert(b)));
                    assert_eq!(kinds, want.iter().copied().collect(), "round {round}: section {s}");
                    let done = b.section(s);
                    assert!((0..4096).all(|i| done.get(i) == want[i] as u16), "round {round}: section {s} when it is done");
                    assert!(kinds.len() > 1 || matches!(done.look(), crate::world::chunk::Inside::One(_)));
                }
            }
        }
    }
}
