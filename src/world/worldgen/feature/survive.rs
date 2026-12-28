//! `BlockState.canSurvive` for the blocks world generation places or tests.

use super::super::biome::BiomeId;
use super::super::df::Anchors;
use super::level::*;
use crate::data::reloaded::{BlockTag, FluidTag, Reloaded};
use crate::data::items::block_extra;

fn class(s: u16) -> &'static str {
    block_extra(block_of(s)).class
}

struct Tags {
    vegetation: &'static crate::data::items::Bits,
    dry: &'static crate::data::items::Bits,
    sprouts: &'static crate::data::items::Bits,
    propagule: &'static crate::data::items::Bits,
    hanging_propagule: &'static crate::data::items::Bits,
    cactus: &'static crate::data::items::Bits,
    sugar_cane: &'static crate::data::items::Bits,
    sugar_cane_adj: &'static crate::data::items::Bits,
    no_seagrass: &'static crate::data::items::Bits,
    small_dripleaf: &'static crate::data::items::Bits,
    big_dripleaf: &'static crate::data::items::Bits,
    lily_pad: &'static crate::data::items::Bits,
    no_snow: &'static crate::data::items::Bits,
    snow_override: &'static crate::data::items::Bits,
    soul_fire: &'static crate::data::items::Bits,
    unstable_bottom: &'static crate::data::items::Bits,
    azalea: &'static crate::data::items::Bits,
    cocoa: &'static crate::data::items::Bits,
    big_dripleaf_stem: u16,
}

fn t() -> &'static Tags {
    static T: Reloaded<Tags> = Reloaded::new();
    T.get_or_init(|| Tags {
        vegetation: tag("supports_vegetation"),
        dry: tag("supports_dry_vegetation"),
        sprouts: tag("supports_nether_sprouts"),
        propagule: tag("supports_mangrove_propagule"),
        hanging_propagule: tag("supports_hanging_mangrove_propagule"),
        cactus: tag("supports_cactus"),
        sugar_cane: tag("supports_sugar_cane"),
        sugar_cane_adj: tag("supports_sugar_cane_adjacently"),
        no_seagrass: tag("cannot_support_seagrass"),
        small_dripleaf: tag("supports_small_dripleaf"),
        big_dripleaf: tag("supports_big_dripleaf"),
        lily_pad: tag("supports_lily_pad"),
        no_snow: tag("cannot_support_snow_layer"),
        snow_override: tag("support_override_snow_layer"),
        soul_fire: tag("soul_fire_base_blocks"),
        unstable_bottom: tag("unstable_bottom_center"),
        azalea: tag("supports_azalea"),
        cocoa: tag("supports_cocoa"),
        big_dripleaf_stem: block_index("big_dripleaf_stem"),
    })
}

static LILY_PAD_ON: FluidTag = FluidTag::new("supports_lily_pad");
static SUGAR_CANE_BY: FluidTag = FluidTag::new("supports_sugar_cane_adjacently");

/// `FrogspawnBlock.supportsFrogSpawn`: whether frogspawn floats on a block.
pub fn supports_frogspawn(state: u16) -> bool {
    static FLUIDS: FluidTag = FluidTag::new("supports_frogspawn");
    static BLOCKS: BlockTag = BlockTag::new("supports_frogspawn");
    let f = facts().fluid(state);
    (f.source && FLUIDS.has(f.kind)) || BLOCKS.has(block_of(state))
}

/// Blocks by position: the region being generated, or the live world.
pub trait View {
    fn get(&self, p: P) -> u16;
    fn fluid(&self, p: P) -> Fluid {
        facts().fluid(self.get(p))
    }
    /// The block to ask what can lean on it (`World::support`).
    fn support(&self, p: P) -> u16 {
        self.get(p)
    }
    /// The block to ask what its body is like (`getCollisionShape`): for one that a piston moves a block of that shape.
    fn body(&self, p: P) -> u16 {
        self.get(p)
    }
    fn sturdy(&self, p: P, d: Dir) -> bool {
        facts().sturdy(self.support(p), d)
    }
    /// What only block predicates ask.
    fn biome(&self, p: P) -> BiomeId;
    fn height_at(&self, hm: Hm, x: i32, z: i32) -> i32;
    fn anchors(&self) -> Anchors;
    fn outside_height(&self, y: i32) -> bool;
    /// `getRawBrightness(pos, 0)`.
    fn raw_brightness(&self, p: P) -> i32;
    /// Nobody stands in the block (`isUnobstructed`): so it is while a world is made.
    fn unobstructed(&self, _p: P) -> bool {
        true
    }
}

