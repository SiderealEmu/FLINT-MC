//! What a plugin makes land with ([`Plugin::make_chunk`](crate::Plugin::make_chunk)): a chunk to
//! put blocks into, smooth random numbers for hills, and dice that fall the same way each time.

use crate::{MadeChunk, WantedChunk};
use std::collections::HashMap;
use std::ops::{Bound, RangeBounds};

/// Air, which a chunk is full of until something else is put into it.
const AIR: u16 = 0;

/// A chunk of a world whose land the plugin makes ([`NewWorld::own`](crate::NewWorld::own)). Blocks
/// go by their place in the world; what lies in another chunk is left out, so a tower at the edge
/// can be built by each of the chunks it stands in, whole.
pub struct LandChunk {
    wanted: WantedChunk,
    palette: Vec<String>,
    places: HashMap<String, u16>,
    /// Room for all there can be, as soon as there is one: what grows bit by bit is copied each time.
    blocks: Vec<u16>,
    /// How many layers of `blocks` are in use. Above them is air.
    used: usize,
    contents: Vec<(u32, String)>,
    biomes: Vec<u8>,
    dressed: bool,
    pub(crate) nobody: bool,
}

/// A block a chunk knows already ([`LandChunk::kind`]): quicker to put down many times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LandBlock(u16);

/// What can be put into a chunk: a block as `set_block` takes it, or one the chunk knows.
pub trait IntoLandBlock {
    fn known(self, chunk: &mut LandChunk) -> LandBlock;
}
impl IntoLandBlock for LandBlock {
    fn known(self, _: &mut LandChunk) -> LandBlock {
        self
    }
}
impl IntoLandBlock for &str {
    fn known(self, chunk: &mut LandChunk) -> LandBlock {
        chunk.kind(self)
    }
}

impl LandChunk {
    pub(crate) fn new(wanted: WantedChunk) -> LandChunk {
        LandChunk {
            wanted,
            palette: vec!["minecraft:air".into()],
            places: HashMap::new(),
            blocks: Vec::new(),
            used: 0,
            contents: Vec::new(),
            biomes: Vec::new(),
            dressed: false,
            nobody: false,
        }
    }

    pub(crate) fn made(mut self) -> MadeChunk {
        self.blocks.truncate(self.used * 256);
        MadeChunk { palette: self.palette, blocks: self.blocks, contents: self.contents, biomes: self.biomes, dressed: self.dressed }
    }

