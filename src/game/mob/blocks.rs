//! Per-block-state facts mobs need: the static path type (vanilla
//! `WalkNodeEvaluator.getPathTypeFromState`), `isPathfindable` and `isValidSpawn`, extracted
//! from the vanilla server (tools/extractor/MobDump.java) into assets/mob_blocks.bin.

static RAW: &[u8] = include_bytes!("../../../assets/mob_blocks.bin");

/// Vanilla `PathType`, in declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum PathType {
    Blocked,
    Open,
    Walkable,
    WalkableDoor,
    DropDown,
    PowderSnow,
    OnTopOfPowderSnow,
    Fence,
    Lava,
    Water,
    WaterBorder,
    Rail,
    UnpassableRail,
    FireInNeighbor,
    Fire,
    DamagingInNeighbor,
    Damaging,
    DoorOpen,
    DoorWoodClosed,
    DoorIronClosed,
    Breach,
    Leaves,
    Sticky,
    AvoidInAir,
    DamageCautious,
    OnTopOfDropDown,
    BigMobsCloseToDanger,
}

pub const PATH_TYPES: usize = 27;

impl PathType {
    const ALL: [PathType; PATH_TYPES] = [
        PathType::Blocked,
        PathType::Open,
        PathType::Walkable,
        PathType::WalkableDoor,
        PathType::DropDown,
        PathType::PowderSnow,
        PathType::OnTopOfPowderSnow,
        PathType::Fence,
        PathType::Lava,
        PathType::Water,
        PathType::WaterBorder,
        PathType::Rail,
        PathType::UnpassableRail,
        PathType::FireInNeighbor,
        PathType::Fire,
        PathType::DamagingInNeighbor,
        PathType::Damaging,
        PathType::DoorOpen,
        PathType::DoorWoodClosed,
        PathType::DoorIronClosed,
        PathType::Breach,
        PathType::Leaves,
        PathType::Sticky,
        PathType::AvoidInAir,
        PathType::DamageCautious,
        PathType::OnTopOfDropDown,
        PathType::BigMobsCloseToDanger,
    ];
    /// Default pathfinding malus (negative: impassable).
    pub fn malus(self) -> f32 {
        match self {
            PathType::Blocked
            | PathType::PowderSnow
            | PathType::Fence
            | PathType::Lava
            | PathType::UnpassableRail
            | PathType::Damaging
            | PathType::DoorWoodClosed
            | PathType::DoorIronClosed
            | PathType::Leaves => -1.0,
            PathType::Water | PathType::WaterBorder | PathType::FireInNeighbor | PathType::DamagingInNeighbor | PathType::Sticky => 8.0,
            PathType::Fire => 16.0,
            PathType::Breach | PathType::BigMobsCloseToDanger => 4.0,
            _ => 0.0,
        }
    }
    #[inline]
    pub fn from_u8(v: u8) -> PathType {
        Self::ALL[(v as usize).min(PATH_TYPES - 1)]
    }
}

/// The path type a block state gives on its own (before looking at the block below).
#[inline]
pub fn path_type(state: u16) -> PathType {
    PathType::from_u8(RAW.get(state as usize * 2).copied().unwrap_or_else(|| template_row(state, 0)))
}

#[inline]
fn flags(state: u16) -> u8 {
    RAW.get(state as usize * 2 + 1).copied().unwrap_or_else(|| template_row(state, 1))
}

/// A block a plugin added is to mobs what the block it has the form of is.
#[cold]
fn template_row(state: u16, which: usize) -> u8 {
    crate::data::blocks::registry().form_of(state).and_then(|t| RAW.get(t as usize * 2 + which).copied()).unwrap_or(0)
}

/// Vanilla `isPathfindable(PathComputationType.LAND)`.
#[inline]
pub fn pathfindable_land(state: u16) -> bool {
    flags(state) & 1 != 0
}
#[inline]
pub fn pathfindable_water(state: u16) -> bool {
    flags(state) & 2 != 0
}
#[inline]
pub fn pathfindable_air(state: u16) -> bool {
    flags(state) & 4 != 0
}

/// Which kind of mob `isValidSpawn` is asked about (it differs per block).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnClass {
    Normal,
    FireImmune,
    Ocelot,
    PolarBear,
    Parrot,
}

/// Vanilla `BlockState.isValidSpawn(level, pos, type)` for a block a mob would stand on.
#[inline]
pub fn valid_spawn(state: u16, class: SpawnClass) -> bool {
    let bit = match class {
        SpawnClass::Normal => 8,
        SpawnClass::FireImmune => 16,
        SpawnClass::Ocelot => 32,
        SpawnClass::PolarBear => 64,
        SpawnClass::Parrot => 128,
    };
    flags(state) & bit != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;

    fn st(name: &str) -> u16 {
        registry().block(name).unwrap().default
    }

    #[test]
    fn path_types() {
        assert_eq!(path_type(st("water")), PathType::Water);
        assert_eq!(path_type(st("lava")), PathType::Lava);
        assert_eq!(path_type(st("stone")), PathType::Blocked);
        assert_eq!(path_type(st("air")), PathType::Open);
        assert_eq!(path_type(st("oak_fence")), PathType::Fence);
        assert_eq!(path_type(st("cactus")), PathType::Damaging);
        assert_eq!(path_type(st("rail")), PathType::Rail);
        assert!(pathfindable_land(st("air")));
        assert!(!pathfindable_land(st("stone")));
        assert!(valid_spawn(st("grass_block"), SpawnClass::Normal));
        assert!(!valid_spawn(st("magma_block"), SpawnClass::Normal));
        assert!(valid_spawn(st("magma_block"), SpawnClass::FireImmune));
        assert!(!valid_spawn(st("oak_leaves"), SpawnClass::Normal));
        assert!(valid_spawn(st("oak_leaves"), SpawnClass::Parrot));
    }
}

