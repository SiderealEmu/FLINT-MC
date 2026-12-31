//! Block placement (vanilla `getStateForPlacement`), right-click interactions (doors, gates),
//! tool actions on blocks (stripping, paths, farmland) and neighbour shape updates (fences,
//! walls, panes, stairs, double blocks, blocks that need support).
//!
//! Rules are chosen by the vanilla block class, which the extractor records for every block,
//! so one rule covers every block that shares the behaviour.

use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::data::items::{PANEL, TORCH, block_extra, tags};
use crate::world::World;
use crate::world::worldgen::feature::{level::P, survive::View};

mod plants;

/// Directions in vanilla order: down, up, north, south, west, east.
pub const DIRS: [(i32, i32, i32); 6] = [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)];
pub const DIR_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
const DOWN: u8 = 0;
const UP: u8 = 1;

pub type Change = (i32, i32, i32, u16);

/// What the player clicked and how they were looking.
pub struct Ctx {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub face: u8,
    pub cursor: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Placing while sneaking (a chest then only joins the chest clicked).
    pub sneaking: bool,
    /// Which way the dispenser faces that places it (`DirectionalPlaceContext`); None: a player does.
    pub from: Option<u8>,
}

impl Ctx {
    /// A dispenser that faces `facing` puts a block into `at`, as if `face` of what is there had
    /// been clicked.
    pub fn dispensed(at: [i32; 3], facing: u8, face: u8) -> Ctx {
        // `getRotation`: a quarter turn for each `get2DDataValue`, which is -1 of up and down.
        let yaw = match facing {
            3 => 0.0,
            4 => 90.0,
            2 => 180.0,
            5 => 270.0,
            _ => -90.0,
        };
        Ctx { x: at[0], y: at[1], z: at[2], face, cursor: [0.5, 0.0, 0.5], yaw, pitch: 90.0, sneaking: false, from: Some(facing) }
    }

    /// `getHorizontalDirection`.
    fn side(&self) -> u8 {
        match self.from {
            Some(d) if d > UP => d,
            Some(_) => 2,
            None => horizontal(self.yaw),
        }
    }
}

#[inline]
fn opposite(d: u8) -> u8 {
    d ^ 1
}

pub fn dir_by_name(n: &str) -> Option<u8> {
    DIR_NAMES.iter().position(|x| *x == n).map(|i| i as u8)
}

#[inline]
/// The unit step of a direction named by a `facing` property ("up", "north"...).
pub fn facing_step(name: &str) -> (i32, i32, i32) {
    dir_by_name(name).map_or((0, 0, 0), |d| DIRS[d as usize])
}

pub fn step(x: i32, y: i32, z: i32, d: u8) -> (i32, i32, i32) {
    let (dx, dy, dz) = DIRS[d as usize];
    (x + dx, y + dy, z + dz)
}

/// The horizontal direction the player faces (vanilla `Direction.fromYRot`).
pub fn horizontal(yaw: f32) -> u8 {
    match ((yaw as f64 / 90.0 + 0.5).floor() as i32) & 3 {
        0 => 3, // south
        1 => 4, // west
        2 => 2, // north
        _ => 5, // east
    }
}

/// Clockwise seen from above: north -> east -> south -> west.
fn clockwise(d: u8) -> u8 {
    match d {
        2 => 5,
        5 => 3,
        3 => 4,
        4 => 2,
        x => x,
    }
}

fn counter_clockwise(d: u8) -> u8 {
    match d {
        2 => 4,
        4 => 3,
        3 => 5,
        5 => 2,
        x => x,
    }
}

/// Directions ordered by how directly the player looks along them (vanilla
/// `BlockPlaceContext.getNearestLookingDirections`, with the clicked face first).
fn nearest_looking(c: &Ctx, replace_clicked: bool) -> Vec<u8> {
    if let Some(d) = c.from {
        return Vec::from(match d {
            UP => [0, 1, 2, 5, 3, 4],
            2 => [0, 2, 5, 4, 1, 3],
            3 => [0, 3, 5, 4, 1, 2],
            4 => [0, 4, 3, 1, 2, 5],
            5 => [0, 5, 3, 1, 2, 4],
            _ => [0, 2, 5, 3, 4, 1],
        });
    }
    let (yaw, pitch) = (c.yaw.to_radians() as f64, c.pitch.to_radians() as f64);
    let v = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    let mut ds: Vec<(f64, u8)> = (0..6u8)
        .map(|d| {
            let (dx, dy, dz) = DIRS[d as usize];
            (v[0] * dx as f64 + v[1] * dy as f64 + v[2] * dz as f64, d)
        })
        .collect();
    ds.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<u8> = ds.into_iter().map(|(_, d)| d).collect();
    if !replace_clicked {
        let first = opposite(c.face);
        out.retain(|&d| d != first);
        out.insert(0, first);
    }
    out
}

fn axis_name(d: u8) -> &'static str {
    match d {
        0 | 1 => "y",
        2 | 3 => "z",
        _ => "x",
    }
}

#[inline]
fn class(state: u16) -> &'static str {
    block_extra(registry().block_index(state)).class
}

fn name(state: u16) -> &'static str {
    registry().block_of(state).name
}

pub fn in_tag(tag: &str, state: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

fn replaceable(state: u16) -> bool {
    registry().info(state).has(flag::REPLACEABLE)
}

/// `FluidState.isSourceOfType(Fluids.WATER)`: water, and what is in water (seagrass, wet lichen).
fn is_water_source(state: u16) -> bool {
    let f = crate::game::fluid::of(state);
    f.source && f.kind == crate::data::behavior::WATER
}

/// A half of a tall plant as it goes there (`DoublePlantBlock.copyWaterloggedFrom`).
fn wet_from(world: &World, x: i32, y: i32, z: i32, state: u16) -> u16 {
    let wet = crate::game::fluid::of(world.get_block(x, y, z)).kind == crate::data::behavior::WATER;
    registry().with_prop(state, "waterlogged", if wet { "true" } else { "false" })
}

/// Whether a block's collision box covers the whole block (a sturdy face on every side).
pub fn full_cube(state: u16) -> bool {
    let r = registry();
    let boxes = &r.shapes[r.info(state).shape as usize];
    boxes.iter().any(|b| b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0)
}

/// `BlockState.isFaceSturdy`.
fn sturdy(state: u16, face: u8) -> bool {
    use crate::world::worldgen::feature::level::{Dir, facts};
    facts().sturdy(state, Dir::ALL[face as usize])
}

/// `BlockState.canBeReplaced` by the block `block` from the hand.
pub fn can_be_replaced(state: u16, block: u16) -> bool {
    match class(state) {
        "SnowLayerBlock" => registry().prop(state, "layers") == Some("1") && name(state) != name(block),
        // More of the same vine: `plants::placed` adds a face. One with all five goes for nothing.
        "VineBlock" => ["up", "north", "south", "east", "west"].iter().any(|f| registry().prop(state, f) == Some("false")),
        // (More of the same: `plants::placed` too.)
        "GlowLichenBlock" | "SculkVeinBlock" | "MultifaceBlock" | "MultifaceSpreadeableBlock" if name(state) != name(block) => true,
        _ => replaceable(state) && name(state) != name(block),
    }
}

/// The same for the other half of a door or a bed, or the wall behind a head, whose own place
/// has `at`: a vine there asks the vine at the block's own place, if that is one
/// (`VineBlock.canBeReplaced`), and else gives way with all five faces too.
fn also_replaced(state: u16, at: u16, block: u16) -> bool {
    match (class(state), class(at)) {
        ("VineBlock", "VineBlock") => can_be_replaced(at, block),
        ("VineBlock", _) => replaceable(state) && name(state) != name(block),
        _ => can_be_replaced(state, block),
    }
}

/// The same for what is no block: a stand, a cushion, something falling (`BlockPlaceContext`
/// with such an item, or with none).
pub fn gives_way(state: u16) -> bool {
    registry().info(state).has(flag::AIR) || can_be_replaced(state, ids::AIR)
}

/// `ScaffoldingBlock.getDistance`: 0 on a sturdy top, else the scaffolding below's distance
/// or one more than the nearest scaffolding beside it, 7 when nothing holds it up.
pub fn scaffolding_distance(get: &dyn Fn(i32, i32, i32) -> u16, x: i32, y: i32, z: i32) -> u8 {
    let r = registry();
    let dist = |s: u16| r.prop(s, "distance").and_then(|v| v.parse::<u8>().ok()).unwrap_or(7);
    let below = get(x, y - 1, z);
    let mut d = 7;
    if name(below) == "scaffolding" {
        d = dist(below);
    } else if crate::data::behavior::sturdy(below, UP, crate::data::behavior::Support::Full) {
        return 0;
    }
    for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
        let s = get(x + dx, y, z + dz);
        if name(s) == "scaffolding" {
            d = d.min(dist(s) + 1);
            if d == 1 {
                break;
            }
        }
    }
    d
}

/// `ScaffoldingBlock.getStateForPlacement` at a spot.
pub fn scaffolding_state(get: &dyn Fn(i32, i32, i32) -> u16, block: u16, x: i32, y: i32, z: i32, water: bool) -> u16 {
    let r = registry();
    let d = scaffolding_distance(get, x, y, z);
    let bottom = d > 0 && name(get(x, y - 1, z)) != "scaffolding";
    let s = r.with_prop(block, "distance", &d.to_string());
    let s = r.with_prop(s, "bottom", if bottom { "true" } else { "false" });
    r.with_prop(s, "waterlogged", if water { "true" } else { "false" })
}

