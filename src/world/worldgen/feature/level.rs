//! The world a feature sees while chunks generate (`WorldGenRegion` at the features step):
//! the 3x3 proto chunks around the chunk being decorated, their heightmaps, and the block
//! facts placement code asks about.

use super::super::biome::BiomeId;
use super::super::rand::Random;
use super::super::structure::FINALIZE;
use super::super::layers::Values;
use super::super::terrain::Proto;
use crate::data::generated::AIR;
use crate::data::reloaded::Reloaded;
use crate::world::chunk::{HM_MOTION_BLOCKING, HM_MOTION_BLOCKING_NO_LEAVES, HM_OCEAN_FLOOR, HM_WORLD_SURFACE, hm_test, not_air};
use crate::data::blocks::{flag, registry};
use crate::data::items::{Bits, tags};
use std::collections::BTreeMap;
use std::sync::OnceLock;

// ---------------------------------------------------------------- positions and directions

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct P {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl P {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        P { x, y, z }
    }
    #[inline]
    pub fn offset(self, x: i32, y: i32, z: i32) -> Self {
        P { x: self.x + x, y: self.y + y, z: self.z + z }
    }
    #[inline]
    pub fn above(self) -> Self {
        self.offset(0, 1, 0)
    }
    #[inline]
    pub fn below(self) -> Self {
        self.offset(0, -1, 0)
    }
    #[inline]
    pub fn above_n(self, n: i32) -> Self {
        self.offset(0, n, 0)
    }
    #[inline]
    pub fn below_n(self, n: i32) -> Self {
        self.offset(0, -n, 0)
    }
    #[inline]
    pub fn rel(self, d: Dir) -> Self {
        let (x, y, z) = d.step();
        self.offset(x, y, z)
    }
    #[inline]
    pub fn rel_n(self, d: Dir, n: i32) -> Self {
        let (x, y, z) = d.step();
        self.offset(x * n, y * n, z * n)
    }
    #[inline]
    pub fn at_y(self, y: i32) -> Self {
        P { y, ..self }
    }
    #[inline]
    pub fn add(self, o: P) -> Self {
        self.offset(o.x, o.y, o.z)
    }
    #[inline]
    pub fn sub(self, o: P) -> Self {
        self.offset(-o.x, -o.y, -o.z)
    }
    /// `BlockPos.distSqr` (to the other position, both corners).
    #[inline]
    pub fn dist_sqr(self, o: P) -> f64 {
        let (dx, dy, dz) = ((self.x - o.x) as f64, (self.y - o.y) as f64, (self.z - o.z) as f64);
        dx * dx + dy * dy + dz * dz
    }
    /// `Vec3i.closerThan`.
    #[inline]
    pub fn closer_than(self, o: P, d: f64) -> bool {
        self.dist_sqr(o) < d * d
    }
    #[inline]
    pub fn manhattan(self, o: P) -> i32 {
        (self.x - o.x).abs() + (self.y - o.y).abs() + (self.z - o.z).abs()
    }
    /// `BlockPos.asLong`, for hash ordering where vanilla iterates a hash set.
    #[inline]
    pub fn as_long(self) -> i64 {
        ((self.x as i64 & 0x3FFFFFF) << 38) | ((self.z as i64 & 0x3FFFFFF) << 12) | (self.y as i64 & 0xFFF)
    }
}

/// `Direction`, in vanilla's ordinal order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Dir {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Dir {
    pub const ALL: [Dir; 6] = [Dir::Down, Dir::Up, Dir::North, Dir::South, Dir::West, Dir::East];
    /// `Direction.Plane.HORIZONTAL` order.
    pub const HORIZONTAL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];
    pub const VERTICAL: [Dir; 2] = [Dir::Up, Dir::Down];

    #[inline]
    pub fn step(self) -> (i32, i32, i32) {
        match self {
            Dir::Down => (0, -1, 0),
            Dir::Up => (0, 1, 0),
            Dir::North => (0, 0, -1),
            Dir::South => (0, 0, 1),
            Dir::West => (-1, 0, 0),
            Dir::East => (1, 0, 0),
        }
    }
    #[inline]
    pub fn opposite(self) -> Dir {
        match self {
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }
    /// `getClockWise` (around the y axis).
    pub fn clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
            d => d,
        }
    }
    pub fn counter_clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::West,
            Dir::West => Dir::South,
            Dir::South => Dir::East,
            Dir::East => Dir::North,
            d => d,
        }
    }
    pub fn name(self) -> &'static str {
        ["down", "up", "north", "south", "west", "east"][self as usize]
    }
    pub fn from_name(s: &str) -> Option<Dir> {
        Dir::ALL.iter().copied().find(|d| d.name() == s)
    }
    /// 0 = x, 1 = y, 2 = z.
    pub fn axis(self) -> u8 {
        match self {
            Dir::West | Dir::East => 0,
            Dir::Down | Dir::Up => 1,
            _ => 2,
        }
    }
    pub fn is_horizontal(self) -> bool {
        self.axis() != 1
    }
    /// `Direction.getRandom`.
    pub fn random(r: &mut Random) -> Dir {
        Dir::ALL[r.next_int_bound(6) as usize]
    }
    /// `Direction.Plane.HORIZONTAL.getRandomDirection`.
    pub fn random_horizontal(r: &mut Random) -> Dir {
        Dir::HORIZONTAL[r.next_int_bound(4) as usize]
    }
    /// `Direction.from2DDataValue` (south, west, north, east).
    pub fn from_2d(i: i32) -> Dir {
        [Dir::South, Dir::West, Dir::North, Dir::East][i.rem_euclid(4) as usize]
    }
    /// `get2DDataValue` (-1 for up and down).
    pub fn data_2d(self) -> i32 {
        match self {
            Dir::South => 0,
            Dir::West => 1,
            Dir::North => 2,
            Dir::East => 3,
            _ => -1,
        }
    }
}

/// `Util.shuffledCopy` / `Util.shuffle` for a small list (Fisher-Yates from the end).
pub fn shuffle<T>(v: &mut [T], r: &mut Random) {
    let mut i = v.len();
    while i > 1 {
        let j = r.next_int_bound(i as i32) as usize;
        v.swap(i - 1, j);
        i -= 1;
    }
}

// ---------------------------------------------------------------- block facts

pub struct Facts {
    faces: Vec<u32>,
    fluid: Vec<u8>,
    occlusion: Vec<u8>,
}

pub fn facts() -> &'static Facts {
    static F: OnceLock<Facts> = OnceLock::new();
    F.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../../../assets/block_faces.bin");
        let mut out = Vec::new();
        assert!(crate::net::deflate::inflate(false, RAW, &mut out, 1 << 20), "block_faces.bin");
        let n = u32::from_le_bytes(out[..4].try_into().unwrap()) as usize;
        let mut faces = Vec::with_capacity(n);
        let mut fluid = Vec::with_capacity(n);
        let mut occlusion = Vec::with_capacity(n);
        for i in 0..n {
            let o = 4 + i * 6;
            faces.push(u32::from_le_bytes(out[o..o + 4].try_into().unwrap()));
            fluid.push(out[o + 4]);
            occlusion.push(out[o + 5]);
        }
        // Blocks plugins add have the faces of the block they have the form of.
        let r = crate::data::blocks::registry();
        r.extend_forms(&mut faces);
        r.extend_forms(&mut fluid);
        r.extend_forms(&mut occlusion);
        Facts { faces, fluid, occlusion }
    })
}

pub const FLUID_NONE: u8 = 0;
pub const FLUID_WATER: u8 = 1;
pub const FLUID_LAVA: u8 = 2;

/// A block state's fluid (`getFluidState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluid {
    pub kind: u8,
    pub amount: u8,
    pub source: bool,
}

impl Fluid {
    pub fn is_empty(self) -> bool {
        self.kind == FLUID_NONE
    }
    pub fn is_water(self) -> bool {
        self.kind == FLUID_WATER
    }
    pub fn is_lava(self) -> bool {
        self.kind == FLUID_LAVA
    }
    pub fn is_source_of(self, kind: u8) -> bool {
        self.kind == kind && self.source
    }
}

