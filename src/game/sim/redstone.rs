//! Redstone components, ported from vanilla 26.4.1 (`RedstoneWireBlock` with
//! `DefaultRedstoneWireEvaluator`, `DiodeBlock`, `RepeaterBlock`, `ComparatorBlock`,
//! `RedstoneTorchBlock`, levers, buttons, pressure plates, lamps, observers, note blocks,
//! doors and the other blocks redstone powers). Each function names the vanilla method it
//! follows; the order of reads, writes and updates is kept, because contraptions depend on it.

use super::ties::{ALONE, FIRST};
use super::update::*;
use super::*;
use crate::data::behavior::{self, Support};
use crate::game::kind::{self, Kind};

/// Vanilla `TickPriority` values.
pub mod prio {
    pub const EXTREMELY_HIGH: i8 = -3;
    pub const VERY_HIGH: i8 = -2;
    pub const HIGH: i8 = -1;
    pub const NORMAL: i8 = 0;
}

/// `RedstoneSide`: up, side, none (the order of the wire's side property values).
const SIDE_UP: usize = 0;
const SIDE_SIDE: usize = 1;
pub(super) const SIDE_NONE: usize = 2;

const DIR_PROP: [&str; 6] = ["", "", "north", "south", "west", "east"];

#[inline]
pub(super) fn wire_side(state: u16, d: u8) -> usize {
    kind::wire_side(state, d).unwrap_or(SIDE_NONE)
}

#[inline]
pub(super) fn wire_connected(state: u16, d: u8) -> bool {
    wire_side(state, d) != SIDE_NONE
}

#[inline]
fn with_side(state: u16, d: u8, side: usize) -> u16 {
    kind::set(state, DIR_PROP[d as usize], side)
}

#[inline]
fn power(state: u16) -> i32 {
    kind::power(state)
}

#[inline]
fn powered(state: u16) -> bool {
    kind::powered(state)
}

#[inline]
fn facing(state: u16) -> u8 {
    kind::facing(state).unwrap_or(NORTH)
}

/// The type of a block's container if comparators read how full it is and no more.
fn plain_container(state: u16) -> Option<&'static str> {
    static OF: std::sync::OnceLock<Vec<Option<&'static str>>> = std::sync::OnceLock::new();
    OF.get_or_init(|| {
        let plain = |ty: &&str| {
            crate::data::block_entities::plugin_container(ty)
                || matches!(*ty, "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" | "hopper" | "furnace" | "blast_furnace" | "smoker" | "brewing_stand")
        };
        registry().blocks.iter().map(|b| crate::data::block_entities::of_block(b.name).filter(plain)).collect()
    })[kind::block(state) as usize]
}

fn is_cross(state: u16) -> bool {
    HORIZONTAL.iter().all(|&d| wire_connected(state, d))
}

fn is_dot(state: u16) -> bool {
    HORIZONTAL.iter().all(|&d| !wire_connected(state, d))
}

fn wire_default() -> u16 {
    static WIRE: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *WIRE.get_or_init(|| registry().block("redstone_wire").map_or(0, |b| b.default))
}

/// The wire's block number.
pub(super) fn wire_block() -> u16 {
    kind::block(wire_default())
}

fn wire_cross() -> u16 {
    let mut s = wire_default();
    for d in HORIZONTAL {
        s = with_side(s, d, SIDE_SIDE);
    }
    s
}

/// `FaceAttachedHorizontalDirectionalBlock.getConnectedDirection`: the side the block hangs
/// from, seen from the block (floor: down... no: vanilla returns UP for floor, DOWN for ceiling).
fn attached_dir(state: u16) -> u8 {
    match kind::value(state, "face") {
        Some("ceiling") => DOWN,
        Some("floor") => UP,
        _ => facing(state),
    }
}

pub(super) fn is_diode(state: u16) -> bool {
    matches!(kind::of(state), Kind::Repeater | Kind::Comparator)
}

/// Vanilla `Mth.lerpDiscrete(t, 0, 15)`, how containers turn fullness into a signal.
fn lerp_discrete(t: f32) -> i32 {
    (t * 14.0).floor() as i32 + if t > 0.0 { 1 } else { 0 }
}

/// A sound name built at run time, kept for the life of the server (a few dozen at most).
fn intern(s: &str) -> &'static str {
    static SET: std::sync::OnceLock<parking_lot::Mutex<HashSet<&'static str>>> = std::sync::OnceLock::new();
    let mut set = SET.get_or_init(Default::default).lock();
    if let Some(&v) = set.get(s) {
        return v;
    }
    let v: &'static str = Box::leak(s.to_string().into_boxed_str());
    set.insert(v);
    v
}

/// The order a Java `HashSet<BlockPos>` holding these positions iterates in (16 buckets).
pub fn java_hash_order(ps: &mut Vec<P>) {
    let bucket = |p: &P| {
        let h = (p[1].wrapping_add(p[2].wrapping_mul(31))).wrapping_mul(31).wrapping_add(p[0]);
        let h = h ^ ((h as u32) >> 16) as i32;
        (h & 15) as usize
    };
    // Stable: positions in the same bucket keep their insertion order.
    ps.sort_by_key(bucket);
}

/// Who is in a block that feels it (`Sim::entity_inside_block`).
#[derive(Clone, Copy)]
pub(super) enum By<'a> {
    /// A player, or something in this level.
    Entity(i32),
    /// A projectile, which is not in the level's list while it flies.
    Shot(&'a mob::Mob),
}

impl Sim {
    // ======================================================================
    // Signals (vanilla SignalGetter and each block's getSignal/getDirectSignal)
    // ======================================================================

    /// Whether a block gives redstone by a plugin's word alone: it is a plugin's own, and no
    /// pressure plate, detector rail, button or lever, which give it as vanilla's do.
    fn by_plugin(state: u16) -> bool {
        registry().is_custom(state)
            && !matches!(kind::of(state), Kind::PressurePlate | Kind::WeightedPlate | Kind::DetectorRail | Kind::Button | Kind::Lever)
    }

    /// `isSignalSource`.
    pub(super) fn is_signal_source(&self, state: u16) -> bool {
        if kind::of(state) == Kind::Wire {
            return !self.eng.no_wire_signal;
        }
        if Self::by_plugin(state) {
            // A plugin block its plugin said gives off redstone (sim/plugins.rs).
            return Sim::plugin_emits(state);
        }
        behavior::signal_source(state)
    }

    /// `ownSignal` / `getOwnSignal`.
    pub(super) fn own_signal(&self, state: u16, p: P) -> i32 {
        match kind::of(state) {
            Kind::Wire | Kind::WeightedPlate | Kind::Target | Kind::DaylightDetector | Kind::SculkSensor => power(state),
            Kind::RedTorch | Kind::RedWallTorch => {
                if kind::lit(state) {
                    15
                } else {
                    0
                }
            }
            Kind::Repeater => {
                if powered(state) {
                    15
                } else {
                    0
                }
            }
            Kind::Comparator => {
                if powered(state) {
                    self.comparator_output(p)
                } else {
                    0
                }
            }
            Kind::RedstoneBlock => 15,
            Kind::Lever | Kind::Button | Kind::PressurePlate | Kind::Observer | Kind::TripwireHook | Kind::DetectorRail | Kind::Lectern | Kind::LightningRod => {
                if powered(state) {
                    15
                } else {
                    0
                }
            }
            Kind::TrappedChest => self.helper.as_ref().map_or(&self.openers, |h| &h.ground.openers).get(&p).map_or(0, |&n| (n as i32).clamp(0, 15)),
            Kind::Jukebox if self.beyond_thought() => 0,
            Kind::Jukebox => self.jukebox_signal(p),
            Kind::Other => self.test_block_signal(state, p),
            _ => 0,
        }
    }

    /// `BlockState.getSignal(level, pos, direction)`: `dir` points from the asking block
    /// to this one.
    pub(super) fn signal(&self, state: u16, p: P, dir: u8) -> i32 {
        if Self::by_plugin(state) && !self.beyond_thought() {
            // What its plugin makes a plugin block give (sim/plugins.rs).
            return self.plugin_signal(p, dir);
        }
        match kind::of(state) {
            Kind::Wire => {
                if self.eng.no_wire_signal || dir == DOWN {
                    return 0;
                }
                let pw = power(state);
                if pw == 0 {
                    return 0;
                }
                if dir != UP && !wire_connected(self.wire_connection_state(state, p), opposite(dir)) {
                    0
                } else {
                    pw
                }
            }
            Kind::RedTorch => {
                if dir != UP {
                    self.own_signal(state, p)
                } else {
                    0
                }
            }
            Kind::RedWallTorch => {
                if facing(state) != dir {
                    self.own_signal(state, p)
                } else {
                    0
                }
            }
            Kind::Repeater | Kind::Comparator | Kind::Observer => {
                if facing(state) == dir {
                    self.own_signal(state, p)
                } else {
                    0
                }
            }
            Kind::Air => 0,
            // `CalibratedSculkSensorBlock.getSignal`: nothing out of the side its comparison
            // signal comes in at.
            Kind::SculkSensor if kind::value(state, "facing").is_some() => {
                if kind::value(state, "facing").and_then(place::dir_by_name) != Some(dir) {
                    self.own_signal(state, p)
                } else {
                    0
                }
            }
            Kind::Other => self.test_block_signal(state, p),
            _ => self.own_signal(state, p),
        }
    }

