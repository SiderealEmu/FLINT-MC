//! The seam between land of older versions and new land beside it (vanilla's `Blender` and
//! `BlendingData`): new terrain takes up the heights, the ground and the biomes at the rim of
//! old chunks and turns into its own within a few chunks.
//!
//! What a sum of many small numbers comes to hangs on their order, so old chunks are gone
//! through in the order of vanilla's hash map (`in_map_order`).

use super::biome::{BiomeId, NoiseBiomes};
use super::feature::level::Hm;
use super::noise::{NoiseStack, NormalNoise};
use super::rand::Random;
use super::terrain::Proto;
use crate::data::blocks::registry;
use crate::nbt::Compound;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The columns of an old chunk that are looked at: those along its north and west side
/// (`INSIDE`), and along its east and south side as if one cell further out.
const INSIDE: usize = 7;
const COLUMNS: usize = 16;
/// The height of each of those columns that is known.
pub type Heights = [Option<f32>; COLUMNS];
/// How far heights and biomes reach, in cells of 4 blocks and in chunks.
const RANGE: i32 = 27;
pub const RANGE_CHUNKS: i32 = 7;

/// Offsets of the chunks around one, clockwise from the north (`CompositeDirection.Direction8`).
pub const AROUND: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

/// The land of older versions near new chunks.
pub trait Past: Send + Sync {
    /// Whether any chunk within `range` of this one is of an older version.
    fn any_near(&self, cx: i32, cz: i32, range: i32) -> bool;
    /// What the land around it takes up from an old chunk; None for new ones.
    fn rim(&self, cx: i32, cz: i32) -> Option<Arc<Rim>>;
    /// The biomes of a chunk that is old, or was left half made after them.
    fn noise_biomes(&self, cx: i32, cz: i32) -> Option<Arc<NoiseBiomes>>;
    /// Whether everything saved is this version's own work, from this seed: then the starts that
    /// are saved are those it would make again, with what their pieces learned since.
    fn all_new(&self) -> bool;
    /// The structures that start in a chunk, as it was saved with them (`structures.starts`);
    /// None if nothing is saved.
    fn starts(&self, cx: i32, cz: i32) -> Option<Compound>;
}

/// The blocks and biomes of an old chunk (x and z within it).
pub trait OldLand {
    fn block(&self, x: i32, y: i32, z: i32) -> u16;
    /// The biome of the 4x4x4 blocks of a column (`x` and `z` 0 or 15 at the sides), by its quart y.
    fn biome(&self, x: i32, qy: i32, z: i32) -> BiomeId;
}

/// `BlendingData`.
pub struct Rim {
    /// The sections the older version had made: from..to.
    min_section: i32,
    max_section: i32,
    pub heights: Heights,
    densities: [Option<Vec<f32>>; COLUMNS],
    biomes: [Option<Vec<BiomeId>>; COLUMNS],
}

fn inside(x: i32, z: i32) -> usize {
    (3 - x + z) as usize
}

fn outside(x: i32, z: i32) -> usize {
    INSIDE + (x + 4 - z) as usize
}

/// The cell of a column within its chunk (4 is the first of the next chunk).
fn cell_of(i: usize) -> (i32, i32) {
    let i = i as i32;
    if i < INSIDE as i32 {
        ((3 - i).max(0), (i - 3).max(0))
    } else {
        let o = i - INSIDE as i32;
        (4 - (4 - o).max(0), 4 - (o - 4).max(0))
    }
}

struct Ground {
    surface: Vec<bool>,
    solid: Vec<bool>,
}

/// Which block states end the way down to the surface, and which are ground (not trees).
fn ground() -> &'static Ground {
    static G: OnceLock<Ground> = OnceLock::new();
    G.get_or_init(|| {
        let r = registry();
        let tags = crate::data::items::tags();
        let (leaves, logs) = (tags.block("leaves"), tags.block("logs"));
        const SURFACE: [&str; 11] = ["podzol", "gravel", "grass_block", "stone", "coarse_dirt", "sand", "red_sand", "mycelium", "snow_block", "terracotta", "dirt"];
        let states = 0..r.info.len() as u16;
        let name = |s: u16| r.block_of(s).name.trim_start_matches("minecraft:");
        let tree = |s: u16| {
            let b = r.block_index(s);
            [leaves, logs].iter().flatten().any(|t| t.contains(b)) || ["brown_mushroom_block", "red_mushroom_block"].contains(&name(s))
        };
        Ground {
            surface: states.clone().map(|s| SURFACE.contains(&name(s))).collect(),
            solid: states.map(|s| !tree(s) && !crate::data::behavior::empty_shape(s)).collect(),
        }
    })
}