impl Facts {
    /// How many block states there are.
    pub fn states(&self) -> usize {
        self.faces.len()
    }
    /// `isFaceSturdy(.., FULL)`.
    #[inline]
    pub fn sturdy(&self, s: u16, d: Dir) -> bool {
        self.faces[s as usize] >> (d as u32) & 1 != 0
    }
    #[inline]
    pub fn sturdy_center(&self, s: u16, d: Dir) -> bool {
        self.faces[s as usize] >> (6 + d as u32) & 1 != 0
    }
    #[inline]
    pub fn sturdy_rigid(&self, s: u16, d: Dir) -> bool {
        self.faces[s as usize] >> (12 + d as u32) & 1 != 0
    }
    /// `Block.isFaceFull(getCollisionShape(..), d)`.
    #[inline]
    pub fn collision_face_full(&self, s: u16, d: Dir) -> bool {
        self.faces[s as usize] >> (18 + d as u32) & 1 != 0
    }
    /// `!getCollisionShape(..).getFaceShape(d).isEmpty()`.
    #[inline]
    pub fn collision_face_any(&self, s: u16, d: Dir) -> bool {
        self.faces[s as usize] >> (25 + d as u32) & 1 != 0
    }
    #[inline]
    pub fn collision_full_block(&self, s: u16) -> bool {
        self.faces[s as usize] >> 24 & 1 != 0
    }
    /// `Block.isShapeFullBlock(getFaceOcclusionShape(d))`.
    #[inline]
    pub fn occludes_face(&self, s: u16, d: Dir) -> bool {
        self.occlusion[s as usize] >> (d as u8) & 1 != 0
    }
    #[inline]
    pub fn fluid(&self, s: u16) -> Fluid {
        let f = self.fluid[s as usize];
        Fluid { kind: f & 7, amount: (f >> 3) & 15, source: f & 0x80 != 0 }
    }
}

#[inline]
pub fn info_has(s: u16, f: u32) -> bool {
    registry().info(s).has(f)
}
#[inline]
pub fn is_air(s: u16) -> bool {
    info_has(s, flag::AIR)
}
/// `BlockState.isSolid` (legacy solid).
#[inline]
pub fn is_solid(s: u16) -> bool {
    info_has(s, flag::SOLID)
}
#[inline]
pub fn replaceable(s: u16) -> bool {
    info_has(s, flag::REPLACEABLE)
}
#[inline]
pub fn liquid(s: u16) -> bool {
    info_has(s, flag::LIQUID)
}
#[inline]
pub fn has_block_entity(s: u16) -> bool {
    info_has(s, flag::BLOCK_ENTITY)
}
#[inline]
pub fn solid_render(s: u16) -> bool {
    info_has(s, flag::SOLID_RENDER)
}
#[inline]
pub fn block_of(s: u16) -> u16 {
    registry().block_index(s)
}
#[inline]
pub fn block_name(s: u16) -> &'static str {
    registry().block_of(s).name
}

/// A block's index by name (panics on unknown names: callers pass vanilla names).
pub fn block_index(name: &str) -> u16 {
    let r = registry();
    let b = r.block(name).unwrap_or_else(|| panic!("unknown block {name}"));
    r.block_index(b.default)
}
/// A block's default state by name.
pub fn default_state(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("unknown block {name}")).default
}

/// A block tag by name (`#minecraft:` optional).
pub fn tag(name: &str) -> &'static Bits {
    static EMPTY: Bits = Bits::empty();
    tags().block(name).unwrap_or(&EMPTY)
}

#[inline]
pub fn in_tag(s: u16, t: &Bits) -> bool {
    t.contains(block_of(s))
}

/// Block indices and tags the feature code checks often.
pub struct Blocks {
    pub air: u16,
    pub cave_air: u16,
    pub void_air: u16,
    pub water: u16,
    pub lava: u16,
    pub bedrock: u16,
    pub leaves: &'static Bits,
    pub logs: &'static Bits,
    pub dirt: &'static Bits,
    pub s_air: u16,
    pub s_cave_air: u16,
    pub s_void_air: u16,
    pub s_water: u16,
    pub s_lava: u16,
}

pub fn blocks() -> &'static Blocks {
    static B: Reloaded<Blocks> = Reloaded::new();
    B.get_or_init(|| Blocks {
        air: block_index("air"),
        cave_air: block_index("cave_air"),
        void_air: block_index("void_air"),
        water: block_index("water"),
        lava: block_index("lava"),
        bedrock: block_index("bedrock"),
        leaves: tag("leaves"),
        logs: tag("logs"),
        dirt: tag("dirt"),
        s_air: default_state("air"),
        s_cave_air: default_state("cave_air"),
        s_void_air: default_state("void_air"),
        s_water: default_state("water"),
        s_lava: default_state("lava"),
    })
}

/// What there is outside the build range.
#[cold]
#[inline(never)]
fn void_air() -> u16 {
    blocks().s_void_air
}

/// Fast property access: a property's position in a block's state numbering.
pub fn prop_value(s: u16, name: &str) -> Option<&'static str> {
    registry().prop(s, name)
}
pub fn with_prop(s: u16, name: &str, value: &str) -> u16 {
    registry().with_prop(s, name, value)
}
pub fn has_prop(s: u16, name: &str) -> bool {
    registry().block_of(s).props.iter().any(|p| p.name == name)
}
pub fn prop_bool(s: u16, name: &str) -> bool {
    prop_value(s, name) == Some("true")
}
pub fn prop_int(s: u16, name: &str) -> Option<i32> {
    prop_value(s, name).and_then(|v| v.parse().ok())
}

// ---------------------------------------------------------------- heightmaps

/// `Heightmap.Types`, in vanilla order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Hm {
    WorldSurfaceWg = 0,
    WorldSurface = 1,
    OceanFloorWg = 2,
    OceanFloor = 3,
    MotionBlocking = 4,
    MotionBlockingNoLeaves = 5,
}

impl Hm {
    pub fn from_name(s: &str) -> Option<Hm> {
        Some(match s {
            "WORLD_SURFACE_WG" => Hm::WorldSurfaceWg,
            "WORLD_SURFACE" => Hm::WorldSurface,
            "OCEAN_FLOOR_WG" => Hm::OceanFloorWg,
            "OCEAN_FLOOR" => Hm::OceanFloor,
            "MOTION_BLOCKING" => Hm::MotionBlocking,
            "MOTION_BLOCKING_NO_LEAVES" => Hm::MotionBlockingNoLeaves,
            _ => return None,
        })
    }
    /// The heightmap's opacity test.
    pub fn opaque(self, s: u16) -> bool {
        match self {
            Hm::WorldSurfaceWg | Hm::WorldSurface => !is_air(s),
            Hm::OceanFloorWg | Hm::OceanFloor => hm_test(HM_OCEAN_FLOOR, s),
            Hm::MotionBlocking => hm_test(HM_MOTION_BLOCKING, s),
            Hm::MotionBlockingNoLeaves => hm_test(HM_MOTION_BLOCKING_NO_LEAVES, s),
        }
    }
}

/// The heightmaps a chunk keeps updated once its terrain is done (`ChunkStatus.FINAL_HEIGHTMAPS`).
pub const FINAL: [Hm; 4] = [Hm::WorldSurface, Hm::OceanFloor, Hm::MotionBlocking, Hm::MotionBlockingNoLeaves];

/// What the features step adds to a proto chunk: heightmaps, block entities, ticks.
#[derive(Clone, Default)]
pub struct Extra {
    /// First free y (absolute) per heightmap type and column (x + z * 16).
    pub heights: Vec<[i32; 256]>,
    /// Non-air blocks per section (`hasOnlyAir`).
    pub non_air: Vec<u16>,
    /// Block entities by block index: None is vanilla's "DUMMY" (a fresh block entity).
    pub block_entities: BTreeMap<u32, Option<crate::nbt::Compound>>,
    /// Scheduled fluid and block ticks: (block index, fluid or block state, delay).
    pub fluid_ticks: Vec<(u32, u16, i32)>,
    pub block_ticks: Vec<(u32, u16, i32)>,
    /// Entities features add (end crystals), as saved entity data with "id" and "Pos".
    pub entities: Vec<crate::nbt::Compound>,
    /// Biomes in the chunk's biome palettes (`collectBiomesInPalette`), as a bit set.
    pub palette: [u64; 4],
    /// Nobody made it (`worldgen::own`): it is empty for now, and never saved.
    pub missing: u32,
    /// Of a chunk that was saved half made: what of its data goes on with it as it is (its
    /// structures, the ticks it had, `blending_data`).
    pub kept: crate::nbt::Compound,
}

impl Proto {
    /// After the terrain step: prime the final heightmaps and copy the worldgen ones
    /// (`ChunkStatusTasks.generateNoise`), and count non-air blocks.
    pub fn prime(&mut self) {
        let mut e = std::mem::take(&mut self.extra);
        e.heights = vec![[self.min_y; 256]; 6];
        let sections = (self.height / 16) as usize;
        e.non_air = vec![0; sections];
        for (n, s) in e.non_air.iter_mut().zip(self.blocks.sections()) {
            *n = match s {
                Values::All(b) => if is_air(b) { 0 } else { 4096 },
                Values::Few(s) => not_air(&s.plain()),
                Values::Each(s) => not_air(s),
            };
        }
        let tops = self.blocks.tops();
        for (h, kind) in [(Hm::WorldSurface, HM_WORLD_SURFACE), (Hm::OceanFloor, HM_OCEAN_FLOOR), (Hm::MotionBlocking, HM_MOTION_BLOCKING), (Hm::MotionBlockingNoLeaves, HM_MOTION_BLOCKING_NO_LEAVES)] {
            for (to, top) in e.heights[h as usize].iter_mut().zip(&tops[kind]) {
                *to = self.min_y + *top as i32;
            }
        }
        e.heights[Hm::WorldSurfaceWg as usize] = e.heights[Hm::WorldSurface as usize];
        e.heights[Hm::OceanFloorWg as usize] = e.heights[Hm::OceanFloor as usize];
        self.extra = e;
    }

