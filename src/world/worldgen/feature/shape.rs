//! `BlockState.updateShape` for the blocks that world generation puts next to each other
//! (trees, plants, vines, snow, fluids), with the ticks vanilla schedules.
//! Blocks without an entry here keep their state, as most vanilla blocks do.

use super::basic::can_attach_to;
use super::cave::has_face;
use super::level::*;
use super::survive::can_survive;
use crate::data::items::block_extra;
use std::sync::OnceLock;

const WATER_DELAY: i32 = 5;
const LAVA_DELAY: i32 = 30;

fn class(s: u16) -> &'static str {
    block_extra(block_of(s)).class
}

fn water_tick(l: &mut Region, p: P, s: u16) {
    if !facts().fluid(s).is_empty() && prop_bool(s, "waterlogged") {
        let w = blocks().s_water;
        l.schedule_fluid_tick(p, w, WATER_DELAY);
    }
}

/// `LeavesBlock.getDistanceAt`.
pub fn leaf_distance(s: u16) -> i32 {
    if in_tag(s, tag("prevents_nearby_leaf_decay")) {
        return 0;
    }
    distance(s).unwrap_or(7)
}

/// `prop_int(s, "distance")`.
fn distance(s: u16) -> Option<i32> {
    /// One more than that, by state; 0 for those that have none.
    static ALL: OnceLock<Vec<u8>> = OnceLock::new();
    let all = ALL.get_or_init(|| (0..facts().states() as u16).map(|s| prop_int(s, "distance").map_or(0, |d| d as u8 + 1)).collect());
    (all[s as usize] as i32).checked_sub(1).filter(|d| *d >= 0)
}

/// Head and body blocks of growing plants: (head, body, grows up, schedules water ticks).
fn growing(b: u16) -> Option<(u16, u16, bool, bool)> {
    static T: OnceLock<Vec<(u16, u16, bool, bool)>> = OnceLock::new();
    let t = T.get_or_init(|| {
        [("cave_vines", "cave_vines_plant", false, false), ("weeping_vines", "weeping_vines_plant", false, false), ("twisting_vines", "twisting_vines_plant", true, false), ("kelp", "kelp_plant", true, true)]
            .iter()
            .map(|(h, b, up, w)| (block_index(h), block_index(b), *up, *w))
            .collect()
    });
    t.iter().copied().find(|e| e.0 == b || e.1 == b)
}

/// `VineBlock.canSupportAtFace`.
fn vine_supports(l: &Region, p: P, d: Dir) -> bool {
    if d == Dir::Down {
        return false;
    }
    if can_attach_to(l, p, d) {
        return true;
    }
    if d.axis() == 1 {
        return false;
    }
    let above = l.get(p.above());
    block_of(above) == block_index("vine") && has_face(above, d)
}