    /// `BlockState.getDirectSignal`: strong power into the block in direction `-dir`.
    pub(super) fn direct_signal(&self, state: u16, p: P, dir: u8) -> i32 {
        if Self::by_plugin(state) && !self.beyond_thought() {
            // What a plugin block gives from one side is strong, as a repeater's output.
            return self.plugin_side_signal(p, dir);
        }
        match kind::of(state) {
            Kind::Wire => {
                if self.eng.no_wire_signal {
                    0
                } else {
                    self.signal(state, p, dir)
                }
            }
            Kind::RedTorch | Kind::RedWallTorch => {
                if dir == DOWN {
                    self.signal(state, p, dir)
                } else {
                    0
                }
            }
            Kind::Repeater | Kind::Comparator | Kind::Observer => self.signal(state, p, dir),
            Kind::Lever | Kind::Button => {
                if powered(state) && attached_dir(state) == dir {
                    15
                } else {
                    0
                }
            }
            Kind::PressurePlate | Kind::WeightedPlate | Kind::TrappedChest | Kind::SculkSensor => {
                if dir == UP {
                    self.signal(state, p, dir)
                } else {
                    0
                }
            }
            Kind::TripwireHook | Kind::LightningRod => {
                if powered(state) && facing(state) == dir {
                    15
                } else {
                    0
                }
            }
            Kind::DetectorRail | Kind::Lectern => {
                if powered(state) && dir == UP {
                    15
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// `SignalGetter.getSignal(pos, direction)`: weak power, plus strong power through a
    /// conductor.
    pub(super) fn get_signal(&self, p: P, dir: u8) -> i32 {
        let state = self.bs(p);
        let s = self.signal(state, p, dir);
        if conductor(self.carrier(p)) {
            s.max(self.direct_signal_to(p))
        } else {
            s
        }
    }

    #[inline]
    pub(super) fn has_signal(&self, p: P, dir: u8) -> bool {
        self.get_signal(p, dir) > 0
    }

    /// `getDirectSignalTo`: strong power reaching a block, in direction order.
    pub(super) fn direct_signal_to(&self, p: P) -> i32 {
        let mut r = 0;
        for d in ALL_DIRS {
            let q = rel(p, d);
            r = r.max(self.direct_signal(self.bs(q), q, d));
            if r >= 15 {
                return r;
            }
        }
        r
    }

    /// `hasNeighborSignal`.
    pub(super) fn has_neighbor_signal(&self, p: P) -> bool {
        ALL_DIRS.iter().any(|&d| self.get_signal(rel(p, d), d) > 0)
    }

    /// `getBestNeighborSignal`.
    pub(super) fn best_neighbor_signal(&self, p: P) -> i32 {
        let mut best = 0;
        for d in ALL_DIRS {
            let s = self.get_signal(rel(p, d), d);
            if s >= 15 {
                return 15;
            }
            best = best.max(s);
        }
        best
    }

    /// `getControlInputSignal`: what reaches a diode's side.
    fn control_input_signal(&self, p: P, dir: u8, only_diodes: bool) -> i32 {
        let s = self.bs(p);
        if only_diodes {
            return if is_diode(s) { self.direct_signal(s, p, dir) } else { 0 };
        }
        match kind::of(s) {
            Kind::RedstoneBlock => 15,
            Kind::Wire => power(s),
            _ => {
                if self.is_signal_source(s) {
                    self.direct_signal(s, p, dir)
                } else {
                    0
                }
            }
        }
    }

    /// `getAnalogOutputSignal` for a comparator that faces `d`: a shelf is only read from
    /// behind, every other block from any side.
    fn analog_signal_towards(&mut self, state: u16, p: P, d: u8) -> i32 {
        if kind::of(state) == Kind::Shelf { self.shelf_comparator(state, p, d) } else { self.analog_signal(state, p) }
    }

    /// `getAnalogOutputSignal`: what a comparator reads from a block.
    pub(super) fn analog_signal(&mut self, state: u16, p: P) -> i32 {
        let r = registry();
        let name = r.block_of(state).name;
        let int = |k: &str| kind::get_int(state, k);
        let kept = r.info(state).has(flag::BLOCK_ENTITY) && !matches!(kind::of(state), Kind::Comparator | Kind::Crafter) && plain_container(state).is_none();
        if (kept || kind::of(state) == Kind::DetectorRail) && self.beyond_thought() {
            return 0;
        }
        match kind::of(state) {
            Kind::Comparator => return 0,
            Kind::CopperBulb => return if kind::lit(state) { 15 } else { 0 },
            Kind::Crafter => return self.crafter_signal(p),
            Kind::SculkSensor => return self.sensor_analog_signal(state, p),
            Kind::Jukebox => return self.jukebox_comparator(p),
            Kind::Lectern => return self.lectern_comparator(state, p),
            Kind::DetectorRail => return if powered(state) { self.detector_signal(p) } else { 0 },
            _ => {}
        }
        if let Some(ty) = plain_container(state) {
            return self.container_signal(state, p, ty);
        }
        match name {
            "water_cauldron" | "powder_snow_cauldron" => return int("level"),
            "lava_cauldron" => return 3,
            "cake" => return (7 - int("bites")) * 2,
            "composter" => return int("level"),
            "end_portal_frame" => return if kind::get_bool(state, "eye") { 15 } else { 0 },
            "respawn_anchor" => return ((int("charges") as f32 / 4.0) * 15.0).floor() as i32,
            "beehive" | "bee_nest" => return int("honey_level"),
            "creaking_heart" => return self.creaking_heart_signal(state, p),
            n if n.ends_with("candle_cake") => return 14,
            n if n.ends_with("copper_golem_statue") => return super::copper_golem::statue_signal(state),
            _ => {}
        }
        if let Some(ty) = crate::data::block_entities::of_block(name) {
            if ty == "command_block" {
                return self.command_block_signal(p);
            }
            if ty == "chiseled_bookshelf" {
                return self.bookshelf_comparator(p);
            }
            if ty == "decorated_pot" {
                // One slot: how full its stack is.
                return self.pot_item(p).map_or(0, |s| lerp_discrete(s.count as f32 / s.max_stack().min(99) as f32));
            }
        }
        0
    }

    /// `AbstractContainerMenu.getRedstoneSignalFromContainer`: how full a container is, both
    /// halves of a double chest together.
    fn container_signal(&self, state: u16, p: P, ty: &'static str) -> i32 {
        let mut other = None;
        if ty == "chest" || ty == "trapped_chest" {
            other = super::hopper::double_chest_partner(&self.world, p, state);
        }
        let right = registry().prop(state, "type") == Some("right");
        let mut sum = 0.0f32;
        let mut size = 0usize;
        // (The right half first: in floats the order counts.)
        for c in if right { [Some(p), other] } else { [other, Some(p)] }.into_iter().flatten() {
            let items = self.container_items(c, ty);
            size += items.len();
            for s in items.iter().filter(|s| !s.is_empty()) {
                sum += s.count as f32 / (s.max_stack().min(64) as f32);
            }
        }
        if size == 0 { 0 } else { lerp_discrete(sum / size as f32) }
    }

    /// A container's items, live or as saved.
    fn container_items(&self, p: P, ty: &str) -> std::borrow::Cow<'_, [item::ItemStack]> {
        if let Some(c) = self.containers_now().get(&p) {
            return (&c.items[..]).into();
        }
        let be = crate::world::over::aside(|| self.world.block_entity(p[0], p[1], p[2]));
        super::super::container::read_items(be.as_ref().and_then(|b| b.list("Items")), super::super::container::size_of(ty)).into()
    }

    /// `CrafterBlockEntity.getRedstoneSignal`: filled or disabled slots.
    fn crafter_signal(&self, p: P) -> i32 {
        let items = self.container_items(p, "crafter");
        let disabled = match self.containers_now().get(&p).and_then(|c| c.machine.as_ref()) {
            Some(super::super::machine::Machine::Crafter(c)) => c.disabled,
            _ => {
                let be = crate::world::over::aside(|| self.world.block_entity(p[0], p[1], p[2]));
                let mut d = [false; 9];
                if let Some(crate::nbt::Tag::IntArray(a)) = be.as_ref().and_then(|b| b.get("disabled_slots")) {
                    for &i in a {
                        if (0..9).contains(&i) {
                            d[i as usize] = true;
                        }
                    }
                }
                d
            }
        };
        (0..9).filter(|&i| disabled[i] || items.get(i).is_some_and(|s| !s.is_empty())).count() as i32
    }

    // ======================================================================
    // Behaviour dispatch from the update engine
    // ======================================================================

    pub(super) fn redstone_neighbor_changed(&mut self, k: Kind, state: u16, p: P, block: u16, way: Way, moved: bool) {
        match k {
            Kind::Rail | Kind::PoweredRail | Kind::DetectorRail => self.rail_neighbor_changed(state, p, block, moved),
            // (With the experiment one wire works out the others: they need no telling.)
            Kind::Wire if self.redstone_experiment() && block == kind::block(state) => {}
            Kind::Wire if !self.redstone_experiment() && self.dust_hears(p, state) => {}
            Kind::Wire => {
                if self.wire_can_survive(p) {
                    self.wire_update_power(p, state, way, false);
                } else {
                    self.drop_block_resources(state, p);
                    self.remove_block(p, false);
                }
            }
            Kind::RedTorch | Kind::RedWallTorch => {
                if kind::lit(state) == self.torch_input(state, p) && !self.will_tick_this_tick(p, kind::block(state)) {
                    self.schedule_block(p, kind::block(state), 2, prio::NORMAL);
                }
            }
            Kind::Repeater | Kind::Comparator => {
                if kind::block(self.bs(p)) != kind::block(state) {
                    return;
                }
                if self.diode_can_survive(p) {
                    self.diode_check_tick(state, p);
                } else {
                    self.drop_block_resources(state, p);
                    self.remove_block(p, false);
                    for d in ALL_DIRS {
                        self.update_neighbors_at(rel(p, d), kind::block(state));
                    }
                }
            }
            Kind::Lamp => {
                let lit = kind::lit(state);
                if lit != self.has_neighbor_signal(p) {
                    if lit {
                        self.schedule_block(p, kind::block(state), 4, prio::NORMAL);
                    } else {
                        self.set_block_flags(p, kind::set_bool(state, "lit", true), fl::CLIENTS);
                    }
                }
            }
            Kind::NoteBlock => {
                let signal = self.has_neighbor_signal(p);
                if signal != powered(state) {
                    if signal {
                        self.play_note(state, p);
                    }
                    // (A plugin that heard of it may have put something else there.)
                    if self.bs(p) != state {
                        return;
                    }
                    self.set_and_update(p, kind::set_bool(state, "powered", signal));
                }
            }
            Kind::Door => {
                let other = rel(p, if kind::value(state, "half") == Some("lower") { UP } else { DOWN });
                let signal = self.has_neighbor_signal(p) || self.has_neighbor_signal(other);
                if block != kind::block(state) && signal != powered(state) {
                    if signal != kind::get_bool(state, "open") {
                        self.door_sound(state, p, signal);
                        self.game_event_at(open_event(signal), p, GameCtx::NONE);
                    }
                    let s = kind::set_bool(kind::set_bool(state, "powered", signal), "open", signal);
                    self.set_block_flags(p, s, fl::CLIENTS);
                }
            }
            Kind::TrapDoor => {
                let signal = self.has_neighbor_signal(p);
                if signal != powered(state) {
                    let mut s = state;
                    if kind::get_bool(s, "open") != signal {
                        s = kind::set_bool(s, "open", signal);
                        self.trapdoor_sound(state, p, signal);
                        self.game_event_at(open_event(signal), p, GameCtx::NONE);
                    }
                    self.set_block_flags(p, kind::set_bool(s, "powered", signal), fl::CLIENTS);
                    if kind::get_bool(s, "waterlogged") {
                        self.schedule_fluid(p, behavior::WATER, 5);
                    }
                }
            }
            Kind::FenceGate => {
                let signal = self.has_neighbor_signal(p);
                if powered(state) != signal {
                    let s = kind::set_bool(kind::set_bool(state, "powered", signal), "open", signal);
                    self.set_block_flags(p, s, fl::CLIENTS);
                    if kind::get_bool(state, "open") != signal {
                        self.gate_sound(state, p, signal);
                        self.game_event_at(open_event(signal), p, GameCtx::NONE);
                    }
                }
            }
            Kind::CopperBulb => self.bulb_check_and_flip(state, p),
            Kind::Bell => {
                let signal = self.has_neighbor_signal(p);
                if signal != powered(state) {
                    if signal {
                        self.ring_bell(state, p);
                    }
                    if self.bs(p) != state {
                        return;
                    }
                    self.set_and_update(p, kind::set_bool(state, "powered", signal));
                }
            }
            Kind::Hopper => self.hopper_check_powered(state, p),
            Kind::Jukebox => self.jukebox_neighbor_changed(state, p),
            Kind::Shelf => self.shelf_neighbor_changed(state, p),
            Kind::Dispenser | Kind::Dropper => {
                let trigger = self.has_neighbor_signal(p) || self.has_neighbor_signal(rel(p, UP));
                let triggered = kind::get_bool(state, "triggered");
                if trigger && !triggered {
                    self.schedule_block(p, kind::block(state), 4, prio::NORMAL);
                    self.set_block_flags(p, kind::set_bool(state, "triggered", true), fl::CLIENTS);
                } else if !trigger && triggered {
                    self.set_block_flags(p, kind::set_bool(state, "triggered", false), fl::CLIENTS);
                }
            }
            Kind::Crafter => {
                let trigger = self.has_neighbor_signal(p);
                let triggered = kind::get_bool(state, "triggered");
                if trigger && !triggered {
                    self.schedule_block(p, kind::block(state), 4, prio::NORMAL);
                    self.set_block_flags(p, kind::set_bool(state, "triggered", true), fl::CLIENTS);
                    self.crafter_set_triggered(p, true);
                } else if !trigger && triggered {
                    self.set_block_flags(p, kind::set_bool(kind::set_bool(state, "triggered", false), "crafting", false), fl::CLIENTS);
                    self.crafter_set_triggered(p, false);
                }
            }
            Kind::Tnt => {
                if self.has_neighbor_signal(p) && self.prime_tnt(p, None) {
                    self.remove_block(p, false);
                }
            }
            Kind::Piston | Kind::PistonHead => self.piston_neighbor_changed(k, state, p, block, way),
            _ => {}
        }
    }

    pub(super) fn redstone_update_shape(&mut self, k: Kind, state: u16, p: P, dir: u8, npos: P, nstate: u16) -> u16 {
        let air = || crate::data::generated::AIR;
        // Most ask the level what is there now (`canSurvive`), repeaters and wires go by what they
        // were told (`canSurviveOn`). A piston whose arm comes back answers as a piston.
        let told = if kind::of(nstate) == Kind::MovingPiston { self.sup(npos) } else { nstate };
        match k {
            Kind::Wire => self.wire_update_shape(state, p, dir, told),
            Kind::RedTorch => {
                if dir == DOWN && !behavior::sturdy(self.sup(npos), UP, Support::Center) {
                    air()
                } else {
                    state
                }
            }
            Kind::RedWallTorch => {
                if opposite(dir) == facing(state) && !sturdy(self.sup(npos), facing(state)) {
                    air()
                } else {
                    state
                }
            }
            Kind::Repeater => {
                if dir == DOWN && !behavior::sturdy(told, UP, Support::Rigid) {
                    air()
                } else if axis(dir) != axis(facing(state)) {
                    kind::set_bool(state, "locked", self.repeater_locked(state, p))
                } else {
                    state
                }
            }
            Kind::Comparator => {
                if dir == DOWN && !behavior::sturdy(told, UP, Support::Rigid) {
                    air()
                } else {
                    state
                }
            }
            Kind::Lever | Kind::Button => {
                let att = attached_dir(state);
                if opposite(att) == dir && !sturdy(self.sup(npos), att) {
                    air()
                } else {
                    state
                }
            }
            Kind::PressurePlate | Kind::WeightedPlate => {
                let below = self.sup(npos);
                if dir == DOWN && !(behavior::sturdy(below, UP, Support::Rigid) || behavior::sturdy(below, UP, Support::Center)) {
                    air()
                } else {
                    state
                }
            }
            Kind::Observer => {
                if facing(state) == dir && !powered(state) && !self.has_block_tick(p, kind::block(state)) {
                    self.schedule_block(p, kind::block(state), 2, prio::NORMAL);
                }
                state
            }
            Kind::NoteBlock => {
                if axis(dir) == 0 {
                    self.note_instrument(state, p)
                } else {
                    state
                }
            }
            Kind::Door => self.door_update_shape(state, dir, npos, nstate),
            Kind::PistonHead => self.head_update_shape(state, p, dir),
            // Rails only reschedule their water (above); they come off in neighborChanged.
            Kind::Rail | Kind::PoweredRail | Kind::DetectorRail => state,
            Kind::TripwireHook => self.hook_update_shape(state, dir, self.sup(npos)),
            Kind::Tripwire => {
                if dir >= 2 {
                    kind::set_bool(state, place::DIR_NAMES[dir as usize], super::tripwire::wire_connects(nstate, dir))
                } else {
                    state
                }
            }
            Kind::Piston | Kind::MovingPiston => state,
            Kind::Jukebox => self.jukebox_shape(state, p),
            Kind::Bell => place::bell_shape(&self.world, p, state, dir, nstate),
            _ => {
                place::shape_from(&self.world, p, state, dir, nstate)
            }
        }
    }

    pub(super) fn redstone_on_place(&mut self, k: Kind, state: u16, p: P, old: u16, moved: bool) {
        let new_block = kind::block(old) != kind::block(state);
        match k {
            Kind::Rail | Kind::PoweredRail | Kind::DetectorRail => self.rail_on_place(state, p, old, moved),
            Kind::Tripwire => self.wire_on_place(state, p, old),
            Kind::Wire => {
                if new_block {
                    self.wire_update_power(p, state, None, true);
                    for d in VERTICAL {
                        self.update_neighbors_at(rel(p, d), kind::block(state));
                    }
                    self.wire_update_neighbors_of_wires(p);
                }
            }
            Kind::RedTorch | Kind::RedWallTorch => self.torch_notify(state, p),
            Kind::Repeater | Kind::Comparator => self.diode_update_front(state, p),
            Kind::Observer => {
                if new_block && powered(state) && !self.has_block_tick(p, kind::block(state)) {
                    let s = kind::set_bool(state, "powered", false);
                    self.set_block_flags(p, s, fl::CLIENTS | fl::KNOWN_SHAPE);
                    self.diode_update_front(s, p);
                }
            }
            Kind::CopperBulb => {
                if new_block {
                    self.bulb_check_and_flip(state, p);
                }
            }
            Kind::Hopper => {
                if new_block {
                    self.hopper_check_powered(state, p);
                }
            }
            Kind::Target => {
                if new_block && power(state) > 0 && !self.has_block_tick(p, kind::block(state)) {
                    self.set_block_flags(p, kind::set_int(state, "power", 0), fl::CLIENTS | fl::KNOWN_SHAPE);
                }
            }
            Kind::Tnt => {
                if new_block && self.has_neighbor_signal(p) && self.prime_tnt(p, None) {
                    self.remove_block(p, false);
                }
            }
            Kind::Piston => self.piston_on_place(state, p, old),
            Kind::LightningRod => self.lightning_rod_on_place(state, p, old),
            Kind::Shelf => self.shelf_on_place(state, p, old),
            _ => {}
        }
    }

    pub(super) fn redstone_after_removal(&mut self, k: Kind, state: u16, p: P, moved: bool) {
        match k {
            Kind::Rail | Kind::PoweredRail | Kind::DetectorRail => self.rail_after_removal(state, p, moved),
            Kind::TripwireHook => self.hook_after_removal(state, p, moved),
            Kind::Tripwire => self.tripwire_after_removal(state, p, moved),
            Kind::Wire => {
                if !moved {
                    for d in ALL_DIRS {
                        self.update_neighbors_at(rel(p, d), kind::block(state));
                    }
                    self.wire_update_power(p, state, None, false);
                    self.wire_update_neighbors_of_wires(p);
                }
            }
            Kind::RedTorch | Kind::RedWallTorch => {
                if !moved {
                    self.torch_notify(state, p);
                }
            }
            Kind::Repeater | Kind::Comparator => {
                if !moved {
                    self.diode_update_front(state, p);
                }
            }
            Kind::Lever | Kind::Button => {
                if !moved && powered(state) {
                    self.attached_update(state, p);
                }
            }
            Kind::Lectern => self.lectern_after_removal(state, p),
            Kind::PressurePlate | Kind::WeightedPlate => {
                if !moved && self.plate_signal(state) > 0 {
                    self.plate_update(state, p);
                }
            }
            Kind::Observer => {
                if powered(state) && self.has_block_tick(p, kind::block(state)) {
                    self.diode_update_front(kind::set_bool(state, "powered", false), p);
                }
            }
            Kind::PistonHead => self.head_after_removal(state, p),
            Kind::LightningRod => self.lightning_rod_after_removal(state, p),
            Kind::Shelf => self.shelf_after_removal(state, p),
            _ => {}
        }
    }

    pub(super) fn redstone_tick(&mut self, k: Kind, state: u16, p: P) {
        match k {
            Kind::RedTorch | Kind::RedWallTorch => self.torch_tick(state, p),
            Kind::TrappedChest => self.lid_tick(p, state),
            Kind::Repeater => {
                if self.tie(state, p).is_none_or(|t| t & ALONE == 0) && self.repeater_locked(state, p) {
                    return;
                }
                let on = powered(state);
                let should = self.diode_input(state, p) > 0;
                if on && !should {
                    self.set_block_flags(p, kind::set_bool(state, "powered", false), fl::CLIENTS);
                } else if !on {
                    self.set_block_flags(p, kind::set_bool(state, "powered", true), fl::CLIENTS);
                    if !should {
                        self.schedule_block(p, kind::block(state), kind::get_int(state, "delay") as u32 * 2, prio::VERY_HIGH);
                    }
                }
            }
            Kind::Comparator => self.comparator_refresh(state, p),
            Kind::Lectern => self.lectern_tick(state, p),
            Kind::Lamp => {
                if kind::lit(state) && !self.has_neighbor_signal(p) {
                    self.set_block_flags(p, kind::set_bool(state, "lit", false), fl::CLIENTS);
                }
            }
            Kind::Observer => {
                if powered(state) {
                    self.set_block_flags(p, kind::set_bool(state, "powered", false), fl::CLIENTS);
                } else {
                    self.set_block_flags(p, kind::set_bool(state, "powered", true), fl::CLIENTS);
                    self.schedule_block(p, kind::block(state), 2, prio::NORMAL);
                }
                self.diode_update_front(state, p);
            }
            Kind::Button => {
                if powered(state) {
                    self.button_check_pressed(state, p);
                }
            }
            Kind::PressurePlate | Kind::WeightedPlate => {
                let s = self.plate_signal(state);
                if s > 0 {
                    self.plate_check_pressed(state, p, s, None);
                }
            }
            Kind::Target => {
                if power(state) != 0 {
                    self.set_and_update(p, kind::set_int(state, "power", 0));
                }
            }
            Kind::Dispenser | Kind::Dropper | Kind::Crafter => self.dispense_from(k, state, p),
            Kind::DetectorRail => {
                if powered(state) {
                    self.detector_check_pressed(p, state);
                }
            }
            Kind::TripwireHook => self.hook_calculate(p, state, false, true, -1, None),
            Kind::Tripwire => self.wire_tick(p),
            Kind::LightningRod => self.lightning_rod_tick(state, p),
            _ => {}
        }
    }

    // ======================================================================
    // Redstone wire
    // ======================================================================

    /// `canSurviveOn`: a sturdy top face, or a hopper.
    pub(super) fn wire_can_survive_on(state: u16) -> bool {
        sturdy(state, UP) || kind::of(state) == Kind::Hopper
    }

    fn wire_can_survive(&self, p: P) -> bool {
        Self::wire_can_survive_on(self.sup(rel(p, DOWN)))
    }

    /// `shouldRedstoneWireConnectTo`.
    fn should_connect_to(&self, state: u16, dir: Option<u8>) -> bool {
        match kind::of(state) {
            Kind::Wire => true,
            Kind::Repeater => dir.is_some_and(|d| facing(state) == d || opposite(facing(state)) == d),
            Kind::Observer => dir == Some(facing(state)),
            _ => dir.is_some() && self.is_signal_source(state),
        }
    }

    /// `getConnectingSide(level, pos, direction, canConnectUp)`.
    fn wire_connecting_side(&self, p: P, d: u8, can_up: bool) -> usize {
        let rp = rel(p, d);
        let (rs, held) = (self.bs(rp), self.sup(rp));
        if can_up {
            let placeable_above = kind::of(rs) == Kind::TrapDoor || Self::wire_can_survive_on(held);
            if placeable_above && self.should_connect_to(self.bs(rel(rp, UP)), None) {
                return if sturdy(held, opposite(d)) { SIDE_UP } else { SIDE_SIDE };
            }
        }
        if !self.should_connect_to(rs, Some(d)) && (conductor(self.carrier(rp)) || !self.should_connect_to(self.bs(rel(rp, DOWN)), None)) {
            SIDE_NONE
        } else {
            SIDE_SIDE
        }
    }

    fn wire_can_connect_up(&self, p: P) -> bool {
        !conductor(self.carrier(rel(p, UP)))
    }

    /// `getMissingConnections`.
    fn wire_missing_connections(&self, mut state: u16, p: P) -> u16 {
        let can_up = self.wire_can_connect_up(p);
        for d in HORIZONTAL {
            if !wire_connected(state, d) {
                state = with_side(state, d, self.wire_connecting_side(p, d, can_up));
            }
        }
        state
    }

    /// `getConnectionState`.
    pub(super) fn wire_connection_state(&self, state: u16, p: P) -> u16 {
        let was_dot = is_dot(state);
        let mut s = self.wire_missing_connections(kind::set_int(wire_default(), "power", power(state)), p);
        if was_dot && is_dot(s) {
            return s;
        }
        let (n, so, e, w) = (wire_connected(s, NORTH), wire_connected(s, SOUTH), wire_connected(s, EAST), wire_connected(s, WEST));
        let ns_empty = !n && !so;
        let ew_empty = !e && !w;
        if !w && ns_empty {
            s = with_side(s, WEST, SIDE_SIDE);
        }
        if !e && ns_empty {
            s = with_side(s, EAST, SIDE_SIDE);
        }
        if !n && ew_empty {
            s = with_side(s, NORTH, SIDE_SIDE);
        }
        if !so && ew_empty {
            s = with_side(s, SOUTH, SIDE_SIDE);
        }
        s
    }

    /// The state a newly placed wire takes (`getStateForPlacement`).
    pub(super) fn wire_placement_state(&self, p: P) -> u16 {
        self.wire_connection_state(wire_cross(), p)
    }

    pub(super) fn wire_update_shape(&mut self, state: u16, p: P, dir: u8, nstate: u16) -> u16 {
        if dir == DOWN {
            return if Self::wire_can_survive_on(nstate) { state } else { crate::data::generated::AIR };
        }
        if dir == UP {
            return self.wire_connection_state(state, p);
        }
        let side = self.wire_connecting_side(p, dir, self.wire_can_connect_up(p));
        if (side != SIDE_NONE) == wire_connected(state, dir) && !is_cross(state) {
            with_side(state, dir, side)
        } else {
            self.wire_connection_state(with_side(kind::set_int(wire_cross(), "power", power(state)), dir, side), p)
        }
    }

    /// `updateIndirectNeighbourShapes`: wires diagonally above and below.
    pub(super) fn wire_indirect_shapes(&mut self, state: u16, p: P, flags: u32, limit: i32) {
        let wire = kind::block(state);
        for d in HORIZONTAL {
            if wire_side(state, d) != SIDE_NONE && kind::block(self.bs(rel(p, d))) != wire {
                let down = rel(rel(p, d), DOWN);
                if kind::block(self.bs(down)) == wire {
                    let np = rel(down, opposite(d));
                    let ns = self.bs(np);
                    self.neighbor_shape_changed(opposite(d), down, np, ns, flags, limit);
                }
                let up = rel(rel(p, d), UP);
                if kind::block(self.bs(up)) == wire {
                    let np = rel(up, opposite(d));
                    let ns = self.bs(np);
                    self.neighbor_shape_changed(opposite(d), up, np, ns, flags, limit);
                }
            }
        }
    }

    /// `updatePowerStrength`, as `DefaultRedstoneWireEvaluator` has it or as the experiment
    /// does (`placed`: the wire is new).
    fn wire_update_power(&mut self, p: P, state: u16, way: Way, placed: bool) {
        if self.redstone_experiment() {
            return self.wire_update_line(p, way, placed);
        }
        let target = self.wire_target_strength(p);
        if power(state) == target {
            return;
        }
        if self.bs(p) == state {
            self.set_block_flags(p, kind::set_int(state, "power", target), fl::CLIENTS);
        }
        let mut set = Vec::with_capacity(7);
        set.push(p);
        for d in ALL_DIRS {
            set.push(rel(p, d));
        }
        java_hash_order(&mut set);
        let wire = kind::block(state);
        for q in set {
            self.update_neighbors_at(q, wire);
        }
    }

    /// `getBlockSignal`: wires stop signalling while their neighbours are asked.
    pub(super) fn wire_block_signal(&mut self, p: P) -> i32 {
        self.eng.no_wire_signal = true;
        let block = self.best_neighbor_signal(p);
        self.eng.no_wire_signal = false;
        block
    }

    fn wire_target_strength(&mut self, p: P) -> i32 {
        let block = self.wire_block_signal(p);
        if block == 15 {
            15
        } else {
            block.max(self.wire_incoming(p))
        }
    }

    /// `getIncomingWireSignal`.
    fn wire_incoming(&self, p: P) -> i32 {
        self.wire_incoming_by(p, |_, s| if kind::of(s) == Kind::Wire { power(s) } else { 0 })
    }

    /// The same, asking `power_of` what a wire has.
    pub(super) fn wire_incoming_by(&self, p: P, power_of: impl Fn(P, u16) -> i32) -> i32 {
        let ws = |p: P| power_of(p, self.bs(p));
        let mut w = 0;
        for d in HORIZONTAL {
            let np = rel(p, d);
            let ns = self.bs(np);
            w = w.max(power_of(np, ns));
            let above = rel(p, UP);
            let solid = conductor(self.carrier(np));
            if solid && !conductor(self.carrier(above)) {
                w = w.max(ws(rel(np, UP)));
            } else if !solid {
                w = w.max(ws(rel(np, DOWN)));
            }
        }
        (w - 1).max(0)
    }

    /// `checkCornerChangeAt`.
    fn wire_check_corner(&mut self, p: P, wire: u16) {
        if kind::block(self.bs(p)) == wire {
            self.update_neighbors_at(p, wire);
            for d in ALL_DIRS {
                self.update_neighbors_at(rel(p, d), wire);
            }
        }
    }

    /// `updateNeighborsOfNeighboringWires`.
    fn wire_update_neighbors_of_wires(&mut self, p: P) {
        let wire = registry().block_index(wire_default());
        for d in HORIZONTAL {
            self.wire_check_corner(rel(p, d), wire);
        }
        for d in HORIZONTAL {
            let t = rel(p, d);
            if conductor(self.carrier(t)) {
                self.wire_check_corner(rel(t, UP), wire);
            } else {
                self.wire_check_corner(rel(t, DOWN), wire);
            }
        }
    }

    /// Right-click on a dot or cross toggles between the two (`useWithoutItem`).
    pub(super) fn wire_use(&mut self, state: u16, p: P) -> bool {
        if !(is_cross(state) || is_dot(state)) {
            return false;
        }
        let base = if is_cross(state) { wire_default() } else { wire_cross() };
        let new = self.wire_connection_state(kind::set_int(base, "power", power(state)), p);
        if new == state {
            return false;
        }
        self.set_and_update(p, new);
        // `updatesOnShapeChange`.
        let way = self.set_out(None, Some(UP));
        for d in HORIZONTAL {
            let rp = rel(p, d);
            if wire_connected(state, d) != wire_connected(new, d) && conductor(self.carrier(rp)) {
                self.update_neighbors_way(rp, kind::block(new), opposite(d), way.map(|o| o.with_front(d)));
            }
        }
        true
    }

    // ======================================================================
    // Redstone torches
    // ======================================================================

    /// `hasNeighborSignal` of a torch: the block it stands on or hangs from.
    fn torch_input(&self, state: u16, p: P) -> bool {
        if kind::of(state) == Kind::RedWallTorch {
            let d = opposite(facing(state));
            self.has_signal(rel(p, d), d)
        } else {
            self.has_signal(rel(p, DOWN), DOWN)
        }
    }

    /// `notifyNeighbors`.
    fn torch_notify(&mut self, state: u16, p: P) {
        let front = (kind::of(state) == Kind::RedWallTorch).then(|| opposite(facing(state)));
        let way = self.set_out(front, Some(UP));
        for d in ALL_DIRS {
            self.update_neighbors_way(rel(p, d), kind::block(state), 6, way.map(|o| o.with_front(d)));
        }
    }

    /// `isToggledTooFrequently`: 8 toggles within 60 ticks burn a torch out.
    fn torch_too_frequent(&mut self, p: P, add: bool) -> bool {
        let now = self.game_time();
        if add {
            self.eng.torches.add(p, now);
            if let Some(h) = &mut self.helper {
                h.toggles.push((p, now));
            }
        }
        self.eng.torches.lately(p, now) + self.helper.as_ref().map_or(0, |h| h.ground.torches.lately(p, now)) >= 8
    }

    fn torch_tick(&mut self, state: u16, p: P) {
        let signal = self.torch_input(state, p);
        if kind::lit(state) {
            if signal {
                self.set_and_update(p, kind::set_bool(state, "lit", false));
                if self.torch_too_frequent(p, true) {
                    // Burnout: fizz and smoke (level event 1502; Bedrock's torches go out in silence), back
                    // after 160 ticks.
                    self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 1502, bedrock: 0, data: 0 });
                    let b = kind::block(self.bs(p));
                    self.schedule_block(p, b, 160, prio::NORMAL);
                }
            }
        } else if !signal && !self.torch_too_frequent(p, false) {
            self.set_and_update(p, kind::set_bool(state, "lit", true));
        }
    }

    // ======================================================================
    // Repeaters and comparators (DiodeBlock)
    // ======================================================================

    fn diode_can_survive(&self, p: P) -> bool {
        behavior::sturdy(self.sup(rel(p, DOWN)), UP, Support::Rigid)
    }

    /// `getInputSignal` (with the comparator's container reading).
    fn diode_input(&mut self, state: u16, p: P) -> i32 {
        let d = facing(state);
        let tp = rel(p, d);
        let mut input = self.get_signal(tp, d);
        let ts = self.bs(tp);
        if input < 15 && kind::of(ts) == Kind::Wire {
            input = input.max(power(ts));
        }
        if kind::of(state) != Kind::Comparator {
            return input;
        }
        if behavior::analog_output(ts) {
            return self.analog_signal_towards(ts, tp, d);
        }
        if input < 15 && conductor(self.carrier(tp)) {
            let tp2 = rel(tp, d);
            let ts2 = self.bs(tp2);
            // An item frame hanging on the far side of the block reads as its turn; the
            // stronger of it and the block it hangs in wins.
            let frame = self.item_frame_signal(tp2, d);
            let block = if behavior::analog_output(ts2) { Some(self.analog_signal_towards(ts2, tp2, d)) } else { None };
            if let Some(v) = frame.max(block) {
                return v;
            }
        }
        input
    }

    /// `getAlternateSignal`: the stronger side input.
    fn diode_side(&self, state: u16, p: P) -> i32 {
        let d = facing(state);
        let (cw, ccw) = (clockwise(d), counter_clockwise(d));
        let only = kind::of(state) == Kind::Repeater;
        self.control_input_signal(rel(p, cw), cw, only).max(self.control_input_signal(rel(p, ccw), ccw, only))
    }

    fn repeater_locked(&self, state: u16, p: P) -> bool {
        self.diode_side(state, p) > 0
    }

    /// `shouldTurnOn`.
    fn diode_should_turn_on(&mut self, state: u16, p: P) -> bool {
        let input = self.diode_input(state, p);
        if kind::of(state) != Kind::Comparator {
            return input > 0;
        }
        if input == 0 {
            return false;
        }
        let side = self.diode_side(state, p);
        input > side || (input == side && kind::value(state, "mode") == Some("compare"))
    }

    /// `shouldPrioritize`: the diode feeds into another diode that does not face back.
    fn diode_prioritize(&self, state: u16, p: P) -> bool {
        let d = opposite(facing(state));
        let os = self.bs(rel(p, d));
        is_diode(os) && facing(os) != d
    }

    /// `checkTickOnNeighbor`.
    pub(super) fn diode_check_tick(&mut self, state: u16, p: P) {
        let block = kind::block(state);
        if kind::of(state) == Kind::Comparator {
            if self.will_tick_this_tick(p, block) {
                return;
            }
            let out = self.comparator_calculate(state, p);
            let old = self.comparator_output(p);
            if out != old || powered(state) != self.diode_should_turn_on(state, p) {
                let pr = if self.diode_prioritize(state, p) { prio::HIGH } else { prio::NORMAL };
                self.schedule_block(p, block, 2, pr);
            }
            return;
        }
        let tie = self.tie(state, p);
        if tie.is_none_or(|t| t & ALONE == 0) && self.repeater_locked(state, p) {
            return;
        }
        let on = powered(state);
        let should = self.diode_should_turn_on(state, p);
        if on != should && !self.will_tick_this_tick(p, block) {
            let pr = if tie.map_or_else(|| self.diode_prioritize(state, p), |t| t & FIRST != 0) {
                prio::EXTREMELY_HIGH
            } else if on {
                prio::VERY_HIGH
            } else {
                prio::HIGH
            };
            self.schedule_block(p, block, kind::get_int(state, "delay") as u32 * 2, pr);
        }
    }

    /// `updateNeighborsInFront` (diodes and observers): the block in front, then its other
    /// neighbours.
    fn diode_update_front(&mut self, state: u16, p: P) {
        if self.tied_front(state, p) {
            return;
        }
        let d = facing(state);
        let op = rel(p, opposite(d));
        let block = kind::block(state);
        let way = self.set_out(Some(opposite(d)), (kind::of(state) != Kind::Observer).then_some(UP));
        self.neighbor_changed_way(op, block, way);
        self.update_neighbors_way(op, block, d, way);
    }

    /// After placing a repeater or comparator (`setPlacedBy`).
    pub(super) fn diode_placed(&mut self, p: P) {
        let state = self.bs(p);
        if is_diode(state) && self.diode_should_turn_on(state, p) {
            self.schedule_block(p, kind::block(state), 1, prio::NORMAL);
        }
        if kind::of(state) == Kind::Piston {
            self.piston_check_if_extend(state, p);
        }
        if kind::of(state) == Kind::TripwireHook {
            self.hook_calculate(p, state, false, false, -1, None);
        }
    }

    /// The repeater lock a newly placed repeater takes.
    pub(super) fn repeater_placement(&self, state: u16, p: P) -> u16 {
        kind::set_bool(state, "locked", self.repeater_locked(state, p))
    }

    pub(super) fn comparator_output(&self, p: P) -> i32 {
        if let Some(&v) = self.eng.comparators.get(&p) {
            return v;
        }
        if let Some(&v) = self.helper.as_ref().and_then(|h| h.ground.comparators.get(&p)) {
            return v;
        }
        crate::world::over::aside(|| self.world.block_entity(p[0], p[1], p[2])).and_then(|be| be.int("OutputSignal")).unwrap_or(0) as i32
    }

    pub(super) fn set_comparator_output(&mut self, p: P, v: i32) {
        let old = self.comparator_output(p);
        self.eng.comparators.insert(p, v);
        if let Some(h) = &mut self.helper {
            h.signals.push((p, v));
            return;
        }
        if old != v {
            self.world.tell_of(p);
            let mut be = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
            be.insert("OutputSignal", crate::nbt::Tag::Int(v));
            self.world.set_block_entity(p[0], p[1], p[2], "comparator", be);
        }
    }

    /// `calculateOutputSignal`.
    fn comparator_calculate(&mut self, state: u16, p: P) -> i32 {
        let input = self.diode_input(state, p);
        if input == 0 {
            return 0;
        }
        let side = self.diode_side(state, p);
        if side > input {
            0
        } else if kind::value(state, "mode") == Some("subtract") {
            input - side
        } else {
            input
        }
    }

    /// `refreshOutputState`.
    fn comparator_refresh(&mut self, state: u16, p: P) {
        let out = self.comparator_calculate(state, p);
        let old = self.comparator_output(p);
        self.set_comparator_output(p, out);
        if old != out || kind::value(state, "mode") == Some("compare") {
            let source_on = self.diode_should_turn_on(state, p);
            let on = powered(state);
            if on && !source_on {
                self.set_block_flags(p, kind::set_bool(state, "powered", false), fl::CLIENTS);
            } else if !on && source_on {
                self.set_block_flags(p, kind::set_bool(state, "powered", true), fl::CLIENTS);
            }
            self.diode_update_front(state, p);
        }
    }

    // ======================================================================
    // Levers, buttons, pressure plates
    // ======================================================================

    /// `updateNeighbours` of levers and buttons: around the block, then around the block
    /// it is attached to.
    fn attached_update(&mut self, state: u16, p: P) {
        let front = opposite(attached_dir(state));
        let block = kind::block(state);
        let way = self.set_out(Some(front), Some(if axis(front) == axis(UP) { facing(state) } else { UP }));
        self.update_neighbors_way(p, block, 6, way);
        self.update_neighbors_way(rel(p, front), block, 6, way);
    }

    /// `LeverBlock.pull`.
    pub(super) fn lever_pull(&mut self, state: u16, p: P) {
        let s = kind::set_bool(state, "powered", !powered(state));
        self.set_and_update(p, s);
        self.attached_update(s, p);
        let pitch = if powered(s) { 0.6 } else { 0.5 };
        // Bedrock has no lever sound of its own: Mojang's server sends the button click.
        self.play_block(p, "block.lever.click", if powered(s) { "button.click_on" } else { "button.click_off" }, s, 0.3, pitch);
        self.game_event_at(active_event(powered(s)), p, GameCtx::maybe(self.eng.actor));
    }

    fn button_ticks(state: u16) -> u32 {
        if Self::stone_set(registry().acts_as(state)) { 20 } else { 30 }
    }

    /// Whether a pressure plate goes down under players and mobs alone.
    pub(super) fn only_beings_press(state: u16) -> bool {
        kind::of(state) == Kind::PressurePlate && Self::stone_set(registry().acts_as(state))
    }

    fn stone_set(name: &str) -> bool {
        name.starts_with("stone_") || name.starts_with("polished_blackstone_")
    }

    /// `BlockSetType` sound prefix for buttons and pressure plates.
    fn set_sound(name: &str, what: &str, on: bool) -> &'static str {
        let set = if Self::stone_set(name) {
            "stone"
        } else if name.starts_with("cherry_") {
            "cherry_wood"
        } else if name.starts_with("bamboo_") {
            "bamboo_wood"
        } else if name.starts_with("crimson_") || name.starts_with("warped_") {
            "nether_wood"
        } else if name.starts_with("light_weighted") || name.starts_with("heavy_weighted") {
            "metal"
        } else {
            "wooden"
        };
        let key = format!("block.{set}_{what}.click_{}", if on { "on" } else { "off" });
        intern(&key)
    }