    #[inline]
    pub fn first_free(&self, hm: Hm, x: i32, z: i32) -> i32 {
        self.extra.heights[hm as usize][(x + z * 16) as usize]
    }

    /// `ProtoChunk.setBlockState` with the final heightmaps kept current. Returns the old state.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, s: u16) -> Option<u16> {
        if y < self.min_y || y >= self.min_y + self.height {
            return None;
        }
        let sec = ((y - self.min_y) >> 4) as usize;
        let was_empty = self.extra.non_air[sec] == 0;
        let b = blocks();
        if was_empty && s == b.s_air {
            return Some(s);
        }
        let i = self.idx(x, y, z);
        let old = self.blocks[i];
        self.blocks.set(i, s);
        match (is_air(old), is_air(s)) {
            (true, false) => self.extra.non_air[sec] += 1,
            (false, true) => self.extra.non_air[sec] -= 1,
            _ => {}
        }
        let col = (x + z * 16) as usize;
        for h in FINAL {
            let first = self.extra.heights[h as usize][col];
            if y <= first - 2 {
                continue;
            }
            if h.opaque(s) {
                if y >= first {
                    self.extra.heights[h as usize][col] = y + 1;
                }
            } else if first - 1 == y {
                let mut ny = self.min_y;
                let mut yy = y - 1;
                while yy >= self.min_y {
                    if h.opaque(self.blocks[self.idx(x, yy, z)]) {
                        ny = yy + 1;
                        break;
                    }
                    yy -= 1;
                }
                self.extra.heights[h as usize][col] = ny;
            }
        }
        Some(old)
    }

    /// `LevelChunkSection.setBlockState` straight on the section (ores): no heightmaps.
    #[inline]
    pub fn set_raw(&mut self, x: i32, y: i32, z: i32, s: u16) {
        let sec = ((y - self.min_y) >> 4) as usize;
        let i = self.idx(x, y, z);
        let old = self.blocks[i];
        self.blocks.set(i, s);
        match (is_air(old), is_air(s)) {
            (true, false) => self.extra.non_air[sec] += 1,
            (false, true) => self.extra.non_air[sec] -= 1,
            _ => {}
        }
    }

    /// `set_raw` for the blocks of columns, all in the chunk: of each `z * 16 + x`, the lowest and the highest. `to` says
    /// what a block becomes, if anything, and how many blocks more that is not air. How many there are that became something.
    pub fn replace_up(&mut self, columns: &[(usize, i32, i32)], mut to: impl FnMut(u16) -> Option<(u16, i16)>) -> usize {
        let Some(low) = columns.iter().map(|c| c.1 - self.min_y).min() else { return 0 };
        let high = columns.iter().map(|c| c.2 - self.min_y).max().unwrap();
        let mut n = 0;
        for section in low as usize / 16..=high as usize / 16 {
            let some = match self.blocks.section(section) {
                Values::All(b) => to(b).is_some(),
                Values::Few(few) => few.values().iter().any(|&b| to(b).is_some()),
                Values::Each(_) => true,
            };
            if !some {
                continue;
            }
            let blocks = self.blocks.array_of(section);
            let first = self.min_y + section as i32 * 16;
            let mut more = 0;
            for &(place, low, high) in columns {
                for y in (low - first).max(0)..=(high - first).min(15) {
                    let b = &mut blocks[y as usize * 256 + place];
                    if let Some((new, m)) = to(*b) {
                        *b = new;
                        more += m;
                        n += 1;
                    }
                }
            }
            if more != 0 {
                let there = &mut self.extra.non_air[section];
                *there = there.wrapping_add_signed(more);
            }
        }
        n
    }

    /// `ProtoChunk.getBlockState`: void air outside the build range, air in sections with
    /// nothing but air (which can be of other kinds).
    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        let up = y.wrapping_sub(self.min_y);
        if up as u32 >= self.height as u32 {
            return void_air();
        }
        let s = self.blocks[((up * 16 + z) * 16 + x) as usize];
        if s != AIR && self.extra.non_air.get((up >> 4) as usize) == Some(&0) { AIR } else { s }
    }

    /// The 27 blocks around one that is not at the chunk's edge: `Region::around`.
    fn around(&self, x: i32, y: i32, z: i32) -> [u16; 27] {
        let mut out = [0; 27];
        for dy in 0..3 {
            let up = y + dy as i32 - 1 - self.min_y;
            let some = self.extra.non_air.get((up >> 4) as usize) != Some(&0);
            if let Some(layer) = self.blocks.plain_layer(up as usize).filter(|_| some) {
                for dz in 0..3 {
                    let from = ((z - 1) * 16 + x - 1) as usize + dz * 16;
                    let row: &[u16; 3] = layer[from..from + 3].try_into().unwrap();
                    for dx in 0..3 {
                        out[dx * 9 + dy * 3 + dz] = row[dx];
                    }
                }
            } else {
                for i in 0..9 {
                    out[i / 3 * 9 + dy * 3 + i % 3] = self.block(x + i as i32 / 3 - 1, y + dy as i32 - 1, z + i as i32 % 3 - 1);
                }
            }
        }
        out
    }

    /// Fills `extra.palette` from the block biomes and each section's first noise biome.
    pub fn collect_palette(&mut self, section_first: impl Fn(usize) -> BiomeId) {
        let mut set = [0u64; 4];
        let mut add = |b: BiomeId| set[b as usize / 64] |= 1 << (b % 64);
        for i in 0..self.biomes.sections() {
            add(section_first(i));
            self.biomes.each_of(i, &mut add);
        }
        self.extra.palette = set;
    }
}

// ---------------------------------------------------------------- the region

/// `WorldGenRegion` around a chunk being decorated: reads and writes within one chunk.
pub struct Region<'a> {
    /// The (2r + 1)² chunks around the centre, index (dz + r) * (2r + 1) + (dx + r).
    pub chunks: Vec<&'a mut Proto>,
    pub cx: i32,
    pub cz: i32,
    /// Chunks on each side of the centre: 1 (3x3) for world generation; /place template
    /// uses a bigger area so a whole template goes in at once, like vanilla's live world.
    pub r: i32,
    pub min_y: i32,
    pub height: i32,
    pub sea_level: i32,
    pub seed: i64,
    /// `VerticalAnchor.Context.from(generator, level)`: the generator's noise range clamped
    /// to the dimension, with the generator's sea level.
    pub anchors: super::super::df::Anchors,
    /// `ChunkGenerator.getGenDepth`.
    pub gen_depth: i32,
    /// `getRandom()`: the "worldgen_region_random" positional random at the chunk's corner.
    pub random: Random,
    /// Live worlds only (None while chunks generate): the worldgen heightmaps as a full
    /// chunk has them in vanilla. `LevelChunk` keeps only the four final heightmaps
    /// current; a `_WG` one is made on its first read (`ChunkAccess.getHeightmap`) and
    /// never updated after, so a structure put into a live world keeps reading the ground
    /// as it was when it first asked. Chunks by position; a read adds the missing entry.
    pub frozen_wg: Option<std::cell::RefCell<FrozenWg>>,
    /// The highest OCEAN_FLOOR_WG of each of the chunks, once asked for.
    pub floors: std::cell::OnceCell<Vec<i32>>,
    /// Live worlds only: all that is done, in order, for the caller to do it again in the world
    /// itself (vanilla's generator code writes straight into the live level there, so each write
    /// updates its neighbours' shapes as it happens).
    pub log: Option<Log>,
    /// Not 0: the chunks are coarse ones (`Generator::generate_far_coarse`), whose columns are `1 << shift` blocks apart,
    /// while the centre and every position are the real ones. Only what is put into the blocks that
    /// have a column shows.
    pub shift: u32,
}

/// What generator code does to a live world.
#[derive(Default)]
pub struct Log {
    pub deeds: Vec<Deed>,
    /// What is going on now is all in the last of them (`Region::quietly`).
    within: bool,
}

pub enum Deed {
    /// `setBlock` with its flags.
    Set(P, u16, u32),
    /// A block reads its data.
    Data(P, crate::nbt::Compound),
    /// `StructureTemplate.updateShapeAtEdge`.
    Edge(super::shape::Voxels, u32),
    /// The blocks of a template (`structure::template::lay`).
    Lay(Vec<crate::world::worldgen::structure::template::BlockInfo>, crate::world::worldgen::structure::template::Laying),
}

/// Per chunk: the frozen WORLD_SURFACE_WG and OCEAN_FLOOR_WG maps (first free y per column).
pub type FrozenWg = std::collections::HashMap<(i32, i32), [Option<Box<[i32; 256]>>; 2]>;