impl Rim {
    pub const COLUMNS: usize = COLUMNS;

    /// Reads the rim of an old chunk. `old_around`: whether the chunks around it are old too, in
    /// the order of `AROUND`: a side is of use only where new land is next to it. `heights` are
    /// those worked out before, which hold whatever was built there since.
    pub fn read(land: &dyn OldLand, sections: (i32, i32), heights: Option<Heights>, old_around: [bool; 8]) -> Rim {
        let mut r = Rim {
            min_section: sections.0,
            max_section: sections.1.max(sections.0),
            heights: heights.unwrap_or_default(),
            densities: Default::default(),
            biomes: Default::default(),
        };
        if r.min_section == r.max_section {
            return r;
        }
        let [n, ne, e, se, s, _, w, nw] = old_around.map(|old| !old);
        let mut add = |index: usize, x: i32, z: i32| r.add_column(index, land, x, z);
        if n || w || nw {
            add(inside(0, 0), 0, 0);
        }
        if n {
            (1..4).for_each(|i| add(inside(i, 0), 4 * i, 0));
        }
        if w {
            (1..4).for_each(|i| add(inside(0, i), 0, 4 * i));
        }
        if e {
            (1..4).for_each(|i| add(outside(4, i), 15, 4 * i));
        }
        if s {
            (0..4).for_each(|i| add(outside(i, 4), 4 * i, 15));
        }
        if e && ne {
            add(outside(4, 0), 15, 0);
        }
        if e && s && se {
            add(outside(4, 4), 15, 15);
        }
        r
    }

    fn min_y(&self) -> i32 {
        self.min_section * 16
    }

    fn max_y(&self) -> i32 {
        self.max_section * 16 - 1
    }

    /// The first cell of 8 blocks a column of densities tells of.
    fn first_cell(&self) -> i32 {
        self.min_section * 2 + 1
    }

    fn add_column(&mut self, index: usize, land: &dyn OldLand, x: i32, z: i32) {
        let height = *self.heights[index].get_or_insert_with(|| {
            let ground = ground();
            (self.min_section * 16 + 1..self.max_section * 16).rev().find(|&y| ground.surface[land.block(x, y, z) as usize]).unwrap_or(self.min_section * 16) as f32
        });
        self.densities[index] = Some(self.density_column(land, x, z, height.floor() as i32));
        let quarts = self.min_y() >> 2..(self.max_y() + 1) >> 2;
        self.biomes[index] = Some(quarts.map(|qy| land.biome(x, qy, z)).collect());
    }

    fn density_column(&self, land: &dyn OldLand, x: i32, z: i32, height: i32) -> Vec<f32> {
        let ground = ground();
        let mut y = self.max_y() + 1;
        let mut one = || {
            y -= 1;
            if y >= self.min_y() && ground.solid[land.block(x, y, z) as usize] { 1.0f32 } else { -1.0 }
        };
        let mut seven = |one: &mut dyn FnMut() -> f32| (0..7).fold(0.0f32, |sum, _| sum + one());
        let count = (self.max_section - self.min_section) as usize * 2;
        let mut out = vec![-1.0f32; count];
        let mut last = seven(&mut one);
        for i in (0..count - 1).rev() {
            let between = one();
            let now = seven(&mut one);
            out[i] = (last + between + now) / 15.0;
            last = now;
        }
        let surface = height.div_euclid(8) - self.first_cell();
        if surface >= 0 && surface < count as i32 - 1 {
            let within = (height as f32 + 0.5) % 8.0 / 8.0;
            let above = (1.0 - within) / within;
            let max = super::interval::jmax(above, 1.0) * 0.25;
            out[surface as usize + 1] = -above / max;
            out[surface as usize] = 1.0 / max;
        }
        out
    }

