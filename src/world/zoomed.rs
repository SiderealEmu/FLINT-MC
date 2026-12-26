//! The biomes of a section as what they were made from.
//!
//! A biome is chosen for every 4 x 4 x 4 blocks, and the border between two is then ragged by
//! chance (`biome::block_biome`): a block has the biome of the nearest cell, and every cell is moved a
//! little, by the world's seed and its place. Saved chunks have the outcome, a biome for each block. That is
//! hard to make small, above all in the sky, where one ragged border lies above the next and nobody
//! looks at them: a quarter of all that chunks take in memory was that. But whoever knows the seed needs only
//! the cells, a few bits each. One block is found nearly as fast (mostly all cells around it are the
//! same), and a whole section is laid out again in some microseconds.
//!
//! The cells are worked out from the blocks ([`lay`]), and only where every single block then comes out
//! as it is: what a command or a plugin has set otherwise stays as it was.

use super::bricks::{Bricks, Yard};
use super::chunk::Blocks;
use super::worldgen::biome::cell_moved;

/// Where a chunk is, and the seed of its world's borders (`biome::zoom_seed`).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub seed: i64,
    pub cx: i32,
    pub cz: i32,
}

/// Cells along each side that have a say in a section: its four, and one beyond on each side.
const SIDE: usize = 6;
pub const CELLS: usize = SIDE * SIDE * SIDE;
/// Rooms between them: the blocks in one lie between the same eight cells. (Two blocks wide at the edge
/// of the section, else four.)
const ROOMS: usize = 5;

/// The numbers in front: the seed, the place of the first cell (x, z, y), in how many bits a cell is
/// (as a power of two), and which of the patterns each layer of cells has, four bits each. Then the patterns, and
/// at the end the palette (`Bricks::with_palette`).
const FRONT: usize = 12;

/// Numbers a layer of cells takes.
fn pattern(shift: usize) -> usize {
    (SIDE * SIDE << shift).div_ceil(16)
}

/// A section, as [`lay`] wrote it.
#[derive(Clone, Copy, Debug)]
pub struct Zoomed<'a>(&'a [u16]);

/// How far each of the cells is moved, as far as anybody asked.
struct Moves {
    seed: i64,
    first: [i32; 3],
    known: [[f64; 3]; CELLS],
}

impl Moves {
    fn new(seed: i64, first: [i32; 3]) -> Moves {
        Moves { seed, first, known: [[f64::NAN; 3]; CELLS] }
    }

    fn of(&mut self, [x, y, z]: [usize; 3]) -> [f64; 3] {
        let to = &mut self.known[cell(x, y, z)];
        if to[0].is_nan() {
            *to = cell_moved(self.seed, self.first[0] + x as i32, self.first[1] + y as i32, self.first[2] + z as i32);
        }
        *to
    }

    /// Which of the eight cells around a room (numbered as in `corner`) is the nearest to each of the 64
    /// places in it: x fastest, then z, then y.
    fn nearest(&mut self, room: [usize; 3]) -> [u8; 64] {
        let mut squares: Squares = [[[0.0; 4]; 3]; 8];
        for (i, of) in squares.iter_mut().enumerate() {
            let by = self.of(corner(room, i));
            for (axis, far) in [i >> 2, i >> 1 & 1, i & 1].into_iter().enumerate() {
                for (at, to) in of[axis].iter_mut().enumerate() {
                    let d = at as f64 / 4.0 - far as f64 + by[axis];
                    *to = d * d;
                }
            }
        }
        nearest(&squares, room)
    }
}

/// Of eight cells, along each axis, the squares of the distances to the four places in a room.
type Squares = [[[f64; 4]; 3]; 8];