impl<'a> Region<'a> {
    #[inline]
    pub(super) fn slot(&self, x: i32, z: i32) -> usize {
        let s = self.shift;
        let (dx, dz, r) = ((x >> (4 + s)) - (self.cx >> s), (z >> (4 + s)) - (self.cz >> s), self.r);
        assert!(dx.abs() <= r && dz.abs() <= r, "chunk {},{} outside the region of {},{}", x >> 4, z >> 4, self.cx, self.cz);
        ((dz + r) * (2 * r + 1) + (dx + r)) as usize
    }
    /// Where a block's column is in its chunk, along either side.
    #[inline]
    pub fn col(&self, at: i32) -> i32 {
        at >> self.shift & 15
    }
    /// Whether what is put at a block shows: in coarse chunks, that of one column in so many.
    #[inline]
    pub fn shows(&self, p: P) -> bool {
        (p.x | p.z) & ((1 << self.shift) - 1) == 0
    }
    #[inline]
    pub fn chunk(&self, x: i32, z: i32) -> &Proto {
        &self.chunks[self.slot(x, z)]
    }
    #[inline]
    pub fn chunk_mut(&mut self, x: i32, z: i32) -> &mut Proto {
        let i = self.slot(x, z);
        &mut self.chunks[i]
    }
    /// The chunk of a block, None further away. Vanilla lets a chunk that is decorated look
    /// at those up to 8 away, which have no blocks yet: a big building of a data pack asks its
    /// processors about all its blocks, also those beyond what this chunk may change.
    #[inline]
    pub(super) fn near(&self, x: i32, z: i32) -> Option<&Proto> {
        let s = self.shift;
        let (dx, dz, r) = ((x >> (4 + s)) - (self.cx >> s), (z >> (4 + s)) - (self.cz >> s), self.r);
        (dx.abs() <= r && dz.abs() <= r).then(|| &*self.chunks[((dz + r) * (2 * r + 1) + (dx + r)) as usize])
    }
    /// Whether a chunk (by chunk coordinates) is in the region (`hasChunk`).
    pub fn has_chunk(&self, cx: i32, cz: i32) -> bool {
        (cx - self.cx).abs() <= self.r && (cz - self.cz).abs() <= self.r
    }

    #[inline]
    pub fn get(&self, p: P) -> u16 {
        #[cfg(test)]
        trace_read(self.cx, self.cz, p);
        // (Almost always.)
        if self.shift == 0 {
            let n = 2 * self.r as u32 + 1;
            let (dx, dz) = (((p.x >> 4) - self.cx + self.r) as u32, ((p.z >> 4) - self.cz + self.r) as u32);
            if dx < n && dz < n {
                return self.chunks[(dz * n + dx) as usize].block(p.x & 15, p.y, p.z & 15);
            }
        }
        match self.near(p.x, p.z) {
            Some(c) => c.block(self.col(p.x), p.y, self.col(p.z)),
            None if self.is_outside_build_height(p.y) => blocks().s_void_air,
            None => blocks().s_air,
        }
    }
    /// The 27 blocks around `p` and at it: that at `p.offset(dx, dy, dz)` is number `(dx + 1) * 9 + (dy + 1) * 3 + dz + 1`.
    pub fn around(&self, p: P) -> [u16; 27] {
        let (x, z, up) = (p.x & 15, p.z & 15, p.y - self.min_y);
        if self.shift == 0
            && (1..15).contains(&x)
            && (1..15).contains(&z)
            && up >= 1
            && up < self.height - 1
            && let Some(c) = self.near(p.x, p.z)
        {
            return c.around(x, p.y, z);
        }
        let mut out = [0; 27];
        for (i, s) in out.iter_mut().enumerate() {
            let i = i as i32;
            *s = self.get(p.offset(i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1));
        }
        out
    }
    #[inline]
    pub fn fluid(&self, p: P) -> Fluid {
        facts().fluid(self.get(p))
    }
    #[inline]
    pub fn is_air(&self, p: P) -> bool {
        is_air(self.get(p))
    }
    #[inline]
    pub fn is_outside_build_height(&self, y: i32) -> bool {
        y < self.min_y || y >= self.min_y + self.height
    }
    #[inline]
    pub fn max_y(&self) -> i32 {
        self.min_y + self.height - 1
    }
    /// `getHeight(type, x, z)`: the first free y.
    #[inline]
    pub fn height_at(&self, hm: Hm, x: i32, z: i32) -> i32 {
        if self.near(x, z).is_none() {
            return self.min_y;
        }
        if let Some(frozen) = &self.frozen_wg {
            let (which, now) = match hm {
                Hm::WorldSurfaceWg => (0, Hm::WorldSurface),
                Hm::OceanFloorWg => (1, Hm::OceanFloor),
                _ => return self.chunk(x, z).first_free(hm, self.col(x), self.col(z)),
            };
            let mut frozen = frozen.borrow_mut();
            let maps = frozen.entry((x >> 4, z >> 4)).or_default();
            let map = maps[which].get_or_insert_with(|| Box::new(self.chunk(x, z).extra.heights[now as usize]));
            return map[((x & 15) + (z & 15) * 16) as usize];
        }
        self.chunk(x, z).first_free(hm, self.col(x), self.col(z))
    }
    /// No column of an area has a higher OCEAN_FLOOR_WG: that of the highest one in the chunks it
    /// is in. None where these heights are not what the terrain step left.
    pub fn highest_floor(&self, low: [i32; 2], high: [i32; 2]) -> Option<i32> {
        if self.frozen_wg.is_some() || self.shift > 0 {
            return None;
        }
        let floors = self.floors.get_or_init(|| self.chunks.iter().map(|c| c.extra.heights[Hm::OceanFloorWg as usize].iter().copied().max().unwrap_or(i32::MAX)).collect());
        // (Beyond the chunks there is nothing, as `height_at` has it.)
        let mut highest = self.min_y;
        for cz in low[1] >> 4..=high[1] >> 4 {
            for cx in low[0] >> 4..=high[0] >> 4 {
                if self.has_chunk(cx, cz) {
                    highest = highest.max(floors[((cz - self.cz + self.r) * (2 * self.r + 1) + (cx - self.cx + self.r)) as usize]);
                }
            }
        }
        Some(highest)
    }
    /// Whether a column of an area has an OCEAN_FLOOR_WG of `y` or more.
    pub fn floor_reaches(&self, low: [i32; 2], high: [i32; 2], y: i32) -> bool {
        // (For the many veins that are up in the sky.)
        if self.highest_floor(low, high).is_some_and(|top| top < y) {
            return false;
        }
        (low[1]..=high[1]).any(|z| (low[0]..=high[0]).any(|x| self.height_at(Hm::OceanFloorWg, x, z) >= y))
    }
    pub fn heightmap_pos(&self, hm: Hm, p: P) -> P {
        p.at_y(self.height_at(hm, p.x, p.z))
    }
    /// `getBiome`. (Beyond the region, where nothing is built: that of its edge.)
    #[inline]
    pub fn biome(&self, p: P) -> BiomeId {
        let s = self.shift;
        let within = |v: i32, c: i32| v.clamp(((c >> s) - self.r) << (4 + s), (((c >> s) + self.r + 1) << (4 + s)) - 1);
        let (x, z) = (within(p.x, self.cx), within(p.z, self.cz));
        self.chunk(x, z).biome(self.col(x), p.y, self.col(z))
    }
    /// Whether the biome of a block is one of these. Mostly all the biomes of its chunk are, or none, and
    /// nobody has to find out which one it is.
    pub fn biome_in(&self, p: P, set: &[u64; 4]) -> bool {
        let s = self.shift;
        let within = |v: i32, c: i32| v.clamp(((c >> s) - self.r) << (4 + s), (((c >> s) + self.r + 1) << (4 + s)) - 1);
        let there = &self.chunk(within(p.x, self.cx), within(p.z, self.cz)).extra.palette;
        let any = |of: [u64; 4]| of != [0; 4];
        let (mut inside, mut outside) = ([0; 4], [0; 4]);
        for i in 0..4 {
            (inside[i], outside[i]) = (there[i] & set[i], there[i] & !set[i]);
        }
        // (Nobody wrote down which biomes there are in the chunks of a live world.)
        if any(inside) != any(outside) {
            return any(inside);
        }
        let b = self.biome(p) as usize;
        set[b / 64] >> (b % 64) & 1 != 0
    }
    pub fn can_write(&self, p: P) -> bool {
        ((p.x >> 4) - self.cx).abs() <= self.r && ((p.z >> 4) - self.cz).abs() <= self.r
    }

