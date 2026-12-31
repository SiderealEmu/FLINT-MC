//! `BlockState.updateShape` for the blocks structures place (stairs, fences, walls, panes,
//! doors, beds, chests, attached blocks, redstone parts...), as vanilla 26.x implements it.
//! `update` returns None for blocks it does not know; those keep their state.

use super::level::*;
use super::survive::View;
use crate::data::behavior;
use crate::data::blocks::{flag, registry};
use crate::data::items::block_extra;

const WATER_DELAY: i32 = 5;

fn class(s: u16) -> &'static str {
    block_extra(block_of(s)).class
}

/// Whether the shape of such a block depends on a tick that waits for it (dripstone and the like, which hangs
/// on until it falls).
pub fn asks_for_ticks(s: u16) -> bool {
    matches!(class(s), "PointedDripstoneBlock" | "SulfurSpikeBlock" | "IcicleBlock")
}

fn water_tick(l: &mut Region, p: P, s: u16) {
    if !facts().fluid(s).is_empty() && prop_bool(s, "waterlogged") {
        l.schedule_fluid_tick(p, blocks().s_water, WATER_DELAY);
    }
}

fn facing(s: u16) -> Dir {
    prop_value(s, "facing").and_then(Dir::from_name).unwrap_or(Dir::North)
}

fn b(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

fn conductor(s: u16) -> bool {
    registry().info(s).has(flag::CONDUCTOR)
}

/// `Block.isExceptionForConnection`.
fn connection_exception(s: u16) -> bool {
    matches!(class(s), "LeavesBlock" | "FallingParticlesLeavesBlock" | "MangroveLeavesBlock" | "TintedParticleLeavesBlock" | "UntintedParticleLeavesBlock")
        || matches!(block_name(s), "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin")
        || in_tag(s, tag("shulker_boxes"))
}

fn is_pane(s: u16) -> bool {
    matches!(class(s), "IronBarsBlock" | "StainedGlassPaneBlock" | "WeatheringCopperBarsBlock")
}

fn is_gate(s: u16) -> bool {
    class(s) == "FenceGateBlock"
}

/// `FenceGateBlock.connectsToDirection`.
fn gate_connects(s: u16, d: Dir) -> bool {
    facing(s).axis() == d.clockwise().axis()
}

fn is_stairs(s: u16) -> bool {
    matches!(class(s), "StairBlock" | "WeatheringCopperStairBlock")
}

/// The block below or beside that a face-attached block hangs on (`getConnectedDirection`).
fn face_connected(s: u16) -> Dir {
    match prop_value(s, "face") {
        Some("ceiling") => Dir::Down,
        Some("floor") => Dir::Up,
        _ => facing(s),
    }
}

/// `FaceAttachedHorizontalDirectionalBlock.canAttach`.
fn can_attach(l: &Region, p: P, d: Dir) -> bool {
    let r = p.rel(d);
    facts().sturdy(l.get(r), d.opposite())
}

/// `WallTorchBlock.canSurvive(level, pos, facing)`.
fn wall_torch_survives(l: &Region, p: P, f: Dir) -> bool {
    facts().sturdy(l.get(p.rel(f.opposite())), f)
}

fn tip_dir(s: u16) -> Dir {
    if prop_value(s, "vertical_direction") == Some("down") { Dir::Down } else { Dir::Up }
}

/// `SpeleothemBlock.isSpeleothemWithDirection`.
fn speleothem_with(s: u16, tip: Dir) -> bool {
    in_tag(s, tag("speleothems")) && matches!(class(s), "PointedDripstoneBlock" | "SulfurSpikeBlock" | "IcicleBlock") && tip_dir(s) == tip
}

/// `SpeleothemBlock.isValidSpeleothemPlacement`, the way its tip points.
pub fn speleothem_survives(l: &impl View, p: P, s: u16) -> bool {
    let tip = tip_dir(s);
    let behind = l.support(p.rel(tip.opposite()));
    facts().sturdy(behind, tip) || speleothem_with(behind, tip) && block_of(behind) == block_of(s)
}

/// `PistonHeadBlock.canSurvive`: the base behind it is an extended piston that faces the same way, or one that moves.
pub fn piston_head_survives(l: &impl View, p: P, s: u16) -> bool {
    let f = facing(s);
    let base = l.get(p.rel(f.opposite()));
    let piston = if prop_value(s, "type") == Some("sticky") { "sticky_piston" } else { "piston" };
    (block_name(base) == piston && prop_bool(base, "extended") || block_name(base) == "moving_piston") && facing(base) == f
}

/// `SpeleothemBlock.calculateSpeleothemThickness`.
fn speleothem_thickness(l: &Region, p: P, s: u16, tip: Dir, merge: bool) -> &'static str {
    let base = tip.opposite();
    let front = l.get(p.rel(tip));
    if speleothem_with(front, base) && block_of(front) == block_of(s) {
        if !merge && prop_value(front, "thickness") != Some("tip_merge") { "tip" } else { "tip_merge" }
    } else if !speleothem_with(front, tip) {
        "tip"
    } else if !matches!(prop_value(front, "thickness"), Some("tip" | "tip_merge")) {
        if speleothem_with(l.get(p.rel(base)), tip) { "middle" } else { "base" }
    } else {
        "frustum"
    }
}