/// Which of them is the nearest to each place that has a block of the section.
fn nearest(squares: &Squares, room: [usize; 3]) -> [u8; 64] {
    #[inline(always)]
    fn run(squares: &Squares, [_, y, z]: [usize; 3]) -> [u8; 64] {
        let mut all = [0; 64];
        // (The outermost rooms are half outside.)
        let inside = |p: usize| if p == 0 { 2..4 } else if p == ROOMS - 1 { 0..2 } else { 0..4 };
        for y in inside(y) {
            for z in inside(z) {
                let (mut least, mut nearest) = ([f64::INFINITY; 4], [0u64; 4]);
                for (i, of) in (0u64..).zip(squares) {
                    // (In the order in which vanilla adds them up.)
                    let beside = of[2][z] + of[1][y];
                    for x in 0..4 {
                        let d = beside + of[0][x];
                        let nearer = d < least[x];
                        least[x] = if nearer { d } else { least[x] };
                        nearest[x] = if nearer { i } else { nearest[x] };
                    }
                }
                let to = y << 4 | z << 2;
                for x in 0..4 {
                    all[to | x] = nearest[x] as u8;
                }
            }
        }
        all
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        #[target_feature(enable = "avx2")]
        fn wide(squares: &Squares, room: [usize; 3]) -> [u8; 64] {
            run(squares, room)
        }
        // SAFETY: the processor can do it.
        return unsafe { wide(squares, room) };
    }
    run(squares, room)
}

#[inline(always)]
fn cell(x: usize, y: usize, z: usize) -> usize {
    (y * SIDE + z) * SIDE + x
}

/// One of the eight cells around a room.
#[inline(always)]
fn corner([x, y, z]: [usize; 3], i: usize) -> [usize; 3] {
    [x + (i >> 2), y + (i >> 1 & 1), z + (i & 1)]
}

#[inline(always)]
fn around(room: [usize; 3]) -> [usize; 8] {
    std::array::from_fn(|i| {
        let [x, y, z] = corner(room, i);
        cell(x, y, z)
    })
}

/// The blocks along an axis that are in a room: from two before its second cell on.
#[inline(always)]
fn along(p: usize) -> std::ops::Range<usize> {
    (p * 4).max(2) - 2..(p * 4 + 2).min(16)
}

/// Calls for each block in a room, with its number in the section and its place in the room.
#[inline(always)]
fn blocks([x, y, z]: [usize; 3], mut f: impl FnMut(usize, usize)) {
    for by in along(y) {
        for bz in along(z) {
            for bx in along(x) {
                f(by << 8 | bz << 4 | bx, (by + 2 & 3) << 4 | (bz + 2 & 3) << 2 | bx + 2 & 3);
            }
        }
    }
}

/// What the rooms side by side along x have, for each block of the row.
#[inline(always)]
fn row(rooms: [u16; ROOMS]) -> [u16; 16] {
    std::array::from_fn(|x| rooms[(x + 2) >> 2])
}

/// Nobody knows yet.
const OPEN: u16 = u16::MAX;
/// Rooms of several biomes would each have it theirs.
const SEVERAL: u16 = u16::MAX - 1;

/// The cells a section's biomes (places in a palette) come from. None if there are no such cells.
fn cells_of(values: &[u16; 4096], moves: &mut Moves) -> Option<[u16; CELLS]> {
    // What is certain: a block has it from there.
    let mut sure = [OPEN; CELLS];
    fn see(values: &[u16; 4096], moves: &mut Moves, room: [usize; 3], sure: &mut [u16; CELLS]) -> Option<()> {
        let (nearest, cells) = (moves.nearest(room), around(room));
        let mut fits = true;
        blocks(room, |i, at| {
            let c = &mut sure[cells[nearest[at] as usize]];
            if *c == OPEN {
                *c = values[i];
            }
            fits &= *c == values[i];
        });
        fits.then_some(())
    }
    // Where there is but one biome it makes no difference which cell is the nearest, as long as all eight are of it.
    let mut wish = [OPEN; CELLS];
    let mut even = [([0; 3], 0); ROOMS * ROOMS * ROOMS];
    let mut n = 0;
    let rows = values.as_chunks::<16>().0;
    for y in 0..ROOMS {
        for z in 0..ROOMS {
            let from = &rows[along(y).start << 4 | along(z).start];
            let first: [u16; ROOMS] = std::array::from_fn(|x| from[along(x).start]);
            let (all, mut other) = (row(first), [0; 16]);
            for y in along(y) {
                for z in along(z) {
                    let row = &rows[y << 4 | z];
                    for x in 0..16 {
                        other[x] |= row[x] ^ all[x];
                    }
                }
            }
            for x in 0..ROOMS {
                let room = [x, y, z];
                if other[along(x)].iter().any(|d| *d != 0) {
                    see(values, moves, room, &mut sure)?;
                    continue;
                }
                for c in around(room) {
                    wish[c] = if wish[c] == OPEN || wish[c] == first[x] { first[x] } else { SEVERAL };
                }
                even[n] = (room, first[x]);
                n += 1;
            }
        }
    }
    // Otherwise the others may not be the nearest anywhere.
    for &(room, one) in &even[..n] {
        if around(room).iter().any(|&c| wish[c] == SEVERAL || sure[c] != OPEN && sure[c] != one) {
            see(values, moves, room, &mut sure)?;
        }
    }
    for (c, wish) in sure.iter_mut().zip(wish) {
        if *c == OPEN {
            // (If it is nobody's, it may as well be the first of the palette.)
            *c = if wish < SEVERAL { wish } else { 0 };
        }
    }
    Some(sure)
}