/// `ScaffoldingBlockItem.updatePlacementContext` + placement: clicking scaffolding builds
/// up (or outwards from its top, or along the clicked face while sneaking) to the first free
/// spot, at most 7 blocks sideways; elsewhere it needs something within 7 to hold it.
fn place_scaffolding(world: &World, c: &Ctx, block: u16) -> Option<Vec<Change>> {
    let get = |x: i32, y: i32, z: i32| world.get_block(x, y, z);
    let in_world = |y: i32| world.dim.contains_y(y);
    let takes = |s: u16| name(s) == "scaffolding" || can_be_replaced(s, block);
    let here = takes(get(c.x, c.y, c.z));
    let (px, py, pz) = if here { (c.x, c.y, c.z) } else { step(c.x, c.y, c.z, c.face) };
    if !here && c.from.is_some() || !in_world(py) || !takes(get(px, py, pz)) {
        return None;
    }
    let (px, py, pz) = if name(get(px, py, pz)) == "scaffolding" {
        let dir = if c.sneaking { c.face } else if c.face == UP { c.side() } else { UP };
        let mut q = step(px, py, pz, dir);
        let mut sideways = 0;
        loop {
            if sideways >= 7 || !in_world(q.1) {
                return None;
            }
            let s = get(q.0, q.1, q.2);
            if name(s) != "scaffolding" {
                if !can_be_replaced(s, block) {
                    return None;
                }
                break q;
            }
            q = step(q.0, q.1, q.2, dir);
            if dir > UP {
                sideways += 1;
            }
        }
    } else if scaffolding_distance(&|x, y, z| world.support(x, y, z), px, py, pz) == 7 {
        return None;
    } else {
        (px, py, pz)
    };
    let water = is_water_source(get(px, py, pz));
    Some(vec![(px, py, pz, scaffolding_state(&get, block, px, py, pz, water))])
}

/// Exceptions vanilla never connects fences, panes and walls to.
fn connection_exception(state: u16) -> bool {
    in_tag("leaves", state) || in_tag("shulker_boxes", state) || matches!(name(state), "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin")
}

/// Floor plants and the tag naming what they grow on.
fn plant_support_tag(cls: &str, block: &str) -> Option<&'static str> {
    Some(match cls {
        "SaplingBlock" | "FlowerBlock" | "TallGrassBlock" | "BushBlock" | "DoublePlantBlock" | "TallFlowerBlock" | "FlowerBedBlock" | "SweetBerryBushBlock" | "LeafLitterBlock" | "FireflyBushBlock" | "ShortDryGrassBlock" | "TallDryGrassBlock" => {
            if cls == "BushBlock" && block == "dead_bush" { "supports_dry_vegetation" } else { "supports_vegetation" }
        }
        "StemBlock" | "AttachedStemBlock" => {
            if block.ends_with("pumpkin_stem") { "supports_pumpkin_stem" } else { "supports_melon_stem" }
        }
        "NetherWartBlock" => "supports_nether_wart",
        "WitherRoseBlock" => "supports_wither_rose",
        _ => return None,
    })
}

/// The direction a block leans on for support, if it needs any.
fn support_dir(state: u16) -> Option<u8> {
    let r = registry();
    let cls = class(state);
    let facing = || r.prop(state, "facing").and_then(dir_by_name);
    match cls {
        "TorchBlock" | "RedstoneTorchBlock" | "CandleBlock" | "CarpetBlock" | "WoolCarpetBlock" | "PressurePlateBlock" | "WeightedPressurePlateBlock" | "RailBlock" | "PoweredRailBlock" | "DetectorRailBlock" | "RedstoneWireBlock" | "RepeaterBlock" | "ComparatorBlock" | "StandingSignBlock" | "BannerBlock" | "SnowLayerBlock" | "CoralPlantBlock" | "CoralFanBlock" | "BaseCoralPlantBlock" | "BaseCoralFanBlock" => Some(DOWN),
        "DoorBlock" | "WeatheringCopperDoorBlock" => (r.prop(state, "half") == Some("lower")).then_some(DOWN),
        "WallTorchBlock" | "RedstoneWallTorchBlock" | "LadderBlock" | "WallSignBlock" | "WallBannerBlock" | "TripWireHookBlock" | "CocoaBlock" | "BaseCoralWallFanBlock" | "CoralWallFanBlock" | PANEL => facing().map(opposite),
        TORCH => Some(facing().map_or(DOWN, opposite)),
        "ButtonBlock" | "LeverBlock" => match r.prop(state, "face") {
            Some("floor") => Some(DOWN),
            Some("ceiling") => Some(UP),
            _ => facing().map(opposite),
        },
        "LanternBlock" | "WeatheringLanternBlock" => Some(if r.prop(state, "hanging") == Some("true") { UP } else { DOWN }),
        "CeilingHangingSignBlock" => Some(UP),
        "BellBlock" => match r.prop(state, "attachment") {
            Some("floor") => Some(DOWN),
            Some("ceiling") => Some(UP),
            _ => facing(),
        },
        "CakeBlock" | "CandleCakeBlock" => Some(DOWN),
        _ => plant_support_tag(cls, name(state)).map(|_| DOWN).filter(|_| !(matches!(cls, "DoublePlantBlock" | "TallFlowerBlock" | "PitcherCropBlock") && r.prop(state, "half") == Some("upper"))),
    }
}

/// Blocks whose `canSurvive` world generation has in full (worldgen/feature/survive.rs).
fn survive_as_generated(cls: &str) -> bool {
    matches!(
        cls,
        "VegetationBlock" | "BushBlock" | "FlowerBlock" | "TallGrassBlock" | "SaplingBlock" | "FireflyBushBlock" | "SweetBerryBushBlock" | "FlowerBedBlock" | "EyeblossomBlock" | "DryVegetationBlock"
            | "ShortDryGrassBlock" | "TallDryGrassBlock" | "NetherSproutsBlock" | "NetherRootsBlock" | "NetherFungusBlock" | "AzaleaBlock" | "SeagrassBlock" | "SeaPickleBlock" | "LilyPadBlock" | "FrogspawnBlock"
            | "WitherRoseBlock" | "CactusFlowerBlock" | "MangrovePropaguleBlock" | "DoublePlantBlock" | "TallFlowerBlock" | "TallSeagrassBlock" | "SmallDripleafBlock" | "MushroomBlock" | "SporeBlossomBlock"
            | "HangingRootsBlock" | "LeafLitterBlock" | "SnowLayerBlock" | "AmethystClusterBlock" | "IceCrystalBlock" | "AbstractCrystalClusterBlock" | "ShelfMushroomBlock" | "CocoaBlock" | "CarpetBlock"
            | "WoolCarpetBlock" | "BigDripleafBlock" | "MossyCarpetBlock" | "SugarCaneBlock" | "CactusBlock"
            | "CropBlock" | "CarrotBlock" | "PotatoBlock" | "BeetrootBlock" | "TorchflowerCropBlock" | "PitcherCropBlock"
    )
}

/// Vanilla `canSurvive`, for the blocks that break at once without a neighbour to hold them
/// (farmland, stalactites and the like have ways of their own).
pub fn can_survive(world: &World, x: i32, y: i32, z: i32, state: u16) -> bool {
    use crate::world::worldgen::feature::survive;
    let p = P { x, y, z };
    if survive_as_generated(class(state)) { survive::can_survive(world, p, state) } else { holds(world, p, state) }
}