    fn column(x: i32, z: i32) -> Option<usize> {
        if x == 4 || z == 4 {
            Some(outside(x, z))
        } else if x == 0 || z == 0 {
            Some(inside(x, z))
        } else {
            None
        }
    }

    fn height(&self, x: i32, z: i32) -> Option<f32> {
        self.heights[Self::column(x, z)?]
    }

    /// `getDensity`; `y` in cells of 8 blocks.
    fn density(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        if y == self.min_section * 2 {
            return Some(0.1);
        }
        let column = self.densities[Self::column(x, z)?].as_ref()?;
        let i = y - self.first_cell();
        (i >= 0).then(|| column.get(i as usize).map(|d| d * 0.1)).flatten()
    }
}

/// `Blender`, for one new chunk.
pub struct Blender {
    /// The old chunks in reach, in the order of vanilla's map, and those right beside this one.
    old: Vec<(i32, i32, Arc<Rim>)>,
    beside: Vec<usize>,
    at: HashMap<(i32, i32), usize>,
    /// The boxes of the old chunks around this one, for its caves: offset in blocks, middle and
    /// half of the height.
    boxes: Vec<(f64, f64, f64, f64)>,
    /// How much of the land is its own, and what is added to the rest, for the 5x5 cells of
    /// this chunk (from `cell`), by z and x.
    cell: (i32, i32),
    cells: [(f32, f32); 25],
}

/// The order in which vanilla's map of chunks (fastutil's `Long2ObjectOpenHashMap`) hands out
/// what was put into it.
fn in_map_order<T>(entries: Vec<(i32, i32, T)>) -> Vec<(i32, i32, T)> {
    use super::structure::{long_set_order, pack};
    let mut by_key: HashMap<i64, (i32, i32, T)> = HashMap::new();
    let keys: Vec<i64> = entries.into_iter().map(|e| (pack(e.0, e.1), e)).map(|(k, e)| (by_key.insert(k, e), k).1).collect();
    long_set_order(keys).into_iter().filter_map(|k| by_key.remove(&k)).collect()
}

fn shift_noise() -> &'static NoiseStack {
    static N: OnceLock<NoiseStack> = OnceLock::new();
    N.get_or_init(|| NormalNoise::parity(-3, &[1.0, 1.0, 1.0, 0.0]).create(&mut Random::xoroshiro(42)))
}

fn smooth(alpha: f64) -> f64 {
    3.0 * alpha * alpha - 2.0 * alpha * alpha * alpha
}

fn height_to_offset(height: f64) -> f64 {
    let y = height + 0.5;
    let m = (y % 8.0 + 8.0) % 8.0;
    (32.0 * (y - 128.0) - 3.0 * (y - 120.0) * m + 3.0 * m * m) / (128.0 * (32.0 - 3.0 * m))
}

/// A mean of values, those nearer weighing far more.
#[derive(Default)]
struct Mean {
    weights: f64,
    sum: f64,
    nearest: Option<f64>,
}

impl Mean {
    fn add(&mut self, value: f32, distance: f32) {
        let d = distance as f64;
        if self.nearest.is_none_or(|n| d < n) {
            self.nearest = Some(d);
        }
        let weight = 1.0 / (d * d * d * d);
        self.sum += value as f64 * weight;
        self.weights += weight;
    }
}

