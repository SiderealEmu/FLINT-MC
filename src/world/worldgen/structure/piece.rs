//! What structure pieces share: block rotation and mirroring, and `StructurePiece`'s drawing
//! helpers (placing blocks in the piece's own coordinates, boxes, chests).

use super::BoundingBox;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{Dir, Hm, P, Region, block_of, blocks, default_state, facts, is_air, liquid};
use crate::world::worldgen::rand::Random;
use std::sync::OnceLock;

/// A block state from text like "oak_stairs[facing=north,half=top]", looked up once per call
/// site.
macro_rules! bs {
    ($s:literal) => {{
        static S: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
        *S.get_or_init(|| $crate::world::worldgen::structure::piece::parse_state($s))
    }};
}
pub(crate) use bs;

/// Parses "name[prop=value,...]" (namespace optional). Panics on unknown blocks: the
/// strings are vanilla's own.
pub fn parse_state(s: &str) -> u16 {
    let s = s.strip_prefix("minecraft:").unwrap_or(s);
    let (name, props) = match s.find('[') {
        Some(i) => (&s[..i], &s[i + 1..s.len() - 1]),
        None => (s, ""),
    };
    let mut st = default_state(name);
    for kv in props.split(',').filter(|x| !x.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        st = crate::world::worldgen::feature::level::with_prop(st, k.trim(), v.trim());
        assert_eq!(crate::world::worldgen::feature::level::prop_value(st, k.trim()), Some(v.trim()), "bad state {s}");
    }
    st
}

/// The same for a text of somebody else's (`BlockStateParser`): None if there is no such block, or it has no such property or value.
pub fn known_state(s: &str) -> Option<u16> {
    let (name, props) = s.split_once('[').map_or((s, ""), |(name, props)| (name, props.trim_end_matches(']')));
    let reg = crate::data::blocks::registry();
    let mut st = reg.block(name.trim().strip_prefix("minecraft:").unwrap_or(name.trim()))?.default;
    for kv in props.split(',').filter(|x| !x.trim().is_empty()) {
        let (k, v) = kv.split_once('=').map(|(k, v)| (k.trim(), v.trim()))?;
        reg.values(st, k).contains(&v).then_some(())?;
        st = crate::world::worldgen::feature::level::with_prop(st, k, v);
    }
    Some(st)
}

/// `Rotation`, in vanilla order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rotation {
    None = 0,
    Cw90 = 1,
    Cw180 = 2,
    Ccw90 = 3,
}

pub const ROTATIONS: [Rotation; 4] = [Rotation::None, Rotation::Cw90, Rotation::Cw180, Rotation::Ccw90];

impl Rotation {
    pub fn from_index(i: i32) -> Rotation {
        ROTATIONS[i.rem_euclid(4) as usize]
    }
    /// `getRotated`.
    pub fn then(self, r: Rotation) -> Rotation {
        Rotation::from_index(self as i32 + r as i32)
    }
    pub fn rotate(self, d: Dir) -> Dir {
        if !d.is_horizontal() {
            return d;
        }
        match self {
            Rotation::Cw90 => d.clockwise(),
            Rotation::Cw180 => d.opposite(),
            Rotation::Ccw90 => d.counter_clockwise(),
            Rotation::None => d,
        }
    }
    /// `getRandom`.
    pub fn random(r: &mut Random) -> Rotation {
        ROTATIONS[r.next_int_bound(4) as usize]
    }
    /// `getShuffled`.
    pub fn shuffled(r: &mut Random) -> Vec<Rotation> {
        let mut v = ROTATIONS.to_vec();
        crate::world::worldgen::feature::level::shuffle(&mut v, r);
        v
    }
    pub fn name(self) -> &'static str {
        ["NONE", "CLOCKWISE_90", "CLOCKWISE_180", "COUNTERCLOCKWISE_90"][self as usize]
    }
    pub fn from_name(s: &str) -> Option<Rotation> {
        ROTATIONS.into_iter().find(|r| r.name() == s)
    }
}