/// `canSurvive` of the blocks world generation has no rule of its own for; `survive::can_survive`
/// is the whole of it.
pub fn holds(world: &impl View, at: P, state: u16) -> bool {
    use crate::world::worldgen::feature::{
        level::{Dir, facts},
        survive,
    };
    if let Some(ok) = plants::can_survive(world, at, state) {
        return ok;
    }
    let get = |(x, y, z): (i32, i32, i32)| world.get(P { x, y, z });
    let (x, y, z) = (at.x, at.y, at.z);
    let cls = class(state);
    match cls {
        // `DoorBlock` and `DoublePlantBlock`, the upper half; `BigDripleafStemBlock`; `MultifaceBlock`.
        "DoorBlock" | "WeatheringCopperDoorBlock" if registry().prop(state, "half") == Some("upper") => return name(get((x, y - 1, z))) == name(state),
        "BigDripleafStemBlock" => {
            let (below, above) = (get((x, y - 1, z)), get((x, y + 1, z)));
            return (name(below) == "big_dripleaf_stem" || in_tag("supports_big_dripleaf", below)) && matches!(name(above), "big_dripleaf_stem" | "big_dripleaf");
        }
        "GlowLichenBlock" | "SculkVeinBlock" | "MultifaceBlock" => {
            let mut faces = Dir::ALL.into_iter().filter(|d| registry().prop(state, d.name()) == Some("true")).peekable();
            return faces.peek().is_some() && faces.all(|d| crate::world::worldgen::feature::basic::can_attach_to(world, at, d));
        }
        _ => {}
    }
    let Some(d) = support_dir(state) else { return true };
    let (sx, sy, sz) = step(x, y, z, d);
    let below = get((sx, sy, sz));
    let holder = world.support(P { x: sx, y: sy, z: sz });
    if let Some(tag) = plant_support_tag(cls, name(state)) {
        return in_tag(tag, below);
    }
    match cls {
        "CarpetBlock" | "WoolCarpetBlock" => !registry().info(below).has(flag::AIR),
        // `Block.canSupportCenter`.
        "LanternBlock" | "WeatheringLanternBlock" => survive::support_center(world, P { x: sx, y: sy, z: sz }, Dir::ALL[opposite(d) as usize]),
        "CeilingHangingSignBlock" => facts().sturdy_center(holder, Dir::Down),
        // `isSolid`.
        "StandingSignBlock" | "BannerBlock" | "WallSignBlock" | "WallBannerBlock" | PANEL => registry().info(below).has(flag::SOLID),
        // `Block.canSupportCenter`: a fence post, a wall or a glass pane's middle holds a
        // torch as well; pressure plates also sit on anything rigid.
        "TorchBlock" | "RedstoneTorchBlock" | "CandleBlock" => facts().sturdy_center(holder, Dir::Up),
        TORCH if d == DOWN => facts().sturdy_center(holder, Dir::Up),
        // `canSupportRigidBlock`: a hopper's rim will do.
        "RailBlock" | "PoweredRailBlock" | "DetectorRailBlock" | "RepeaterBlock" | "ComparatorBlock" => facts().sturdy_rigid(holder, Dir::Up),
        "RedstoneWireBlock" => sturdy(holder, UP) || name(below) == "hopper",
        "PressurePlateBlock" | "WeightedPressurePlateBlock" => {
            let f = crate::world::worldgen::feature::level::facts();
            f.sturdy_rigid(holder, crate::world::worldgen::feature::level::Dir::Up) || f.sturdy_center(holder, crate::world::worldgen::feature::level::Dir::Up)
        }
        // `Block.canSupportCenter` from above, a full face on the other sides.
        "BellBlock" if d == UP => crate::world::worldgen::feature::level::facts().sturdy_center(holder, crate::world::worldgen::feature::level::Dir::Down),
        // Cake stands on anything solid (vanilla `isSolid`).
        "CakeBlock" | "CandleCakeBlock" => registry().info(below).has(flag::SOLID),
        _ => sturdy(holder, opposite(d)),
    }
}

/// Is `state` a stair-like block (for stair shapes).
fn is_stairs(state: u16) -> bool {
    matches!(class(state), "StairBlock" | "WeatheringCopperStairBlock")
}

/// The other half of a two-block block, if `state` is one.
pub fn other_half(x: i32, y: i32, z: i32, state: u16) -> Option<(i32, i32, i32)> {
    let r = registry();
    // (What a plugin calls the properties of its own blocks says nothing of the kind.)
    if r.is_custom(state) && r.kin_of(r.block_index(state)).is_none() {
        return None;
    }
    match r.prop(state, "half") {
        Some("upper") if !is_stairs(state) && !class(state).contains("TrapDoor") => return Some((x, y - 1, z)),
        Some("lower") => return Some((x, y + 1, z)),
        _ => {}
    }
    if let Some(part) = r.prop(state, "part") {
        let f = r.prop(state, "facing").and_then(dir_by_name)?;
        let d = if part == "foot" { f } else { opposite(f) };
        return Some(step(x, y, z, d));
    }
    None
}

/// Right-click on a block with an empty hand or while not sneaking. Returns the changes, or
/// None when the block has no interaction (the item in hand is used instead).
pub fn interact(world: &World, x: i32, y: i32, z: i32, state: u16, c: &Ctx) -> Option<Vec<Change>> {
    let r = registry();
    let n = name(state);
    match class(state) {
        "DoorBlock" | "WeatheringCopperDoorBlock" if r.acts_as(state) != "iron_door" => {
            let open = if r.prop(state, "open") == Some("true") { "false" } else { "true" };
            let mut out = vec![(x, y, z, r.with_prop(state, "open", open))];
            if let Some((ox, oy, oz)) = other_half(x, y, z, state) {
                let o = world.get_block(ox, oy, oz);
                if r.block_of(o).name == n && r.prop(o, "half") != r.prop(state, "half") {
                    out.push((ox, oy, oz, r.with_prop(o, "open", open)));
                }
            }
            Some(out)
        }
        "TrapDoorBlock" | "WeatheringCopperTrapDoorBlock" if r.acts_as(state) != "iron_trapdoor" => {
            let open = if r.prop(state, "open") == Some("true") { "false" } else { "true" };
            Some(vec![(x, y, z, r.with_prop(state, "open", open))])
        }
        "FenceGateBlock" => {
            let mut s = state;
            if r.prop(state, "open") == Some("true") {
                s = r.with_prop(s, "open", "false");
            } else {
                // Opening swings away from the player.
                let h = horizontal(c.yaw);
                if r.prop(s, "facing").and_then(dir_by_name) == Some(opposite(h)) {
                    s = r.with_prop(s, "facing", DIR_NAMES[h as usize]);
                }
                s = r.with_prop(s, "open", "true");
            }
            Some(vec![(x, y, z, s)])
        }
        "LeverBlock" => {
            let p = if r.prop(state, "powered") == Some("true") { "false" } else { "true" };
            Some(vec![(x, y, z, r.with_prop(state, "powered", p))])
        }
        _ => None,
    }
}

/// `MultifaceBlock.getStateForPlacement` (sculk veins, glow lichen, resin clumps): the block
/// goes on the first face, of the ones the player looks towards, that has something to hold
/// on to. One of its own kind with a free face takes the new face as well
/// (`MultifaceBlock.canBeReplaced`).
fn place_multiface(world: &World, c: &Ctx, block: u16) -> Option<Vec<Change>> {
    use crate::world::worldgen::feature::level as wl;
    let r = registry();
    let same = |s: u16| r.block_index(s) == r.block_index(block);
    let takes = |s: u16| if same(s) { DIR_NAMES.iter().any(|d| r.prop(s, d) == Some("false")) } else { can_be_replaced(s, block) };
    let clicked = world.get_block(c.x, c.y, c.z);
    let replace_clicked = takes(clicked);
    if !replace_clicked && c.from.is_some() {
        return None;
    }
    let (px, py, pz) = if replace_clicked { (c.x, c.y, c.z) } else { step(c.x, c.y, c.z, c.face) };
    if !world.dim.contains_y(py) {
        return None;
    }
    let old = world.get_block(px, py, pz);
    if !takes(old) {
        return None;
    }
    let facts = wl::facts();
    for d in nearest_looking(c, replace_clicked) {
        let face = DIR_NAMES[d as usize];
        if same(old) && r.prop(old, face) == Some("true") {
            continue;
        }
        // `canAttachTo`: a full face of the neighbour's support or collision shape.
        let (nx, ny, nz) = step(px, py, pz, d);
        let n = world.get_block(nx, ny, nz);
        let o = wl::Dir::ALL[opposite(d) as usize];
        let body = world.moved_holds([nx, ny, nz]).unwrap_or(n);
        if !(facts.sturdy(world.support(nx, ny, nz), o) || facts.collision_face_full(body, o)) {
            continue;
        }
        let base = if same(old) {
            old
        } else if is_water_source(old) {
            r.with_prop(block, "waterlogged", "true")
        } else {
            block
        };
        // (Not on one with a face that hangs in the air.)
        let s = r.with_prop(base, face, "true");
        return can_survive(world, px, py, pz, s).then(|| vec![(px, py, pz, s)]);
    }
    None
}

/// Axe, shovel and hoe actions. Returns the changes and whether a hanging-roots item drops.
/// What an item does to blocks as a tool. Axes, shovels and hoes are data driven items now:
/// the item table calls them all `Item`, so their names decide.
pub fn tool_class(name: &str, class: &'static str) -> &'static str {
    match name.rsplit('_').next() {
        Some("axe") if !name.ends_with("pickaxe") => "AxeItem",
        Some("shovel") => "ShovelItem",
        Some("hoe") => "HoeItem",
        _ => class,
    }
}

/// The direction of a double chest's other half (`ChestBlock.getConnectedDirection`).
pub fn chest_other_half(state: u16) -> Option<u8> {
    let f = registry().prop(state, "facing").and_then(dir_by_name)?;
    match registry().prop(state, "type") {
        Some("left") => Some(clockwise(f)),
        Some("right") => Some(counter_clockwise(f)),
        _ => None,
    }
}

/// `ChestBlock.chestCanConnectTo`: chests of the same block join into one, copper chests of
/// any age, waxed or not.
fn chests_join(a: u16, b: u16) -> bool {
    let r = registry();
    r.block_index(a) == r.block_index(b) || (in_tag("copper_chests", a) && in_tag("copper_chests", b))
}

/// `ChestBlock.getChestType`: what half of a double chest a chest at `at` that looks this
/// way becomes beside the single ones there are (`block` tells what lies on a side).
pub fn chest_type(chest: u16, facing: u8, block: impl Fn(u8) -> u16) -> &'static str {
    let joins = |side: u8| {
        let o = block(side);
        let r = registry();
        chests_join(chest, o) && r.prop(o, "type") == Some("single") && r.prop(o, "facing") == Some(DIR_NAMES[facing as usize])
    };
    if joins(clockwise(facing)) {
        "left"
    } else if joins(counter_clockwise(facing)) {
        "right"
    } else {
        "single"
    }
}