impl Blender {
    /// What a new chunk has to take up from old ones; None far from them.
    pub fn of(past: &dyn Past, cx: i32, cz: i32) -> Option<Blender> {
        if !past.any_near(cx, cz, RANGE_CHUNKS) {
            return None;
        }
        let mut old = Vec::new();
        for dx in -RANGE_CHUNKS..=RANGE_CHUNKS {
            for dz in -RANGE_CHUNKS..=RANGE_CHUNKS {
                if dx * dx + dz * dz <= (RANGE_CHUNKS + 1) * (RANGE_CHUNKS + 1)
                    && let Some(r) = past.rim(cx + dx, cz + dz)
                {
                    old.push((cx + dx, cz + dz, r));
                }
            }
        }
        if old.is_empty() {
            return None;
        }
        let near = |x: i32, z: i32| (x - cx).abs() <= 1 && (z - cz).abs() <= 1;
        let mut boxes = Vec::new();
        for (dx, dz) in AROUND {
            if let Some((_, _, r)) = old.iter().find(|o| (o.0, o.1) == (cx + dx, cz + dz)) {
                let half = (r.max_section - r.min_section) as f64 * 8.0;
                boxes.push(((dx * 16) as f64, (dz * 16) as f64, r.min_y() as f64 + half, half));
            }
        }
        // (The near ones were put into a map of their own.)
        let beside: Vec<(i32, i32, ())> = old.iter().filter(|o| near(o.0, o.1)).map(|o| (o.0, o.1, ())).collect();
        let old = in_map_order(old);
        let at: HashMap<_, _> = old.iter().enumerate().map(|(i, o)| ((o.0, o.1), i)).collect();
        let beside = in_map_order(beside).into_iter().map(|(x, z, ())| at[&(x, z)]).collect();
        let mut b = Blender { old, beside, at, boxes, cell: (cx * 4, cz * 4), cells: [(1.0, 0.0); 25] };
        b.cells = std::array::from_fn(|i| b.offset_of_cell(cx * 4 + i as i32 % 5, cz * 4 + i as i32 / 5));
        Some(b)
    }

    /// What an old chunk itself says of a cell at its side (`getBlendingDataValue`).
    fn fixed(&self, x: i32, z: i32, of: impl Fn(&Rim, i32, i32) -> Option<f32>) -> Option<f32> {
        let (cx, cz) = (x >> 2, z >> 2);
        let ask = |cx: i32, cz: i32| of(&self.old[*self.at.get(&(cx, cz))?].2, x - cx * 4, z - cz * 4);
        let (min_x, min_z) = (x & 3 == 0, z & 3 == 0);
        ask(cx, cz)
            .or_else(|| (min_x && min_z).then(|| ask(cx - 1, cz - 1)).flatten())
            .or_else(|| min_x.then(|| ask(cx - 1, cz)).flatten())
            .or_else(|| min_z.then(|| ask(cx, cz - 1)).flatten())
    }

    /// `blendOffsetAndFactor`.
    fn offset_of_cell(&self, x: i32, z: i32) -> (f32, f32) {
        if let Some(h) = self.fixed(x, z, |r, x, z| r.height(x, z)) {
            return (0.0, height_to_offset(h as f64) as f32);
        }
        let mut mean = Mean::default();
        for (cx, cz, r) in &self.old {
            for (i, h) in r.heights.iter().enumerate() {
                let Some(h) = h else { continue };
                let (tx, tz) = cell_of(i);
                let (dx, dz) = ((x - (cx * 4 + tx)) as f32, (z - (cz * 4 + tz)) as f32);
                let d = ((dx * dx + dz * dz) as f64).sqrt() as f32;
                if d <= RANGE as f32 {
                    mean.add(*h, d);
                }
            }
        }
        let Some(nearest) = mean.nearest else { return (1.0, 0.0) };
        let alpha = smooth((nearest / (RANGE + 1) as f64).clamp(0.0, 1.0));
        (alpha as f32, height_to_offset(mean.sum / mean.weights) as f32)
    }

    /// How much of the shape of the land at a column is its own (0 to 1), and the height, as an
    /// offset, for the rest.
    pub fn offset(&self, x: i32, z: i32) -> (f32, f32) {
        let (qx, qz) = (x >> 2, z >> 2);
        let (rx, rz) = (qx - self.cell.0, qz - self.cell.1);
        if (0..5).contains(&rx) && (0..5).contains(&rz) { self.cells[(rx + rz * 5) as usize] } else { self.offset_of_cell(qx, qz) }
    }