/// `updateShape(state, direction, neighbourPos, neighbourState)`; may schedule ticks and use
/// the region's random (growing plants).
pub fn update_shape(l: &mut Region, s: u16, p: P, d: Dir, ns: u16) -> u16 {
    let air = blocks().s_air;
    if is_air(s) {
        return s;
    }
    let b = block_of(s);
    match class(s) {
        "LeavesBlock" | "FallingParticlesLeavesBlock" | "MangroveLeavesBlock" | "TintedParticleLeavesBlock" | "UntintedParticleLeavesBlock" => {
            water_tick(l, p, s);
            if distance(s) != Some(leaf_distance(ns) + 1) {
                l.schedule_block_tick(p, s, 1);
            }
            s
        }
        "DoublePlantBlock" | "TallFlowerBlock" | "TallSeagrassBlock" | "SmallDripleafBlock" | "PitcherCropBlock" => {
            if class(s) == "SmallDripleafBlock" {
                water_tick(l, p, s);
            }
            // Its other half is gone, or (from whichever side it is asked) it cannot stay. A
            // young pitcher crop has no other half.
            let lower = prop_value(s, "half") == Some("lower");
            let alone = d == if lower { Dir::Up } else { Dir::Down } && !(block_of(ns) == b && prop_value(ns, "half") != prop_value(s, "half"));
            let whole = class(s) == "PitcherCropBlock" && prop_int(s, "age").is_some_and(|a| a < 3);
            if alone && !whole || !can_survive(l, p, s) { air } else { s }
        }
        "VineBlock" => {
            if d == Dir::Down {
                return s;
            }
            let mut st = s;
            if prop_bool(st, "up") {
                st = with_prop(st, "up", if super::basic::vine_top_stays(l, p) { "true" } else { "false" });
            }
            let mut above: Option<u16> = None;
            for h in Dir::HORIZONTAL {
                if has_face(st, h) {
                    let mut ok = vine_supports(l, p, h);
                    if !ok {
                        let a = *above.get_or_insert_with(|| l.get(p.above()));
                        ok = block_of(a) == b && has_face(a, h);
                    }
                    st = with_prop(st, h.name(), if ok { "true" } else { "false" });
                }
            }
            let any = Dir::ALL.iter().any(|&f| f != Dir::Down && has_face(st, f));
            if any { st } else { air }
        }
        "CocoaBlock" => {
            if prop_value(s, "facing") == Some(d.name()) && !can_survive(l, p, s) { air } else { s }
        }
        "GrassBlock" | "MyceliumBlock" | "SnowyBlock" | "SpreadingSnowyBlock" => {
            if d == Dir::Up { with_prop(s, "snowy", if in_tag(ns, tag("snow")) { "true" } else { "false" }) } else { s }
        }
        "LiquidBlock" => {
            let f = facts().fluid(s);
            if f.source || facts().fluid(ns).source {
                let delay = if f.is_lava() { LAVA_DELAY } else { WATER_DELAY };
                l.schedule_fluid_tick(p, s, delay);
            }
            s
        }
        "HugeMushroomBlock" => {
            if block_of(ns) == b { with_prop(s, d.name(), "false") } else { s }
        }
        "MultifaceBlock" | "GlowLichenBlock" | "SculkVeinBlock" | "MultifaceSpreadeableBlock" => {
            water_tick(l, p, s);
            let any = Dir::ALL.iter().any(|&f| has_face(s, f));
            if !any {
                return air;
            }
            if has_face(s, d) && !can_attach_to(l, p, d) {
                let ns2 = with_prop(s, d.name(), "false");
                if Dir::ALL.iter().any(|&f| has_face(ns2, f)) { ns2 } else { air }
            } else {
                s
            }
        }
        "GrowingPlantBodyBlock" | "GrowingPlantHeadBlock" | "CaveVinesBlock" | "CaveVinesPlantBlock" | "KelpBlock" | "KelpPlantBlock" | "TwistingVinesBlock" | "TwistingVinesPlantBlock" | "WeepingVinesBlock" | "WeepingVinesPlantBlock" => {
            let Some((head, body, up, water)) = growing(b) else { return s };
            let growth = if up { Dir::Up } else { Dir::Down };
            let berries = |from: u16, to: u16| if has_prop(from, "berries") && has_prop(to, "berries") { with_prop(to, "berries", prop_value(from, "berries").unwrap()) } else { to };
            let reg = crate::data::blocks::registry();
            if b == body {
                if d == growth.opposite() && !can_survive(l, p, s) {
                    l.schedule_block_tick(p, s, 1);
                }
                if d == growth && block_of(ns) != body && block_of(ns) != head {
                    let mut rng = std::mem::replace(&mut l.random, super::super::rand::Random::legacy(0));
                    let age = rng.next_int_bound(25);
                    l.random = rng;
                    let h = with_prop(reg.blocks[head as usize].default, "age", &age.to_string());
                    return berries(s, h);
                }
                if water {
                    l.schedule_fluid_tick(p, blocks().s_water, WATER_DELAY);
                }
                s
            } else {
                if d == growth.opposite() {
                    if !can_survive(l, p, s) {
                        l.schedule_block_tick(p, s, 1);
                    } else {
                        let g = block_of(l.get(p.rel(growth)));
                        if g == head || g == body {
                            return berries(s, reg.blocks[body as usize].default);
                        }
                    }
                }
                if d != growth || (block_of(ns) != head && block_of(ns) != body) {
                    if water {
                        l.schedule_fluid_tick(p, blocks().s_water, WATER_DELAY);
                    }
                    s
                } else {
                    berries(s, reg.blocks[body as usize].default)
                }
            }
        }
        "SeagrassBlock" => {
            if !can_survive(l, p, s) {
                return air;
            }
            l.schedule_fluid_tick(p, blocks().s_water, WATER_DELAY);
            s
        }
        "MossyCarpetBlock" => {
            if !can_survive(l, p, s) {
                return air;
            }
            // getUpdatedState(state, level, pos, false)
            super::basic::mossy_carpet_update(s, l, p)
        }
        "HangingRootsBlock" => {
            if d == Dir::Up && !can_survive(l, p, s) {
                return air;
            }
            water_tick(l, p, s);
            s
        }
        "SporeBlossomBlock" => {
            if d == Dir::Up && !can_survive(l, p, s) { air } else { s }
        }
        "CarpetBlock" | "WoolCarpetBlock" | "SnowLayerBlock" => {
            if !can_survive(l, p, s) { air } else { s }
        }
        "BigDripleafBlock" => {
            if d == Dir::Down && !can_survive(l, p, s) {
                return air;
            }
            water_tick(l, p, s);
            if d == Dir::Up && block_of(ns) == b {
                super::state::with_properties_of(default_state("big_dripleaf_stem"), s)
            } else {
                s
            }
        }
        "BigDripleafStemBlock" => {
            if (d == Dir::Down || d == Dir::Up) && !can_survive(l, p, s) {
                l.schedule_block_tick(p, s, 1);
            }
            water_tick(l, p, s);
            s
        }
        "MangrovePropaguleBlock" => {
            water_tick(l, p, s);
            if d == Dir::Up && !can_survive(l, p, s) { air } else { s }
        }
        "MangroveRootsBlock" | "WaterloggedTransparentBlock" => {
            water_tick(l, p, s);
            s
        }
        "CreakingHeartBlock" => {
            l.schedule_block_tick(p, s, 1);
            s
        }
        "ShelfMushroomBlock" => {
            let facing = prop_value(s, "facing").and_then(Dir::from_name);
            if facing.map(|f| f.opposite()) == Some(d) && !can_survive(l, p, s) { air } else { s }
        }
        "SeaPickleBlock" => {
            if !can_survive(l, p, s) {
                return air;
            }
            water_tick(l, p, s);
            s
        }
        "AbstractCrystalClusterBlock" | "AmethystClusterBlock" | "IceCrystalBlock" => {
            water_tick(l, p, s);
            let facing = prop_value(s, "facing").and_then(Dir::from_name);
            if facing.map(|f| f.opposite()) == Some(d) && !can_survive(l, p, s) { air } else { s }
        }
        "CactusBlock" | "SugarCaneBlock" => {
            if !can_survive(l, p, s) {
                l.schedule_block_tick(p, s, 1);
            }
            s
        }
        "BaseCoralPlantTypeBlock" | "BaseCoralPlantBlock" | "BaseCoralFanBlock" => {
            water_tick(l, p, s);
            if d == Dir::Down && !can_survive(l, p, s) { air } else { s }
        }
        c if is_vegetation(c) => {
            if !can_survive(l, p, s) { air } else { s }
        }
        _ => super::shape_blocks::update(l, s, p, d, ns).unwrap_or(s),
    }
}