/// `ChestBlock.updateShape`, `CopperChestBlock.updateShape`: beside a new half that looks
/// for it a single chest becomes the other half, a half whose partner is gone becomes a
/// single one, and the halves of a copper chest rust and are waxed together.
fn chest_shape(state: u16, d: u8, neighbour: u16) -> u16 {
    let r = registry();
    let (Some(ty), true) = (r.prop(state, "type"), d >= 2) else { return state };
    let mut s = state;
    if !chests_join(state, neighbour) {
        return if chest_other_half(state) == Some(d) { r.with_prop(s, "type", "single") } else { s };
    }
    if ty == "single" && r.prop(state, "facing") == r.prop(neighbour, "facing") && chest_other_half(neighbour) == Some(opposite(d)) {
        s = r.with_prop(s, "type", if r.prop(neighbour, "type") == Some("left") { "right" } else { "left" });
    }
    if chest_other_half(s) == Some(d) && r.block_index(s) != r.block_index(neighbour) {
        s = crate::world::worldgen::feature::state::with_properties_of(r.block_of(neighbour).default, s);
    }
    s
}

/// `CopperChestBlock.getLeastOxidizedChestOfConnectedBlocks`: a copper chest that joins
/// another becomes the less rusted of the two, without wax unless both have it.
pub fn least_oxidized_chest(chest: u16, other: u16) -> u16 {
    let r = registry();
    let (a, b) = (r.block_of(chest).name, r.block_of(other).name);
    if r.prop(chest, "type") == Some("single") || !in_tag("copper_chests", chest) || !in_tag("copper_chests", other) {
        return chest;
    }
    let bare = |n: &'static str| n.strip_prefix("waxed_").unwrap_or(n);
    let age = |n: &'static str| ["exposed_", "weathered_", "oxidized_"].iter().position(|w| bare(n).starts_with(w)).map_or(0, |i| i + 1);
    let least = if age(a) <= age(b) { a } else { b };
    let least = if (bare(a) == a) == (bare(b) == b) { least } else { bare(least) };
    r.block(least).map_or(chest, |b| crate::world::worldgen::feature::state::with_properties_of(b.default, chest))
}