    /// `WorldGenRegion.setBlock`. Flag 16 skips post-processing marks.
    pub fn set(&mut self, p: P, s: u16, flags: u32) -> bool {
        if !self.can_write(p) {
            return false;
        }
        #[cfg(test)]
        trace_set(self.cx, self.cz, p, s, flags);
        if self.shift > 0 {
            // (Nothing ever happens in such a chunk, so its blocks are all there is to it.)
            if self.shows(p) {
                let (lx, lz) = (self.col(p.x), self.col(p.z));
                self.chunk_mut(p.x, p.z).set_block(lx, p.y, lz, s);
            }
            return true;
        }
        let live = self.frozen_wg.is_some();
        let ch = self.chunk_mut(p.x, p.z);
        let (lx, lz) = (p.x & 15, p.z & 15);
        // `LevelChunk.setBlockState` turns down every kind of air in a section that holds
        // only air (a chunk being generated turns down plain air alone, as `set_block` does).
        if live && is_air(s) && p.y >= ch.min_y && p.y < ch.min_y + ch.height && ch.extra.non_air[((p.y - ch.min_y) >> 4) as usize] == 0 {
            return false;
        }
        let old = ch.set_block(lx, p.y, lz, s);
        self.note(|| Deed::Set(p, s, flags));
        let ch = self.chunk_mut(p.x, p.z);
        if p.y >= ch.min_y && p.y < ch.min_y + ch.height {
            let i = ch.idx(lx, p.y, lz) as u32;
            if has_block_entity(s) {
                // One that is there stays when its block only changes (a ruined portal's chest
                // that water flows into keeps its loot).
                let ty = crate::data::block_entities::of_block(block_name(s)).map(crate::data::block_entities::full_id);
                let same = |d: &crate::nbt::Compound| d.str("id").is_some() && d.str("id") == ty.as_deref();
                if !ch.extra.block_entities.get(&i).is_some_and(|e| e.as_ref().is_some_and(same)) {
                    ch.extra.block_entities.insert(i, None);
                }
            } else if old.is_some_and(has_block_entity) {
                ch.extra.block_entities.remove(&i);
            }
        }
        if flags & 16 == 0 {
            if let Some(q) = post_process_pos(s, p) {
                self.mark_post(q);
            }
        }
        true
    }

    /// Something a live world does in a way of its own: it is to do `deed` as a whole. (The region does it too,
    /// `quietly`, so that what comes later finds the blocks it has to.)
    pub fn note(&mut self, deed: impl FnOnce() -> Deed) {
        if let Some(log) = &mut self.log
            && !log.within
        {
            log.deeds.push(deed());
        }
    }

    /// What `f` does is all in one deed.
    pub fn quietly(&mut self, f: impl FnOnce(&mut Self)) {
        let outer = self.log.as_mut().is_some_and(|l| std::mem::replace(&mut l.within, true));
        f(self);
        if let Some(log) = &mut self.log {
            log.within = outer;
        }
    }

    /// Whether the world itself sees to what follows from what is done now.
    fn world_sees_to_it(&self) -> bool {
        self.log.as_ref().is_some_and(|l| l.within)
    }

    /// `setBlock(pos, state, 3)`, as `Feature.setBlock` uses.
    #[inline]
    pub fn set3(&mut self, p: P, s: u16) -> bool {
        self.set(p, s, 3)
    }
    #[inline]
    pub fn set2(&mut self, p: P, s: u16) -> bool {
        self.set(p, s, 2)
    }

    /// `Feature.safeSetBlock`.
    pub fn safe_set(&mut self, p: P, s: u16, can_replace: impl Fn(u16) -> bool) {
        if can_replace(self.get(p)) {
            self.set(p, s, 2);
        }
    }

    pub fn mark_post(&mut self, p: P) {
        if self.shift > 0 || !self.can_write(p) {
            return;
        }
        let ch = self.chunk_mut(p.x, p.z);
        if p.y >= ch.min_y && p.y < ch.min_y + ch.height {
            let i = ch.idx(p.x & 15, p.y, p.z & 15) as u32;
            ch.post.push(i);
        }
    }

    /// `Feature.markAboveForPostProcessing`.
    pub fn mark_above_for_post(&mut self, p: P) {
        let mut q = p;
        for _ in 0..2 {
            q = q.above();
            if self.is_air(q) {
                return;
            }
            self.mark_post(q);
        }
    }

    pub fn schedule_fluid_tick(&mut self, p: P, fluid_state: u16, delay: i32) {
        if self.shift > 0 || !self.can_write(p) || self.world_sees_to_it() {
            return;
        }
        let ch = self.chunk_mut(p.x, p.z);
        if p.y >= ch.min_y && p.y < ch.min_y + ch.height {
            let i = ch.idx(p.x & 15, p.y, p.z & 15) as u32;
            ch.extra.fluid_ticks.push((i, fluid_state, delay));
        }
    }
    pub fn schedule_block_tick(&mut self, p: P, block_state: u16, delay: i32) {
        if self.shift > 0 || !self.can_write(p) || self.world_sees_to_it() {
            return;
        }
        let ch = self.chunk_mut(p.x, p.z);
        if p.y >= ch.min_y && p.y < ch.min_y + ch.height {
            let i = ch.idx(p.x & 15, p.y, p.z & 15) as u32;
            ch.extra.block_ticks.push((i, block_state, delay));
        }
    }

    /// `getBlockTicks().hasScheduledTick(pos, block)`.
    pub fn has_block_tick(&self, p: P, block: u16) -> bool {
        let Some(ch) = self.near(p.x, p.z).filter(|c| self.shift == 0 && p.y >= c.min_y && p.y < c.min_y + c.height) else { return false };
        let i = ch.idx(p.x & 15, p.y, p.z & 15) as u32;
        ch.extra.block_ticks.iter().any(|&(at, s, _)| at == i && block_of(s) == block)
    }

    /// `addFreshEntity`: the entity goes into the chunk its position is in. One that is still to
    /// get its looks and gear takes along the random vanilla throws for them here.
    pub fn add_entity(&mut self, mut e: crate::nbt::Compound) {
        if self.shift > 0 {
            return;
        }
        if let Some(t) = e.get_mut(FINALIZE) {
            *t = crate::nbt::Tag::LongArray(self.random.state());
        }
        let pos: Vec<f64> = e.list("Pos").map(|l| l.iter().filter_map(|t| t.as_f64()).collect()).unwrap_or_default();
        if pos.len() == 3 {
            let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
            if self.can_write(P::new(x, 0, z)) {
                self.chunk_mut(x, z).extra.entities.push(e);
            }
        }
    }

    /// Stores block entity data (replacing a DUMMY marker).
    pub fn set_block_entity(&mut self, p: P, data: crate::nbt::Compound) {
        if self.shift > 0 || !self.can_write(p) {
            return;
        }
        let ch = self.chunk_mut(p.x, p.z);
        if p.y >= ch.min_y && p.y < ch.min_y + ch.height {
            let i = ch.idx(p.x & 15, p.y, p.z & 15) as u32;
            if self.log.is_some() {
                self.note(|| Deed::Data(p, data.clone()));
            }
            self.chunk_mut(p.x, p.z).extra.block_entities.insert(i, Some(data));
        }
    }
    pub fn has_block_entity_at(&self, p: P) -> bool {
        let Some(ch) = self.near(p.x, p.z).filter(|c| self.shift == 0 && p.y >= c.min_y && p.y < c.min_y + c.height) else { return false };
        ch.extra.block_entities.contains_key(&(ch.idx(p.x & 15, p.y, p.z & 15) as u32))
    }

    /// `isStateAtPosition` style helpers.
    #[inline]
    pub fn is(&self, p: P, block: u16) -> bool {
        block_of(self.get(p)) == block
    }
    #[inline]
    pub fn sturdy(&self, p: P, d: Dir) -> bool {
        facts().sturdy(self.get(p), d)
    }
}

