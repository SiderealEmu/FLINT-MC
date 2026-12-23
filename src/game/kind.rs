//! Which vanilla behaviour a block has (its block class), as a compact enum per block, so the
//! update engine can dispatch with a table lookup instead of string compares. Also fast
//! property access on states (no allocation).

use crate::data::blocks::registry;
use crate::data::items::block_extra;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Other,
    Air,
    // ----- redstone -----
    Wire,
    /// Redstone torch on the floor.
    RedTorch,
    /// Redstone torch on a wall.
    RedWallTorch,
    Repeater,
    Comparator,
    /// Block of redstone.
    RedstoneBlock,
    Lever,
    /// Buttons: `ticks` pressed (30 wooden, 20 stone); wooden ones see arrows.
    Button,
    /// Wooden plates see every entity, stone ones only living things.
    PressurePlate,
    /// Gold (light) and iron (heavy) plates count entities.
    WeightedPlate,
    Lamp,
    Observer,
    NoteBlock,
    Door,
    TrapDoor,
    FenceGate,
    TrappedChest,
    Target,
    CopperBulb,
    Lectern,
    DaylightDetector,
    TripwireHook,
    Tripwire,
    RedstoneOre,
    Tnt,
    Bell,
    Piston,
    PistonHead,
    MovingPiston,
    Dispenser,
    Dropper,
    Crafter,
    Hopper,
    PoweredRail,
    DetectorRail,
    Rail,
    LightningRod,
    SculkSensor,
    Jukebox,
    Shelf,
    // ----- fluids -----
    Liquid,
    BubbleColumn,
}

fn classify(name: &str, class: &str) -> Kind {
    use Kind::*;
    match class {
        "AirBlock" => Air,
        "RedstoneWireBlock" => Wire,
        "RedstoneTorchBlock" => RedTorch,
        "RedstoneWallTorchBlock" => RedWallTorch,
        "RepeaterBlock" => Repeater,
        "ComparatorBlock" => Comparator,
        "PoweredBlock" => RedstoneBlock,
        "LeverBlock" => Lever,
        "ButtonBlock" => Button,
        "PressurePlateBlock" => PressurePlate,
        "WeightedPressurePlateBlock" => WeightedPlate,
        "RedstoneLampBlock" => Lamp,
        "ObserverBlock" => Observer,
        "NoteBlock" => NoteBlock,
        "DoorBlock" | "WeatheringCopperDoorBlock" => Door,
        "TrapDoorBlock" | "WeatheringCopperTrapDoorBlock" => TrapDoor,
        "FenceGateBlock" => FenceGate,
        "TrappedChestBlock" => TrappedChest,
        "TargetBlock" => Target,
        "CopperBulbBlock" | "WeatheringCopperBulbBlock" => CopperBulb,
        "LecternBlock" => Lectern,
        "DaylightDetectorBlock" => DaylightDetector,
        "TripWireHookBlock" => TripwireHook,
        "TripWireBlock" => Tripwire,
        "RedStoneOreBlock" => RedstoneOre,
        "TntBlock" => Tnt,
        "BellBlock" => Bell,
        "PistonBaseBlock" => Piston,
        "PistonHeadBlock" => PistonHead,
        "MovingPistonBlock" => MovingPiston,
        "DispenserBlock" => Dispenser,
        "DropperBlock" => Dropper,
        "CrafterBlock" => Crafter,
        "HopperBlock" => Hopper,
        "PoweredRailBlock" => PoweredRail,
        "DetectorRailBlock" => DetectorRail,
        "RailBlock" => Rail,
        "LightningRodBlock" | "WeatheringLightningRodBlock" => LightningRod,
        "SculkSensorBlock" | "CalibratedSculkSensorBlock" => SculkSensor,
        "JukeboxBlock" => Jukebox,
        "ShelfBlock" => Shelf,
        "LiquidBlock" => Liquid,
        "BubbleColumnBlock" => BubbleColumn,
        _ => {
            let _ = name;
            Other
        }
    }
}

fn table() -> &'static [Kind] {
    static T: OnceLock<Vec<Kind>> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        (0..r.blocks.len()).map(|i| classify(r.blocks[i].name, block_extra(i as u16).class)).collect()
    })
}

/// The behaviour of a block (by block index).
#[inline]
pub fn of_block(block: u16) -> Kind {
    table()[block as usize]
}

/// What redstone asks of every state.
struct State {
    /// Its block's behaviour.
    kind: Kind,
    /// Its "power".
    power: u8,
    /// Its "facing", 255 if it has none.
    facing: u8,
    /// Whether it is "powered".
    powered: bool,
}

fn states() -> &'static [State] {
    static T: OnceLock<Vec<State>> = OnceLock::new();
    T.get_or_init(|| {
        let of = |s: u16| State { kind: of_block(block(s)), power: get_int(s, "power") as u8, facing: get_dir(s, "facing").unwrap_or(255), powered: get_bool(s, "powered") };
        (0..registry().state_count()).map(|s| of(s as u16)).collect()
    })
}

/// The behaviour of a state's block.
#[inline]
pub fn of(state: u16) -> Kind {
    states()[state as usize].kind
}

/// `get_int(state, "power")`: how much a wire, a target or the like carries.
#[inline]
pub fn power(state: u16) -> i32 {
    states()[state as usize].power as i32
}