/// `StairBlock.getStairsShape`.
fn stairs_shape(l: &Region, s: u16, p: P) -> &'static str {
    let f = facing(s);
    let half = prop_value(s, "half");
    let can_take = |d: Dir| {
        let n = l.get(p.rel(d));
        !is_stairs(n) || facing(n) != f || prop_value(n, "half") != half
    };
    let behind = l.get(p.rel(f));
    if is_stairs(behind) && prop_value(behind, "half") == half {
        let bf = facing(behind);
        if bf.axis() != f.axis() && can_take(bf.opposite()) {
            return if bf == f.counter_clockwise() { "outer_left" } else { "outer_right" };
        }
    }
    let front = l.get(p.rel(f.opposite()));
    if is_stairs(front) && prop_value(front, "half") == half {
        let ff = facing(front);
        if ff.axis() != f.axis() && can_take(ff) {
            return if ff == f.counter_clockwise() { "inner_left" } else { "inner_right" };
        }
    }
    "straight"
}

/// `isCovered(aboveShape.getFaceShape(DOWN), test)`: the bottom face of the block above
/// (its collision shape, or its outline for `wall_side_shape_override`) covers the test
/// box's x/z footprint, in 1/16 of a block. The face shape spans the whole height, so only
/// x and z matter.
fn covered(s: u16, test: [i32; 6]) -> bool {
    if in_tag(s, tag("wall_side_shape_override")) {
        return true; // honey block: its outline is a full cube
    }
    let r = registry();
    boxes_cover(&r.shapes[r.info(s).shape as usize], test)
}

/// Whether what these boxes have at the bottom covers the test box's x/z footprint.
pub fn boxes_cover(boxes: &[[f32; 6]], test: [i32; 6]) -> bool {
    let inside = |x: i32, z: i32| {
        let (cx, cz) = ((x as f32 + 0.5) / 16.0, (z as f32 + 0.5) / 16.0);
        boxes.iter().any(|bx| bx[1] < 1.0e-4 && bx[4] > 1.0e-4 && cx > bx[0] && cx < bx[3] && cz > bx[2] && cz < bx[5])
    };
    (test[0]..test[3]).all(|x| (test[2]..test[5]).all(|z| inside(x, z)))
}

/// `WallBlock.connectsTo`.
fn wall_connects(n: u16, face_solid: bool, d: Dir) -> bool {
    in_tag(n, tag("walls")) || (!connection_exception(n) && face_solid) || is_pane(n) || (is_gate(n) && gate_connects(n, d))
}

/// `WallBlock.updateShape(level, state, topPos, topNeighbour, n, e, s, w)`.
pub fn wall_shape(s: u16, top: u16, n: bool, e: bool, so: bool, w: bool) -> u16 {
    wall_shape_under(s, top, |test| covered(top, test), [n, e, so, w])
}