/// `Mirror`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mirror {
    None = 0,
    LeftRight = 1,
    FrontBack = 2,
}

impl Mirror {
    pub fn mirror(self, d: Dir) -> Dir {
        match (self, d) {
            (Mirror::FrontBack, Dir::East | Dir::West) | (Mirror::LeftRight, Dir::North | Dir::South) => d.opposite(),
            _ => d,
        }
    }
    pub fn name(self) -> &'static str {
        ["NONE", "LEFT_RIGHT", "FRONT_BACK"][self as usize]
    }
    pub fn from_name(s: &str) -> Option<Mirror> {
        [Mirror::None, Mirror::LeftRight, Mirror::FrontBack].into_iter().find(|m| m.name() == s)
    }
}

/// `BlockState.rotate` / `mirror` for every state, from vanilla (tools/validator GenDump
/// transforms): rotations clockwise_90, 180, counterclockwise_90, then mirrors.
fn transforms() -> &'static Vec<u16> {
    static T: OnceLock<Vec<u16>> = OnceLock::new();
    T.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../../../assets/block_transforms.bin");
        let mut out = Vec::new();
        assert!(crate::net::deflate::inflate(false, RAW, &mut out, 1 << 20), "block_transforms.bin");
        let n = u32::from_le_bytes(out[..4].try_into().unwrap()) as usize;
        (0..5 * n)
            .map(|k| {
                let d = u16::from_le_bytes([out[4 + 2 * k], out[5 + 2 * k]]);
                ((k % n) as u16).wrapping_add(d)
            })
            .collect()
    })
}

pub fn rotate_state(s: u16, r: Rotation) -> u16 {
    if r == Rotation::None {
        return s;
    }
    let t = transforms();
    let n = t.len() / 5;
    if s as usize >= n {
        return own_state(s, |like| rotate_state(like, r), |d| r.rotate(d));
    }
    t[(r as usize - 1) * n + s as usize]
}

/// The state of a block a plugin added once it is turned or mirrored. Stairs, fences and such go as
/// the vanilla ones they are like, whose states `like` turns; the others by the way they face
/// or lie, which `way` turns.
fn own_state(s: u16, like: impl Fn(u16) -> u16, way: impl Fn(Dir) -> Dir) -> u16 {
    let r = crate::data::blocks::registry();
    let b = r.block_of(s);
    if let Some(theirs) = r.like(s) {
        return b.base + (like(theirs) - r.block_of(theirs).base);
    }
    // (A pipe's sides, each a property of the plugin's own.)
    let sides = [Dir::North, Dir::East, Dir::South, Dir::West].map(|d| (d, r.prop(s, d.name())));
    let mut out = s;
    if sides.iter().all(|(_, value)| value.is_some()) {
        for (d, value) in sides {
            out = r.with_prop(out, way(d).name(), value.unwrap_or_default());
        }
    }
    if let Some(d) = r.prop(s, "facing").and_then(Dir::from_name) {
        return r.with_prop(out, "facing", way(d).name());
    }
    match r.prop(s, "axis") {
        Some(a @ ("x" | "z")) => {
            let to = way(if a == "x" { Dir::East } else { Dir::South });
            r.with_prop(out, "axis", if matches!(to, Dir::East | Dir::West) { "x" } else { "z" })
        }
        _ => out,
    }
}

pub fn mirror_state(s: u16, m: Mirror) -> u16 {
    if m == Mirror::None {
        return s;
    }
    let t = transforms();
    let n = t.len() / 5;
    if s as usize >= n {
        return own_state(s, |like| mirror_state(like, m), |d| m.mirror(d));
    }
    t[(m as usize + 2) * n + s as usize]
}