    /// `ButtonBlock.press`.
    pub(super) fn button_press(&mut self, state: u16, p: P) -> bool {
        if powered(state) {
            return false;
        }
        self.set_and_update(p, kind::set_bool(state, "powered", true));
        self.attached_update(state, p);
        self.schedule_block(p, kind::block(state), Self::button_ticks(state), prio::NORMAL);
        let name = registry().acts_as(state);
        // (A client that is shown something else in a plugin block's place makes no sound of it.)
        let by = self.eng.actor.filter(|_| !registry().is_custom(state) || kind::of(crate::data::java_blocks::shown(state)) == Kind::Button);
        self.play_block_by(by, p, Self::set_sound(name, "button", true), "button.click_on", kind::set_bool(state, "powered", true), 1.0, 0.6);
        self.game_event_at(GameEvent::BlockActivate, p, GameCtx::maybe(self.eng.actor));
        true
    }

    /// `checkPressed`: an arrow (or trident) in a wooden button keeps it pressed.
    fn button_check_pressed(&mut self, state: u16, p: P) {
        let name = registry().acts_as(state);
        let pressed = !Self::stone_set(name) && self.arrow_in(&Self::button_bounds(state, p));
        if pressed != powered(state) {
            self.set_and_update(p, kind::set_bool(state, "powered", pressed));
            self.attached_update(state, p);
            let now = kind::set_bool(state, "powered", pressed);
            self.play_block(p, Self::set_sound(name, "button", pressed), if pressed { "button.click_on" } else { "button.click_off" }, now, 1.0, if pressed { 0.6 } else { 0.5 });
            self.game_event_at(active_event(pressed), p, GameCtx::NONE);
        }
        if pressed {
            self.schedule_block(p, kind::block(state), Self::button_ticks(state), prio::NORMAL);
        }
    }