/// Where a block item placed against `c` goes, and the states to set. None when it can't
/// be placed there.
pub fn place(world: &World, c: &Ctx, block: u16, wall_block: u16, item_name: &str) -> Option<Vec<Change>> {
    let r = registry();
    let clicked = world.get_block(c.x, c.y, c.z);
    let cls = class(block);
    let bname = name(block);

    if cls == "ScaffoldingBlock" {
        return place_scaffolding(world, c, block);
    }
    if matches!(cls, "SculkVeinBlock" | "GlowLichenBlock" | "MultifaceBlock") {
        return place_multiface(world, c, block);
    }
    // Merging into the clicked block: slabs into doubles, more candles, pickles, eggs, petals.
    if let Some(s) = merge_into(clicked, block, c, false) {
        return can_survive(world, c.x, c.y, c.z, s).then(|| vec![(c.x, c.y, c.z, s)]);
    }
    let replace_clicked = can_be_replaced(clicked, block);
    if !replace_clicked && c.from.is_some() {
        return None;
    }
    let (px, py, pz) = if replace_clicked { (c.x, c.y, c.z) } else { step(c.x, c.y, c.z, c.face) };
    let target = world.get_block(px, py, pz);
    if !world.dim.contains_y(py) {
        return None;
    }
    if !replace_clicked {
        if let Some(s) = merge_into(target, block, c, true) {
            return can_survive(world, px, py, pz, s).then(|| vec![(px, py, pz, s)]);
        }
    }
    if !can_be_replaced(target, block) {
        return None;
    }
    let water = is_water_source(target);
    let face = c.face;
    let look = nearest_looking(c, replace_clicked);
    let h = c.side();
    let set = |s: u16, k: &str, v: &str| r.with_prop(s, k, v);
    let mut s = block;

    // Wall variants (torches, signs, banners, heads, coral fans, hanging signs).
    // `StandingAndWallBlockItem.getPlacementState`.
    if wall_block != crate::data::items::NONE {
        let hanging = bname.ends_with("_hanging_sign");
        let attach = if hanging { UP } else { DOWN };
        let head = bname.ends_with("_head") || bname.ends_with("_skull");
        let on_wall = if hanging {
            wall_hanging_sign(world, wall_block, &look, face, [px, py, pz])
        } else {
            look.iter().filter(|d| **d > UP).find_map(|&d| {
                let st = set(wall_block, "facing", DIR_NAMES[opposite(d) as usize]);
                // `WallSkullBlock.getStateForPlacement`: a head needs any block behind it.
                let (ax, ay, az) = step(px, py, pz, d);
                let holds = if head { !also_replaced(world.get_block(ax, ay, az), target, block) } else { can_survive(world, px, py, pz, st) };
                holds.then_some(st)
            })
        };
        let mut chosen = None;
        for &d in &look {
            if d == opposite(attach) {
                continue;
            }
            let cand = if d == attach {
                let mut st = block;
                if hanging {
                    st = ceiling_hanging_sign(world, c, st, [px, py, pz]);
                } else if r.prop(st, "rotation").is_some() {
                    // A head looks the way the player does, a sign or banner back at them.
                    let yaw = if r.prop(st, "powered").is_some() { c.yaw + 180.0 } else { c.yaw };
                    st = set(st, "rotation", &rotation16(yaw).to_string());
                }
                st
            } else {
                match on_wall {
                    Some(st) => st,
                    None => continue,
                }
            };
            if can_survive(world, px, py, pz, cand) {
                chosen = Some(cand);
                break;
            }
        }
        s = chosen?;
    } else if let Some(plant) = plants::placed(world, &look, crate::world::worldgen::feature::level::P { x: px, y: py, z: pz }, target, block) {
        s = plant?;
    } else {
        match cls {
            _ if r.prop(s, "axis").is_some() && cls != "NetherPortalBlock" => s = set(s, "axis", axis_name(face)),
            // A plugin block that turns faces the player: six ways as a dispenser does, or
            // four as a furnace does (`plugin::content`). Its stairs, doors and the like go by
            // vanilla's rules, and what hangs on a wall as those of vanilla's do that hang there.
            _ if !matches!(cls, PANEL | TORCH) && r.is_custom(s) && r.prop(s, "facing").is_some() && r.kin_of(r.block_index(s)).is_none() => {
                let six = r.block_of(s).props.iter().any(|p| p.values.len() == 6);
                s = set(s, "facing", DIR_NAMES[opposite(if six { look_any(c) } else { h }) as usize]);
            }
            // Covered at once: plain dirt (`PathBlock` and `FarmlandBlock.getStateForPlacement`).
            "PathBlock" | "FarmlandBlock" => {
                let above = world.get_block(px, py + 1, pz);
                let open = if cls == "PathBlock" { class(above) == "FenceGateBlock" } else { in_tag("maintains_farmland", above) };
                if r.info(above).has(flag::SOLID) && !open {
                    s = crate::game::kind::default_state("dirt");
                }
            }
            "BigDripleafBlock" => {
                let below = world.get_block(px, py - 1, pz);
                let facing = r.prop(below, "facing").filter(|_| matches!(name(below), "big_dripleaf" | "big_dripleaf_stem"));
                s = set(s, "facing", facing.unwrap_or(DIR_NAMES[opposite(h) as usize]));
            }
            "HugeMushroomBlock" => {
                for d in 0..6u8 {
                    let (ax, ay, az) = step(px, py, pz, d);
                    if name(world.get_block(ax, ay, az)) == bname {
                        s = set(s, DIR_NAMES[d as usize], "false");
                    }
                }
            }
            "PotentSulfurBlock" => s = super::sim::springs::placed(world, s, [px, py, pz]),
            _ if r.is_custom(s) && crate::data::blocks::may_decay(s) => s = set(s, crate::data::blocks::PERSISTENT, "true"),
            // `LeavesBlock.getStateForPlacement`: leaves put there by a player never decay.
            _ if r.prop(s, "persistent").is_some() && r.prop(s, "distance").is_some() => {
                let near = (0..6u8).map(|d| {
                    let (ax, ay, az) = step(px, py, pz, d);
                    let n = world.get_block(ax, ay, az);
                    if in_tag("prevents_nearby_leaf_decay", n) { 0 } else { r.prop(n, "distance").filter(|_| r.prop(n, "persistent").is_some()).and_then(|v| v.parse().ok()).unwrap_or(7) }
                });
                let distance: i32 = near.min().map_or(7, |n| (n + 1).min(7));
                s = set(set(s, "persistent", "true"), "distance", &distance.to_string());
            }
            "SlabBlock" | "WeatheringCopperSlabBlock" => {
                let top = face == DOWN || (face != UP && c.cursor[1] > 0.5);
                s = set(s, "type", if top { "top" } else { "bottom" });
            }
            "StairBlock" | "WeatheringCopperStairBlock" => {
                let top = face == DOWN || (face != UP && c.cursor[1] > 0.5);
                s = set(set(s, "facing", DIR_NAMES[h as usize]), "half", if top { "top" } else { "bottom" });
            }
            "TrapDoorBlock" | "WeatheringCopperTrapDoorBlock" => {
                if face == UP || face == DOWN || replace_clicked {
                    s = set(set(s, "facing", DIR_NAMES[opposite(h) as usize]), "half", if face == UP { "bottom" } else { "top" });
                } else {
                    s = set(set(s, "facing", DIR_NAMES[face as usize]), "half", if c.cursor[1] > 0.5 { "top" } else { "bottom" });
                }
            }
            "DoorBlock" | "WeatheringCopperDoorBlock" => {
                let above = world.get_block(px, py + 1, pz);
                if !also_replaced(above, target, block) || py + 1 >= world.dim.max_y() {
                    return None;
                }
                s = set(set(s, "facing", DIR_NAMES[h as usize]), "half", "lower");
                s = set(s, "hinge", door_hinge(world, px, py, pz, h, [c.x as f64 + c.cursor[0] as f64 - px as f64, c.z as f64 + c.cursor[2] as f64 - pz as f64]));
                let upper = set(s, "half", "upper");
                if !can_survive(world, px, py, pz, s) {
                    return None;
                }
                return Some(vec![(px, py, pz, s), (px, py + 1, pz, upper)]);
            }
            "BedBlock" | "StrawBedBlock" => {
                let (hx, hy, hz) = step(px, py, pz, h);
                if !also_replaced(world.get_block(hx, hy, hz), target, block) || !world.border().contains_block([hx, hy, hz]) {
                    return None;
                }
                let foot = set(set(s, "facing", DIR_NAMES[h as usize]), "part", "foot");
                return Some(vec![(px, py, pz, foot), (hx, hy, hz, set(foot, "part", "head"))]);
            }
            "DoublePlantBlock" | "TallFlowerBlock" | "SmallDripleafBlock" | "TallSeagrassBlock" => {
                if !also_replaced(world.get_block(px, py + 1, pz), target, block) || py + 1 >= world.dim.max_y() {
                    return None;
                }
                if r.prop(s, "facing").is_some() {
                    s = set(s, "facing", DIR_NAMES[opposite(h) as usize]);
                }
                let lower = set(s, "half", "lower");
                if !can_survive(world, px, py, pz, lower) {
                    return None;
                }
                let upper = wet_from(world, px, py + 1, pz, set(lower, "half", "upper"));
                return Some(vec![(px, py, pz, wet_from(world, px, py, pz, lower)), (px, py + 1, pz, upper)]);
            }
            "ButtonBlock" | "LeverBlock" | "GrindstoneBlock" => {
                let mut chosen = None;
                for &d in &look {
                    let cand = match d {
                        DOWN => set(set(s, "face", "floor"), "facing", DIR_NAMES[h as usize]),
                        UP => set(set(s, "face", "ceiling"), "facing", DIR_NAMES[h as usize]),
                        _ => set(set(s, "face", "wall"), "facing", DIR_NAMES[opposite(d) as usize]),
                    };
                    if cls == "GrindstoneBlock" || can_survive(world, px, py, pz, cand) {
                        chosen = Some(cand);
                        break;
                    }
                }
                s = chosen?;
            }
            // As `StandingAndWallBlockItem` has it for the two blocks a torch of vanilla's is: on the
            // ground, or on the first wall one looks at that holds it.
            TORCH => {
                let from = |d: u8| Some(set(s, "facing", DIR_NAMES[opposite(d) as usize])).filter(|&t| can_survive(world, px, py, pz, t));
                let on_wall = look.iter().filter(|d| **d > UP).find_map(|&d| from(d));
                s = look.iter().filter(|d| **d != UP).find_map(|&d| if d == DOWN { from(DOWN) } else { on_wall })?;
            }
            "LadderBlock" | "TripWireHookBlock" | "CocoaBlock" | PANEL => {
                // Not in front of a ladder.
                if cls == "LadderBlock" && !replace_clicked && class(clicked) == cls && r.prop(clicked, "facing") == Some(DIR_NAMES[face as usize]) {
                    return None;
                }
                let mut chosen = None;
                for &d in &look {
                    if d > 1 {
                        let cand = set(s, "facing", DIR_NAMES[if cls == "CocoaBlock" { d } else { opposite(d) } as usize]);
                        if can_survive(world, px, py, pz, cand) {
                            chosen = Some(cand);
                            break;
                        }
                    }
                }
                s = chosen?;
            }
            "LanternBlock" | "WeatheringLanternBlock" => {
                let ways = look.iter().filter(|d| **d <= UP).map(|&d| set(s, "hanging", if d == UP { "true" } else { "false" }));
                s = ways.into_iter().find(|&t| can_survive(world, px, py, pz, t))?;
            }
            "PistonBaseBlock" | "DispenserBlock" | "DropperBlock" | "CommandBlock" | "BarrelBlock" => s = set(s, "facing", DIR_NAMES[opposite(look_any(c)) as usize]),
            "ObserverBlock" => s = set(s, "facing", DIR_NAMES[look_any(c) as usize]),
            // Front faces the player; the top follows where they face when the front is vertical
            // (vanilla `CrafterBlock`/`JigsawBlock.getStateForPlacement`).
            "CrafterBlock" | "JigsawBlock" => {
                let front = if cls == "CrafterBlock" { opposite(look_any(c)) } else { face };
                let top = match front {
                    DOWN => opposite(h),
                    UP if cls == "CrafterBlock" => h,
                    UP => opposite(h),
                    _ => UP,
                };
                s = set(s, "orientation", &format!("{}_{}", DIR_NAMES[front as usize], DIR_NAMES[top as usize]));
            }
            "EndRodBlock" | "LightningRodBlock" | "WeatheringLightningRodBlock" | "AmethystClusterBlock" | "ShulkerBoxBlock" | "IceCrystalBlock" => {
                let mut f = face;
                // End rods flip when placed onto another rod facing the same way.
                let (ax, ay, az) = step(px, py, pz, opposite(face));
                let on = world.get_block(ax, ay, az);
                if cls == "EndRodBlock" && class(on) == cls && r.prop(on, "facing") == Some(DIR_NAMES[face as usize]) {
                    f = opposite(face);
                }
                s = set(s, "facing", DIR_NAMES[f as usize]);
            }
            // `ShelfMushroomBlock`: on the first wall it looks at that holds it.
            "ShelfMushroomBlock" => {
                let mut on = look.iter().filter(|d| **d > UP).map(|&d| set(s, "facing", DIR_NAMES[opposite(d) as usize]));
                s = on.find(|&t| can_survive(world, px, py, pz, t))?;
            }
            "HopperBlock" => {
                let d = opposite(face);
                s = set(s, "facing", if d == DOWN || d == UP { "down" } else { DIR_NAMES[d as usize] });
            }
            "AnvilBlock" => s = set(s, "facing", DIR_NAMES[clockwise(h) as usize]),
            // A jukebox under a chest plays the chest's discs (`JukeboxBlock.getStateForPlacement`).
            "JukeboxBlock" => s = set(s, "playlist_mode", if super::blockfx::playlist_chest(world.get_block(px, py + 1, pz)) { "true" } else { "false" }),
            "ConcretePowderBlock" => s = super::sim::falling::concrete_placement(&|q| world.get_block(q[0], q[1], q[2]), [px, py, pz], s),
            // (`getNearestLookingVerticalDirection` asks a player: nothing comes of it without one.)
            "PointedDripstoneBlock" | "IcicleBlock" | "SulfurSpikeBlock" if c.from.is_some() => return None,
            "PointedDripstoneBlock" | "IcicleBlock" | "SulfurSpikeBlock" => {
                s = super::sim::speleothem::placement(&|q| world.get_block(q[0], q[1], q[2]), [px, py, pz], s, c.pitch >= 0.0, c.sneaking)?;
            }
            "RailBlock" | "PoweredRailBlock" | "DetectorRailBlock" => s = set(s, "shape", if h == 4 || h == 5 { "east_west" } else { "north_south" }),
            "StandingSignBlock" | "BannerBlock" | "CeilingHangingSignBlock" => {
                s = set(s, "rotation", &rotation16(c.yaw).to_string());
            }
            "ChestBlock" | "TrappedChestBlock" | "CopperChestBlock" | "WeatheringCopperChestBlock" => {
                // Vanilla `ChestBlock.getStateForPlacement`.
                let partner_facing = |d: u8| -> Option<u8> {
                    let (ox, oy, oz) = step(px, py, pz, d);
                    let o = world.get_block(ox, oy, oz);
                    (chests_join(s, o) && r.prop(o, "type") == Some("single")).then(|| r.prop(o, "facing").and_then(dir_by_name)).flatten()
                };
                let mut f = opposite(h);
                let mut ty = "single";
                let horizontal_face = face >= 2;
                if horizontal_face && c.sneaking {
                    // Sneak-clicking a chest's side joins that chest, whichever way it faces.
                    if let Some(nf) = partner_facing(opposite(face)) {
                        if (nf ^ face) > 1 {
                            f = nf;
                            ty = if counter_clockwise(nf) == opposite(face) { "right" } else { "left" };
                        }
                    }
                }
                if ty == "single" && !c.sneaking {
                    if partner_facing(clockwise(f)) == Some(f) {
                        ty = "left";
                    } else if partner_facing(counter_clockwise(f)) == Some(f) {
                        ty = "right";
                    }
                }
                s = set(set(s, "facing", DIR_NAMES[f as usize]), "type", ty);
                if ty != "single" {
                    let side = if ty == "left" { clockwise(f) } else { counter_clockwise(f) };
                    let (ox, oy, oz) = step(px, py, pz, side);
                    let o = world.get_block(ox, oy, oz);
                    s = least_oxidized_chest(s, o);
                    let o = crate::world::worldgen::feature::state::with_properties_of(r.block_of(s).default, o);
                    let mut out = vec![(px, py, pz, if water { set(s, "waterlogged", "true") } else { s })];
                    out.push((ox, oy, oz, set(o, "type", if ty == "left" { "right" } else { "left" })));
                    return Some(out);
                }
            }
            "RepeaterBlock" | "ComparatorBlock" | "DiodeBlock" => s = set(s, "facing", DIR_NAMES[opposite(h) as usize]),
            "CampfireBlock" | "DecoratedPotBlock" | "FenceGateBlock" | "CalibratedSculkSensorBlock" => s = set(s, "facing", DIR_NAMES[h as usize]),
            "BellBlock" => {
                s = match face {
                    UP | DOWN => set(set(s, "attachment", if face == UP { "floor" } else { "ceiling" }), "facing", DIR_NAMES[h as usize]),
                    f => {
                        let holds = |d: u8| {
                            let (ax, ay, az) = step(px, py, pz, d);
                            sturdy(world.support(ax, ay, az), opposite(d))
                        };
                        let both = holds(f) && holds(opposite(f));
                        let wall = set(set(s, "attachment", if both { "double_wall" } else { "single_wall" }), "facing", DIR_NAMES[opposite(f) as usize]);
                        // No wall to hang on: it stands or hangs from the ceiling.
                        if can_survive(world, px, py, pz, wall) { wall } else { set(wall, "attachment", if holds(DOWN) { "floor" } else { "ceiling" }) }
                    }
                };
            }
            _ if r.prop(s, "facing").is_some() => {
                // Most directional blocks (furnaces, pumpkins, looms...) face the player.
                let f = r.block_of(s).props.iter().find(|p| p.name == "facing").map(|p| p.values.len()).unwrap_or(4);
                s = if f == 6 { set(s, "facing", DIR_NAMES[opposite(look_any(c)) as usize]) } else { set(s, "facing", DIR_NAMES[opposite(h) as usize]) };
            }
            _ => {}
        }
    }
    if r.prop(s, "waterlogged").is_some() && cls != "LightBlock" {
        // Coral, sea pickles and conduits are wet by default: not on dry land. (Falling water does for
        // corals and conduits: it is as full as a source.)
        let water = water || (cls == "ConduitBlock" || cls.contains("Coral")) && plants::full_water(target);
        s = set(s, "waterlogged", if water { "true" } else { "false" });
        if water && cls == "CampfireBlock" {
            s = set(s, "lit", "false");
        }
    }
    if let Some(whole) = crate::data::places::of(s) {
        return room_for(world, whole, [px, py, pz], target, block, c.face == DOWN && !replace_clicked);
    }
    if !can_survive(world, px, py, pz, s) {
        return None;
    }
    let _ = item_name;
    // (A chest put down beside half a double chest stays by itself.)
    if !matches!(cls, "ChestBlock" | "TrappedChestBlock" | "CopperChestBlock" | "WeatheringCopperChestBlock") {
        s = shape(world, px, py, pz, s);
    }
    Some(vec![(px, py, pz, s)])
}