    /// Which land is wanted: what the plugin said when it made the world.
    pub fn land(&self) -> &str {
        &self.wanted.land
    }
    /// The id of the world it is for: `mazes:hedge`.
    pub fn world(&self) -> &str {
        &self.wanted.world
    }
    /// The world's seed.
    pub fn seed(&self) -> i64 {
        self.wanted.seed
    }
    /// Which chunk it is. (Its blocks begin at 16 times this.)
    pub fn x(&self) -> i32 {
        self.wanted.x
    }
    pub fn z(&self) -> i32 {
        self.wanted.z
    }
    /// The lowest y there is.
    pub fn min_y(&self) -> i32 {
        self.wanted.min_y
    }
    /// How many blocks there are from `min_y` up.
    pub fn height(&self) -> i32 {
        self.wanted.height as i32
    }
    /// The (x, z) of all its 256 columns, in the world.
    pub fn columns(&self) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (x0, z0) = (self.wanted.x * 16, self.wanted.z * 16);
        (0..16).flat_map(move |z| (0..16).map(move |x| (x0 + x, z0 + z)))
    }
    /// Dice for this chunk, which fall the same way whenever it is made. Another `salt` for other
    /// things, so that one more tree does not move the treasure.
    pub fn dice(&self, salt: u32) -> Dice {
        Dice::at(self.wanted.seed, self.wanted.x, self.wanted.z, salt)
    }

    /// A block, as `set_block` takes it (`oak_stairs[facing=east]`, `gems:ruby_ore`), to put down
    /// many times.
    pub fn kind(&mut self, block: &str) -> LandBlock {
        if let Some(&at) = self.places.get(block) {
            return LandBlock(at);
        }
        let at = if matches!(block, "air" | "minecraft:air") { AIR } else { self.palette.len() as u16 };
        if at != AIR {
            self.palette.push(block.into());
        }
        self.places.insert(block.into(), at);
        LandBlock(at)
    }

    /// The place of a block in `blocks`, if it is in this chunk.
    fn place(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let layer = y - self.wanted.min_y;
        let mine = x >> 4 == self.wanted.x && z >> 4 == self.wanted.z && (0..self.height()).contains(&layer);
        mine.then(|| layer as usize * 256 + ((z & 15) * 16 + (x & 15)) as usize)
    }

    /// Something is put into the layers below this one.
    fn use_to(&mut self, layer: usize) {
        if self.blocks.is_empty() {
            self.blocks = vec![AIR; self.wanted.height as usize * 256];
        }
        self.used = self.used.max(layer);
    }

    fn put(&mut self, at: usize, b: LandBlock) {
        if b.0 != AIR {
            self.use_to(at / 256 + 1);
        }
        if let Some(to) = self.blocks.get_mut(at) {
            *to = b.0;
        }
    }

    /// Put a block somewhere in the world. What is not in this chunk is left out.
    pub fn set(&mut self, x: i32, y: i32, z: i32, block: impl IntoLandBlock) {
        let b = block.known(self);
        if let Some(at) = self.place(x, y, z) {
            self.put(at, b);
        }
    }

    /// Fill a column: `chunk.fill(x, z, ..60, "stone")`. No beginning is the bottom of the world.
    pub fn fill(&mut self, x: i32, z: i32, ys: impl RangeBounds<i32>, block: impl IntoLandBlock) {
        let b = block.known(self);
        let (low, high) = self.layers(ys);
        if low < high
            && let Some(at) = self.place(x, low, z)
        {
            let layers = (high - low) as usize;
            if b.0 != AIR {
                self.use_to(at / 256 + layers);
            }
            let end = (at + layers * 256).min(self.blocks.len());
            // (Four layers at a time: columns are what land is mostly made of.)
            let mut four = self.blocks[at.min(end)..end].chunks_exact_mut(4 * 256);
            for part in &mut four {
                (part[0], part[256], part[512], part[768]) = (b.0, b.0, b.0, b.0);
            }
            four.into_remainder().iter_mut().step_by(256).for_each(|to| *to = b.0);
        }
    }

    /// Fill a box, from one corner to the other, both included, as far as it is in this chunk.
    pub fn fill_box(&mut self, from: [i32; 3], to: [i32; 3], block: impl IntoLandBlock) {
        let b = block.known(self);
        let span = |i: usize| (from[i].min(to[i]), from[i].max(to[i]));
        let ((x0, x1), (y0, y1), (z0, z1)) = (span(0), span(1), span(2));
        let (cx, cz) = (self.wanted.x * 16, self.wanted.z * 16);
        for z in z0.max(cz)..=z1.min(cz + 15) {
            for x in x0.max(cx)..=x1.min(cx + 15) {
                self.fill(x, z, y0..=y1, b);
            }
        }
    }

    /// A range of y as far as the world goes: from, and up to but without.
    fn layers(&self, ys: impl RangeBounds<i32>) -> (i32, i32) {
        let (bottom, top) = (self.min_y(), self.min_y() + self.height());
        let low = match ys.start_bound() {
            Bound::Included(&y) => y,
            Bound::Excluded(&y) => y.saturating_add(1),
            Bound::Unbounded => bottom,
        };
        let high = match ys.end_bound() {
            Bound::Included(&y) => y.saturating_add(1),
            Bound::Excluded(&y) => y,
            Bound::Unbounded => top,
        };
        (low.max(bottom), high.min(top))
    }

    /// What was put there. None: it is in another chunk.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Option<&str> {
        let at = self.place(x, y, z)?;
        Some(&self.palette[self.blocks.get(at).copied().unwrap_or(AIR) as usize])
    }

    /// The highest block of a column that is not air.
    pub fn top(&self, x: i32, z: i32) -> Option<i32> {
        let at = self.place(x, self.min_y(), z)?;
        (0..self.used).rev().find(|layer| self.blocks[layer * 256 + at] != AIR).map(|layer| self.min_y() + layer as i32)
    }

    /// What is in a block that was put there, or written on it, as `/data` shows it:
    /// `{LootTable: "minecraft:chests/simple_dungeon"}`.
    pub fn contents(&mut self, x: i32, y: i32, z: i32, data: &str) {
        if let Some(at) = self.place(x, y, z)
            && at < self.used * 256
        {
            self.contents.push((at as u32, data.into()));
        }
    }

    /// The biome of a column, by its place in the list the plugin gave with the world. (Each four
    /// by four columns have one: what is said last counts.)
    pub fn biome(&mut self, x: i32, z: i32, biome: usize) {
        if self.place(x, self.min_y(), z).is_some() {
            if self.biomes.is_empty() {
                self.biomes = vec![0; 16];
            }
            let cell = (((z & 15) >> 2) * 4 + ((x & 15) >> 2)) as usize;
            for at in (cell..self.biomes.len()).step_by(16) {
                self.biomes[at] = biome as u8;
            }
        }
    }

    /// The biome at one height, as in a cave. (Each four by four by four blocks have one.)
    pub fn biome_at(&mut self, x: i32, y: i32, z: i32, biome: usize) {
        if self.place(x, y, z).is_some() {
            let floors = self.height() as usize / 4;
            let column = if self.biomes.is_empty() { vec![0; 16] } else { std::mem::take(&mut self.biomes) };
            self.biomes = if column.len() == 16 { column.repeat(floors) } else { column };
            let cell = (((z & 15) >> 2) * 4 + ((x & 15) >> 2)) as usize;
            let floor = (y - self.min_y()) as usize / 4;
            self.biomes[floor * 16 + cell] = biome as u8;
        }
    }

    /// Have the game put the ground on the `stone` that belongs to the biome: grass and earth, sand,
    /// snow, deepslate and bedrock far below. Everything that is not stone stays as it is.
    pub fn dress(&mut self) {
        self.dressed = true;
    }
}