/// One kind of block wherever one looks, for conditions that ask nothing else (`BlockPred::is_of_state`).
pub struct Only(pub u16);

impl View for Only {
    fn get(&self, _p: P) -> u16 {
        self.0
    }
    fn biome(&self, _p: P) -> BiomeId {
        unreachable!()
    }
    fn height_at(&self, _hm: Hm, _x: i32, _z: i32) -> i32 {
        unreachable!()
    }
    fn anchors(&self) -> Anchors {
        unreachable!()
    }
    fn outside_height(&self, _y: i32) -> bool {
        unreachable!()
    }
    fn raw_brightness(&self, _p: P) -> i32 {
        unreachable!()
    }
}

impl View for Region<'_> {
    #[inline]
    fn get(&self, p: P) -> u16 {
        Region::get(self, p)
    }
    fn biome(&self, p: P) -> BiomeId {
        Region::biome(self, p)
    }
    fn height_at(&self, hm: Hm, x: i32, z: i32) -> i32 {
        Region::height_at(self, hm, x, z)
    }
    fn anchors(&self) -> Anchors {
        self.anchors
    }
    fn outside_height(&self, y: i32) -> bool {
        self.is_outside_build_height(y)
    }
    /// Land that is being made is dark. (Vanilla says 15 as long as its light engine knows nothing of a
    /// chunk, but once one of those around was done with `initialize_light` there is empty light up to a
    /// section above their blocks, and that is so for nearly every chunk but the first.) So no
    /// wheat stays in the farms of woodland mansions.
    fn raw_brightness(&self, _p: P) -> i32 {
        if self.frozen_wg.is_some() { 15 } else { 0 }
    }
}

impl View for crate::world::World {
    #[inline]
    fn get(&self, p: P) -> u16 {
        self.get_block(p.x, p.y, p.z)
    }
    fn support(&self, p: P) -> u16 {
        crate::world::World::support(self, p.x, p.y, p.z)
    }
    fn body(&self, p: P) -> u16 {
        self.moved_holds([p.x, p.y, p.z]).unwrap_or_else(|| self.get(p))
    }
    fn raw_brightness(&self, p: P) -> i32 {
        crate::world::World::raw_brightness(self, p.x, p.y, p.z, 0)
    }
    fn biome(&self, p: P) -> BiomeId {
        self.with_loaded_chunk(crate::world::ChunkPos::of_block(p.x, p.z), |c| c.biome(p.x, p.y, p.z)).unwrap_or(0)
    }
    fn height_at(&self, hm: Hm, x: i32, z: i32) -> i32 {
        use crate::world::chunk::*;
        let kind = match hm {
            Hm::WorldSurface | Hm::WorldSurfaceWg => HM_WORLD_SURFACE,
            Hm::OceanFloor | Hm::OceanFloorWg => HM_OCEAN_FLOOR,
            Hm::MotionBlocking => HM_MOTION_BLOCKING,
            Hm::MotionBlockingNoLeaves => HM_MOTION_BLOCKING_NO_LEAVES,
        };
        self.with_loaded_chunk(crate::world::ChunkPos::of_block(x, z), |c| c.top(kind, x, z)).unwrap_or(self.dim().min_y())
    }
    fn anchors(&self) -> Anchors {
        crate::world::World::anchors(self)
    }
    fn outside_height(&self, y: i32) -> bool {
        !self.dim().contains_y(y)
    }
}

/// `Block.canSupportCenter`.
pub fn support_center(l: &impl View, p: P, d: Dir) -> bool {
    let s = l.support(p);
    if d == Dir::Down && in_tag(s, t().unstable_bottom) {
        return false;
    }
    facts().sturdy_center(s, d)
}