    /// The bounds of a button's shape (vanilla `ButtonBlock.makeShapes`: 6 by 4 pixels, 2 deep,
    /// 1 when pressed, turned to the face it is on).
    fn button_bounds(state: u16, p: P) -> physics::Aabb {
        let depth = if powered(state) { 1.0 } else { 2.0 };
        let along_x = matches!(kind::value(state, "facing"), Some("north" | "south"));
        let (w0, w1, h0, h1) = (5.0, 11.0, 6.0, 10.0);
        let (min, max) = match (kind::value(state, "face"), kind::value(state, "facing")) {
            (Some("floor"), _) => {
                if along_x {
                    ([w0, 0.0, h0], [w1, depth, h1])
                } else {
                    ([h0, 0.0, w0], [h1, depth, w1])
                }
            }
            (Some("ceiling"), _) => {
                if along_x {
                    ([w0, 16.0 - depth, h0], [w1, 16.0, h1])
                } else {
                    ([h0, 16.0 - depth, w0], [h1, 16.0, w1])
                }
            }
            (_, Some("south")) => ([w0, h0, 0.0], [w1, h1, depth]),
            (_, Some("west")) => ([16.0 - depth, h0, w0], [16.0, h1, w1]),
            (_, Some("east")) => ([0.0, h0, w0], [depth, h1, w1]),
            _ => ([w0, h0, 16.0 - depth], [w1, h1, 16.0]),
        };
        let o = [p[0] as f64, p[1] as f64, p[2] as f64];
        physics::Aabb { min: [o[0] + min[0] / 16.0, o[1] + min[1] / 16.0, o[2] + min[2] / 16.0], max: [o[0] + max[0] / 16.0, o[1] + max[1] / 16.0, o[2] + max[2] / 16.0] }
    }