/// The last step of a hash: every bit of `h` counts for all of what comes out.
fn mix(mut h: u32) -> u32 {
    h = (h ^ h >> 16).wrapping_mul(0x85eb_ca6b);
    h = (h ^ h >> 13).wrapping_mul(0xc2b2_ae35);
    h ^ h >> 16
}

/// A place and a seed as one number.
fn hash(seed: u32, x: i32, y: i32, z: i32) -> u32 {
    let h = seed ^ (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    mix(h)
}

fn fold(seed: i64) -> u32 {
    seed as u32 ^ mix((seed >> 32) as u32)
}

/// Numbers between -1 and 1 that change smoothly from place to place, the same for the same seed:
/// for hills, caves, and whatever else has no edges (Perlin's noise).
///
/// <!-- code: let chunk: LandChunk -->
/// ```ignore
/// let hills = Noise::new(chunk.seed(), 4);
/// let stone = chunk.kind("stone");
/// for (x, z) in chunk.columns() {
///     // Hills about 200 blocks wide and up to 40 high.
///     let top = 70 + (hills.at(x as f64 / 200.0, z as f64 / 200.0) * 40.0) as i32;
///     chunk.fill(x, z, ..top, stone);
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Noise {
    seeds: Vec<u32>,
}

impl Noise {
    /// `octaves` is how fine it gets: each next one is twice as fine as the one before and counts
    /// half as much. One is round hills, four or five are rough ones.
    pub fn new(seed: i64, octaves: u32) -> Noise {
        let first = fold(seed);
        Noise { seeds: (0..octaves.max(1)).map(|o| mix(first.wrapping_add(o.wrapping_mul(0x9e37_79b9)))).collect() }
    }

    /// On a plane. From one whole number to the next is about half a hill.
    pub fn at(&self, x: f64, z: f64) -> f64 {
        self.sum::<true>(x, 0.0, z)
    }

    /// In space: caves are where this is near 0, or higher than something.
    pub fn at3(&self, x: f64, y: f64, z: f64) -> f64 {
        self.sum::<false>(x, y, z)
    }

    /// `PLANE`: y is 0.
    #[inline]
    fn sum<const PLANE: bool>(&self, x: f64, y: f64, z: f64) -> f64 {
        CUBES.with_borrow_mut(|cubes| {
            let (mut sum, mut most, mut weight, mut fine) = (0.0, 0.0, 1.0, 1.0);
            for &seed in &self.seeds {
                sum += weight * perlin::<PLANE>(cubes, seed, x * fine, y * fine, z * fine);
                most += weight;
                weight /= 2.0;
                fine *= 2.0;
            }
            (sum / most).clamp(-1.0, 1.0)
        })
    }
}

/// A cube of the noise, from one whole number to the next: where its eight corners point. Land is asked for block by
/// block, and hundreds of them lie in the same cube.
#[derive(Clone, Copy)]
struct Cube {
    seed: u32,
    at: [i32; 3],
    /// How many corners are known: none, the four below, or all eight.
    known: u32,
    /// Four bits for each, by `dy * 4 + dz * 2 + dx`: which of `DIRECTIONS`.
    corners: u32,
}

/// How many cubes are remembered. (A chunk needs some 30, few of which should want the same place.)
const CUBES_KEPT: usize = 256;

thread_local! {
    static CUBES: std::cell::RefCell<[Cube; CUBES_KEPT]> =
        const { std::cell::RefCell::new([Cube { seed: 0, at: [0; 3], known: 0, corners: 0 }; CUBES_KEPT]) };
}

/// The twelve directions from the middle of a cube to its edges, four of them twice.
const DIRECTIONS: [[f64; 3]; 16] = {
    let mut all = [[0.0; 3]; 16];
    let mut h = 0;
    while h < 16 {
        let (one, other) = (if h & 1 == 0 { 1.0 } else { -1.0 }, if h & 2 == 0 { 1.0 } else { -1.0 });
        all[h] = match h {
            0..4 => [one, other, 0.0],
            4..8 => [one, 0.0, other],
            12 | 14 => [other, one, 0.0],
            _ => [0.0, one, other],
        };
        h += 1;
    }
    all
};

impl Cube {
    /// Get to know so many corners.
    #[cold]
    #[inline(never)]
    fn look(&mut self, seed: u32, at: [i32; 3], known: u32) {
        let [x, y, z] = at;
        let corner = |i: i32| (hash(seed, x.wrapping_add(i & 1), y.wrapping_add(i >> 2), z.wrapping_add(i >> 1 & 1)) & 15) << (i * 4);
        *self = Cube { seed, at, known, corners: (0..known as i32).map(corner).sum() };
    }
}

#[inline]
fn perlin<const PLANE: bool>(cubes: &mut [Cube; CUBES_KEPT], seed: u32, x: f64, y: f64, z: f64) -> f64 {
    let (x0, y0, z0) = (x.floor(), if PLANE { 0.0 } else { y.floor() }, z.floor());
    let (fx, fy, fz) = (x - x0, y - y0, z - z0);
    let at = [x0 as i64 as i32, y0 as i64 as i32, z0 as i64 as i32];
    // (On a plane there is nothing above to go towards.)
    let known = if PLANE || fy == 0.0 { 4 } else { 8 };
    // Cubes side by side have places side by side.
    let place = seed.wrapping_add(at[0] as u32).wrapping_add((at[2] as u32).wrapping_mul(7)).wrapping_add((at[1] as u32).wrapping_mul(53));
    let cube = &mut cubes[place as usize % CUBES_KEPT];
    if cube.seed != seed || cube.at != at || cube.known < known {
        cube.look(seed, at, known);
    }
    let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let mid = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let (u, w) = (ease(fx), ease(fz));
    let floor = |corners: u32, y: f64| {
        let corner = |i: u32, x: f64, z: f64| {
            let to = &DIRECTIONS[(corners >> (i * 4) & 15) as usize];
            if PLANE { to[0] * x + to[2] * z } else { to[0] * x + to[1] * y + to[2] * z }
        };
        mid(mid(corner(0, fx, fz), corner(1, fx - 1.0, fz), u), mid(corner(2, fx, fz - 1.0), corner(3, fx - 1.0, fz - 1.0), u), w)
    };
    if known == 4 { floor(cube.corners, 0.0) } else { mid(floor(cube.corners, fy), floor(cube.corners >> 16, fy - 1.0), ease(fy)) }
}

/// Dice that fall the same way each time they are thrown in the same place of the same world.
#[derive(Clone, Debug)]
pub struct Dice(u32);

impl Dice {
    /// Dice for a place: a chunk, a block, a cell of a maze.
    pub fn at(seed: i64, x: i32, z: i32, salt: u32) -> Dice {
        Dice(hash(fold(seed), x, salt as i32, z))
    }
    /// Any number there is.
    pub fn throw(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ self.0 >> 15).wrapping_mul(self.0 | 1);
        t ^= t.wrapping_add((t ^ t >> 7).wrapping_mul(t | 61));
        t ^ t >> 14
    }
    /// From 0 to below `n`.
    pub fn below(&mut self, n: u32) -> u32 {
        ((self.throw() as u64 * n as u64) >> 32) as u32
    }
    /// From one number to another, both included.
    pub fn between(&mut self, low: i32, high: i32) -> i32 {
        low + self.below((high - low).max(0) as u32 + 1) as i32
    }
    /// True this often: 0.25 is one time in four.
    pub fn chance(&mut self, often: f64) -> bool {
        (self.throw() as f64) < often * 4_294_967_296.0
    }
    /// One of several things.
    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len() as u32) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(x: i32, z: i32) -> LandChunk {
        LandChunk::new(WantedChunk { world: "a:b".into(), land: "hills".into(), seed: 7, x, z, min_y: -64, height: 384 })
    }

    #[test]
    fn blocks_go_where_they_belong() {
        let mut c = chunk(-1, 2);
        let stone = c.kind("stone");
        assert_eq!((c.kind("stone"), c.kind("air"), c.kind("minecraft:air")), (stone, LandBlock(0), LandBlock(0)));
        c.set(-1, -64, 32, stone);
        c.set(0, -64, 32, "gold_block");
        c.set(-1, -65, 32, "gold_block");
        c.set(-16, 400, 32, "gold_block");
        assert_eq!((c.get(-1, -64, 32), c.get(-2, -64, 32), c.get(0, -64, 32)), (Some("stone"), Some("minecraft:air"), None));
        c.fill(-16, 47, ..-60, "dirt");
        c.fill(-16, 47, -60..=-60, "grass_block");
        assert_eq!((c.top(-16, 47), c.top(-1, 32), c.top(-5, 40), c.top(5, 40)), (Some(-60), Some(-64), None, None));
        c.fill_box([-3, 10, 60], [30, 8, 46], "bricks");
        let bricks = c.columns().filter(|&(x, z)| c.top(x, z) == Some(10)).count();
        assert_eq!(bricks, 3 * 2);
        c.contents(-3, 9, 46, "{a:1}");
        c.contents(-3, 9, 48, "{a:1}");
        c.contents(-3, 300, 46, "{a:1}");
        let m = c.made();
        assert_eq!(m.palette, ["minecraft:air", "stone", "gold_block", "dirt", "grass_block", "bricks"]);
        assert_eq!(m.blocks.len(), (10 + 64 + 1) * 256);
        assert_eq!(m.blocks[15], 1);
        assert_eq!(m.contents, [((9 + 64) * 256 + 14 * 16 + 13, "{a:1}".to_string())]);
        assert!(m.biomes.is_empty() && !m.dressed);
    }

    #[test]
    fn biomes_are_said_by_column_and_by_height() {
        let mut c = chunk(0, 0);
        c.biome(5, 15, 2);
        c.biome(16, 0, 3);
        assert_eq!(c.biomes, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0]);
        c.biome_at(0, -57, 0, 1);
        assert_eq!((c.biomes.len(), c.biomes[16], c.biomes[0], c.biomes[13], c.biomes[95 * 16 + 13]), (96 * 16, 1, 0, 2, 2));
        c.biome(0, 0, 4);
        assert_eq!((c.biomes[0], c.biomes[16], c.biomes[95 * 16]), (4, 4, 4));
    }

    #[test]
    fn noise_is_smooth_and_the_same_each_time() {
        let n = Noise::new(-5, 4);
        let (mut low, mut high, mut jump) = (0f64, 0f64, 0f64);
        for i in 0..20_000 {
            let (x, z) = (i as f64 * 0.037 - 300.0, i as f64 * -0.011);
            let v = n.at(x, z);
            (low, high) = (low.min(v), high.max(v));
            jump = jump.max((v - n.at(x + 0.001, z)).abs());
        }
        assert!(low < -0.4 && high > 0.4 && jump < 0.01, "{low} {high} {jump}");
        for i in 0..1000 {
            let (x, z) = (i as f64 * 0.31 - 99.0, i as f64 * 0.17 - 88.0);
            assert_eq!(n.at(x, z).to_bits(), n.at3(x, 0.0, z).to_bits());
        }
        assert_ne!(n.at(1.3, 2.6), Noise::new(-6, 4).at(1.3, 2.6));
        // (It is 0 on whole numbers, where the first octave has its corners.)
        assert_eq!(Noise::new(3, 1).at3(4.0, -2.0, 9.0), 0.0);
        // The JavaScript SDK says the same.
        assert_eq!(format!("{:.12}", Noise::new(1 << 40 | 99, 3).at3(1.25, -7.5, 1000.125)), "-0.156054760729");
    }

    /// The noise as it is said to be, without remembering anything.
    fn plain(n: &Noise, at: [f64; 3]) -> f64 {
        let perlin = |seed: u32, x: f64, y: f64, z: f64| {
            let (x0, y0, z0) = (x.floor(), y.floor(), z.floor());
            let (fx, fy, fz) = (x - x0, y - y0, z - z0);
            let (ix, iy, iz) = (x0 as i64 as i32, y0 as i64 as i32, z0 as i64 as i32);
            let corner = |dx: i32, dy: i32, dz: i32| {
                let (x, y, z) = (fx - dx as f64, fy - dy as f64, fz - dz as f64);
                let h = hash(seed, ix.wrapping_add(dx), iy.wrapping_add(dy), iz.wrapping_add(dz)) & 15;
                let u = if h < 8 { x } else { y };
                let v = if h < 4 {
                    y
                } else if h == 12 || h == 14 {
                    x
                } else {
                    z
                };
                (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
            };
            let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
            let mid = |a: f64, b: f64, t: f64| a + (b - a) * t;
            let (u, v, w) = (ease(fx), ease(fy), ease(fz));
            let floor = |dy: i32| mid(mid(corner(0, dy, 0), corner(1, dy, 0), u), mid(corner(0, dy, 1), corner(1, dy, 1), u), w);
            if fy == 0.0 { floor(0) } else { mid(floor(0), floor(1), v) }
        };
        let (mut sum, mut most, mut weight, mut fine) = (0.0, 0.0, 1.0, 1.0);
        for &seed in &n.seeds {
            sum += weight * perlin(seed, at[0] * fine, at[1] * fine, at[2] * fine);
            most += weight;
            weight /= 2.0;
            fine *= 2.0;
        }
        (sum / most).clamp(-1.0, 1.0)
    }

    #[test]
    fn noise_that_remembers_its_cubes_is_the_same_to_the_last_bit() {
        let noises: Vec<Noise> = (0..7).map(|i| Noise::new(i * 77_777 - 3, i as u32 % 5 + 1)).collect();
        let mut dice = Dice::at(1, 2, 3, 4);
        let same = |n: &Noise, at: [f64; 3]| assert_eq!(n.at3(at[0], at[1], at[2]).to_bits(), plain(n, at).to_bits(), "{at:?}");
        // As land asks: side by side, on a plane and in space, several noises in turns.
        for i in 0..40_000 {
            let (x, z) = ((i % 200) as f64 / 13.0 - 7.0, (i / 200) as f64 / 13.0 - 7.0);
            same(&noises[i % 7], [x, if i % 3 == 0 { 0.0 } else { (i % 11) as f64 / 4.0 - 1.0 }, z]);
        }
        // And anywhere, on whole numbers too, and further out than whole numbers go.
        for i in 0..100_000 {
            let wide = [3.0, 1e3, 1e9, 1e12, 1e20][i % 5];
            let mut any = || {
                let v = (dice.throw() as f64 / 2_147_483_648.0 - 1.0) * wide;
                if dice.chance(0.2) { v.round() } else { v }
            };
            same(&noises[i % 7], [any(), any(), any()]);
        }
    }

    #[test]
    fn dice_fall_the_same_way() {
        let mut d = Dice::at(-1, 3, -4, 9);
        let throws: Vec<u32> = (0..3).map(|_| d.throw()).collect();
        assert_eq!(throws, [3_256_867_271, 1_349_137_909, 1_475_694_183]);
        let mut many = [0; 6];
        (0..6000).for_each(|_| many[d.below(6) as usize] += 1);
        assert!(many.iter().all(|&n| (850..1150).contains(&n)), "{many:?}");
        assert!((0..100).all(|_| (-2..=2).contains(&d.between(-2, 2))));
        assert!(!d.chance(0.0) && d.chance(1.0) && [4, 5].contains(d.pick(&[4, 5])));
    }
}