/// Classes that inherit `VegetationBlock.updateShape` unchanged.
fn is_vegetation(c: &str) -> bool {
    matches!(
        c,
        "VegetationBlock"
            | "AzaleaBlock"
            | "BeetrootBlock"
            | "BushBlock"
            | "CactusFlowerBlock"
            | "CarrotBlock"
            | "CropBlock"
            | "DryVegetationBlock"
            | "EyeblossomBlock"
            | "FireflyBushBlock"
            | "FlowerBedBlock"
            | "FlowerBlock"
            | "LeafLitterBlock"
            | "LilyPadBlock"
            | "MushroomBlock"
            | "NetherFungusBlock"
            | "NetherRootsBlock"
            | "NetherSproutsBlock"
            | "NetherWartBlock"
            | "PotatoBlock"
            | "SaplingBlock"
            | "ShortDryGrassBlock"
            | "StemBlock"
            | "SweetBerryBushBlock"
            | "TallDryGrassBlock"
            | "TallGrassBlock"
            | "TorchflowerCropBlock"
            | "WitherRoseBlock"
    )
}

/// `StructureTemplate.updateShapeAtEdge` over a voxel set (trees): every face of the shape
/// updates the block inside against the one outside and the other way round.
pub fn update_shape_at_edge(l: &mut Region, shape: &Voxels, flags: u32) {
    l.note(|| Deed::Edge(shape.clone(), flags));
    l.quietly(|l| {
        shape.faces(|p, d| {
            let np = p.rel(d);
            let s = l.get(p);
            let ns = l.get(np);
            let new = update_shape(l, s, p, d, ns);
            if new != s {
                l.set(p, new, flags & !1);
            }
            let nn = update_shape(l, ns, np, d.opposite(), new);
            if nn != ns {
                l.set(np, nn, flags & !1);
            }
        });
    });
}