/// Debugging aid for tests: FLINT_TRACE=x0,y0,z0,x1,y1,z1 prints every write in that box.
#[cfg(test)]
thread_local! {
    /// What is placing blocks now (feature or structure), for FLINT_TRACE.
    pub static TRACE_WHAT: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// FLINT_READS=feature,cx,cz prints every block read while that feature decorates that chunk.
#[cfg(test)]
fn trace_read(cx: i32, cz: i32, p: P) {
    static R: OnceLock<Option<(String, i32, i32)>> = OnceLock::new();
    let r = R.get_or_init(|| {
        std::env::var("FLINT_READS").ok().map(|v| {
            let parts: Vec<&str> = v.split(',').collect();
            (parts[0].to_string(), parts[1].parse().unwrap(), parts[2].parse().unwrap())
        })
    });
    if let Some((what, x, z)) = r {
        if (cx, cz) == (*x, *z) && TRACE_WHAT.with(|w| w.borrow().starts_with(what.as_str())) {
            eprintln!("READ {} {} {}", p.x, p.y, p.z);
        }
    }
}

#[cfg(test)]
fn trace_set(cx: i32, cz: i32, p: P, s: u16, flags: u32) {
    static B: OnceLock<Option<Vec<i32>>> = OnceLock::new();
    let b = B.get_or_init(|| std::env::var("FLINT_TRACE").ok().map(|v| v.split(',').map(|x| x.parse().unwrap()).collect()));
    if let Some(b) = b {
        if p.x >= b[0] && p.x <= b[3] && p.y >= b[1] && p.y <= b[4] && p.z >= b[2] && p.z <= b[5] {
            let r = registry();
            let props: Vec<String> = r.props(s).map(|(k, v)| format!("{k}={v}")).collect();
            let what = TRACE_WHAT.with(|w| w.borrow().clone());
            eprintln!("TRACE {cx},{cz} {} {} {} {}[{}] f{flags} {what}", p.x, p.y, p.z, r.block_of(s).name, props.join(","));
        }
    }
}

/// `BlockState.getPostProcessPos`: mushrooms mark themselves, soul sand and magma the block above.
fn post_process_pos(s: u16, p: P) -> Option<P> {
    static B: OnceLock<[u16; 4]> = OnceLock::new();
    let b = B.get_or_init(|| [block_index("brown_mushroom"), block_index("red_mushroom"), block_index("soul_sand"), block_index("magma_block")]);
    let k = block_of(s);
    if k == b[0] || k == b[1] {
        Some(p)
    } else if k == b[2] || k == b[3] {
        Some(p.above())
    } else {
        None
    }
}

// ---------------------------------------------------------------- java.util.HashSet<BlockPos>

/// `Vec3i.hashCode`.
#[inline]
pub fn java_hash(p: P) -> i32 {
    (p.y.wrapping_add(p.z.wrapping_mul(31))).wrapping_mul(31).wrapping_add(p.x)
}

/// A `HashSet<BlockPos>` that iterates in the same order as Java's: bucket order, insertion
/// order within a bucket, the same resizes, and `HashMap`'s tree bins (a bucket that
/// reaches 9 entries in a table of 64 or more becomes a red-black tree whose root moves to
/// the front, and later entries go in right after their tree parent). Vanilla features walk
/// such sets while drawing random numbers, so the order matters. Staircase-shaped sets of
/// positions collide a lot under `Vec3i.hashCode`, so tree bins do happen.
#[derive(Clone, Default)]
pub struct JSet {
    buckets: Vec<Bin>,
    members: rustc_hash::FxHashSet<P>,
}

#[derive(Clone)]
enum Bin {
    List(Vec<P>),
    Tree(TreeBin),
}

const NIL: u32 = u32::MAX;

#[derive(Clone)]
struct TNode {
    p: P,
    h: i32,
    left: u32,
    right: u32,
    parent: u32,
    red: bool,
}

/// `HashMap.TreeNode` bin: nodes in an arena, `order` is the `next` chain.
#[derive(Clone)]
struct TreeBin {
    nodes: Vec<TNode>,
    order: Vec<u32>,
    root: u32,
}

impl TreeBin {
    /// `TreeNode.treeify` over a list (in list order), then `moveRootToFront`.
    fn treeify(list: &[P]) -> TreeBin {
        let mut t = TreeBin { nodes: Vec::with_capacity(list.len()), order: (0..list.len() as u32).collect(), root: NIL };
        for &p in list {
            let x = t.nodes.len() as u32;
            t.nodes.push(TNode { p, h: JSet::spread(p) as i32, left: NIL, right: NIL, parent: NIL, red: false });
            if t.root == NIL {
                t.root = x;
                continue;
            }
            let xp = t.descend(t.nodes[x as usize].h);
            t.attach(xp, x);
            t.root = t.balance_insertion(t.root, x);
        }
        t.move_root_to_front();
        t
    }

    /// The parent a new node with hash `h` hangs from (equal hashes go left, as
    /// `tieBreakOrder` would for most identity hashes).
    fn descend(&self, h: i32) -> u32 {
        let mut p = self.root;
        loop {
            let n = &self.nodes[p as usize];
            let next = if n.h > h || n.h == h { n.left } else { n.right };
            if next == NIL {
                return p;
            }
            p = next;
        }
    }

    fn attach(&mut self, xp: u32, x: u32) {
        let h = self.nodes[x as usize].h;
        let ph = self.nodes[xp as usize].h;
        if ph >= h {
            self.nodes[xp as usize].left = x;
        } else {
            self.nodes[xp as usize].right = x;
        }
        self.nodes[x as usize].parent = xp;
    }

    /// `putTreeVal` for a new key.
    fn insert(&mut self, p: P) {
        let x = self.nodes.len() as u32;
        let h = JSet::spread(p) as i32;
        self.nodes.push(TNode { p, h, left: NIL, right: NIL, parent: NIL, red: false });
        let xp = self.descend(h);
        self.attach(xp, x);
        let at = self.order.iter().position(|&n| n == xp).unwrap();
        self.order.insert(at + 1, x);
        self.root = self.balance_insertion(self.root, x);
        self.move_root_to_front();
    }

    fn move_root_to_front(&mut self) {
        if self.order.first() != Some(&self.root) {
            let at = self.order.iter().position(|&n| n == self.root).unwrap();
            self.order.remove(at);
            self.order.insert(0, self.root);
        }
    }

    fn points(&self) -> impl Iterator<Item = P> + '_ {
        self.order.iter().map(|&i| self.nodes[i as usize].p)
    }

    fn rotate_left(&mut self, mut root: u32, p: u32) -> u32 {
        if p == NIL {
            return root;
        }
        let r = self.nodes[p as usize].right;
        if r == NIL {
            return root;
        }
        let rl = self.nodes[r as usize].left;
        self.nodes[p as usize].right = rl;
        if rl != NIL {
            self.nodes[rl as usize].parent = p;
        }
        let pp = self.nodes[p as usize].parent;
        self.nodes[r as usize].parent = pp;
        if pp == NIL {
            root = r;
            self.nodes[r as usize].red = false;
        } else if self.nodes[pp as usize].left == p {
            self.nodes[pp as usize].left = r;
        } else {
            self.nodes[pp as usize].right = r;
        }
        self.nodes[r as usize].left = p;
        self.nodes[p as usize].parent = r;
        root
    }

    fn rotate_right(&mut self, mut root: u32, p: u32) -> u32 {
        if p == NIL {
            return root;
        }
        let l = self.nodes[p as usize].left;
        if l == NIL {
            return root;
        }
        let lr = self.nodes[l as usize].right;
        self.nodes[p as usize].left = lr;
        if lr != NIL {
            self.nodes[lr as usize].parent = p;
        }
        let pp = self.nodes[p as usize].parent;
        self.nodes[l as usize].parent = pp;
        if pp == NIL {
            root = l;
            self.nodes[l as usize].red = false;
        } else if self.nodes[pp as usize].right == p {
            self.nodes[pp as usize].right = l;
        } else {
            self.nodes[pp as usize].left = l;
        }
        self.nodes[l as usize].right = p;
        self.nodes[p as usize].parent = l;
        root
    }

    /// `TreeNode.balanceInsertion`.
    fn balance_insertion(&mut self, mut root: u32, mut x: u32) -> u32 {
        self.nodes[x as usize].red = true;
        loop {
            let mut xp = self.nodes[x as usize].parent;
            if xp == NIL {
                self.nodes[x as usize].red = false;
                return x;
            }
            if !self.nodes[xp as usize].red {
                return root;
            }
            let mut xpp = self.nodes[xp as usize].parent;
            if xpp == NIL {
                return root;
            }
            let xppl = self.nodes[xpp as usize].left;
            if xp == xppl {
                let xppr = self.nodes[xpp as usize].right;
                if xppr != NIL && self.nodes[xppr as usize].red {
                    self.nodes[xppr as usize].red = false;
                    self.nodes[xp as usize].red = false;
                    self.nodes[xpp as usize].red = true;
                    x = xpp;
                } else {
                    if x == self.nodes[xp as usize].right {
                        x = xp;
                        root = self.rotate_left(root, x);
                        xp = self.nodes[x as usize].parent;
                        xpp = if xp == NIL { NIL } else { self.nodes[xp as usize].parent };
                    }
                    if xp != NIL {
                        self.nodes[xp as usize].red = false;
                        if xpp != NIL {
                            self.nodes[xpp as usize].red = true;
                            root = self.rotate_right(root, xpp);
                        }
                    }
                }
            } else if xppl != NIL && self.nodes[xppl as usize].red {
                self.nodes[xppl as usize].red = false;
                self.nodes[xp as usize].red = false;
                self.nodes[xpp as usize].red = true;
                x = xpp;
            } else {
                if x == self.nodes[xp as usize].left {
                    x = xp;
                    root = self.rotate_right(root, x);
                    xp = self.nodes[x as usize].parent;
                    xpp = if xp == NIL { NIL } else { self.nodes[xp as usize].parent };
                }
                if xp != NIL {
                    self.nodes[xp as usize].red = false;
                    if xpp != NIL {
                        self.nodes[xpp as usize].red = true;
                        root = self.rotate_left(root, xpp);
                    }
                }
            }
        }
    }
}

impl Bin {
    fn len(&self) -> usize {
        match self {
            Bin::List(v) => v.len(),
            Bin::Tree(t) => t.order.len(),
        }
    }
    fn to_vec(&self) -> Vec<P> {
        match self {
            Bin::List(v) => v.clone(),
            Bin::Tree(t) => t.points().collect(),
        }
    }
}