    /// Is an arrow or trident (`AbstractArrow`) in `bb`.
    fn arrow_in(&self, bb: &physics::Aabb) -> bool {
        use crate::game::mob::projectile as pj;
        self.eng.mover.is_some_and(|(b, arrow)| arrow && b.intersects(bb))
            || self.mobs.list.any_near(bb, |m| pj::class(m.ty) == Some(pj::Class::Arrow))
    }

    /// `getSignalForState`.
    fn plate_signal(&self, state: u16) -> i32 {
        if kind::of(state) == Kind::WeightedPlate {
            power(state)
        } else if powered(state) {
            15
        } else {
            0
        }
    }

    /// `getSignalStrength`: entities on the plate.
    fn plate_strength(&self, state: u16, p: P) -> i32 {
        let name = registry().acts_as(state);
        // `TOUCH_AABB`: 14 pixels wide, 4 high.
        let bb = physics::Aabb { min: [p[0] as f64 + 0.0625, p[1] as f64, p[2] as f64 + 0.0625], max: [p[0] as f64 + 0.9375, p[1] as f64 + 0.25, p[2] as f64 + 0.9375] };
        match kind::of(state) {
            Kind::WeightedPlate => {
                let max = if name.starts_with("light") { 15 } else { 150 };
                let count = self.entities_touching(&bb, false, max as usize).min(max);
                if count > 0 {
                    ((count.min(max) as f32 / max as f32) * 15.0).ceil() as i32
                } else {
                    0
                }
            }
            _ => {
                let living_only = Self::only_beings_press(state);
                if self.entities_touching(&bb, living_only, 1) > 0 {
                    15
                } else {
                    0
                }
            }
        }
    }

