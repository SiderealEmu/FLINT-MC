//! Per-block-state facts mobs need: the static path type (vanilla
//! `WalkNodeEvaluator.getPathTypeFromState`), `isPathfindable` and `isValidSpawn`, extracted
//! from the vanilla server (tools/extractor/MobDump.java) into assets/mob_blocks.bin.

use crate::data::reloaded::{BlockTag, Reloaded};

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
    static T: Reloaded<Vec<PathType>> = Reloaded::new();
    T.get_or_init(path_types).get(state as usize).copied().unwrap_or(PathType::Blocked)
}

/// `WalkNodeEvaluator.getPathTypeFromState` of every state, by the data packs' tags.
fn path_types() -> Vec<PathType> {
    // `PathType.isForState`, in the enum's order.
    let by_tag = [
        ("pathfinding/open", PathType::Open),
        ("pathfinding/drop_down", PathType::DropDown),
        ("pathfinding/powder_snow", PathType::PowderSnow),
        ("pathfinding/rails", PathType::Rail),
        ("pathfinding/damaging", PathType::Damaging),
        ("pathfinding/leaves", PathType::Leaves),
        ("pathfinding/sticky", PathType::Sticky),
        ("pathfinding/avoid_in_air", PathType::AvoidInAir),
        ("pathfinding/damage_cautious", PathType::DamageCautious),
    ]
    .map(|(tag, t)| (BlockTag::new(tag), t));
    let [fire, campfires, fences, walls] = ["fire", "campfires", "fences", "walls"].map(BlockTag::new);
    let r = crate::data::blocks::registry();
    (0..r.state_count() as u16)
        .map(|state| {
            // A block a plugin added is to mobs what the block it has the form of is.
            let state = r.form_of(state).unwrap_or(state);
            let b = r.block_index(state);
            let name = r.blocks[b as usize].name;
            let class = crate::data::items::block_extra(b).class;
            let fluid = crate::data::behavior::fluid(state).0;
            if let Some((_, t)) = by_tag.iter().find(|(tag, _)| tag.has(b)) {
                *t
            } else if fluid == crate::data::behavior::LAVA {
                PathType::Lava
            } else if fire.has(b) || matches!(name, "magma_block" | "lava_cauldron") || (campfires.has(b) && r.prop(state, "lit") == Some("true")) {
                PathType::Fire
            } else if matches!(class, "DoorBlock" | "WeatheringCopperDoorBlock") {
                match r.prop(state, "open") {
                    Some("true") => PathType::DoorOpen,
                    _ if name == "iron_door" => PathType::DoorIronClosed,
                    _ => PathType::DoorWoodClosed,
                }
            } else if fences.has(b) || walls.has(b) || (class == "FenceGateBlock" && r.prop(state, "open") != Some("true")) {
                PathType::Fence
            } else if !pathfindable_land(state) {
                PathType::Blocked
            } else if fluid == crate::data::behavior::WATER {
                PathType::Water
            } else {
                PathType::Open
            }
        })
        .collect()
}

#[inline]
fn flags(state: u16) -> u8 {
    RAW.get(state as usize * 2 + 1).copied().unwrap_or_else(|| template_flags(state))
}

/// A block a plugin added is to mobs what the block it has the form of is.
#[cold]
fn template_flags(state: u16) -> u8 {
    crate::data::blocks::registry().form_of(state).and_then(|t| RAW.get(t as usize * 2 + 1).copied()).unwrap_or(0)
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

    /// With vanilla's own tags every state is what vanilla said it is.
    #[test]
    fn path_types_go_by_tags() {
        let r = registry();
        for (state, t) in path_types().iter().enumerate().take(RAW.len() / 2) {
            let name = r.block_of(state as u16).name;
            assert_eq!(*t, PathType::from_u8(RAW[state * 2]), "{name} (state {state})");
        }
    }

    #[test]
    fn path_type_of_blocks() {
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
    Fence,
    Wall,
    FenceGate,
    /// Sculk sensors, calibrated sensors and shriekers (`stepOn`).
    Sculk,
    /// Takes dropped items that move into it.
    Hopper,
    /// Trampled by ravagers.
    Crop,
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
                    "FenceBlock" => Special::Fence,
                    "WallBlock" => Special::Wall,
                    "FenceGateBlock" => Special::FenceGate,
                    "SculkSensorBlock" | "CalibratedSculkSensorBlock" | "SculkShriekerBlock" => Special::Sculk,
                    "HopperBlock" => Special::Hopper,
                    "CropBlock" | "BeetrootBlock" | "CarrotBlock" | "PotatoBlock" | "TorchflowerCropBlock" | "PitcherCropBlock" => Special::Crop,
                    _ => Special::None,
                }
            })
            .collect()
    });
    t[crate::data::blocks::registry().block_index(state) as usize]
}

/// What can be climbed (`#climbable`).
pub fn climbable(state: u16) -> bool {
    static TAG: BlockTag = BlockTag::new("climbable");
    TAG.has(crate::data::blocks::registry().block_index(state))
}

/// What ends a fall without harm (`#fall_damage_resetting`).
pub fn breaks_fall(state: u16) -> bool {
    static TAG: BlockTag = BlockTag::new("fall_damage_resetting");
    TAG.has(crate::data::blocks::registry().block_index(state))
}

/// Whether a block may do something to a mob or a vehicle inside it, or feel it
/// (`motion::entity_inside`, `way::Effects`). Most don't: air, grass, flowers, rails, whatever is
/// solid.
#[inline]
pub fn minds_mobs(state: u16) -> bool {
    use std::sync::OnceLock;
    static T: OnceLock<Vec<bool>> = OnceLock::new();
    let t = T.get_or_init(|| {
        use crate::game::mob::vehicle::minecart::{RailKind, rail};
        let reg = crate::data::blocks::registry();
        let nothing = |s: u16| {
            use Special::*;
            let still = matches!(
                special(s),
                None | Magma | Slime | Bed | Hay | PointedDripstone | Farmland | TurtleEgg | BrittleIce | Ladder | Scaffolding | Fence | Wall | FenceGate | Sculk | Hopper
            );
            still
                && !breaks_fall(s)
                && !touch_sensitive(s)
                && super::fluid::of(s).is_empty()
                && !rail(s).is_some_and(|r| r.kind == RailKind::Detector)
                && reg.blocks[reg.block_index(s) as usize].name != "lily_pad"
        };
        (0..reg.info.len() as u32).map(|s| !nothing(s as u16)).collect()
    });
    t[state as usize]
}

/// Blocks that react to an entity inside them in ways the sim applies to the world
/// (pressure plates, tripwires, big dripleaves).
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
                        | "SculkSensorBlock"
                        | "CalibratedSculkSensorBlock"
                )
            })
            .collect()
    });
    t[crate::data::blocks::registry().block_index(state) as usize]
}