/// The same (sides north, east, south, west) below something that knows itself what it covers.
pub fn wall_shape_under(s: u16, top: u16, covers: impl Fn([i32; 6]) -> bool, [n, e, so, w]: [bool; 4]) -> u16 {
    // TEST_SHAPE_POST and TEST_SHAPES_WALL, in 1/16 of a block
    const POST: [i32; 6] = [7, 0, 7, 9, 16, 9];
    const SIDES: [(Dir, [i32; 6]); 4] =
        [(Dir::North, [7, 0, 0, 9, 16, 9]), (Dir::East, [7, 0, 7, 16, 16, 9]), (Dir::South, [7, 0, 7, 9, 16, 16]), (Dir::West, [0, 0, 7, 9, 16, 9])];
    let conn = |d: Dir| match d {
        Dir::North => n,
        Dir::East => e,
        Dir::South => so,
        _ => w,
    };
    let mut st = s;
    for (d, test) in SIDES {
        let v = if !conn(d) {
            "none"
        } else if covers(test) {
            "tall"
        } else {
            "low"
        };
        st = with_prop(st, d.name(), v);
    }
    // shouldRaisePost
    let side = |d: Dir| prop_value(st, d.name()).unwrap_or("none");
    let raise = if class(top) == "WallBlock" && prop_bool(top, "up") {
        true
    } else {
        let (nn, sn, en, wn) = (side(Dir::North) == "none", side(Dir::South) == "none", side(Dir::East) == "none", side(Dir::West) == "none");
        let corner = (nn && sn && wn && en) || nn != sn || wn != en;
        if corner {
            true
        } else {
            let high = (side(Dir::North) == "tall" && side(Dir::South) == "tall") || (side(Dir::East) == "tall" && side(Dir::West) == "tall");
            !high && (in_tag(top, tag("wall_post_override")) || covers(POST))
        }
    };
    with_prop(st, "up", b(raise))
}

fn wall_connected(s: u16, d: Dir) -> bool {
    prop_value(s, d.name()).is_some_and(|v| v != "none")
}

/// `ChestBlock.getConnectedDirection`.
fn chest_connected(s: u16) -> Dir {
    if prop_value(s, "type") == Some("left") { facing(s).clockwise() } else { facing(s).counter_clockwise() }
}

fn chest_update(l: &mut Region, s: u16, p: P, d: Dir, n: u16, can_connect: impl Fn(u16) -> bool) -> u16 {
    water_tick(l, p, s);
    if can_connect(n) && d.is_horizontal() {
        let nt = prop_value(n, "type").unwrap_or("single");
        if prop_value(s, "type") == Some("single") && nt != "single" && facing(s) == facing(n) && chest_connected(n) == d.opposite() {
            return with_prop(s, "type", if nt == "left" { "right" } else { "left" });
        }
    } else if chest_connected(s) == d && prop_value(s, "type") != Some("single") {
        return with_prop(s, "type", "single");
    }
    s
}

/// `shouldRedstoneWireConnectTo`.
fn wire_connects_to(s: u16, d: Option<Dir>) -> bool {
    match class(s) {
        "RedstoneWireBlock" => true,
        "RepeaterBlock" => d.is_some_and(|d| facing(s) == d || facing(s).opposite() == d),
        "ObserverBlock" => d == Some(facing(s)),
        _ => d.is_some() && behavior::signal_source(s),
    }
}

fn wire_survives_on(s: u16) -> bool {
    facts().sturdy(s, Dir::Up) || block_name(s) == "hopper"
}

fn wire_side(l: &Region, p: P, d: Dir, can_up: bool) -> &'static str {
    let rp = p.rel(d);
    let rs = l.get(rp);
    if can_up {
        let placeable = matches!(class(rs), "TrapDoorBlock" | "WeatheringCopperTrapDoorBlock") || wire_survives_on(rs);
        if placeable && wire_connects_to(l.get(rp.above()), None) {
            return if facts().sturdy(rs, d.opposite()) { "up" } else { "side" };
        }
    }
    if !wire_connects_to(rs, Some(d)) && (conductor(rs) || !wire_connects_to(l.get(rp.below()), None)) { "none" } else { "side" }
}

fn wire_on(s: u16, d: Dir) -> bool {
    prop_value(s, d.name()).is_some_and(|v| v != "none")
}