/// `VegetationBlock.mayPlaceOn` and its overrides, for the block below at `below`.
fn may_place_on(l: &impl View, cls: &str, plant: u16, below: P) -> bool {
    let s = l.get(below);
    // A plugin's plant that says what it stands on.
    if let Some(stands) = crate::data::blocks::stands_on(plant, s) {
        return stands;
    }
    let tg = t();
    match cls {
        "DryVegetationBlock" | "ShortDryGrassBlock" | "TallDryGrassBlock" => in_tag(s, tg.dry),
        "NetherSproutsBlock" => in_tag(s, tg.sprouts),
        "NetherRootsBlock" | "NetherFungusBlock" => in_tag(s, tag(&format!("supports_{}", block_name(plant)))),
        "MangrovePropaguleBlock" => in_tag(s, tg.propagule),
        "AzaleaBlock" => in_tag(s, tg.azalea),
        "WitherRoseBlock" => in_tag(s, tag("supports_wither_rose")),
        "SeagrassBlock" | "TallSeagrassBlock" => facts().sturdy(s, Dir::Up) && !in_tag(s, tg.no_seagrass),
        "SeaPickleBlock" => facts().collision_face_any(s, Dir::Up) || facts().sturdy(s, Dir::Up),
        "CactusFlowerBlock" => in_tag(s, tag("support_override_cactus_flower")) || facts().sturdy_center(s, Dir::Up),
        "SmallDripleafBlock" => in_tag(s, tg.small_dripleaf) || (l.fluid(below.above()).is_source_of(FLUID_WATER) && in_tag(s, tg.vegetation)),
        "LilyPadBlock" => {
            let f = l.fluid(below);
            let above = l.fluid(below.above());
            ((f.source && LILY_PAD_ON.has(f.kind)) || in_tag(s, tg.lily_pad)) && above.is_empty()
        }
        _ => in_tag(s, tg.vegetation),
    }
}