    /// `blendDensity`.
    pub fn density(&self, x: i32, y: i32, z: i32, own: f32) -> f32 {
        let (qx, cy, qz) = (x >> 2, y / 8, z >> 2);
        if let Some(d) = self.fixed(qx, qz, |r, x, z| r.density(x, cy, z)) {
            return d;
        }
        let mut mean = Mean::default();
        for &i in &self.beside {
            let (cx, cz, r) = &self.old[i];
            let first = r.first_cell();
            for (i, column) in r.densities.iter().enumerate() {
                let Some(column) = column else { continue };
                let (tx, tz) = cell_of(i);
                let (dx, dz) = ((qx - (cx * 4 + tx)) as f32, (qz - (cz * 4 + tz)) as f32);
                for at in (cy - 1 - first).max(0)..(cy + 1 - first).min(column.len() as i32) {
                    let dy = ((cy - (at + first)) * 2) as f32;
                    let d = ((dx * dx + dy * dy + dz * dz) as f64).sqrt() as f32;
                    if d <= 2.0 {
                        mean.add(column[at as usize] * 0.1, d);
                    }
                }
            }
        }
        let Some(nearest) = mean.nearest else { return own };
        super::noise::lerp_d((nearest / 3.0).clamp(0.0, 1.0), mean.sum / mean.weights, own as f64) as f32
    }

    /// The biomes of a new chunk, given its own.
    pub fn blend_biomes(&self, cx: i32, cz: i32, own: &mut NoiseBiomes) {
        let (from, to) = own.layers();
        for qy in from..to {
            for (qz, qx) in (0..4).flat_map(|z| (0..4).map(move |x| (z, x))) {
                if let Some(b) = self.biome(cx * 4 + qx, qy, cz * 4 + qz) {
                    own.biomes[NoiseBiomes::idx(qx, qy - from, qz)] = b;
                }
            }
        }
    }

    /// The biome the 4x4x4 blocks at these quarts take up from old land nearby, if any
    /// (`blendBiome`).
    pub fn biome(&self, x: i32, y: i32, z: i32) -> Option<BiomeId> {
        let mut nearest: Option<(f32, BiomeId)> = None;
        for (cx, cz, r) in &self.old {
            let i = y - (r.min_y() >> 2);
            for (c, column) in r.biomes.iter().enumerate() {
                let Some(&biome) = column.as_ref().and_then(|c| c.get(usize::try_from(i).ok()?)) else { continue };
                let (tx, tz) = cell_of(c);
                let (dx, dz) = ((x - (cx * 4 + tx)) as f32, (z - (cz * 4 + tz)) as f32);
                let d = ((dx * dx + dz * dz) as f64).sqrt() as f32;
                if d <= RANGE as f32 && nearest.is_none_or(|n| d < n.0) {
                    nearest = Some((d, biome));
                }
            }
        }
        let (d, biome) = nearest?;
        let shift = shift_noise().get(x as f64, 0.0, z as f64) * 12.0;
        let alpha = ((d + shift) / (RANGE + 1) as f32).clamp(0.0, 1.0);
        (alpha <= 0.5).then_some(biome)
    }

    /// Whether a cave may cut through a block of this chunk (`x` and `z` within it); None: caves
    /// are as everywhere.
    pub fn caves(&self) -> Option<impl Fn(i32, i32, i32) -> bool + '_> {
        let noise = shift_noise();
        (!self.boxes.is_empty()).then_some(move |x: i32, y: i32, z: i32| {
            let (x, y, z) = (x as f64, y as f64, z as f64);
            let sx = x + 0.5 + (noise.get(x, y, z) * 4.0) as f64;
            let sy = y + 0.5 + (noise.get(y, z, x) * 4.0) as f64;
            let sz = z + 0.5 + (noise.get(z, x, y) * 4.0) as f64;
            self.boxes.iter().any(|&(ox, oz, middle, half)| {
                let (dx, dy, dz) = ((sx - 8.0 - ox).abs() - 8.0, (sy - middle).abs() - half, (sz - 8.0 - oz).abs() - 8.0);
                let [dx, dy, dz] = [dx, dy, dz].map(|d| d.max(0.0));
                (dx * dx + dy * dy + dz * dz).sqrt() < 4.0
            })
        })
    }
}