/// Blocks that do something to entities touching, standing on, or falling on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Special {
    None,
    Cobweb,
    SweetBerryBush,
    PowderSnow,
    Fire,
    SoulFire,
    Campfire,
    SoulCampfire,
    Magma,
    Cactus,
    WitherRose,
    /// Poisons bees.
    Eyeblossom,
    Honey,
    BubbleColumn,
    Slime,
    /// Beds and shelf mushrooms: bounce and halve fall damage.
    Bed,
    Hay,
    PointedDripstone,
    Farmland,
    TurtleEgg,
    BrittleIce,
    LavaCauldron,
    /// Of water or of powder snow.
    WaterCauldron,
    EndPortal,
    NetherPortal,
    EndGateway,
    Ladder,
    Scaffolding,
    /// Other climbable blocks (vines, cave vines...).
    Climbable,
    Fence,
    Wall,
    FenceGate,
    /// Sculk sensors, calibrated sensors and shriekers (`stepOn`).
    Sculk,
    /// Takes dropped items that move into it.
    Hopper,
    Tripwire,
}

/// What a block does to entities (by block class).
pub fn special(state: u16) -> Special {
    use std::sync::OnceLock;
    static T: OnceLock<Vec<Special>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let reg = crate::data::blocks::registry();
        (0..reg.blocks.len() as u16)
            .map(|b| {
                let name = reg.blocks[b as usize].name;
                match crate::data::items::block_extra(b).class {
                    "WebBlock" => Special::Cobweb,
                    "TripWireBlock" => Special::Tripwire,
                    "SweetBerryBushBlock" => Special::SweetBerryBush,
                    "PowderSnowBlock" => Special::PowderSnow,
                    "FireBlock" => Special::Fire,
                    "SoulFireBlock" => Special::SoulFire,
                    "CampfireBlock" if name == "soul_campfire" => Special::SoulCampfire,
                    "CampfireBlock" => Special::Campfire,
                    "MagmaBlock" => Special::Magma,
                    "CactusBlock" => Special::Cactus,
                    "WitherRoseBlock" => Special::WitherRose,
                    "EyeblossomBlock" => Special::Eyeblossom,
                    "HoneyBlock" => Special::Honey,
                    "BubbleColumnBlock" => Special::BubbleColumn,
                    "SlimeBlock" => Special::Slime,
                    "BedBlock" | "ShelfMushroomBlock" => Special::Bed,
                    "HayBlock" => Special::Hay,
                    "PointedDripstoneBlock" | "IcicleBlock" => Special::PointedDripstone,
                    "FarmlandBlock" => Special::Farmland,
                    "TurtleEggBlock" => Special::TurtleEgg,
                    "BrittleIceBlock" => Special::BrittleIce,
                    "LavaCauldronBlock" => Special::LavaCauldron,
                    "LayeredCauldronBlock" => Special::WaterCauldron,
                    "EndPortalBlock" => Special::EndPortal,
                    "NetherPortalBlock" => Special::NetherPortal,
                    "EndGatewayBlock" => Special::EndGateway,
                    "LadderBlock" => Special::Ladder,
                    "ScaffoldingBlock" => Special::Scaffolding,
                    "VineBlock"
                    | "WeepingVinesBlock"
                    | "WeepingVinesPlantBlock"
                    | "TwistingVinesBlock"
                    | "TwistingVinesPlantBlock"
                    | "CaveVinesBlock"
                    | "CaveVinesPlantBlock" => Special::Climbable,
                    "FenceBlock" => Special::Fence,
                    "WallBlock" => Special::Wall,
                    "FenceGateBlock" => Special::FenceGate,
                    "SculkSensorBlock" | "CalibratedSculkSensorBlock" | "SculkShriekerBlock" => Special::Sculk,
                    "HopperBlock" => Special::Hopper,
                    _ => Special::None,
                }
            })
            .collect()
    });
    t[crate::data::blocks::registry().block_index(state) as usize]
}

/// Climbable (the `climbable` tag, plus powder snow for movement sounds).
pub fn climbable(state: u16) -> bool {
    matches!(special(state), Special::Ladder | Special::Scaffolding | Special::Climbable)
}

/// The `fall_damage_resetting` tag: climbable blocks, cobwebs and berry bushes.
pub fn breaks_fall(state: u16) -> bool {
    climbable(state) || matches!(special(state), Special::SweetBerryBush | Special::Cobweb)
}

/// Blocks that react to an entity inside them in ways the sim applies to the world
/// (pressure plates, tripwires, big dripleaves; crops and lily pads for ravagers and boats).
pub fn touch_sensitive(state: u16) -> bool {
    use std::sync::OnceLock;
    static T: OnceLock<Vec<bool>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let reg = crate::data::blocks::registry();
        (0..reg.blocks.len() as u16)
            .map(|b| {
                matches!(
                    crate::data::items::block_extra(b).class,
                    "PressurePlateBlock"
                        | "WeightedPressurePlateBlock"
                        | "TripWireBlock"
                        | "BigDripleafBlock"
                        | "CropBlock"
                        | "BeetrootBlock"
                        | "CarrotBlock"
                        | "PotatoBlock"
                        | "TorchflowerCropBlock"
                        | "PitcherCropBlock"
                        | "LilyPadBlock"
                        | "SculkSensorBlock"
                        | "CalibratedSculkSensorBlock"
                )
            })
            .collect()
    });
    t[crate::data::blocks::registry().block_index(state) as usize]
}