/// Where a plugin block goes that takes several places, and what it is in each, its first place
/// first: with one of its lowest at `p` (of its highest where it `hangs`), its first if that is
/// one of them and there is room for the others. None: there is no room for it.
fn room_for(world: &World, whole: crate::data::places::Whole, p: [i32; 3], target: u16, block: u16, hangs: bool) -> Option<Vec<Change>> {
    let r = registry();
    let places: Vec<([i32; 3], u16)> = whole.all([0; 3]).collect();
    let level = places.iter().map(|(at, _)| at[1]);
    let level = if hangs { level.max() } else { level.min() }?;
    let room = |first: [i32; 3]| -> Option<Vec<Change>> {
        let here = |&(at, s): &([i32; 3], u16)| {
            let [x, y, z] = [first[0] + at[0], first[1] + at[1], first[2] + at[2]];
            if !world.dim.contains_y(y) || !world.border().contains_block([x, y, z]) {
                return None;
            }
            let there = world.get_block(x, y, z);
            if [x, y, z] != p && !also_replaced(there, target, block) {
                return None;
            }
            Some((x, y, z, r.with_prop(s, "waterlogged", if is_water_source(there) { "true" } else { "false" })))
        };
        places.iter().map(here).collect()
    };
    places.iter().filter(|(at, _)| at[1] == level).find_map(|(at, _)| room([p[0] - at[0], p[1] - at[1], p[2] - at[2]]))
}

fn look_any(c: &Ctx) -> u8 {
    nearest_looking(c, true)[0]
}

/// `CeilingHangingSignBlock.getStateForPlacement`: under a full face the sign hangs on two
/// chains squared to the player; under anything else, or when sneaking, from the middle at
/// any of 16 angles. Under another hanging sign on the player's axis it lines up with it.
fn ceiling_hanging_sign(world: &World, c: &Ctx, block: u16, [px, py, pz]: [i32; 3]) -> u16 {
    let r = registry();
    let above = world.get_block(px, py + 1, pz);
    // (By the angle, not `side`: a dispenser that looks up or down counts as looking east.)
    let h = horizontal(c.yaw);
    let full_below = r.shapes[r.info(above).shape as usize].iter().any(|b| b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0);
    let mut attached = !full_below || c.sneaking;
    if !c.sneaking && in_tag("all_hanging_signs", above) {
        let axis = match r.prop(above, "facing").and_then(dir_by_name) {
            Some(f) => Some(axis_name(f)),
            None => match r.prop(above, "rotation").and_then(|v| v.parse::<i32>().ok()) {
                Some(0 | 8) => Some("z"),
                Some(4 | 12) => Some("x"),
                _ => None,
            },
        };
        if axis == Some(axis_name(h)) {
            attached = false;
        }
    }
    let rot = if attached { rotation16(c.yaw) } else { [8, 0, 4, 12][(opposite(h) - 2) as usize] };
    r.with_prop(r.with_prop(block, "attached", if attached { "true" } else { "false" }), "rotation", &rot.to_string())
}

/// `WallHangingSignBlock.canPlace`: something at one of its two ends holds a sign that faces
/// `facing`.
fn wall_hanging_sign_holds(world: &World, [x, y, z]: [i32; 3], facing: u8) -> bool {
    [clockwise(facing), counter_clockwise(facing)].into_iter().any(|side| {
        let (ax, ay, az) = step(x, y, z, side);
        let at = world.get_block(ax, ay, az);
        if in_tag("wall_hanging_signs", at) {
            registry().prop(at, "facing").and_then(dir_by_name).is_some_and(|f| axis_name(f) == axis_name(facing))
        } else {
            sturdy(world.support(ax, ay, az), opposite(side))
        }
    })
}

/// `WallHangingSignBlock.getStateForPlacement`: across the first way the player looks that
/// is not the clicked face's axis, if a sturdy face or a wall hanging sign in line with it
/// holds either end.
fn wall_hanging_sign(world: &World, wall_block: u16, look: &[u8], face: u8, [px, py, pz]: [i32; 3]) -> Option<u16> {
    let r = registry();
    for &d in look {
        if d < 2 || axis_name(d) == axis_name(face) {
            continue;
        }
        let facing = opposite(d);
        if wall_hanging_sign_holds(world, [px, py, pz], facing) {
            return Some(r.with_prop(wall_block, "facing", DIR_NAMES[facing as usize]));
        }
    }
    None
}

fn rotation16(yaw: f32) -> i32 {
    (((180.0 + yaw as f64) * 16.0 / 360.0 + 0.5).floor() as i32) & 15
}

fn door_hinge(world: &World, x: i32, y: i32, z: i32, facing: u8, spot: [f64; 2]) -> &'static str {
    // Vanilla: hinge on the side with more solid blocks, else towards an adjacent door, else by
    // where on the face the player clicked.
    let r = registry();
    let left = counter_clockwise(facing);
    let right = clockwise(facing);
    let solid = |d: u8, dy: i32| {
        let (ax, ay, az) = step(x, y + dy, z, d);
        full_cube(world.get_block(ax, ay, az)) as i32
    };
    let score = solid(left, 0) + solid(left, 1) - solid(right, 0) - solid(right, 1);
    let door_at = |d: u8| {
        let (ax, ay, az) = step(x, y, z, d);
        let s = world.get_block(ax, ay, az);
        matches!(class(s), "DoorBlock" | "WeatheringCopperDoorBlock") && r.prop(s, "half") == Some("lower")
    };
    if door_at(left) && !door_at(right) || score < 0 {
        "right"
    } else if door_at(right) && !door_at(left) || score > 0 {
        "left"
    } else {
        let (sx, sz) = (DIRS[facing as usize].0, DIRS[facing as usize].2);
        let (cx, cz) = (spot[0] - 0.5, spot[1] - 0.5);
        let side = if sx < 0 { cz < 0.0 } else if sx > 0 { cz > 0.0 } else if sz < 0 { cx > 0.0 } else { cx < 0.0 };
        if side { "right" } else { "left" }
    }
}