/// `Blender.generateBorderTicks`: where an old chunk that gets its features ends, its water, lava
/// and leaves look around once its ticks begin. `chunks`: it (4) and those around it.
pub fn border_ticks(chunks: &mut [&mut Proto]) {
    let old = |p: &Proto| p.extra.kept.compound("blending_data").map(|b| [b.int("min_section"), b.int("max_section")].map(|s| s.unwrap_or(0) as i32));
    let Some([min_section, max_section]) = old(chunks[4]) else { return };
    let (min_y, max_y) = (min_section * 16, max_section * 16 - 1);
    // North, east, south and west.
    let new = [1, 5, 7, 3].map(|i| old(chunks[i]).is_none());
    let p = &mut *chunks[4];
    let tops = p.extra.heights[Hm::MotionBlocking as usize];
    let leaves = crate::data::items::tags().block("leaves");
    let r = registry();
    let facts = super::feature::level::facts();
    let mut look = |x: i32, y: i32, z: i32| {
        if y < p.min_y || y >= p.min_y + p.height {
            return;
        }
        let i = p.idx(x, y, z);
        let s = p.blocks[i];
        if leaves.is_some_and(|l| l.contains(r.block_index(s))) {
            p.post.push(i as u32);
        }
        if !facts.fluid(s).is_empty() {
            p.post.push(i as u32);
        }
    };
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        [min_y - 1, min_y, max_y, max_y + 1].into_iter().for_each(|y| look(x, y, z));
    }
    for (side, _) in new.into_iter().enumerate().filter(|(_, new)| *new) {
        for i in 0..16 {
            let (x, z) = [(i, 0), (15, i), (i, 15), (0, i)][side];
            let top = max_y.min(tops[(x + z * 16) as usize] - 1) + 1;
            (min_y..top).for_each(|y| look(x, y, z));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Old land that is flat, of one biome.
    struct Flat;

    impl OldLand for Flat {
        fn block(&self, _x: i32, y: i32, _z: i32) -> u16 {
            if y <= 100 { crate::world::ids::STONE } else { 0 }
        }

        fn biome(&self, _x: i32, _qy: i32, _z: i32) -> BiomeId {
            7
        }
    }

    /// Everything west of x 0 is old.
    struct West(Arc<Rim>);

    impl Past for West {
        fn any_near(&self, cx: i32, _cz: i32, range: i32) -> bool {
            cx - range < 0
        }
        fn rim(&self, cx: i32, _cz: i32) -> Option<Arc<Rim>> {
            (cx < 0).then(|| self.0.clone())
        }
        fn noise_biomes(&self, _cx: i32, _cz: i32) -> Option<Arc<NoiseBiomes>> {
            None
        }
        fn all_new(&self) -> bool {
            false
        }
        fn starts(&self, _cx: i32, _cz: i32) -> Option<Compound> {
            None
        }
    }

    #[test]
    fn columns_know_their_cells() {
        for i in 0..COLUMNS {
            let (x, z) = cell_of(i);
            assert_eq!(Rim::column(x, z), Some(i), "{x} {z}");
        }
    }

    #[test]
    fn new_land_meets_old_land() {
        // (New land lies to the east of it.)
        let around = AROUND.map(|(dx, _)| dx <= 0);
        let past = West(Arc::new(Rim::read(&Flat, (-4, 20), None, around)));
        assert!(Blender::of(&past, 40, 0).is_none(), "far away nothing is blended");
        let b = Blender::of(&past, 0, 3).unwrap();
        // At the side it is as high as the old land, and its own the farther it is away.
        assert_eq!(b.offset(0, 48), (0.0, height_to_offset(100.0) as f32));
        let own: Vec<f32> = (0..5).map(|x| b.offset(x * 4, 52).0).collect();
        assert!(own.windows(2).all(|w| w[0] < w[1]) && own[4] < 1.0, "{own:?}");
        // Solid below, open above, and its own again a few blocks on.
        assert!(b.density(0, 60, 48, -1.0) > 0.0 && b.density(0, 160, 48, 1.0) < 0.0);
        assert_eq!(b.density(15, 60, 48, -0.25), -0.25);
        // The biome reaches over, not without end.
        assert_eq!(b.biome(0, 10, 12), Some(7));
        assert_eq!(Blender::of(&past, 6, 3).and_then(|b| b.biome(27, 10, 12)), None);
    }
}