impl JSet {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    fn spread(p: P) -> usize {
        let h = java_hash(p) as u32;
        (h ^ (h >> 16)) as usize
    }

    /// `HashMap.resize`: every bucket splits into a low and a high half in order; tree bins
    /// of six or fewer entries turn back into lists, larger halves are re-treeified unless
    /// the whole tree moved.
    fn grow(&mut self) {
        let old_cap = self.buckets.len();
        let cap = old_cap * 2;
        let old = std::mem::replace(&mut self.buckets, (0..cap).map(|_| Bin::List(Vec::new())).collect());
        for (j, bin) in old.into_iter().enumerate() {
            let half = |p: &P| Self::spread(*p) & old_cap == 0;
            match bin {
                // (Most have none or one.)
                Bin::List(all) if all.len() <= 1 => {
                    let to = if all.first().is_none_or(half) { j } else { j + old_cap };
                    self.buckets[to] = Bin::List(all);
                }
                Bin::List(all) => {
                    let (lo, hi) = all.into_iter().partition(half);
                    self.buckets[j] = Bin::List(lo);
                    self.buckets[j + old_cap] = Bin::List(hi);
                }
                Bin::Tree(t) => {
                    let (lo, hi): (Vec<P>, Vec<P>) = t.points().partition(half);
                    let place = |half: Vec<P>, other_empty: bool, t: &TreeBin| {
                        if half.len() <= 6 {
                            Bin::List(half)
                        } else if other_empty {
                            Bin::Tree(t.clone())
                        } else {
                            Bin::Tree(TreeBin::treeify(&half))
                        }
                    };
                    let (lo_empty, hi_empty) = (lo.is_empty(), hi.is_empty());
                    self.buckets[j] = place(lo, hi_empty, &t);
                    self.buckets[j + old_cap] = place(hi, lo_empty, &t);
                }
            }
        }
    }

    pub fn insert(&mut self, p: P) -> bool {
        if !self.members.insert(p) {
            return false;
        }
        if self.buckets.is_empty() {
            self.buckets = (0..16).map(|_| Bin::List(Vec::new())).collect();
        }
        let cap = self.buckets.len();
        let i = Self::spread(p) & (cap - 1);
        match &mut self.buckets[i] {
            Bin::Tree(t) => t.insert(p),
            Bin::List(v) => {
                let before = v.len();
                v.push(p);
                if before >= 8 {
                    // treeifyBin: a small table resizes instead
                    if cap < 64 {
                        self.grow();
                    } else {
                        let t = TreeBin::treeify(v);
                        self.buckets[i] = Bin::Tree(t);
                    }
                }
            }
        }
        if self.members.len() > self.buckets.len() * 3 / 4 {
            self.grow();
        }
        true
    }

    /// Removes a position (tree bins keep their order; vanilla's re-balancing on removal is
    /// not modelled, no feature removes from these sets).
    pub fn remove(&mut self, p: P) -> bool {
        if !self.members.remove(&p) {
            return false;
        }
        let i = Self::spread(p) & (self.buckets.len() - 1);
        let mut v = self.buckets[i].to_vec();
        v.retain(|q| *q != p);
        self.buckets[i] = Bin::List(v);
        true
    }

    #[inline]
    pub fn contains(&self, p: P) -> bool {
        self.members.contains(&p)
    }
    pub fn len(&self) -> usize {
        self.members.len()
    }
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }
    /// Elements in Java's iteration order.
    pub fn iter(&self) -> impl Iterator<Item = P> + '_ {
        self.buckets.iter().flat_map(|b| -> Box<dyn Iterator<Item = P> + '_> {
            match b {
                Bin::List(v) => Box::new(v.iter().copied()),
                Bin::Tree(t) => Box::new(t.points()),
            }
        })
    }
    pub fn to_vec(&self) -> Vec<P> {
        let mut out = Vec::with_capacity(self.len());
        for b in &self.buckets {
            match b {
                Bin::List(v) => out.extend_from_slice(v),
                Bin::Tree(t) => out.extend(t.points()),
            }
        }
        out
    }
    #[allow(dead_code)]
    fn bin_sizes(&self) -> Vec<usize> {
        self.buckets.iter().map(|b| b.len()).collect()
    }
}

#[cfg(test)]
mod jset_tests {
    use super::*;