/// `canSurvive` for a state placed at `p`: of any block, as data packs ask for (`would_survive`).
pub fn can_survive(l: &impl View, p: P, s: u16) -> bool {
    let cls = class(s);
    let half_upper = || prop_value(s, "half") == Some("upper");
    let tg = t();
    match cls {
        "VegetationBlock" | "BushBlock" | "FlowerBlock" | "TallGrassBlock" | "SaplingBlock" | "FireflyBushBlock" | "SweetBerryBushBlock" | "FlowerBedBlock"
        | "EyeblossomBlock" | "DryVegetationBlock" | "ShortDryGrassBlock" | "TallDryGrassBlock" | "NetherSproutsBlock" | "NetherRootsBlock" | "NetherFungusBlock"
        | "AzaleaBlock" | "SeagrassBlock" | "SeaPickleBlock" | "LilyPadBlock" | "WitherRoseBlock" | "CactusFlowerBlock" => may_place_on(l, cls, s, p.below()),
        "MangrovePropaguleBlock" => {
            if prop_bool(s, "hanging") {
                in_tag(l.get(p.above()), tg.hanging_propagule)
            } else {
                may_place_on(l, cls, s, p.below())
            }
        }
        "DoublePlantBlock" | "TallFlowerBlock" => {
            if half_upper() {
                let b = l.get(p.below());
                block_of(b) == block_of(s) && prop_value(b, "half") == Some("lower")
            } else {
                may_place_on(l, cls, s, p.below())
            }
        }
        "TallSeagrassBlock" => {
            if half_upper() {
                let b = l.get(p.below());
                block_of(b) == block_of(s) && prop_value(b, "half") == Some("lower")
            } else {
                let f = l.fluid(p);
                may_place_on(l, cls, s, p.below()) && f.is_water() && f.amount == 8
            }
        }
        "SmallDripleafBlock" => {
            if half_upper() {
                let b = l.get(p.below());
                block_of(b) == block_of(s) && prop_value(b, "half") == Some("lower")
            } else {
                may_place_on(l, cls, s, p.below())
            }
        }
        "FrogspawnBlock" => supports_frogspawn(l.get(p.below())) && l.fluid(p).is_empty(),
        "MushroomBlock" => support_center(l, p.below(), Dir::Up),
        "CactusBlock" => {
            for d in Dir::HORIZONTAL {
                let q = p.rel(d);
                let n = l.get(q);
                if is_solid(n) || facts().fluid(n).is_lava() {
                    return false;
                }
            }
            let b = l.get(p.below());
            (block_of(b) == block_of(s) || in_tag(b, tg.cactus)) && !liquid(l.get(p.above()))
        }
        "SugarCaneBlock" => {
            let b = l.get(p.below());
            if block_of(b) == block_of(s) {
                return true;
            }
            if in_tag(b, tg.sugar_cane) {
                let below = p.below();
                for d in Dir::HORIZONTAL {
                    let n = l.get(below.rel(d));
                    if SUGAR_CANE_BY.has(facts().fluid(n).kind) || in_tag(n, tg.sugar_cane_adj) {
                        return true;
                    }
                }
            }
            false
        }
        "PitcherCropBlock" if half_upper() => {
            let b = l.get(p.below());
            block_of(b) == block_of(s) && prop_value(b, "half") == Some("lower")
        }
        // `CropBlock.hasSufficientLight`, `mayPlaceOn`.
        "CropBlock" | "CarrotBlock" | "PotatoBlock" | "BeetrootBlock" | "TorchflowerCropBlock" | "PitcherCropBlock" => l.raw_brightness(p) >= 8 && in_tag(l.get(p.below()), tag("supports_crops")),
        "SporeBlossomBlock" => support_center(l, p.above(), Dir::Down) && !l.fluid(p).is_water(),
        "HangingRootsBlock" => l.sturdy(p.above(), Dir::Down),
        "LeafLitterBlock" => l.sturdy(p.below(), Dir::Up),
        "SnowLayerBlock" => {
            let b = l.get(p.below());
            if in_tag(b, tg.no_snow) {
                false
            } else if in_tag(b, tg.snow_override) {
                true
            } else {
                facts().collision_face_full(l.body(p.below()), Dir::Up) || (block_of(b) == block_of(s) && prop_int(b, "layers") == Some(8))
            }
        }
        "FireBlock" => super::shape_blocks::fire_survives(l, p),
        "SoulFireBlock" => in_tag(l.get(p.below()), tg.soul_fire),
        "AmethystClusterBlock" | "IceCrystalBlock" | "AbstractCrystalClusterBlock" => {
            let Some(d) = prop_value(s, "facing").and_then(Dir::from_name) else { return true };
            l.sturdy(p.rel(d.opposite()), d)
        }
        "ShelfMushroomBlock" => {
            let Some(d) = prop_value(s, "facing").and_then(Dir::from_name) else { return true };
            l.sturdy(p.rel(d.opposite()), d)
        }
        "CocoaBlock" => {
            let Some(d) = prop_value(s, "facing").and_then(Dir::from_name) else { return true };
            in_tag(l.get(p.rel(d)), tg.cocoa)
        }
        "CarpetBlock" | "WoolCarpetBlock" => !is_air(l.get(p.below())),
        "MossyCarpetBlock" => {
            let b = l.get(p.below());
            if prop_bool(s, "bottom") { !is_air(b) } else { block_of(b) == block_of(s) && prop_bool(b, "bottom") }
        }
        "BigDripleafBlock" => {
            let b = l.get(p.below());
            block_of(b) == block_of(s) || block_of(b) == tg.big_dripleaf_stem || in_tag(b, tg.big_dripleaf)
        }
        "FarmlandBlock" => {
            let above = l.get(p.above());
            !is_solid(above) || in_tag(above, tag("maintains_farmland"))
        }
        "PathBlock" => {
            let above = l.get(p.above());
            !is_solid(above) || class(above) == "FenceGateBlock"
        }
        "BubbleColumnBlock" => {
            let b = l.get(p.below());
            block_of(b) == block_of(s) || in_tag(b, tag("enables_bubble_column_push_up")) || in_tag(b, tag("enables_bubble_column_drag_down"))
        }
        "PointedDripstoneBlock" | "SulfurSpikeBlock" | "IcicleBlock" => super::shape_blocks::speleothem_survives(l, p, s),
        "ScaffoldingBlock" => crate::game::place::scaffolding_distance(&|x, y, z| l.support(P { x, y, z }), p.x, p.y, p.z) < 7,
        "PistonHeadBlock" => super::shape_blocks::piston_head_survives(l, p, s),
        _ => crate::game::place::holds(l, p, s),
    }
}