/// `RedstoneWireBlock.getConnectionState`.
fn wire_connection_state(l: &Region, s: u16, p: P) -> u16 {
    let dot = |s: u16| Dir::HORIZONTAL.iter().all(|&d| !wire_on(s, d));
    let was_dot = dot(s);
    let mut st = with_prop(default_state("redstone_wire"), "power", prop_value(s, "power").unwrap_or("0"));
    let can_up = !conductor(l.get(p.above()));
    for d in Dir::HORIZONTAL {
        if !wire_on(st, d) {
            st = with_prop(st, d.name(), wire_side(l, p, d, can_up));
        }
    }
    if was_dot && dot(st) {
        return st;
    }
    let (n, so, e, w) = (wire_on(st, Dir::North), wire_on(st, Dir::South), wire_on(st, Dir::East), wire_on(st, Dir::West));
    let ns_empty = !n && !so;
    let ew_empty = !e && !w;
    if !w && ns_empty {
        st = with_prop(st, "west", "side");
    }
    if !e && ns_empty {
        st = with_prop(st, "east", "side");
    }
    if !n && ew_empty {
        st = with_prop(st, "north", "side");
    }
    if !so && ew_empty {
        st = with_prop(st, "south", "side");
    }
    st
}

/// `FireBlock.getIgniteOdds(state) > 0`.
fn can_burn(s: u16) -> bool {
    !prop_bool(s, "waterlogged") && behavior::ignite_odds(block_of(s)) > 0
}

/// `FireBlock.canSurvive`.
pub fn fire_survives(l: &impl View, p: P) -> bool {
    l.sturdy(p.below(), Dir::Up) || Dir::ALL.iter().any(|&d| can_burn(l.get(p.rel(d))))
}

/// `BaseFireBlock.getState`.
fn fire_state(l: &Region, p: P) -> u16 {
    let below = l.get(p.below());
    if in_tag(below, tag("soul_fire_base_blocks")) {
        return default_state("soul_fire");
    }
    let mut s = default_state("fire");
    if !can_burn(below) && !facts().sturdy(below, Dir::Up) {
        for d in [Dir::Up, Dir::North, Dir::East, Dir::South, Dir::West] {
            s = with_prop(s, d.name(), b(can_burn(l.get(p.rel(d)))));
        }
    }
    s
}

/// `RepeaterBlock.isLocked`: a powered diode at a side points into this one.
fn repeater_locked(l: &Region, p: P, s: u16) -> bool {
    let f = facing(s);
    [f.clockwise(), f.counter_clockwise()].into_iter().any(|d| {
        let n = l.get(p.rel(d));
        matches!(class(n), "RepeaterBlock" | "ComparatorBlock") && prop_bool(n, "powered") && facing(n) == d
    })
}