/// Blocks whose shape `placeBlock` re-checks once the chunk is live.
fn shape_check(s: u16) -> bool {
    static SET: OnceLock<Vec<u16>> = OnceLock::new();
    let set = SET.get_or_init(|| {
        [
            "nether_brick_fence",
            "torch",
            "wall_torch",
            "oak_fence",
            "spruce_fence",
            "dark_oak_fence",
            "pale_oak_fence",
            "acacia_fence",
            "birch_fence",
            "jungle_fence",
            "ladder",
            "iron_bars",
        ]
        .iter()
        .map(|n| block_of(default_state(n)))
        .collect()
    });
    set.contains(&block_of(s))
}

/// `StructurePiece`'s own coordinates and drawing helpers.
#[derive(Clone, Debug)]
pub struct PieceBase {
    pub ty: &'static str,
    pub bb: BoundingBox,
    pub gen_depth: i32,
    orientation: Option<Dir>,
    pub mirror: Mirror,
    pub rotation: Rotation,
}

impl PieceBase {
    pub fn new(ty: &'static str, gen_depth: i32, bb: BoundingBox) -> Self {
        PieceBase { ty, bb, gen_depth, orientation: None, mirror: Mirror::None, rotation: Rotation::None }
    }

    pub fn orientation(&self) -> Option<Dir> {
        self.orientation
    }

    /// `setOrientation` (which also picks the mirror and rotation blocks get).
    pub fn set_orientation(&mut self, d: Option<Dir>) {
        self.orientation = d;
        (self.mirror, self.rotation) = match d {
            Some(Dir::South) => (Mirror::LeftRight, Rotation::None),
            Some(Dir::West) => (Mirror::LeftRight, Rotation::Cw90),
            Some(Dir::East) => (Mirror::None, Rotation::Cw90),
            _ => (Mirror::None, Rotation::None),
        };
    }

    /// A saved piece's base (`StructurePiece(type, tag)`).
    pub fn read(ty: &'static str, c: &Compound) -> Option<Self> {
        let Some(Tag::IntArray(bb)) = c.get("BB") else { return None };
        let mut b = PieceBase::new(ty, c.int("GD").unwrap_or(0) as i32, BoundingBox::from_ints(bb)?);
        let o = c.int("O").unwrap_or(0) as i32;
        b.set_orientation((o != -1).then(|| Dir::from_2d(o)));
        Some(b)
    }