    /// Is any entity (not a spectator) in `bb`.
    pub(super) fn entities_touching_box(&self, bb: &physics::Aabb) -> bool {
        self.entities_touching(bb, false, 1) > 0
    }

    /// Entities (not spectators) whose box overlaps `bb`, counting up to `limit`.
    fn entities_touching(&self, bb: &physics::Aabb, living_only: bool, limit: usize) -> usize {
        let mut n = 0;
        for pl in self.players.values() {
            if !pl.alive() || !pl.stirs_blocks() {
                continue;
            }
            let b = pl.bb();
            if b.intersects(bb) {
                n += 1;
                if n >= limit {
                    return n;
                }
            }
        }
        // Mobs, and the other entities of the mob framework (projectiles, clouds...).
        let presses = |m: &mob::Mob| !(living_only && !(m.t.has(mob::MobType::LIVING) && m.alive()) || mob::decor::presses_nothing(m));
        let mut one_more = || {
            n += 1;
            n >= limit
        };
        if self.mobs.list.any_near(bb, |m| presses(m) && one_more()) || living_only {
            return n;
        }
        if self.eng.mover.is_some_and(|(b, _)| b.intersects(bb)) {
            n += 1;
            if n >= limit {
                return n;
            }
        }
        self.entities.any_near(bb, |_| {
            n += 1;
            n >= limit
        });
        n
    }

    fn plate_update(&mut self, state: u16, p: P) {
        let block = kind::block(state);
        self.update_neighbors_at(p, block);
        self.update_neighbors_at(rel(p, DOWN), block);
    }

    /// `checkPressed`; `by` is who got into a plate that is not pressed.
    fn plate_check_pressed(&mut self, state: u16, p: P, old: i32, by: Option<By>) {
        let signal = self.plate_strength(state, p);
        let (was, is) = (old > 0, signal > 0);
        if is && !was && by.is_some_and(|by| !self.plugin_plate_press(p, state, by)) {
            return;
        }
        if old != signal {
            let new = if kind::of(state) == Kind::WeightedPlate { kind::set_int(state, "power", signal) } else { kind::set_bool(state, "powered", is) };
            self.set_block_flags(p, new, fl::CLIENTS);
            self.plate_update(state, p);
        }
        let name = registry().acts_as(state);
        if !is && was {
            self.play_block(p, Self::set_sound(name, "pressure_plate", false), "pressure_plate.click_off", state, 1.0, 0.5);
            self.game_event_at(GameEvent::BlockDeactivate, p, GameCtx::NONE);
        } else if is && !was {
            self.play_block(p, Self::set_sound(name, "pressure_plate", true), "pressure_plate.click_on", state, 1.0, 0.6);
            self.game_event_at(GameEvent::BlockActivate, p, GameCtx::NONE);
        }
        if is {
            let delay = if kind::of(state) == Kind::WeightedPlate { 10 } else { 20 };
            self.schedule_block(p, kind::block(state), delay, prio::NORMAL);
        }
    }

    /// Vanilla `entityInside` of the redstone blocks: pressure plates check for entities,
    /// wooden buttons for arrows, and tripwires take `presses`: whoever is in the string
    /// is not one of those that press nothing (`isIgnoringBlockTriggers`).
    pub(super) fn entity_inside_block(&mut self, c: P, state: u16, presses: bool, by: By) {
        match kind::of(state) {
            Kind::PressurePlate | Kind::WeightedPlate if self.plate_signal(state) == 0 => self.plate_check_pressed(state, c, 0, Some(by)),
            Kind::Tripwire => self.wire_entity_inside(c, state, presses),
            Kind::Button if !powered(state) && !Self::stone_set(registry().acts_as(state)) => self.button_check_pressed(state, c),
            // `DetectorRailBlock.entityInside`: a rail that is off looks for a cart.
            Kind::DetectorRail if !powered(state) => self.detector_check_pressed(c, state),
            _ => {}
        }
    }

    /// Blocks whose `entityInside` does something here (`entity_inside_block`).
    pub(super) fn reacts_to_entities(state: u16) -> bool {
        match kind::of(state) {
            Kind::PressurePlate | Kind::WeightedPlate | Kind::Tripwire | Kind::DetectorRail => true,
            Kind::Button => !Self::stone_set(registry().acts_as(state)),
            _ => false,
        }
    }

    // ======================================================================
    // Other powered blocks
    // ======================================================================

    /// `NoteBlock.setInstrument`.
    fn note_instrument(&self, state: u16, p: P) -> u16 {
        note_block_beside(state, self.bs(rel(p, DOWN)), self.bs(rel(p, UP)))
    }

    /// The instrument a newly placed note block takes.
    pub(super) fn note_placement(&self, state: u16, p: P) -> u16 {
        self.note_instrument(state, p)
    }

    /// `playNote`.
    fn play_note(&mut self, state: u16, p: P) {
        let inst = kind::get(state, "instrument").unwrap_or(0);
        if (inst >= 20 || behavior::air(self.bs(rel(p, UP)))) && self.plugin_note(state, p, self.eng.actor) && self.bs(p) == state {
            self.block_event(p, kind::block(state), 0, 0);
            self.game_event_at(GameEvent::NoteBlockPlay, p, GameCtx::maybe(self.eng.actor));
        }
    }

    /// Right-click tunes the note block and plays it.
    pub(super) fn note_use(&mut self, state: u16, p: P) {
        let n = (kind::get_int(state, "note") + 1) % 25;
        let s = kind::set_int(state, "note", n);
        self.set_and_update(p, s);
        let s = self.bs(p);
        if kind::of(s) == Kind::NoteBlock {
            self.play_note(s, p);
        }
        if let Some(by) = self.eng.actor {
            self.award_custom(by, crate::game::stats::custom::TUNE_NOTEBLOCK, 1);
        }
    }

    /// Left-click plays the note block.
    pub(super) fn note_attack(&mut self, state: u16, p: P) {
        self.play_note(state, p);
    }

    /// `NoteBlock.triggerEvent`.
    pub(super) fn note_trigger_event(&mut self, state: u16, p: P, _a: i32, _b: i32) -> bool {
        const NAMES: [&str; 26] = [
            "harp", "basedrum", "snare", "hat", "bass", "flute", "bell", "guitar", "chime", "xylophone", "iron_xylophone", "cow_bell", "didgeridoo", "bit", "banjo", "pling", "trumpet", "trumpet_exposed", "trumpet_oxidized", "trumpet_weathered", "zombie", "skeleton", "creeper", "ender_dragon", "wither_skeleton", "piglin",
        ];
        let inst = kind::get(state, "instrument").unwrap_or(0);
        if inst >= 26 {
            // A player's head plays the sound its `note_block_sound` names, or nothing.
            let head = self.world.block_entity(p[0], p[1] + 1, p[2]);
            let Some(id) = head.as_ref().and_then(|h| h.str("note_block_sound")) else { return false };
            let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
            let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
            let ev = crate::game::command_out::CmdEvent::Sound { id, range: None, category: 2, pos: at, volume: 3.0, pitch: 1.0, seed: fastrand::i64(..) };
            self.broadcast_near(at, 48.0, Event::Cmd(Arc::new(ev)));
            return true;
        }
        let pitch = if inst < 20 { 2f32.powf((kind::get_int(state, "note") - 12) as f32 / 12.0) } else { 1.0 };
        let java = if inst < 20 { format!("block.note_block.{}", NAMES[inst]) } else { format!("block.note_block.imitate.{}", NAMES[inst]) };
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        self.broadcast_near(at, 48.0, Event::Sound { java: intern(&java), bedrock: "", pos: at, volume: 3.0, pitch });
        // Bedrock's sound "note" carries (instrument << 8) | note. Its instruments are in Java's
        // order but for weathered copper, which comes before oxidized; heads have no note (the
        // sound says 9, the note that rises is 0).
        let kind = match inst {
            18 => 19,
            19 => 18,
            i => i as i32,
        };
        let (heard, data) = if inst < 20 { (kind::get_int(state, "note"), kind::get_int(state, "note")) } else { (9, 0) };
        self.broadcast_near(at, 48.0, Event::LevelSound { pos: at, name: "note", extra: (kind << 8) | heard, state: 0, entity: "" });
        self.broadcast_near(at, 48.0, Event::BedrockBlockEvent { x: p[0], y: p[1], z: p[2], kind, data });
        true
    }