/// Placing an item into a block of its own kind: slab halves, candles, pickles, eggs, petals,
/// snow layers.
fn merge_into(existing: u16, block: u16, c: &Ctx, adjacent: bool) -> Option<u16> {
    let r = registry();
    if r.block_of(existing).name != r.block_of(block).name {
        return None;
    }
    let cls = class(block);
    let bump = |prop: &str, max: u32| -> Option<u16> {
        let n: u32 = r.prop(existing, prop)?.parse().ok()?;
        (n < max).then(|| r.with_prop(existing, prop, &(n + 1).to_string()))
    };
    match cls {
        "SlabBlock" | "WeatheringCopperSlabBlock" => {
            let ty = r.prop(existing, "type")?;
            let ok = if adjacent {
                true
            } else {
                let above = c.cursor[1] > 0.5;
                if ty == "bottom" { c.face == UP || (above && c.face > UP) } else { c.face == DOWN || (!above && c.face > UP) }
            };
            (ty != "double" && ok).then(|| r.with_prop(r.with_prop(existing, "type", "double"), "waterlogged", "false"))
        }
        "SnowLayerBlock" if adjacent || c.face == UP => bump("layers", 8),
        // `isSecondaryUseActive`: one who sneaks puts another beside it.
        _ if c.sneaking => None,
        "CandleBlock" => bump("candles", 4),
        "SeaPickleBlock" => bump("pickles", 4),
        "TurtleEggBlock" => bump("eggs", 4),
        "FlowerBedBlock" => bump("flower_amount", 4),
        "LeafLitterBlock" => bump("segment_amount", 4),
        _ => None,
    }
}

/// Recompute the properties that depend on neighbours (fences, panes, walls, stairs, snowy
/// grass, chests), or return AIR when the block can no longer stay (lost support, half of a
/// door or bed gone).
pub fn shape(world: &World, x: i32, y: i32, z: i32, state: u16) -> u16 {
    let r = registry();
    if r.info(state).has(flag::AIR) {
        return state;
    }
    let cls = class(state);
    let n = name(state);
    // Two-block blocks lose the other half: both go. (`PitcherCropBlock.isDouble`: a young one
    // has no upper half.)
    let young = cls == "PitcherCropBlock" && r.prop(state, "age").is_some_and(|a| a < "3");
    if let Some((ox, oy, oz)) = other_half(x, y, z, state).filter(|_| !young) {
        let o = world.get_block(ox, oy, oz);
        let paired = r.block_of(o).name == n
            && match (r.prop(state, "half"), r.prop(state, "part")) {
                (Some(h), _) => r.prop(o, "half") == Some(if h == "upper" { "lower" } else { "upper" }),
                (_, Some(p)) => r.prop(o, "part") == Some(if p == "foot" { "head" } else { "foot" }),
                _ => true,
            };
        if !paired {
            return ids::AIR;
        }
    }
    if !can_survive(world, x, y, z, state) {
        return ids::AIR;
    }
    let nb = |d: u8| {
        let (ax, ay, az) = step(x, y, z, d);
        world.get_block(ax, ay, az)
    };
    let mut s = state;
    match cls {
        // `AbstractBedBlock.updateShape`: the two halves share `occupied`.
        "BedBlock" | "StrawBedBlock" => {
            if let Some((ox, oy, oz)) = other_half(x, y, z, state) {
                if let Some(v) = r.prop(world.get_block(ox, oy, oz), "occupied") {
                    s = r.with_prop(s, "occupied", v);
                }
            }
        }
        "MossyCarpetBlock" => {
            use crate::world::worldgen::feature::{basic, level::P};
            s = basic::carpet_updated(s, world, P { x, y, z }, false);
            if !basic::carpet_has_faces(s) {
                return ids::AIR;
            }
        }
        // A hay bale under a campfire makes its smoke rise high (signal fire).
        "CampfireBlock" => s = r.with_prop(s, "signal_fire", if name(nb(DOWN)) == "hay_block" { "true" } else { "false" }),
        "FenceBlock" => {
            for d in 2..6u8 {
                s = r.with_prop(s, DIR_NAMES[d as usize], if fence_connects(s, nb(d), d) { "true" } else { "false" });
            }
        }
        "IronBarsBlock" | "StainedGlassPaneBlock" | "WeatheringCopperBarsBlock" => {
            for d in 2..6u8 {
                s = r.with_prop(s, DIR_NAMES[d as usize], if pane_connects(nb(d), d) { "true" } else { "false" });
            }
        }
        "WallBlock" => {
            let mut conn = [false; 6];
            for d in 2..6u8 {
                conn[d as usize] = wall_connects(nb(d), d);
            }
            s = wall_sides(world, step(x, y, z, UP), s, conn, nb(UP));
        }
        "StairBlock" | "WeatheringCopperStairBlock" => s = r.with_prop(s, "shape", stair_shape(world, x, y, z, s)),
        // A gate beside a wall sits a little lower.
        "FenceGateBlock" => {
            if let Some(f) = r.prop(s, "facing").and_then(dir_by_name) {
                let walls = [clockwise(f), opposite(clockwise(f))].into_iter().any(|d| in_tag("walls", nb(d)));
                s = r.with_prop(s, "in_wall", if walls { "true" } else { "false" });
            }
        }
        "GrassBlock" | "MyceliumBlock" | "SnowyBlock" => {
            let snowy = in_tag("snow", nb(UP));
            s = r.with_prop(s, "snowy", if snowy { "true" } else { "false" });
        }
        c if c.ends_with("ChestBlock") => s = (2..6).fold(s, |s, d| chest_shape(s, d, nb(d))),
        _ => {}
    }
    s
}

/// `updateShape` for a change on one side (`d`, from this block towards the neighbour): only what
/// vanilla's class of the block looks at for that side. A block put down in an odd state (a
/// structure's bars, `/setblock ... strict`) keeps it until the side that decides it changes.
/// `nb` is the neighbour as it was when it told this block, which can be older than what
/// stands there now.
pub fn shape_from(world: &World, [x, y, z]: [i32; 3], state: u16, d: u8, nb: u16) -> u16 {
    let r = registry();
    let at = |d: u8| {
        let (ax, ay, az) = step(x, y, z, d);
        world.get_block(ax, ay, az)
    };
    let facing = || r.prop(state, "facing").and_then(dir_by_name);
    let survives = || if can_survive(world, x, y, z, state) { state } else { ids::AIR };
    let cls = class(state);
    match cls {
        "FenceBlock" | "IronBarsBlock" | "StainedGlassPaneBlock" | "WeatheringCopperBarsBlock" => {
            if d < 2 {
                return state;
            }
            let nb = arm_coming_back(world, [x, y, z], d, nb);
            let joins = if cls == "FenceBlock" { fence_connects(state, nb, d) } else { pane_connects(nb, d) };
            r.with_prop(state, DIR_NAMES[d as usize], if joins { "true" } else { "false" })
        }
        // `WallBlock.topUpdate` / `sideUpdate`: the other sides keep whether they connect;
        // heights and the post follow the block above.
        "WallBlock" => {
            if d == DOWN {
                return state;
            }
            let mut conn = [false; 6];
            for e in 2..6u8 {
                conn[e as usize] = if e == d { wall_connects(arm_coming_back(world, [x, y, z], e, nb), e) } else { r.prop(state, DIR_NAMES[e as usize]).is_some_and(|v| v != "none") };
            }
            wall_sides(world, step(x, y, z, UP), state, conn, if d == UP { nb } else { at(UP) })
        }
        "StairBlock" | "WeatheringCopperStairBlock" if d >= 2 => r.with_prop(state, "shape", stair_shape(world, x, y, z, state)),
        // Only a wall beside a gate changes it, not one in front or behind.
        "FenceGateBlock" if d >= 2 && facing().is_some_and(|f| f >> 1 != d >> 1) => {
            r.with_prop(state, "in_wall", if in_tag("walls", nb) || in_tag("walls", at(opposite(d))) { "true" } else { "false" })
        }
        "GrassBlock" | "MyceliumBlock" | "SnowyBlock" if d == UP => r.with_prop(state, "snowy", if in_tag("snow", nb) { "true" } else { "false" }),
        // A hay bale under a campfire makes its smoke rise high.
        "CampfireBlock" if d == DOWN => r.with_prop(state, "signal_fire", if name(nb) == "hay_block" { "true" } else { "false" }),
        c if c.ends_with("ChestBlock") => chest_shape(state, d, nb),
        // `HugeMushroomBlock`: no skin towards more of the same.
        "HugeMushroomBlock" if name(nb) == name(state) => r.with_prop(state, DIR_NAMES[d as usize], "false"),
        // Only its other half matters, which shares `occupied`.
        "BedBlock" | "StrawBedBlock" if other_half(0, 0, 0, state) == Some(step(0, 0, 0, d)) => {
            if name(nb) == name(state) && r.prop(nb, "part") != r.prop(state, "part") { r.with_prop(state, "occupied", r.prop(nb, "occupied").unwrap_or("false")) } else { ids::AIR }
        }
        // `DoublePlantBlock`: each half looks for the other one on its side.
        "DoublePlantBlock" | "TallFlowerBlock" | "TallSeagrassBlock" | "SmallDripleafBlock" | "PitcherCropBlock" => {
            let lower = r.prop(state, "half") == Some("lower");
            if cls == "PitcherCropBlock" && r.prop(state, "age").is_some_and(|a| a < "3") {
                return survives();
            }
            if d == if lower { UP } else { DOWN } && !(name(nb) == name(state) && r.prop(nb, "half") != r.prop(state, "half")) {
                return ids::AIR;
            }
            survives()
        }
        // What hangs on a wall or lies against one looks at that side alone.
        PANEL | "LadderBlock" | "WallTorchBlock" | "WallSignBlock" | "WallBannerBlock" | "BaseCoralWallFanBlock" | "CoralWallFanBlock" | "ShelfMushroomBlock" | "AmethystClusterBlock" | "IceCrystalBlock" | "AbstractCrystalClusterBlock"
            if facing().is_some_and(|f| d == opposite(f)) =>
        {
            survives()
        }
        TORCH if support_dir(state) == Some(d) => survives(),
        // (Vanilla's wall hanging signs have a `canPlace` but always survive.)
        "WallHangingSignBlock" => state,
        "TorchBlock" | "StandingSignBlock" | "BannerBlock" | "CakeBlock" | "CandleCakeBlock" | "CoralPlantBlock" | "CoralFanBlock" | "BaseCoralPlantBlock" | "BaseCoralPlantTypeBlock" | "BaseCoralFanBlock" if d == DOWN => survives(),
        "CeilingHangingSignBlock" | "SporeBlossomBlock" | "HangingRootsBlock" if d == UP => survives(),
        "LanternBlock" | "WeatheringLanternBlock" if support_dir(state) == Some(d) => survives(),
        "MossyCarpetBlock" => shape(world, x, y, z, state),
        // Snow, carpets and all that grows on the ground go as soon as anything beside them
        // changes and they could not stand there.
        "SnowLayerBlock" | "CarpetBlock" | "WoolCarpetBlock" | "FrogspawnBlock" | "SeaPickleBlock" => survives(),
        _ if vegetation(cls) => survives(),
        _ => state,
    }
}