    /// `StructurePiece.createTag` without the piece's own fields.
    pub fn tag(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::String(format!("minecraft:{}", self.ty)));
        c.insert("BB", Tag::IntArray(self.bb.to_ints()));
        c.insert("O", Tag::Int(self.orientation.map(|d| d.data_2d()).unwrap_or(-1)));
        c.insert("GD", Tag::Int(self.gen_depth));
        c
    }

    /// `makeBoundingBox`.
    pub fn make_bb(x: i32, y: i32, z: i32, d: Dir, width: i32, height: i32, depth: i32) -> BoundingBox {
        if matches!(d, Dir::North | Dir::South) {
            BoundingBox::new(x, y, z, x + width - 1, y + height - 1, z + depth - 1)
        } else {
            BoundingBox::new(x, y, z, x + depth - 1, y + height - 1, z + width - 1)
        }
    }

    pub fn world_x(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            Some(Dir::North | Dir::South) => self.bb.min_x + x,
            Some(Dir::West) => self.bb.max_x - z,
            Some(Dir::East) => self.bb.min_x + z,
            _ => x,
        }
    }
    pub fn world_y(&self, y: i32) -> i32 {
        if self.orientation.is_none() { y } else { y + self.bb.min_y }
    }
    pub fn world_z(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            Some(Dir::North) => self.bb.max_z - z,
            Some(Dir::South) => self.bb.min_z + z,
            Some(Dir::West | Dir::East) => self.bb.min_z + x,
            _ => z,
        }
    }
    pub fn world_pos(&self, x: i32, y: i32, z: i32) -> P {
        P::new(self.world_x(x, z), self.world_y(y), self.world_z(x, z))
    }

    /// `placeBlock` (pieces that refuse some positions pass `can_replace`).
    pub fn place(&self, w: &mut Region, s: u16, x: i32, y: i32, z: i32, chunk_bb: &BoundingBox) {
        self.place_if(w, s, x, y, z, chunk_bb, |_, _, _, _| true)
    }

    pub fn place_if(&self, w: &mut Region, mut s: u16, x: i32, y: i32, z: i32, chunk_bb: &BoundingBox, can_replace: impl Fn(&Region, i32, i32, i32) -> bool) {
        let p = self.world_pos(x, y, z);
        if !chunk_bb.is_inside(p) || !can_replace(w, x, y, z) {
            return;
        }
        s = mirror_state(s, self.mirror);
        s = rotate_state(s, self.rotation);
        w.set2(p, s);
        let f = facts().fluid(w.get(p));
        if !f.is_empty() {
            w.schedule_fluid_tick(p, w.get(p), 0);
        }
        if shape_check(s) {
            w.mark_post(p);
        }
    }

    /// `getBlock`: air outside the chunk's box.
    pub fn get(&self, w: &Region, x: i32, y: i32, z: i32, chunk_bb: &BoundingBox) -> u16 {
        let p = self.world_pos(x, y, z);
        if chunk_bb.is_inside(p) { w.get(p) } else { blocks().s_air }
    }

    /// `isInterior`: below the ocean-floor heightmap.
    pub fn is_interior(&self, w: &Region, x: i32, y: i32, z: i32, chunk_bb: &BoundingBox) -> bool {
        let p = self.world_pos(x, y + 1, z);
        chunk_bb.is_inside(p) && p.y < w.height_at(Hm::OceanFloorWg, p.x, p.z)
    }

    /// The part of a box that lies in the chunk's box, for loops which do nothing outside of it: the first
    /// and last x, y and z in the piece's coordinates. (A chunk mostly touches a corner of a large piece.)
    #[allow(clippy::too_many_arguments)]
    pub fn part_in(&self, chunk_bb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> [(i32, i32); 3] {
        /// `at` goes up or down by one with each step.
        fn cut(from: i32, to: i32, min: i32, max: i32, at: impl Fn(i32) -> i32) -> (i32, i32) {
            let start = at(0);
            let (low, high) = if at(1) > start { (min.saturating_sub(start), max.saturating_sub(start)) } else { (start.saturating_sub(max), start.saturating_sub(min)) };
            (from.max(low), to.min(high))
        }
        let b = chunk_bb;
        let ys = cut(y0, y1, b.min_y, b.max_y, |y| self.world_y(y));
        if matches!(self.orientation, Some(Dir::West | Dir::East)) {
            [cut(x0, x1, b.min_z, b.max_z, |x| self.world_z(x, 0)), ys, cut(z0, z1, b.min_x, b.max_x, |z| self.world_x(0, z))]
        } else {
            [cut(x0, x1, b.min_x, b.max_x, |x| self.world_x(x, 0)), ys, cut(z0, z1, b.min_z, b.max_z, |z| self.world_z(0, z))]
        }
    }

    pub fn air_box(&self, w: &mut Region, chunk_bb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        let air = blocks().s_air;
        let [(xa, xb), (ya, yb), (za, zb)] = self.part_in(chunk_bb, x0, y0, z0, x1, y1, z1);
        for y in ya..=yb {
            for x in xa..=xb {
                for z in za..=zb {
                    self.place(w, air, x, y, z, chunk_bb);
                }
            }
        }
    }

    /// `generateBox` with an edge and a fill block.
    #[allow(clippy::too_many_arguments)]
    pub fn fill(&self, w: &mut Region, chunk_bb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, edge: u16, fill: u16, skip_air: bool) {
        let [(xa, xb), (ya, yb), (za, zb)] = self.part_in(chunk_bb, x0, y0, z0, x1, y1, z1);
        for y in ya..=yb {
            for x in xa..=xb {
                for z in za..=zb {
                    if !skip_air || !is_air(self.get(w, x, y, z, chunk_bb)) {
                        let inner = y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1;
                        self.place(w, if inner { fill } else { edge }, x, y, z, chunk_bb);
                    }
                }
            }
        }
    }

    pub fn fill_bb(&self, w: &mut Region, chunk_bb: &BoundingBox, b: &BoundingBox, edge: u16, fill: u16, skip_air: bool) {
        self.fill(w, chunk_bb, b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z, edge, fill, skip_air)
    }

    /// `generateBox` with a `BlockSelector`: `select(random, x, y, z, is_edge)` gives the block.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_with(
        &self,
        w: &mut Region,
        chunk_bb: &BoundingBox,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        skip_air: bool,
        r: &mut Random,
        select: &mut dyn FnMut(&mut Random, i32, i32, i32, bool) -> u16,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if !skip_air || !is_air(self.get(w, x, y, z, chunk_bb)) {
                        let s = select(r, x, y, z, y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1);
                        self.place(w, s, x, y, z, chunk_bb);
                    }
                }
            }
        }
    }

    /// `generateMaybeBox`.
    #[allow(clippy::too_many_arguments)]
    pub fn maybe_fill(
        &self,
        w: &mut Region,
        chunk_bb: &BoundingBox,
        r: &mut Random,
        probability: f32,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: u16,
        fill: u16,
        skip_air: bool,
        inside: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if r.next_float() <= probability
                        && (!skip_air || !is_air(self.get(w, x, y, z, chunk_bb)))
                        && (!inside || self.is_interior(w, x, y, z, chunk_bb))
                    {
                        let inner = y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1;
                        self.place(w, if inner { fill } else { edge }, x, y, z, chunk_bb);
                    }
                }
            }
        }
    }

    /// `maybeGenerateBlock`.
    #[allow(clippy::too_many_arguments)]
    pub fn maybe_place(&self, w: &mut Region, chunk_bb: &BoundingBox, r: &mut Random, probability: f32, x: i32, y: i32, z: i32, s: u16) {
        if r.next_float() < probability {
            self.place(w, s, x, y, z, chunk_bb);
        }
    }

    /// `generateUpperHalfSphere`.
    #[allow(clippy::too_many_arguments)]
    pub fn upper_half_sphere(&self, w: &mut Region, chunk_bb: &BoundingBox, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, fill: u16, skip_air: bool) {
        let dx = (x1 - x0 + 1) as f32;
        let dy = (y1 - y0 + 1) as f32;
        let dz = (z1 - z0 + 1) as f32;
        let cx = x0 as f32 + dx / 2.0;
        let cz = z0 as f32 + dz / 2.0;
        for y in y0..=y1 {
            let ny = (y - y0) as f32 / dy;
            for x in x0..=x1 {
                let nx = (x as f32 - cx) / (dx * 0.5);
                for z in z0..=z1 {
                    let nz = (z as f32 - cz) / (dz * 0.5);
                    if !skip_air || !is_air(self.get(w, x, y, z, chunk_bb)) {
                        let d = nx * nx + ny * ny + nz * nz;
                        if d <= 1.05 {
                            self.place(w, fill, x, y, z, chunk_bb);
                        }
                    }
                }
            }
        }
    }

    /// `fillColumnDown`.
    pub fn fill_column_down(&self, w: &mut Region, s: u16, x: i32, start_y: i32, z: i32, chunk_bb: &BoundingBox) {
        let mut p = self.world_pos(x, start_y, z);
        if chunk_bb.is_inside(p) {
            while replaceable_by_structures(w.get(p)) && p.y > w.min_y + 1 {
                w.set2(p, s);
                p = p.below();
            }
        }
    }

    /// `createChest` at piece coordinates.
    pub fn create_chest(&self, w: &mut Region, chunk_bb: &BoundingBox, r: &mut Random, x: i32, y: i32, z: i32, loot: &str) -> bool {
        create_chest(w, chunk_bb, r, self.world_pos(x, y, z), loot, None)
    }

    /// `createDispenser`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_dispenser(&self, w: &mut Region, chunk_bb: &BoundingBox, r: &mut Random, x: i32, y: i32, z: i32, facing: Dir, loot: &str) -> bool {
        let p = self.world_pos(x, y, z);
        let dispenser = default_state("dispenser");
        if chunk_bb.is_inside(p) && block_of(w.get(p)) != block_of(dispenser) {
            self.place(w, crate::world::worldgen::feature::level::with_prop(dispenser, "facing", facing.name()), x, y, z, chunk_bb);
            if block_of(w.get(p)) == block_of(dispenser) {
                set_loot(w, p, "minecraft:dispenser", loot, r.next_long());
            }
            return true;
        }
        false
    }
}