/// `get_dir(state, "facing")`.
#[inline]
pub fn facing(state: u16) -> Option<u8> {
    Some(states()[state as usize].facing).filter(|d| *d != 255)
}

/// `get_bool(state, "powered")`.
#[inline]
pub fn powered(state: u16) -> bool {
    states()[state as usize].powered
}

/// A state's block index.
#[inline]
pub fn block(state: u16) -> u16 {
    registry().block_index(state)
}

/// A block's default state by name (air for a name the registry lacks).
pub fn default_state(name: &str) -> u16 {
    registry().block(name).map_or(crate::data::generated::AIR, |b| b.default)
}

/// Value index of a property (in the order vanilla lists the values), if the block has it.
#[inline]
pub fn get(state: u16, name: &str) -> Option<usize> {
    let b = registry().block_of(state);
    let rel = (state - b.base) as usize;
    let mut radix = b.state_count() as usize;
    for p in &b.props {
        radix /= p.values.len();
        if p.name == name {
            return Some((rel / radix) % p.values.len());
        }
    }
    None
}

/// The same block with a property set to the value at `index` (unchanged if absent).
#[inline]
pub fn set(state: u16, name: &str, index: usize) -> u16 {
    let b = registry().block_of(state);
    let rel = (state - b.base) as usize;
    let mut radix = b.state_count() as usize;
    for p in &b.props {
        radix /= p.values.len();
        if p.name == name {
            let old = (rel / radix) % p.values.len();
            return (state as usize - old * radix + index.min(p.values.len() - 1) * radix) as u16;
        }
    }
    state
}

/// A boolean property (false if absent).
#[inline]
pub fn get_bool(state: u16, name: &str) -> bool {
    value(state, name) == Some("true")
}

#[inline]
pub fn set_bool(state: u16, name: &str, v: bool) -> u16 {
    set_str(state, name, if v { "true" } else { "false" })
}

/// A property's value name.
#[inline]
pub fn value(state: u16, name: &str) -> Option<&'static str> {
    let b = registry().block_of(state);
    let rel = (state - b.base) as usize;
    let mut radix = b.state_count() as usize;
    for p in &b.props {
        radix /= p.values.len();
        if p.name == name {
            return Some(p.values[(rel / radix) % p.values.len()]);
        }
    }
    None
}

#[inline]
pub fn set_str(state: u16, name: &str, v: &str) -> u16 {
    let b = registry().block_of(state);
    let rel = (state - b.base) as usize;
    let mut radix = b.state_count() as usize;
    for p in &b.props {
        radix /= p.values.len();
        if p.name == name {
            let Some(i) = p.values.iter().position(|x| *x == v) else { return state };
            let old = (rel / radix) % p.values.len();
            return (state as usize - old * radix + i * radix) as u16;
        }
    }
    state
}

/// An integer property (0 if absent).
#[inline]
pub fn get_int(state: u16, name: &str) -> i32 {
    value(state, name).and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[inline]
pub fn set_int(state: u16, name: &str, v: i32) -> u16 {
    let b = registry().block_of(state);
    let rel = (state - b.base) as usize;
    let mut radix = b.state_count() as usize;
    for p in &b.props {
        radix /= p.values.len();
        if p.name == name {
            let min: i32 = p.values[0].parse().unwrap_or(0);
            let i = (v - min).clamp(0, p.values.len() as i32 - 1) as usize;
            let old = (rel / radix) % p.values.len();
            return (state as usize - old * radix + i * radix) as u16;
        }
    }
    state
}

/// A direction property ("facing") as a vanilla direction index (down, up, north, south, west,
/// east), if present.
#[inline]
pub fn get_dir(state: u16, name: &str) -> Option<u8> {
    value(state, name).and_then(|v| DIR_NAMES.iter().position(|d| *d == v)).map(|i| i as u8)
}

#[inline]
pub fn set_dir(state: u16, name: &str, d: u8) -> u16 {
    set_str(state, name, DIR_NAMES[d as usize])
}

pub const DIR_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_is_as_the_property_says() {
        let r = registry();
        for s in 0..r.state_count() as u16 {
            assert_eq!(power(s), r.prop(s, "power").map_or(0, |v| v.parse().unwrap()), "state {s}");
            assert_eq!(of(s), of_block(block(s)), "state {s}");
        }
    }

    #[test]
    fn props_fast_path() {
        let r = registry();
        let wire = r.state("redstone_wire", |_| None).unwrap();
        assert_eq!(of(wire), Kind::Wire);
        let p7 = set_int(wire, "power", 7);
        assert_eq!(get_int(p7, "power"), 7);
        assert_eq!(r.prop(p7, "power"), Some("7"));
        let side = set_str(p7, "north", "side");
        assert_eq!(r.prop(side, "north"), Some("side"));
        assert_eq!(get_int(side, "power"), 7);
        let rep = r.state("repeater", |_| None).unwrap();
        let on = set_bool(rep, "powered", true);
        assert!(get_bool(on, "powered") && !get_bool(rep, "powered"));
        assert_eq!(r.prop(on, "powered"), Some("true"));
        let d = set_int(rep, "delay", 4);
        assert_eq!(get_int(d, "delay"), 4);
        let f = set_dir(rep, "facing", 5);
        assert_eq!(get_dir(f, "facing"), Some(5));
        assert_eq!(r.prop(f, "facing"), Some("east"));
        assert_eq!(set(rep, "nope", 1), rep);
    }
}