    fn door_update_shape(&mut self, state: u16, dir: u8, npos: P, nstate: u16) -> u16 {
        let lower = kind::value(state, "half") == Some("lower");
        if axis(dir) == 0 && lower == (dir == UP) {
            // A door of another kind makes this half one of its own.
            return if kind::of(nstate) == Kind::Door && kind::value(nstate, "half") != kind::value(state, "half") {
                kind::set_str(nstate, "half", if lower { "lower" } else { "upper" })
            } else {
                crate::data::generated::AIR
            };
        }
        if lower && dir == DOWN && !sturdy(self.sup(npos), UP) {
            return crate::data::generated::AIR;
        }
        state
    }

    fn door_sound(&mut self, state: u16, p: P, open: bool) {
        self.swing_sound(None, state, p, open);
    }

    fn trapdoor_sound(&mut self, state: u16, p: P, open: bool) {
        self.swing_sound(None, state, p, open);
    }

    /// A door, trapdoor or fence gate (`state`, before or after) swung open or shut. `by` is
    /// the player who did it by hand: its own Java client has made the sound already
    /// (`playSound(player, ..)`), a Bedrock client has not.
    pub(in crate::game) fn swing_sound(&mut self, by: Option<i32>, state: u16, p: P, open: bool) {
        let (what, bedrock) = match (kind::of(state), open) {
            (Kind::Door, true) => ("door", "door.open"),
            (Kind::Door, false) => ("door", "door.close"),
            (Kind::TrapDoor, true) => ("trapdoor", "trapdoor.open"),
            (Kind::TrapDoor, false) => ("trapdoor", "trapdoor.close"),
            (Kind::FenceGate, true) => ("fence_gate", "fence_gate.open"),
            (Kind::FenceGate, false) => ("fence_gate", "fence_gate.close"),
            _ => return,
        };
        let java = Self::door_sound_name(registry().acts_as(state), what, open);
        // Bedrock picks the block's own sound from the state that goes with it: Mojang's
        // server sends a trapdoor or gate as it is now, and a door as it was.
        let sent = kind::set_bool(state, "open", open != (kind::of(state) == Kind::Door));
        self.play_block_by(by, p, java, bedrock, sent, 1.0, fastrand::f32() * 0.1 + 0.9);
    }

    fn gate_sound(&mut self, state: u16, p: P, open: bool) {
        self.swing_sound(None, state, p, open);
    }