/// `isReplaceableByStructures`.
pub fn replaceable_by_structures(s: u16) -> bool {
    if is_air(s) || liquid(s) {
        return true;
    }
    let b = block_of(s);
    static SET: OnceLock<[u16; 3]> = OnceLock::new();
    let set = SET.get_or_init(|| ["glow_lichen", "seagrass", "tall_seagrass"].map(|n| block_of(default_state(n))));
    set.contains(&b)
}

/// A container's loot table (`RandomizableContainer.setLootTable`).
pub fn set_loot(w: &mut Region, p: P, id: &str, loot: &str, seed: i64) {
    let mut data = Compound::new();
    data.insert("id", Tag::String(id.into()));
    data.insert("LootTable", Tag::String(loot.into()));
    data.insert("LootTableSeed", Tag::Long(seed));
    w.set_block_entity(p, data);
}

/// `StructurePiece.createChest` at a world position.
pub fn create_chest(w: &mut Region, chunk_bb: &BoundingBox, r: &mut Random, p: P, loot: &str, state: Option<u16>) -> bool {
    let chest = default_state("chest");
    if !chunk_bb.is_inside(p) || block_of(w.get(p)) == block_of(chest) {
        return false;
    }
    let s = state.unwrap_or_else(|| crate::world::worldgen::feature::misc::reorient(w, p, chest));
    w.set2(p, s);
    if w.has_block_entity_at(p) && matches!(crate::world::worldgen::feature::level::block_name(w.get(p)), "chest") {
        set_loot(w, p, "minecraft:chest", loot, r.next_long());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What of a box lies in a chunk is what a walk over all of it finds, in the same order, whichever way the piece faces.
    #[test]
    fn part_of_a_box_in_a_chunk() {
        let mut r = fastrand::Rng::with_seed(3);
        let mut found = 0;
        for i in 0..2000 {
            let mut piece = PieceBase::new("test", 0, BoundingBox::new(r.i32(-30..30), r.i32(-9..9), r.i32(-30..30), r.i32(30..60), 20, r.i32(30..60)));
            piece.set_orientation([None, Some(Dir::North), Some(Dir::South), Some(Dir::West), Some(Dir::East)][i % 5]);
            let (x, z) = (r.i32(-3..4) * 16, r.i32(-3..4) * 16);
            let chunk = BoundingBox::new(x, r.i32(-20..0), z, x + 15, r.i32(0..30), z + 15);
            let [x0, y0, z0] = [(); 3].map(|_| r.i32(-12..20));
            let [x1, y1, z1] = [x0, y0, z0].map(|v| v + r.i32(-1..20));
            let walk = |[(xa, xb), (ya, yb), (za, zb)]: [(i32, i32); 3]| (ya..=yb).flat_map(move |y| (xa..=xb).flat_map(move |x| (za..=zb).map(move |z| [x, y, z]))).collect::<Vec<_>>();
            let mut all = walk([(x0, x1), (y0, y1), (z0, z1)]);
            all.retain(|&[x, y, z]| chunk.is_inside(piece.world_pos(x, y, z)));
            assert_eq!(walk(piece.part_in(&chunk, x0, y0, z0, x1, y1, z1)), all);
            found += all.len();
        }
        assert!(found > 10_000);
    }
}