/// Writes a section's biomes behind `out` as their cells, `palette` after them (`Yard::put`). False, and
/// nothing is written, if they are not what comes of any cells. `section` counts from height 0.
pub fn lay(values: &[u16; 4096], palette: &[u16], bits: u8, at: Spot, section: i32, out: &mut Vec<u16>) -> bool {
    if palette.len() > 256 {
        return false;
    }
    let first = [at.cx * 4 - 1, section * 4 - 1, at.cz * 4 - 1];
    if i16::try_from(first[1]).is_err() {
        return false;
    }
    let Some(cells) = cells_of(values, &mut Moves::new(at.seed, first)) else { return false };
    write(&cells, palette, bits, at.seed, first, out);
    true
}

/// A section whose cells are known, as places in `palette`: for land that is made. `first`: which cell of the
/// world the first one is, one outside the section on each side.
pub fn of_cells(cells: &[u16; CELLS], palette: &[u16], bits: u8, seed: i64, first: [i32; 3]) -> Blocks {
    let mut out = Vec::with_capacity(FRONT + CELLS);
    write(cells, palette, bits, seed, first, &mut out);
    Blocks::cells(Yard::new(Yard::room(out.len())).put(out.into_iter()))
}

fn write(cells: &[u16; CELLS], palette: &[u16], bits: u8, seed: i64, first: [i32; 3], out: &mut Vec<u16>) {
    let shift = [2, 4, 16].iter().filter(|most| palette.len() > **most).count();
    let from = out.len();
    out.extend((0..4).map(|k| (seed >> (k * 16)) as u16));
    out.extend([first[0], first[2]].iter().flat_map(|v| [*v as u16, (*v >> 16) as u16]));
    out.extend([first[1] as u16, shift as u16, 0, 0]);
    let len = pattern(shift);
    for (y, layer) in cells.as_chunks::<{ SIDE * SIDE }>().0.iter().enumerate() {
        let start = out.len();
        out.resize(start + len, 0);
        for (i, &v) in layer.iter().enumerate() {
            out[start + (i << shift >> 4)] |= v << ((i << shift) & 15);
        }
        // Above the ground, a layer is as the one below.
        let (before, new) = out[from + FRONT..].split_at(start - from - FRONT);
        let which = before.chunks(len).position(|p| p == new);
        if which.is_some() {
            out.truncate(start);
        }
        out[from + 10 + y / 4] |= (which.unwrap_or((start - from - FRONT) / len) as u16) << (y % 4 * 4);
    }
    Bricks::with_palette(palette, bits, out);
}

impl<'a> Zoomed<'a> {
    /// What `lay` wrote.
    pub fn new(all: &'a [u16]) -> Self {
        Zoomed(all)
    }