pub fn update(l: &mut Region, s: u16, p: P, d: Dir, n: u16) -> Option<u16> {
    let air = blocks().s_air;
    Some(match class(s) {
        "StairBlock" | "WeatheringCopperStairBlock" => {
            water_tick(l, p, s);
            if d.is_horizontal() { with_prop(s, "shape", stairs_shape(l, s, p)) } else { s }
        }
        "FenceBlock" => {
            water_tick(l, p, s);
            if !d.is_horizontal() {
                return Some(s);
            }
            let wooden = tag("wooden_fences");
            let same = in_tag(n, tag("fences")) && in_tag(n, wooden) == in_tag(s, wooden);
            let solid = facts().sturdy(n, d.opposite());
            let c = (!connection_exception(n) && solid) || same || (is_gate(n) && gate_connects(n, d.opposite()));
            with_prop(s, d.name(), b(c))
        }
        "IronBarsBlock" | "StainedGlassPaneBlock" | "WeatheringCopperBarsBlock" => {
            water_tick(l, p, s);
            if !d.is_horizontal() {
                return Some(s);
            }
            let solid = facts().sturdy(n, d.opposite());
            let c = (!connection_exception(n) && solid) || is_pane(n) || in_tag(n, tag("walls"));
            with_prop(s, d.name(), b(c))
        }
        "WallBlock" => {
            water_tick(l, p, s);
            match d {
                Dir::Down => s,
                Dir::Up => {
                    wall_shape(s, n, wall_connected(s, Dir::North), wall_connected(s, Dir::East), wall_connected(s, Dir::South), wall_connected(s, Dir::West))
                }
                _ => {
                    let c = wall_connects(n, facts().sturdy(n, d.opposite()), d.opposite());
                    let side = |x: Dir| if x == d { c } else { wall_connected(s, x) };
                    let top = l.get(p.above());
                    wall_shape(s, top, side(Dir::North), side(Dir::East), side(Dir::South), side(Dir::West))
                }
            }
        }
        "FenceGateBlock" => {
            if facing(s).clockwise().axis() != d.axis() {
                return Some(s);
            }
            let walls = tag("walls");
            let in_wall = in_tag(n, walls) || in_tag(l.get(p.rel(d.opposite())), walls);
            with_prop(s, "in_wall", b(in_wall))
        }
        "DoorBlock" | "WeatheringCopperDoorBlock" => {
            let half = prop_value(s, "half").unwrap_or("lower");
            let lower = half == "lower";
            if d.axis() != 1 || lower != (d == Dir::Up) {
                if lower && d == Dir::Down && !facts().sturdy(l.get(p.below()), Dir::Up) { air } else { s }
            } else if matches!(class(n), "DoorBlock" | "WeatheringCopperDoorBlock") && prop_value(n, "half") != Some(half) {
                with_prop(n, "half", half)
            } else {
                air
            }
        }
        "TrapDoorBlock"
        | "WeatheringCopperTrapDoorBlock"
        | "SlabBlock"
        | "WeatheringCopperSlabBlock"
        | "CandleBlock"
        | "ChainBlock"
        | "WeatheringCopperChainBlock"
        | "RailBlock"
        | "PoweredRailBlock"
        | "DetectorRailBlock"
        | "DecoratedPotBlock"
        | "SculkSensorBlock"
        | "CalibratedSculkSensorBlock"
        | "EnderChestBlock"
        | "WeatheringCopperGolemStatueBlock"
        | "CopperGolemStatueBlock"
        | "LightningRodBlock"
        | "WeatheringLightningRodBlock"
        | "ConduitBlock"
        | "HeavyCoreBlock"
        | "BarrierBlock" => {
            water_tick(l, p, s);
            s
        }
        "ScaffoldingBlock" => {
            water_tick(l, p, s);
            l.schedule_block_tick(p, s, 1);
            s
        }
        "BedBlock" | "StrawBedBlock" => {
            let f = facing(s);
            let foot = prop_value(s, "part") == Some("foot");
            let towards = if foot { f } else { f.opposite() };
            if d != towards {
                return Some(s);
            }
            if block_of(n) == block_of(s) && prop_value(n, "part") != prop_value(s, "part") {
                // neighbourState.is(this)
                with_prop(s, "occupied", prop_value(n, "occupied").unwrap_or("false"))
            } else {
                air
            }
        }
        "ChestBlock" | "TrappedChestBlock" => chest_update(l, s, p, d, n, |x| block_of(x) == block_of(s)),
        "CopperChestBlock" | "WeatheringCopperChestBlock" => {
            let copper = |x: u16| in_tag(x, tag("copper_chests")) && has_prop(x, "type");
            let st = chest_update(l, s, p, d, n, copper);
            if copper(n) && prop_value(st, "type") != Some("single") && chest_connected(st) == d {
                super::state::with_properties_of(default_state(block_name(n)), st)
            } else {
                st
            }
        }
        "LadderBlock" => {
            if d.opposite() == facing(s) && !facts().sturdy(l.get(p.rel(facing(s).opposite())), facing(s)) {
                return Some(air);
            }
            water_tick(l, p, s);
            s
        }
        "LanternBlock" | "WeatheringLanternBlock" => {
            water_tick(l, p, s);
            let conn = if prop_bool(s, "hanging") { Dir::Down } else { Dir::Up };
            // canSurvive: canSupportCenter(pos.relative(-conn), conn)
            let support = conn.opposite();
            if conn.opposite() == d && !facts().sturdy_center(l.get(p.rel(support)), support.opposite()) { air } else { s }
        }
        "TorchBlock" | "RedstoneTorchBlock" | "BaseTorchBlock" => {
            if d == Dir::Down && !facts().sturdy_center(l.get(p.below()), Dir::Up) {
                air
            } else {
                s
            }
        }
        "WallTorchBlock" | "RedstoneWallTorchBlock" => {
            if d.opposite() == facing(s) && !wall_torch_survives(l, p, facing(s)) {
                air
            } else {
                s
            }
        }
        "GrindstoneBlock" => s, // canSurvive is always true
        "ButtonBlock" | "LeverBlock" => {
            let c = face_connected(s);
            if c.opposite() == d && !can_attach(l, p, c.opposite()) { air } else { s }
        }
        "PressurePlateBlock" | "WeightedPressurePlateBlock" => {
            let below = l.get(p.below());
            let ok = facts().sturdy_rigid(below, Dir::Up) || facts().sturdy_center(below, Dir::Up);
            if d == Dir::Down && !ok { air } else { s }
        }
        "WallSignBlock" | "WallBannerBlock" => {
            if d.opposite() == facing(s) && !is_solid(l.get(p.rel(facing(s).opposite()))) {
                return Some(air);
            }
            water_tick(l, p, s);
            s
        }
        "StandingSignBlock" | "BannerBlock" => {
            if d == Dir::Down && !is_solid(l.get(p.below())) {
                return Some(air);
            }
            water_tick(l, p, s);
            s
        }
        "CeilingHangingSignBlock" => {
            if d == Dir::Up && !facts().sturdy_center(l.get(p.above()), Dir::Down) {
                return Some(air);
            }
            water_tick(l, p, s);
            s
        }
        "WallHangingSignBlock" => {
            let f = facing(s);
            // canAttachTo: another wall hanging sign on the same axis, or a full sturdy face
            let attach = |side: Dir| {
                let a = l.get(p.rel(side));
                if in_tag(a, tag("wall_hanging_signs")) { facing(a).axis() == f.axis() } else { facts().sturdy(a, side.opposite()) }
            };
            if d.axis() == f.clockwise().axis() && !(attach(f.clockwise()) || attach(f.counter_clockwise())) {
                return Some(air);
            }
            water_tick(l, p, s);
            s
        }
        "TripWireHookBlock" => {
            let f = facing(s);
            let ok = f.is_horizontal() && facts().sturdy(l.get(p.rel(f.opposite())), f);
            if d.opposite() == f && !ok { air } else { s }
        }
        "TripWireBlock" => {
            if !d.is_horizontal() {
                return Some(s);
            }
            let c = if block_name(n) == "tripwire_hook" { facing(n) == d.opposite() } else { block_of(n) == block_of(s) };
            with_prop(s, d.name(), b(c))
        }
        "BellBlock" => {
            let attach = prop_value(s, "attachment").unwrap_or("floor");
            let connected = match attach {
                "floor" => Dir::Up,
                "ceiling" => Dir::Down,
                _ => facing(s).opposite(),
            }
            .opposite();
            let survives = if connected == Dir::Up { facts().sturdy_center(l.get(p.above()), Dir::Down) } else { can_attach(l, p, connected) };
            if connected == d && !survives && attach != "double_wall" {
                return Some(air);
            }
            if d.axis() == facing(s).axis() {
                if attach == "double_wall" && !facts().sturdy(n, d) {
                    return Some(with_prop(with_prop(s, "attachment", "single_wall"), "facing", d.opposite().name()));
                }
                if attach == "single_wall" && connected.opposite() == d && facts().sturdy(n, facing(s)) {
                    return Some(with_prop(s, "attachment", "double_wall"));
                }
            }
            s
        }
        "CampfireBlock" => {
            water_tick(l, p, s);
            if d == Dir::Down { with_prop(s, "signal_fire", b(block_name(n) == "hay_block")) } else { s }
        }
        "FarmlandBlock" => {
            if d == Dir::Up {
                let above = l.get(p.above());
                if is_solid(above) && !in_tag(above, tag("maintains_farmland")) {
                    l.schedule_block_tick(p, s, 1);
                }
            }
            s
        }
        "PathBlock" => {
            if d == Dir::Up {
                let above = l.get(p.above());
                if is_solid(above) && !is_gate(above) {
                    l.schedule_block_tick(p, s, 1);
                }
            }
            s
        }
        "FallingBlock" | "ColoredFallingBlock" | "SandBlock" | "AnvilBlock" => {
            l.schedule_block_tick(p, s, 2);
            s
        }
        "DragonEggBlock" => {
            l.schedule_block_tick(p, s, 5);
            s
        }
        "ConcretePowderBlock" => {
            // touchesLiquid: water on any side but below whose face towards us is not sturdy
            let wet = [Dir::Up, Dir::North, Dir::South, Dir::West, Dir::East].into_iter().any(|x| {
                let n = l.get(p.rel(x));
                facts().fluid(n).is_water() && !facts().sturdy(n, x.opposite())
            });
            if wet {
                return Some(default_state(block_name(s).trim_end_matches("_powder")));
            }
            l.schedule_block_tick(p, s, 2);
            s
        }
        "BrushableBlock" => {
            l.schedule_block_tick(p, s, 2);
            s
        }
        "RepeaterBlock" => {
            if d == Dir::Down && !facts().sturdy_rigid(n, Dir::Up) {
                air
            } else if d.axis() != facing(s).axis() {
                with_prop(s, "locked", b(repeater_locked(l, p, s)))
            } else {
                s
            }
        }
        "ComparatorBlock" => {
            if d == Dir::Down && !facts().sturdy_rigid(n, Dir::Up) {
                air
            } else {
                s
            }
        }
        "RedstoneWireBlock" => match d {
            Dir::Down => {
                if wire_survives_on(n) {
                    s
                } else {
                    air
                }
            }
            Dir::Up => wire_connection_state(l, s, p),
            _ => {
                let side = wire_side(l, p, d, !conductor(l.get(p.above())));
                let cross = Dir::HORIZONTAL.iter().all(|&x| wire_on(s, x));
                if (side != "none") == wire_on(s, d) && !cross {
                    with_prop(s, d.name(), side)
                } else {
                    let mut c = with_prop(default_state("redstone_wire"), "power", prop_value(s, "power").unwrap_or("0"));
                    for x in Dir::HORIZONTAL {
                        c = with_prop(c, x.name(), "side");
                    }
                    c = with_prop(c, d.name(), side);
                    wire_connection_state(l, c, p)
                }
            }
        },
        "AttachedStemBlock" => {
            let fruit = if block_name(s) == "attached_melon_stem" { "melon" } else { "pumpkin" };
            if block_name(n) != fruit && d == facing(s) {
                let stem = if fruit == "melon" { "melon_stem" } else { "pumpkin_stem" };
                with_prop(default_state(stem), "age", "7")
            } else if !super::survive::can_survive(l, p, s) {
                air
            } else {
                s
            }
        }
        "FireBlock" => {
            if fire_survives(l, p) {
                let f = fire_state(l, p);
                if block_of(f) == block_of(s) { with_prop(f, "age", prop_value(s, "age").unwrap_or("0")) } else { f }
            } else {
                air
            }
        }
        "SoulFireBlock" => {
            if in_tag(l.get(p.below()), tag("soul_fire_base_blocks")) {
                default_state("soul_fire")
            } else {
                air
            }
        }
        "PistonHeadBlock" => {
            if d.opposite() == facing(s) && !piston_head_survives(l, p, s) { air } else { s }
        }
        "HangingMossBlock" => {
            let above = l.get(p.above());
            if !(super::basic::can_attach_to(l, p, Dir::Up) || block_of(above) == block_of(s)) {
                l.schedule_block_tick(p, s, 1);
            }
            let below = l.get(p.below());
            with_prop(s, "tip", b(block_of(below) != block_of(s)))
        }
        "PointedDripstoneBlock" | "SulfurSpikeBlock" | "IcicleBlock" => {
            // SpeleothemBlock.updateShape
            water_tick(l, p, s);
            if !matches!(d, Dir::Up | Dir::Down) {
                return Some(s);
            }
            let tip = tip_dir(s);
            // (Another kind of block that asks for its tick: into `asks_for_ticks`.)
            if tip == Dir::Down && l.has_block_tick(p, block_of(s)) {
                return Some(s);
            }
            if d == tip.opposite() && !speleothem_survives(l, p, s) {
                l.schedule_block_tick(p, s, if tip == Dir::Down { 2 } else { 1 });
                s
            } else {
                let merge = prop_value(s, "thickness") == Some("tip_merge");
                with_prop(s, "thickness", speleothem_thickness(l, p, s, tip, merge))
            }
        }
        _ => return None,
    })
}