/// A box of voxels (`BitSetDiscreteVoxelShape`) placed at x0, y0, z0.
#[derive(Clone)]
pub struct Voxels {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub sx: i32,
    pub sy: i32,
    pub sz: i32,
    bits: Vec<bool>,
}

impl Voxels {
    pub fn new(min: P, max: P) -> Self {
        let (sx, sy, sz) = (max.x - min.x + 1, max.y - min.y + 1, max.z - min.z + 1);
        Voxels { x0: min.x, y0: min.y, z0: min.z, sx, sy, sz, bits: vec![false; (sx * sy * sz) as usize] }
    }
    #[inline]
    fn idx(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * self.sy + y) * self.sz + z) as usize
    }
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> bool {
        self.bits[self.idx(x, y, z)]
    }
    #[inline]
    pub fn fill(&mut self, x: i32, y: i32, z: i32) {
        let i = self.idx(x, y, z);
        self.bits[i] = true;
    }
    pub fn inside(&self, p: P) -> bool {
        p.x >= self.x0 && p.y >= self.y0 && p.z >= self.z0 && p.x < self.x0 + self.sx && p.y < self.y0 + self.sy && p.z < self.z0 + self.sz
    }
    #[inline]
    pub fn get_at(&self, p: P) -> bool {
        self.get(p.x - self.x0, p.y - self.y0, p.z - self.z0)
    }
    #[inline]
    pub fn fill_at(&mut self, p: P) {
        self.fill(p.x - self.x0, p.y - self.y0, p.z - self.z0)
    }

    /// `forAllFaces`: each block of the shape that has none of it beside it on a side, and which side.
    pub fn faces(&self, mut face: impl FnMut(P, Dir)) {
        let (sx, sy, sz) = (self.sx, self.sy, self.sz);
        let mut at = |d: Dir, x: i32, y: i32, z: i32| face(P::new(self.x0 + x, self.y0 + y, self.z0 + z), d);
        // Z faces: x, y, then z
        for x in 0..sx {
            for y in 0..sy {
                let mut last = false;
                for z in 0..=sz {
                    let full = z != sz && self.get(x, y, z);
                    if !last && full {
                        at(Dir::North, x, y, z);
                    }
                    if last && !full {
                        at(Dir::South, x, y, z - 1);
                    }
                    last = full;
                }
            }
        }
        // Y faces: z, x, then y
        for z in 0..sz {
            for x in 0..sx {
                let mut last = false;
                for y in 0..=sy {
                    let full = y != sy && self.get(x, y, z);
                    if !last && full {
                        at(Dir::Down, x, y, z);
                    }
                    if last && !full {
                        at(Dir::Up, x, y - 1, z);
                    }
                    last = full;
                }
            }
        }
        // X faces: y, z, then x
        for y in 0..sy {
            for z in 0..sz {
                let mut last = false;
                for x in 0..=sx {
                    let full = x != sx && self.get(x, y, z);
                    if !last && full {
                        at(Dir::West, x, y, z);
                    }
                    if last && !full {
                        at(Dir::East, x - 1, y, z);
                    }
                    last = full;
                }
            }
        }
    }
}