    /// `BlockSetType` door, trapdoor and gate sounds.
    fn door_sound_name(name: &str, what: &str, open: bool) -> &'static str {
        let set = if name.starts_with("iron_") {
            "iron_"
        } else if name.contains("copper") {
            "copper_"
        } else if name.starts_with("cherry_") {
            "cherry_wood_"
        } else if name.starts_with("bamboo_") {
            "bamboo_wood_"
        } else if name.starts_with("crimson_") || name.starts_with("warped_") {
            "nether_wood_"
        } else if what == "fence_gate" {
            ""
        } else {
            "wooden_"
        };
        let key = format!("block.{set}{what}.{}", if open { "open" } else { "close" });
        intern(&key)
    }

    /// `CopperBulbBlock.checkAndFlip`.
    fn bulb_check_and_flip(&mut self, state: u16, p: P) {
        let signal = self.has_neighbor_signal(p);
        if signal != powered(state) {
            let mut s = state;
            if !powered(state) {
                let lit = !kind::lit(s);
                s = kind::set_bool(s, "lit", lit);
                let java = if lit { "block.copper_bulb.turn_on" } else { "block.copper_bulb.turn_off" };
                self.play_block(p, java, java, kind::set_bool(s, "powered", true), 1.0, 1.0);
            }
            self.set_and_update(p, kind::set_bool(s, "powered", signal));
        }
    }

    /// `DoorBlock.setOpen(entity, ..)` for a mob that walks through a door (vanilla
    /// `InteractWithDoor`): a door of the `mob_interactable_doors` tag swings open or shut,
    /// both halves, with its sound and game event. False when nothing changed.
    pub(in crate::game) fn mob_door(&mut self, mob: i32, p: P, open: bool) -> bool {
        let state = self.bs(p);
        let reg = registry();
        let tagged = crate::data::items::tags().block("mob_interactable_doors").is_some_and(|t| t.contains(reg.block_index(state)));
        if !tagged || kind::of(state) != Kind::Door || kind::get_bool(state, "open") == open {
            return false;
        }
        let flags = fl::CLIENTS | fl::IMMEDIATE;
        self.set_block_flags(p, kind::set_bool(state, "open", open), flags);
        // The other half follows (vanilla: `DoorBlock.updateShape`).
        let other_at = rel(p, if kind::value(state, "half") == Some("lower") { UP } else { DOWN });
        let other = self.bs(other_at);
        if reg.block_index(other) == reg.block_index(state) && kind::get_bool(other, "open") != open {
            self.set_block_flags(other_at, kind::set_bool(other, "open", open), flags);
        }
        self.door_sound(state, p, open);
        self.game_event_at(open_event(open), p, GameCtx::maybe(Some(mob)));
        true
    }

    /// `onExplosionHit` for a blast that triggers blocks (wind charges): buttons press,
    /// levers flip, doors, trapdoors and gates swing (not iron ones, nor powered ones), bells
    /// ring and lit candles go out.
    pub(super) fn trigger_block(&mut self, p: P) {
        let state = self.bs(p);
        let name = registry().block_of(state).name;
        let iron = registry().acts_as(state).starts_with("iron_");
        match kind::of(state) {
            Kind::Button => {
                self.button_press(state, p);
            }
            Kind::Lever => self.lever_pull(state, p),
            Kind::Door if kind::value(state, "half") == Some("lower") && !iron && !powered(state) => {
                let open = !kind::get_bool(state, "open");
                let flags = fl::CLIENTS | fl::IMMEDIATE;
                self.set_block_flags(p, kind::set_bool(state, "open", open), flags);
                let up = rel(p, UP);
                let other = self.bs(up);
                if registry().block_of(other).name == name {
                    self.set_block_flags(up, kind::set_bool(other, "open", open), flags);
                }
                self.door_sound(state, p, open);
                self.game_event_at(open_event(open), p, GameCtx::maybe(self.eng.actor));
            }
            Kind::TrapDoor if !iron && !powered(state) => {
                let open = !kind::get_bool(state, "open");
                self.set_block_flags(p, kind::set_bool(state, "open", open), fl::CLIENTS);
                if kind::get_bool(state, "waterlogged") {
                    self.schedule_fluid(p, behavior::WATER, 5);
                }
                self.trapdoor_sound(state, p, open);
                self.game_event_at(open_event(open), p, GameCtx::maybe(self.eng.actor));
            }
            Kind::FenceGate if !powered(state) => {
                let open = kind::get_bool(state, "open");
                self.set_and_update(p, kind::set_bool(state, "open", !open));
                self.gate_sound(state, p, !open);
                self.game_event_at(open_event(!open), p, GameCtx::maybe(self.eng.actor));
            }
            Kind::Bell => self.ring_bell(state, p),
            _ => {
                let tags = crate::data::items::tags();
                let b = registry().block_index(state);
                let candle = ["candles", "candle_cakes"].iter().any(|t| tags.block(t).is_some_and(|t| t.contains(b)));
                if candle && kind::lit(state) {
                    self.set_block_flags(p, kind::set_bool(state, "lit", false), fl::ALL | fl::IMMEDIATE);
                    self.play(p, "block.candle.extinguish", "extinguish.candle", 1.0, 1.0);
                    self.game_event_at(GameEvent::BlockChange, p, GameCtx::maybe(self.eng.actor));
                }
            }
        }
    }

    /// `BellBlock.attemptToRing` from redstone: rings towards its facing.
    fn ring_bell(&mut self, state: u16, p: P) {
        self.ring_bell_towards(state, p, facing(state));
    }

    /// `BellBlock.attemptToRing`: the bell swings away from `dir`.
    fn ring_bell_towards(&mut self, state: u16, p: P, dir: u8) {
        self.ring_bell_by(state, p, dir, self.eng.actor);
    }

    fn ring_bell_by(&mut self, state: u16, p: P, dir: u8, by: Option<i32>) {
        if !self.plugin_bell(p, by) || self.bs(p) != state {
            return;
        }
        self.play(p, "block.bell.use", "block.bell.hit", 2.0, 1.0);
        self.block_event(p, kind::block(state), 1, dir as i32);
        // The bell's block entity takes the event: villagers near it hear it.
        self.bell_heard(p);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::maybe(by));
    }

    /// `BellBlock.attemptToRing(mob, level, pos, null)`: a villager rings the village bell
    /// before a raid, towards the bell's facing.
    pub(super) fn mob_ring_bell(&mut self, p: P, by: i32) {
        let state = self.bs(p);
        if kind::of(state) == Kind::Bell {
            self.ring_bell_by(state, p, facing(state), Some(by));
        }
    }

    /// `BellBlock.onHit` with `requireHitFromCorrectSide`: a player's click or a projectile
    /// rings the bell when it strikes the bell itself (a side, below 13 pixels, that the
    /// attachment leaves open). `y` is the height of the hit within the block.
    pub(super) fn bell_hit(&mut self, state: u16, p: P, face: u8, y: f64) -> bool {
        if face < 2 || y > 0.8124_f32 as f64 {
            return false;
        }
        let axis_x = |d: u8| d >= 4;
        let f = facing(state);
        let proper = match kind::value(state, "attachment") {
            Some("floor") => axis_x(f) == axis_x(face),
            Some("single_wall" | "double_wall") => axis_x(f) != axis_x(face),
            Some("ceiling") => true,
            _ => false,
        };
        if proper {
            self.ring_bell_towards(state, p, face);
        }
        proper
    }

    /// `BellBlock.useWithoutItem`: a click on the bell itself rings it.
    pub(super) fn bell_use(&mut self, p: P, state: u16, face: u8, y: f64) -> bool {
        let rang = kind::of(state) == Kind::Bell && self.bell_hit(state, p, face, y);
        if let Some(by) = self.eng.actor.filter(|_| rang) {
            self.award_custom(by, crate::game::stats::custom::BELL_RING, 1);
        }
        rang
    }

    /// `TargetBlock.onProjectileHit`: the closer to the middle of the face, the stronger the
    /// signal (1 to 15), for 20 ticks after an arrow or trident and 8 after anything else.
    /// Returns the strength.
    pub(super) fn target_hit(&mut self, state: u16, p: P, face: u8, at: [f64; 3], arrow: bool) -> i32 {
        let d = |a: usize| (at[a] - at[a].floor() - 0.5).abs();
        let dist = match face {
            0 | 1 => d(0).max(d(2)),
            2 | 3 => d(0).max(d(1)),
            _ => d(1).max(d(2)),
        };
        let strength = ((15.0 * ((0.5 - dist) / 0.5).clamp(0.0, 1.0)).ceil() as i32).max(1);
        if !self.has_block_tick(p, kind::block(state)) {
            self.set_and_update(p, kind::set_int(state, "power", strength));
            self.schedule_block(p, kind::block(state), if arrow { 20 } else { 8 }, prio::NORMAL);
        }
        strength
    }

    /// `HopperBlock.checkPoweredState`.
    fn hopper_check_powered(&mut self, state: u16, p: P) {
        let on = !self.has_neighbor_signal(p);
        if on != kind::get_bool(state, "enabled") {
            self.set_block_flags(p, kind::set_bool(state, "enabled", on), fl::CLIENTS);
        }
    }

    pub(super) fn crafter_set_triggered(&mut self, p: P, on: bool) {
        if let Some(c) = self.containers.get_mut(&p) {
            if let Some(super::super::machine::Machine::Crafter(m)) = &mut c.machine {
                m.triggered = on as i32;
                c.machine_dirty = true;
                return;
            }
        }
        let mut be = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
        be.insert("triggered", crate::nbt::Tag::Int(on as i32));
        self.world.set_block_entity(p[0], p[1], p[2], "crafter", be);
    }

    /// Trapped chests tell their neighbours when the number of viewers changes
    /// (`TrappedChestBlockEntity.signalOpenCount`).
    pub(super) fn trapped_chest_opened(&mut self, p: P, state: u16) {
        if kind::of(state) == Kind::TrappedChest {
            let b = kind::block(state);
            let way = self.set_out(Some(opposite(facing(state))), Some(UP));
            self.update_neighbors_way(p, b, 6, way);
            self.update_neighbors_way(rel(p, DOWN), b, 6, way);
        }
    }

    /// A container's contents changed: comparators reading it look again (vanilla
    /// `BlockEntity.setChanged`: beside any block with data; where it gives no signal, only a comparator that
    /// has lost its floor does anything then).
    pub(super) fn contents_changed(&mut self, p: P) {
        let state = self.bs(p);
        if registry().is_custom(state) {
            self.plugin_contents_changed(p);
        }
        if !self.world.comparator_near(&self.near, p) {
            #[cfg(test)]
            assert!(!self.comparator_beside(p), "a comparator beside {p:?} was not noted");
            return;
        }
        if behavior::analog_output(state) || self.comparator_beside(p) {
            self.update_neighbour_for_output_signal(p, kind::block(state));
        }
    }

    /// The same for a container of this type. (Mostly nobody asks what one holds, and then the land
    /// there need not be looked at.)
    #[inline]
    pub(super) fn stacks_changed(&mut self, p: P, ty: &str) {
        if self.world.comparator_near(&self.near, p) || crate::data::block_entities::of_plugin(ty) {
            self.contents_changed(p);
        }
    }

    /// Play a sound at a block to players within range (vanilla `playSound`).
    pub(super) fn play(&self, p: P, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        self.broadcast_near(at, 16.0 * volume.max(1.0) as f64, Event::Sound { java, bedrock, pos: at, volume, pitch });
    }

    /// `play` for something player `by` did: that player's Java client made the sound itself.
    fn play_by(&self, by: Option<i32>, p: P, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let java_player = by.filter(|id| self.players.get(id).is_some_and(|p| p.snap.edition == Edition::Java));
        self.broadcast_near_except(java_player, at, 16.0 * volume.max(1.0) as f64, Event::Sound { java, bedrock, pos: at, volume, pitch });
    }

    /// `play` whose Bedrock sound carries the block's runtime id (door, button and pressure
    /// plate sounds pick the block's own sound set from it).
    pub(super) fn play_block(&self, p: P, java: &'static str, bedrock: &'static str, state: u16, volume: f32, pitch: f32) {
        self.play_block_by(None, p, java, bedrock, state, volume, pitch);
    }

    /// `play_block` for something player `by` did by hand: Java players other than `by`
    /// (whose client made the sound itself) and every Bedrock player hear it.
    pub(super) fn play_block_by(&self, by: Option<i32>, p: P, java: &'static str, bedrock: &'static str, state: u16, volume: f32, pitch: f32) {
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let range = 16.0 * volume.max(1.0) as f64;
        self.broadcast_near_except(by, at, range, Event::Sound { java, bedrock: "", pos: at, volume, pitch });
        self.broadcast_near(at, range, Event::LevelSound { pos: at, name: bedrock, extra: -1, state, entity: "" });
    }

    // ======================================================================
    // Interactions
    // ======================================================================

    /// Right-click on a redstone block (vanilla `useWithoutItem`); true when handled.
    pub(super) fn redstone_use(&mut self, p: P, state: u16, may_build: bool) -> bool {
        match kind::of(state) {
            Kind::Lever => {
                self.lever_pull(state, p);
                true
            }
            Kind::Button => {
                self.button_press(state, p);
                true
            }
            Kind::Repeater => {
                if may_build {
                    let d = kind::get_int(state, "delay") % 4 + 1;
                    self.set_and_update(p, kind::set_int(state, "delay", d));
                }
                may_build
            }
            Kind::Comparator => {
                if !may_build {
                    return false;
                }
                let sub = kind::value(state, "mode") == Some("compare");
                let s = kind::set_str(state, "mode", if sub { "subtract" } else { "compare" });
                // (Bedrock has its lamp on while it compares.)
                self.play_block_by(self.eng.actor, p, "block.comparator.click", if sub { "power.off" } else { "power.on" }, s, 0.3, if sub { 0.55 } else { 0.5 });
                self.set_block_flags(p, s, fl::CLIENTS);
                if kind::of(self.bs(p)) == Kind::Comparator {
                    self.comparator_refresh(s, p);
                }
                true
            }
            Kind::Wire => may_build && self.wire_use(state, p),
            Kind::NoteBlock => {
                self.note_use(state, p);
                true
            }
            Kind::DaylightDetector => {
                if !may_build {
                    return false;
                }
                let s = kind::set_bool(state, "inverted", !kind::get_bool(state, "inverted"));
                self.set_block_flags(p, s, fl::CLIENTS);
                self.game_event_at(GameEvent::BlockChange, p, GameCtx::by_block(self.eng.actor, s));
                self.daylight_update(s, p);
                true
            }
            _ => false,
        }
    }

    /// The state a block placed at `p` takes where redstone decides it (vanilla
    /// `getStateForPlacement` of wire, repeaters, lamps and note blocks).
    pub(super) fn redstone_placement_state(&self, p: P, state: u16) -> u16 {
        match kind::of(state) {
            Kind::Wire => self.wire_placement_state(p),
            Kind::Repeater => self.repeater_placement(state, p),
            Kind::Lamp => kind::set_bool(state, "lit", self.has_neighbor_signal(p)),
            Kind::NoteBlock => self.note_placement(state, p),
            Kind::Tripwire => super::tripwire::wire_connections(state, |d| self.bs(rel(p, d))),
            Kind::Shelf => self.shelf_placement_state(state, p),
            // Beside power a door, trapdoor or gate is open from the start, without a sound.
            Kind::Door => {
                let other = if kind::value(state, "half") == Some("upper") { DOWN } else { UP };
                let signal = self.has_neighbor_signal(p) || self.has_neighbor_signal(rel(p, other));
                kind::set_bool(kind::set_bool(state, "powered", signal), "open", signal)
            }
            Kind::TrapDoor | Kind::FenceGate if self.has_neighbor_signal(p) => kind::set_bool(kind::set_bool(state, "powered", true), "open", true),
            Kind::Crafter => kind::set_bool(state, "triggered", self.has_neighbor_signal(p)),
            Kind::Other if super::interact::ib(state) == super::interact::Ib::Skull => kind::set_bool(state, "powered", self.has_neighbor_signal(p)),
            _ => self.creaking_heart_state(p, state),
        }
    }

    /// `DaylightDetectorBlock.updateSignalStrength`: the sky light that reaches the
    /// detector, darkened by night and rain and weakened by a low sun.
    pub(super) fn daylight_update(&mut self, state: u16, p: P) {
        let sky = (self.world.sky_light(p[0], p[1], p[2]) as i32 - self.sky_darken()).max(0);
        let mut angle = self.env(Attr::SUN_ANGLE, p).as_f32() * (std::f32::consts::PI / 180.0);
        let mut target = sky;
        if kind::get_bool(state, "inverted") {
            target = 15 - target;
        } else if target > 0 {
            let offset = if angle < std::f32::consts::PI { 0.0 } else { std::f32::consts::PI * 2.0 };
            angle += (offset - angle) * 0.2;
            target = (target as f32 * crate::world::worldgen::mth::cos(angle as f64) + 0.5).floor() as i32;
        }
        let target = target.clamp(0, 15);
        if power(state) != target {
            self.set_and_update(p, kind::set_int(state, "power", target));
        }
    }

    /// The daylight detector's block entity tick: once a second, where there is a sky (in the
    /// Nether only a click changes one).
    pub(super) fn tick_daylight_detector(&mut self, p: P) {
        if self.game_time() % 20 == 0 && self.dim().has_skylight() {
            let state = self.bs(p);
            if kind::of(state) == Kind::DaylightDetector {
                self.daylight_update(state, p);
            }
        }
    }
}

/// `BLOCK_OPEN` or `BLOCK_CLOSE` (doors, trapdoors, gates).
fn open_event(open: bool) -> GameEvent {
    if open { GameEvent::BlockOpen } else { GameEvent::BlockClose }
}

/// `BLOCK_ACTIVATE` or `BLOCK_DEACTIVATE` (levers, buttons, plates).
fn active_event(on: bool) -> GameEvent {
    if on { GameEvent::BlockActivate } else { GameEvent::BlockDeactivate }
}

/// `NoteBlock.setInstrument`: a note block as it sounds between these two blocks.
pub fn note_block_beside(state: u16, below: u16, above: u16) -> u16 {
    let above = behavior::instrument(above);
    // Mob heads and custom heads (ordinals 20 and up) work from above the note block.
    if above >= 20 {
        return kind::set(state, "instrument", above as usize);
    }
    let below = behavior::instrument(below);
    kind::set(state, "instrument", if below >= 20 { 0 } else { below as usize })
}