    pub fn raw(&self) -> &'a [u16] {
        self.0
    }

    pub fn palette(&self) -> (&'a [u16], u8) {
        let [front @ .., n, bits] = self.0 else { unreachable!("there are cells") };
        (&front[front.len() - *n as usize..], *bits as u8)
    }

    fn moves(&self) -> Moves {
        let (seed, first) = self.front();
        Moves::new(seed, first)
    }

    fn front(&self) -> (i64, [i32; 3]) {
        let d = self.0;
        let two = |i: usize| (d[i] as u32 | (d[i + 1] as u32) << 16) as i32;
        ((0..4).rev().fold(0, |all, k| all << 16 | d[k] as i64), [two(4), d[8] as i16 as i32, two(6)])
    }

    #[inline]
    fn cell(&self, [x, y, z]: [usize; 3]) -> u16 {
        let (d, shift) = (self.0, self.0[9] as usize);
        let which = (d[10 + y / 4] >> (y % 4 * 4) & 15) as usize;
        let at = (z * SIDE + x) << shift;
        d[FRONT + which * pattern(shift) + (at >> 4)] >> (at & 15) & ((1u32 << (1 << shift)) - 1) as u16
    }

    /// The place in the palette of block `i` (y << 8 | z << 4 | x).
    pub fn get(&self, i: usize) -> u16 {
        let (x, y, z) = ((i & 15) + 2, (i >> 8) + 2, (i >> 4 & 15) + 2);
        let room = [x >> 2, y >> 2, z >> 2];
        let cells: [u16; 8] = std::array::from_fn(|i| self.cell(corner(room, i)));
        if cells == [cells[0]; 8] {
            return cells[0];
        }
        let (seed, first) = self.front();
        let place = [x & 3, y & 3, z & 3].map(|p| p as f64 / 4.0);
        let (mut least, mut nearest) = (f64::INFINITY, 0);
        for i in 0..8 {
            let at = corner(room, i);
            let by = cell_moved(seed, first[0] + at[0] as i32, first[1] + at[1] as i32, first[2] + at[2] as i32);
            let far = [i >> 2, i >> 1 & 1, i & 1];
            let [dx, dy, dz]: [f64; 3] = std::array::from_fn(|a| place[a] - far[a] as f64 + by[a]);
            let d = dz * dz + dy * dy + dx * dx;
            if d < least {
                (least, nearest) = (d, i);
            }
        }
        cells[nearest]
    }

    /// All of them.
    pub fn unpack(&self, out: &mut [u16; 4096]) {
        let mut moves = self.moves();
        let all: [u16; CELLS] = std::array::from_fn(|i| self.cell([i % SIDE, i / (SIDE * SIDE), i / SIDE % SIDE]));
        let rows = out.as_chunks_mut::<16>().0;
        for y in 0..ROOMS {
            for z in 0..ROOMS {
                // As if there were but one biome in each room, and then those where there are more.
                let even = row(std::array::from_fn(|x| all[cell(x, y, z)]));
                for y in along(y) {
                    rows[y << 4..][along(z)].fill(even);
                }
                for x in 0..ROOMS {
                    let cells = around([x, y, z]).map(|c| all[c]);
                    if cells != [cells[0]; 8] {
                        let nearest = moves.nearest([x, y, z]);
                        blocks([x, y, z], |i, at| rows[i >> 4][i & 15] = cells[nearest[at] as usize]);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::worldgen::biome::{block_biome, zoom_seed};
    use super::*;

    /// Random land with cells of a few biomes, here in lumps and there all mixed up.
    pub fn land(rng: &mut fastrand::Rng, spot: Spot, section: i32) -> (Vec<u16>, [u16; 4096]) {
        let (kinds, lumps, salt) = (rng.u16(1..12), rng.i32(1..6), rng.u64(..));
        let mut noise = |x: i32, y: i32, z: i32| {
            let of = [x.div_euclid(lumps), y.div_euclid(lumps * 2), z.div_euclid(lumps)];
            (of.iter().fold(salt, |h, v| (h ^ *v as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23)) % kinds as u64) as u8
        };
        let mut palette = Vec::new();
        let values = std::array::from_fn(|i| {
            let (x, y, z) = (i as i32 & 15, i as i32 >> 8, i as i32 >> 4 & 15);
            let v = block_biome(spot.seed, spot.cx * 16 + x, section * 16 + y, spot.cz * 16 + z, &mut noise) as u16 + 40;
            palette.iter().position(|p| *p == v).unwrap_or_else(|| {
                palette.push(v);
                palette.len() - 1
            }) as u16
        });
        (palette, values)
    }

    /// Every block has the biome it had, asked for alone or with all others, anywhere in the world.
    #[test]
    fn borders_come_back_as_they_were() {
        let mut rng = fastrand::Rng::with_seed(26);
        let (mut took, mut out) = (0, Vec::new());
        for round in 0..300 {
            let far = [16, 2_000, 1_875_000][round % 3];
            let spot = Spot { seed: zoom_seed(rng.i64(..)), cx: rng.i32(-far..far), cz: rng.i32(-far..far) };
            let section = rng.i32(-8..40);
            let (palette, values) = land(&mut rng, spot, section);
            out.clear();
            out.push(7);
            assert!(lay(&values, &palette, 5, spot, section, &mut out), "round {round}: they come from cells");
            let z = Zoomed::new(&out[1..]);
            assert_eq!(z.palette(), (&palette[..], 5));
            let mut back = [0; 4096];
            z.unpack(&mut back);
            assert!(back == values, "round {round}");
            assert!((0..4096).all(|i| z.get(i) == values[i]), "round {round}, one by one");
            took += out.len() * 2;
        }
        assert!(took / 300 < 260, "{} bytes a section", took / 300);
    }

    /// What nobody's cells could give is left alone, and what they could is right.
    #[test]
    fn other_biomes_are_not_touched() {
        let mut rng = fastrand::Rng::with_seed(27);
        let (mut kept, mut out) = (0, Vec::new());
        for round in 0..400 {
            let spot = Spot { seed: rng.i64(..), cx: rng.i32(-99..99), cz: rng.i32(-99..99) };
            let (mut palette, mut values) = land(&mut rng, spot, 3);
            palette.push(200);
            // One block, a few, or a box of them.
            for _ in 0..rng.usize(1..4) {
                let (at, size) = (rng.usize(..4096), [0, 0, 1, 4][rng.usize(..4)]);
                for i in 0..4096 {
                    if [0, 4, 8].iter().all(|s| (i >> s & 15usize).abs_diff(at >> s & 15) <= size) {
                        values[i] = rng.u16(..palette.len() as u16);
                    }
                }
            }
            out.clear();
            if lay(&values, &palette, 4, spot, 3, &mut out) {
                let mut back = [0; 4096];
                Zoomed::new(&out).unpack(&mut back);
                assert!(back == values, "round {round}");
                kept += 1;
            } else {
                assert!(out.is_empty());
            }
        }
        assert!(kept < 200, "{kept} of 400 were taken for borders");
        // (Another world's borders are not this one's.)
        let spot = Spot { seed: 5, cx: 3, cz: 4 };
        let found = (0..50).filter(|_| {
            let (palette, values) = land(&mut rng, spot, 3);
            palette.len() > 1 && lay(&values, &palette, 4, Spot { seed: 6, ..spot }, 3, &mut Vec::new())
        });
        assert_eq!(found.count(), 0);
    }

    /// `cargo test --release zoomed_bench -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn zoomed_bench() {
        let mut rng = fastrand::Rng::with_seed(1);
        let spot = Spot { seed: zoom_seed(7), cx: 3, cz: 4 };
        let all: Vec<_> = (0..2000).map(|_| land(&mut rng, spot, 3)).filter(|(p, _)| p.len() > 1).collect();
        let n = all.len() as u32;
        let (mut out, mut ends) = (Vec::new(), vec![0]);
        let t = std::time::Instant::now();
        for (palette, values) in &all {
            assert!(lay(values, palette, 4, spot, 3, &mut out));
            ends.push(out.len());
        }
        println!("{n} sections, {} bytes each, laid out in {:?}", out.len() * 2 / n as usize, t.elapsed() / n);
        let those = || ends.windows(2).map(|e| Zoomed::new(&out[e[0]..e[1]]));
        let (t, mut back) = (std::time::Instant::now(), [0; 4096]);
        those().for_each(|z| z.unpack(std::hint::black_box(&mut back)));
        println!("unpacked in {:?}", t.elapsed() / n);
        let t = std::time::Instant::now();
        let sum: u64 = those().map(|z| (0..64).map(|i| z.get(i * 1021 & 4095) as u64).sum::<u64>()).sum();
        println!("one block {:?} ({sum})", t.elapsed() / (n * 64));
    }
}