    /// `HashOrder 1 3000` (tools/validator) prints sets and Java's iteration order for them.
    #[test]
    fn jset_matches_java_hashset() {
        let Ok(text) = std::fs::read_to_string("/tmp/gd/hashorder.txt") else { return };
        let parse = |l: &str| -> Vec<P> {
            l.split(' ').skip(1).map(|t| {
                let v: Vec<i32> = t.split(',').map(|x| x.parse().unwrap()).collect();
                P::new(v[0], v[1], v[2])
            }).collect()
        };
        let lines: Vec<&str> = text.lines().collect();
        let (mut bad, mut trees) = (0, 0);
        for pair in lines.chunks(2) {
            let mut s = JSet::new();
            for p in parse(pair[0]) {
                s.insert(p);
            }
            trees += s.buckets.iter().filter(|b| matches!(b, Bin::Tree(_))).count();
            if s.to_vec() != parse(pair[1]) {
                bad += 1;
            }
        }
        eprintln!("{} sets, {bad} differ, {trees} tree bins", lines.len() / 2);
        assert_eq!(bad, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::{Compound, Tag};

    fn protos() -> Vec<Proto> {
        let mut protos: Vec<Proto> = (0..9).map(|i| Proto::new(i % 3 - 1, i / 3 - 1, 0, 64)).collect();
        protos.iter_mut().for_each(Proto::prime);
        protos
    }

    fn region(protos: &mut [Proto]) -> Region<'_> {
        Region {
            chunks: protos.iter_mut().collect(),
            cx: 0,
            cz: 0,
            r: 1,
            min_y: 0,
            height: 64,
            sea_level: 32,
            seed: 0,
            anchors: super::super::super::df::Anchors { min_y: 0, height: 64, sea_level: 32 },
            gen_depth: 64,
            random: Random::legacy(0),
            frozen_wg: None,
            floors: Default::default(),
            log: None,
            shift: 0,
        }
    }

    /// What lies two chunks away is empty and stays so.
    #[test]
    fn beyond_the_region_is_air() {
        let mut protos = protos();
        let mut w = region(&mut protos);
        let (near, far) = (P::new(31, 10, 5), P::new(32, 10, 5));
        assert!(w.set2(near, default_state("chest")) && !w.set2(far, default_state("chest")));
        assert_eq!((w.get(near), w.get(far)), (default_state("chest"), blocks().s_air));
        assert_eq!((w.get(near.at_y(-1)), w.get(far.at_y(-1))), (blocks().s_void_air, blocks().s_void_air));
        assert_eq!((w.height_at(Hm::WorldSurface, 31, 5), w.height_at(Hm::WorldSurface, 32, 5)), (11, 0));
        assert_eq!(w.biome(far), w.biome(near));
        w.mark_post(far);
        w.schedule_block_tick(far, default_state("chest"), 1);
        w.schedule_fluid_tick(far, default_state("water"), 1);
        w.set_block_entity(far, Compound::default());
        w.add_entity(Compound::of(vec![("Pos".into(), Tag::List(6, [32.5, 10.0, 5.5].map(Tag::Double).to_vec()))]));
        assert!(!w.has_block_tick(far, block_of(default_state("chest"))) && !w.has_block_entity_at(far));
    }

    /// What `Region::around`, `Proto::block` and `Proto::replace_up` say is what one finds block by block: within a
    /// chunk, at its edges, above and below the land, and in sections with nothing but some kind of air.
    #[test]
    fn many_blocks_at_once_are_the_same_as_one_by_one() {
        let mut protos = protos();
        let mut w = region(&mut protos);
        let mut r = Random::xoroshiro(5);
        let kinds = ["stone", "air", "cave_air", "water", "sculk_vein", "deepslate"].map(default_state);
        // (Two of the four sections have blocks. One of the others is cave air, which counts as none.)
        for _ in 0..4000 {
            let p = P::new(r.next_int_bound(48) - 16, r.next_int_bound(32), r.next_int_bound(48) - 16);
            w.set2(p, kinds[r.next_int_bound(6) as usize]);
        }
        for ch in &mut w.chunks {
            for i in 48 * 256..49 * 256 {
                ch.blocks.set(i, kinds[2]);
            }
        }
        for _ in 0..4000 {
            let p = P::new(r.next_int_bound(52) - 18, r.next_int_bound(70) - 3, r.next_int_bound(52) - 18);
            if w.can_write(p) && !w.is_outside_build_height(p.y) {
                use super::super::basic::{air_beside, raw};
                assert_eq!(air_beside(&w, p), Dir::ALL.iter().any(|&d| is_air(raw(&w, p.rel(d)))), "{p:?}");
            }
            let around = w.around(p);
            for i in 0..27 {
                let q = p.offset(i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1);
                let there = w.get(q);
                assert_eq!(around[i as usize], there, "{q:?}");
                if w.is_outside_build_height(q.y) {
                    assert_eq!(there, blocks().s_void_air);
                } else if q.y >= 32 {
                    assert_eq!(there, blocks().s_air);
                }
            }
        }
        let [stone, air, _, water, ..] = kinds;
        for _ in 0..200 {
            let (x, z, low) = (r.next_int_bound(16), r.next_int_bound(16), r.next_int_bound(60));
            let high = low + r.next_int_bound(64 - low);
            let ch = &mut *w.chunks[4];
            if low % 5 == 0 {
                // (Sections of one or a few kinds of block are changed too.)
                ch.blocks = super::super::super::layers::Layers::from_slice(&ch.blocks.to_vec());
            }
            let (mut blocks, mut non_air) = (ch.blocks.clone(), ch.extra.non_air.clone());
            let to = |s: u16| if s == stone { Some(air) } else if s == water || is_air(s) && low % 2 == 0 { Some(stone) } else { None };
            let mut n = 0;
            // Two columns, one a little higher.
            let columns = [((z * 16 + x) as usize, low, high), ((z * 16 + x) as usize ^ 5, low + 1, high)];
            for (at, y) in columns.iter().flat_map(|&(at, low, high)| (low..=high).map(move |y| (at, y))) {
                let i = y as usize * 256 + at;
                if let Some(new) = to(blocks[i]) {
                    let there = &mut non_air[(y / 16) as usize];
                    *there = *there + is_air(blocks[i]) as u16 - is_air(new) as u16;
                    blocks.set(i, new);
                    n += 1;
                }
            }
            assert_eq!(ch.replace_up(&columns, |s| to(s).map(|new| (new, is_air(s) as i16 - is_air(new) as i16))), n);
            assert!(ch.blocks == blocks && ch.extra.non_air == non_air);
        }
    }

    /// A search up or down that asks about a kind of block once finds what one that asks at each step does.
    #[test]
    fn a_search_asks_once_for_each_kind() {
        use super::super::placement::{scan, scan_by_steps};
        use super::super::predicate::BlockPred;
        use serde_json::json;
        let of = |v: serde_json::Value| BlockPred::parse(&v).unwrap();
        let air = json!({"type": "matching_block_tag", "tag": "minecraft:air"});
        let (any, solid) = (json!({"type": "true"}), json!({"type": "solid"}));
        let ways = [
            (air.clone(), solid.clone()),
            (any.clone(), json!({"type": "not", "predicate": air})),
            (any, json!({"type": "any_of", "predicates": [{"type": "has_sturdy_face", "direction": "down"}, {"type": "matching_fluids", "fluids": "minecraft:water"}]})),
            (json!({"type": "replaceable"}), solid),
        ]
        .map(|(allowed, target)| (of(allowed), of(target)));
        assert!(!of(json!({"type": "solid", "offset": [0, 1, 0]})).is_of_state() && !of(json!({"type": "inside_world_bounds"})).is_of_state());
        let mut protos = protos();
        let mut w = region(&mut protos);
        let mut r = Random::xoroshiro(6);
        for _ in 0..6000 {
            let p = P::new(r.next_int_bound(16), r.next_int_bound(64), r.next_int_bound(16));
            w.set2(p, default_state(["stone", "air", "water", "short_grass", "oak_slab"][r.next_int_bound(5) as usize]));
        }
        let mut found = 0;
        for _ in 0..4000 {
            let p = P::new(r.next_int_bound(16), r.next_int_bound(68) - 2, r.next_int_bound(16));
            let (dir, max) = (Dir::VERTICAL[r.next_int_bound(2) as usize], r.next_int_bound(33));
            for (allowed, target) in &ways {
                assert!(allowed.is_of_state() && target.is_of_state());
                let at = scan(&w, p, dir, target, allowed, max);
                assert_eq!(at, scan_by_steps(&w, p, dir, target, allowed, max), "{p:?} {dir:?} {max}");
                found += at.is_some() as usize;
            }
        }
        assert!((2000..15000).contains(&found), "{found}");
    }

    /// `Multiface::spread_all` spreads as vanilla does: from each face towards each side, to the first of three places
    /// where there is room (`spread_target`).
    #[test]
    fn veins_spread_as_one_by_one() {
        use super::super::cave::Multiface;
        let mut r = Random::xoroshiro(9);
        let veins = || Multiface { block: block_of(default_state("sculk_vein")), sculk: true };
        let lichen = || Multiface { block: block_of(default_state("glow_lichen")), sculk: false };
        let wet = |b: &str| with_prop(default_state(b), "waterlogged", "true");
        let kinds = [
            "air", "cave_air", "air", "stone", "deepslate", "sculk", "sculk_catalyst", "water", "lava", "short_grass", "fire", "oak_fence", "moss_carpet", "azalea", "chest", "snow",
        ];
        let mut spread = 0;
        for round in 0..3000 {
            let mf = if round % 3 == 0 { lichen() } else { veins() };
            let (mut one, mut two) = (protos(), protos());
            let (mut one, mut two) = (region(&mut one), region(&mut two));
            // (Now and then at the edge of a chunk.)
            let p = P::new([5, 0, 15][r.next_int_bound(3) as usize], 9, 7);
            let few = 2 + r.next_int_bound(kinds.len() as i32 - 2);
            let own = with_prop(if mf.sculk { default_state("sculk_vein") } else { default_state("glow_lichen") }, Dir::ALL[r.next_int_bound(6) as usize].name(), "true");
            for i in 0..27 {
                let s = match r.next_int_bound(8) {
                    0 => own,
                    1 => wet(if mf.sculk { "sculk_vein" } else { "glow_lichen" }),
                    2 => wet("oak_slab"),
                    _ => default_state(kinds[r.next_int_bound(few) as usize]),
                };
                let q = p.offset(i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1);
                one.set2(q, s);
                two.set2(q, s);
            }
            let from = if round % 2 == 0 { own } else { one.get(p) };
            let same_only = mf.sculk && round % 5 == 0;
            let mut n = 0;
            for face in Dir::ALL {
                if !(mf.other_valid_source(from) || super::super::cave::has_face(from, face)) {
                    continue;
                }
                for toward in Dir::ALL {
                    let target = if same_only {
                        (toward.axis() != face.axis() && (mf.other_valid_source(from) || !super::super::cave::has_face(from, toward)) && mf.can_spread_into(&one, p, p, toward)).then_some((p, toward))
                    } else {
                        mf.spread_target(&one, from, p, face, toward)
                    };
                    let Some((q, face)) = target else { continue };
                    let old = one.get(q);
                    if let Some(s) = mf.state_for_placement(&one, old, q, face) {
                        one.mark_post(q);
                        n += one.set(q, s, 2) as u32;
                    }
                }
            }
            assert_eq!(mf.spread_all(&mut two, from, p, true, same_only), n, "{round}");
            spread += n;
            for (a, b) in one.chunks.iter().zip(&two.chunks) {
                assert!(a.blocks == b.blocks && a.post == b.post, "{round}");
            }
        }
        assert!(spread > 3000, "{spread}");
    }

    /// Land that is being made has no light, so wheat does not hold (in the farms of mansions), while
    /// stems do.
    #[test]
    fn crops_need_light() {
        use super::super::survive::can_survive;
        let mut protos = protos();
        let mut w = region(&mut protos);
        let p = P::new(3, 10, 5);
        w.set2(p.below(), default_state("farmland"));
        let holds = |w: &Region| ["wheat", "melon_stem"].map(|b| can_survive(w, p, default_state(b)));
        assert_eq!(holds(&w), [false, true]);
        w.frozen_wg = Some(Default::default());
        assert_eq!(holds(&w), [true, true], "in a live world");
    }

    /// Water that flows into a ruined portal's chest leaves its loot alone; another block does not.
    #[test]
    fn a_changed_block_keeps_its_data() {
        let mut protos = protos();
        let mut w = region(&mut protos);
        let p = P::new(3, 10, 5);
        let chest = |wet: &str| with_prop(default_state("chest"), "waterlogged", wet);
        w.set2(p, chest("false"));
        w.set_block_entity(p, Compound::of(vec![("id".into(), Tag::String("minecraft:chest".into())), ("LootTable".into(), Tag::String("minecraft:chests/ruined_portal".into()))]));
        let i = w.chunks[4].idx(3, 10, 5) as u32;
        let loot = |w: &Region| w.chunks[4].extra.block_entities.get(&i).cloned().map(|e| e.is_some_and(|e| e.str("LootTable").is_some()));
        w.set2(p, chest("true"));
        assert_eq!(loot(&w), Some(true));
        w.set2(p, default_state("barrel"));
        assert_eq!(loot(&w), Some(false), "a new barrel");
        w.set2(p, default_state("stone"));
        assert_eq!(loot(&w), None);
    }
}