/// Vanilla's `VegetationBlock` and what extends it (the double plants aside).
fn vegetation(cls: &str) -> bool {
    matches!(
        cls,
        "VegetationBlock" | "AzaleaBlock" | "BeetrootBlock" | "BushBlock" | "CactusFlowerBlock" | "CarrotBlock" | "CropBlock" | "DryVegetationBlock" | "EyeblossomBlock" | "FireflyBushBlock" | "FlowerBedBlock"
            | "FlowerBlock" | "LeafLitterBlock" | "LilyPadBlock" | "MangrovePropaguleBlock" | "MushroomBlock" | "NetherFungusBlock" | "NetherRootsBlock" | "NetherSproutsBlock" | "NetherWartBlock" | "PotatoBlock"
            | "SaplingBlock" | "SeagrassBlock" | "ShortDryGrassBlock" | "StemBlock" | "SweetBerryBushBlock" | "TallDryGrassBlock" | "TallGrassBlock" | "TorchflowerCropBlock" | "WitherRoseBlock"
    )
}

/// The neighbour on side `d` as fences ask it whether its face is whole: a piston whose arm is
/// coming back answers as the piston it is.
fn arm_coming_back(world: &World, [x, y, z]: [i32; 3], d: u8, nb: u16) -> u16 {
    let (ax, ay, az) = step(x, y, z, d);
    if class(nb) == "MovingPistonBlock" { world.moved_holds([ax, ay, az]).unwrap_or(nb) } else { nb }
}

/// `FenceBlock.connectsTo` for the neighbour `o` on side `d`.
fn fence_connects(fence: u16, o: u16, d: u8) -> bool {
    let nether = |s: u16| registry().acts_as(s) == "nether_brick_fence";
    let oc = class(o);
    (oc == "FenceBlock" && nether(o) == nether(fence)) || (oc == "FenceGateBlock" && gate_perpendicular(o, d)) || (!connection_exception(o) && sturdy(o, opposite(d)))
}

/// `IronBarsBlock.attachsTo` for the neighbour `o` on side `d`.
fn pane_connects(o: u16, d: u8) -> bool {
    matches!(class(o), "IronBarsBlock" | "StainedGlassPaneBlock" | "WeatheringCopperBarsBlock" | "WallBlock") || (!connection_exception(o) && sturdy(o, opposite(d)))
}

/// `WallBlock.connectsTo` for the neighbour `o` on side `d`.
fn wall_connects(o: u16, d: u8) -> bool {
    let oc = class(o);
    oc == "WallBlock" || matches!(oc, "IronBarsBlock" | "StainedGlassPaneBlock" | "WeatheringCopperBarsBlock") || (oc == "FenceGateBlock" && gate_perpendicular(o, d)) || (!connection_exception(o) && sturdy(o, opposite(d)))
}

/// A wall's side heights and post from which sides connect and the block above.
/// `up` is where the block `above` is.
fn wall_sides(world: &World, up: (i32, i32, i32), state: u16, conn: [bool; 6], above: u16) -> u16 {
    use crate::world::worldgen::feature::shape_blocks::{boxes_cover, wall_shape, wall_shape_under};
    if class(above) == "MovingPistonBlock" {
        // What moves there covers it as far as it has got, and so does a base whose arm comes back.
        let boxes = world.moved_boxes([up.0, up.1, up.2]);
        return wall_shape_under(state, above, |test| boxes_cover(&boxes, test), [conn[2], conn[5], conn[3], conn[4]]);
    }
    wall_shape(state, above, conn[2], conn[5], conn[3], conn[4])
}

fn gate_perpendicular(gate: u16, d: u8) -> bool {
    // A gate connects along the axis it spans, i.e. perpendicular to where it faces.
    let f = registry().prop(gate, "facing").and_then(dir_by_name).unwrap_or(2);
    axis_name(f) != axis_name(d)
}

fn stair_shape(world: &World, x: i32, y: i32, z: i32, s: u16) -> &'static str {
    let r = registry();
    let facing = r.prop(s, "facing").and_then(dir_by_name).unwrap_or(2);
    let half = r.prop(s, "half");
    let at = |d: u8| {
        let (ax, ay, az) = step(x, y, z, d);
        world.get_block(ax, ay, az)
    };
    let can_take = |d: u8| {
        let o = at(d);
        !is_stairs(o) || r.prop(o, "facing") != r.prop(s, "facing") || r.prop(o, "half") != half
    };
    let back = at(facing);
    if is_stairs(back) && r.prop(back, "half") == half {
        let d1 = r.prop(back, "facing").and_then(dir_by_name).unwrap_or(facing);
        if axis_name(d1) != axis_name(facing) && can_take(opposite(d1)) {
            return if d1 == counter_clockwise(facing) { "outer_left" } else { "outer_right" };
        }
    }
    let front = at(opposite(facing));
    if is_stairs(front) && r.prop(front, "half") == half {
        let d2 = r.prop(front, "facing").and_then(dir_by_name).unwrap_or(facing);
        if axis_name(d2) != axis_name(facing) && can_take(d2) {
            return if d2 == counter_clockwise(facing) { "inner_left" } else { "inner_right" };
        }
    }
    "straight"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions() {
        assert_eq!(horizontal(0.0), 3);
        assert_eq!(horizontal(90.0), 4);
        assert_eq!(horizontal(180.0), 2);
        assert_eq!(horizontal(-90.0), 5);
        for d in 2..6 {
            assert_eq!(counter_clockwise(clockwise(d)), d);
        }
        assert_eq!(rotation16(0.0), 8);
        let r = registry();
        let oak_log = r.state("oak_log", |_| None).unwrap();
        assert_eq!(support_dir(oak_log), None);
        let torch = r.state("torch", |_| None).unwrap();
        assert_eq!(support_dir(torch), Some(DOWN));
        let door = r.state("oak_door", |k| (k == "half").then_some("upper")).unwrap();
        assert_eq!(other_half(0, 5, 0, door), Some((0, 4, 0)));
        assert!(full_cube(ids::STONE));
        assert!(!full_cube(torch));
    }

    #[test]
    fn tool_classes() {
        assert_eq!(tool_class("iron_hoe", "Item"), "HoeItem");
        assert_eq!(tool_class("wooden_shovel", "Item"), "ShovelItem");
        assert_eq!(tool_class("netherite_axe", "Item"), "AxeItem");
        assert_eq!(tool_class("diamond_pickaxe", "Item"), "Item");
        assert_eq!(tool_class("shears", "ShearsItem"), "ShearsItem");
    }
}

/// `BellBlock.updateShape`: what holds a bell went, or a second wall came or went.
pub fn bell_shape(world: &World, [x, y, z]: [i32; 3], state: u16, d: u8, neighbour: u16) -> u16 {
    let r = registry();
    let attachment = r.prop(state, "attachment").unwrap_or("floor");
    let facing = r.prop(state, "facing").and_then(dir_by_name).unwrap_or(2);
    if attachment != "double_wall" && support_dir(state) == Some(d) && !can_survive(world, x, y, z, state) {
        return ids::AIR;
    }
    if d >> 1 == facing >> 1 {
        // (Vanilla asks the wall's far face here.)
        if attachment == "double_wall" && !sturdy(neighbour, d) {
            // It hangs on from the wall that is left.
            return r.with_prop(r.with_prop(state, "attachment", "single_wall"), "facing", DIR_NAMES[opposite(d) as usize]);
        }
        if attachment == "single_wall" && d == opposite(facing) && sturdy(neighbour, facing) {
            return r.with_prop(state, "attachment", "double_wall");
        }
    }
    state
}
