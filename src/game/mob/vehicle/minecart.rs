//! Minecarts: vanilla `AbstractMinecart` moved by `OldMinecartBehavior` (what the game uses
//! unless the `minecart_improvements` experiment is on) and its seven kinds: the one players
//! ride, and those carrying a chest, a hopper, a furnace, TNT, a command block or a spawner.
//!
//! Carts are ticked by the simulation one after another (`sim/minecarts.rs`), before the
//! mobs think: a cart that bumps another changes both at once, as in vanilla, so the order
//! they tick in is part of the result. This file is what a cart does to itself: gravity,
//! following the rails under it, slowing down, being hit and broken, and the push sums the
//! simulation applies between two entities.

use super::super::kinds::{Behavior, Interact, Kind};
use super::super::scene::{Ent, Scene};
use super::super::types_gen::{base, id, meta};
use super::super::view::BlockView;
use super::super::way::Move;
use super::super::{Action, Cx, Damage, Mob, motion, ride};
use super::{Chest, Hurt};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::physics::Aabb;
use crate::nbt::{Compound, Tag};
use crate::game::spawner::MobSpawner;
use std::sync::OnceLock;

// ----- rails -----

/// The four rail blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailKind {
    Plain,
    Powered,
    Detector,
    Activator,
}

/// A rail block state as carts read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rail {
    pub shape: usize,
    pub kind: RailKind,
    pub powered: bool,
}

/// `RailShape`, in vanilla's order.
#[allow(dead_code)] // all of them, the curves too
pub mod shape {
    pub const NORTH_SOUTH: usize = 0;
    pub const EAST_WEST: usize = 1;
    pub const ASCENDING_EAST: usize = 2;
    pub const ASCENDING_WEST: usize = 3;
    pub const ASCENDING_NORTH: usize = 4;
    pub const ASCENDING_SOUTH: usize = 5;
    pub const SOUTH_EAST: usize = 6;
    pub const SOUTH_WEST: usize = 7;
    pub const NORTH_WEST: usize = 8;
    pub const NORTH_EAST: usize = 9;
    pub const NAMES: [&str; 10] =
        ["north_south", "east_west", "ascending_east", "ascending_west", "ascending_north", "ascending_south", "south_east", "south_west", "north_west", "north_east"];

    /// `RailShape.isSlope`.
    pub fn is_slope(s: usize) -> bool {
        (ASCENDING_EAST..=ASCENDING_SOUTH).contains(&s)
    }
}

/// `AbstractMinecart.EXITS`: the two ends of each rail shape, as steps from its block.
pub(super) const EXITS: [([i32; 3], [i32; 3]); 10] = [
    ([0, 0, -1], [0, 0, 1]),
    ([-1, 0, 0], [1, 0, 0]),
    ([-1, -1, 0], [1, 0, 0]),
    ([-1, 0, 0], [1, -1, 0]),
    ([0, 0, -1], [0, -1, 1]),
    ([0, -1, -1], [0, 0, 1]),
    ([0, 0, 1], [1, 0, 0]),
    ([0, 0, 1], [-1, 0, 0]),
    ([0, 0, -1], [-1, 0, 0]),
    ([0, 0, -1], [1, 0, 0]),
];

/// The rail a block state is, if it is one (`BaseRailBlock.isRail`, the `rails` tag).
pub fn rail(state: u16) -> Option<Rail> {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let reg = registry();
        (0..reg.info.len() as u32)
            .map(|s| {
                let s = s as u16;
                let kind = match reg.acts_as(s) {
                    "rail" => 0u8,
                    "powered_rail" => 1,
                    "detector_rail" => 2,
                    "activator_rail" => 3,
                    _ => return 0,
                };
                let shape = reg.prop(s, "shape").and_then(|n| shape::NAMES.iter().position(|x| *x == n)).unwrap_or(0) as u8;
                let powered = reg.prop(s, "powered") == Some("true");
                0x80 | (powered as u8) << 6 | kind << 4 | shape
            })
            .collect()
    });
    let v = t[state as usize];
    if v == 0 {
        return None;
    }
    let kind = match (v >> 4) & 3 {
        0 => RailKind::Plain,
        1 => RailKind::Powered,
        2 => RailKind::Detector,
        _ => RailKind::Activator,
    };
    Some(Rail { shape: (v & 15) as usize, kind, powered: v & 0x40 != 0 })
}

#[inline]
fn floor(v: f64) -> i32 {
    v.floor() as i32
}
#[inline]
fn hdist2(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[2] * v[2]
}
#[inline]
fn hdist(v: [f64; 3]) -> f64 {
    hdist2(v).sqrt()
}
#[inline]
fn is_rail_at(v: &dyn BlockView, x: i32, y: i32, z: i32) -> bool {
    rail(v.block(x, y, z)).is_some()
}

/// `getCurrentBlockPosOrRailBelow`: the cart's block, or the one under it when that holds
/// the rail (a cart on a slope's upper half).
pub fn rail_pos(m: &Mob, v: &dyn BlockView) -> [i32; 3] {
    let (x, mut y, z) = (floor(m.pos[0]), floor(m.pos[1]), floor(m.pos[2]));
    if is_rail_at(v, x, y - 1, z) {
        y -= 1;
    }
    [x, y, z]
}

/// `OldMinecartBehavior.getPos`: the point on the track nearest a position (`None` off the
/// rails).
pub fn track_pos(v: &dyn BlockView, x: f64, y: f64, z: f64) -> Option<[f64; 3]> {
    let (xt, mut yt, zt) = (floor(x), floor(y), floor(z));
    if is_rail_at(v, xt, yt - 1, zt) {
        yt -= 1;
    }
    let r = rail(v.block(xt, yt, zt))?;
    let (e0, e1) = EXITS[r.shape];
    let x0 = xt as f64 + 0.5 + e0[0] as f64 * 0.5;
    let y0 = yt as f64 + 0.0625 + e0[1] as f64 * 0.5;
    let z0 = zt as f64 + 0.5 + e0[2] as f64 * 0.5;
    let x1 = xt as f64 + 0.5 + e1[0] as f64 * 0.5;
    let y1 = yt as f64 + 0.0625 + e1[1] as f64 * 0.5;
    let z1 = zt as f64 + 0.5 + e1[2] as f64 * 0.5;
    let xd = x1 - x0;
    let yd = (y1 - y0) * 2.0;
    let zd = z1 - z0;
    let progress = if xd == 0.0 {
        z - zt as f64
    } else if zd == 0.0 {
        x - xt as f64
    } else {
        ((x - x0) * xd + (z - z0) * zd) * 2.0
    };
    let mut p = [x0 + xd * progress, y0 + yd * progress, z0 + zd * progress];
    if yd < 0.0 {
        p[1] += 1.0;
    } else if yd > 0.0 {
        p[1] += 0.5;
    }
    Some(p)
}

// ----- state -----

/// Slots of a minecart with a chest and of one with a hopper.
pub const CHEST_SLOTS: usize = 27;
pub const HOPPER_SLOTS: usize = 5;
const FUEL_PER_ITEM: i32 = 3600;
const MAX_FUEL: i32 = 32000;

/// A command block minecart's command block (`BaseCommandBlock`).
#[derive(Clone, Debug)]
pub struct CommandCart {
    pub command: String,
    pub success_count: i32,
    pub track_output: bool,
    pub last_output: Option<Tag>,
    pub update_last_execution: bool,
    pub last_execution: i64,
    /// The age (`tickCount`) it last ran at: activator rails run it every 4 ticks at most.
    pub last_activated: u32,
}

impl Default for CommandCart {
    fn default() -> Self {
        CommandCart { command: String::new(), success_count: 0, track_output: true, last_output: None, update_last_execution: true, last_execution: -1, last_activated: 0 }
    }
}

/// What a cart carries.
#[derive(Clone, Debug)]
pub enum Cargo {
    /// Nothing: players and mobs ride it.
    Seat,
    Chest(Box<Chest>),
    Hopper {
        chest: Box<Chest>,
        /// Off while on a powered activator rail.
        enabled: bool,
    },
    Furnace {
        fuel: i32,
        /// The way it drives. Only x and z are saved; the height part it picks up from
        /// following the cart's own movement lives until the cart is unloaded.
        push: [f64; 3],
    },
    Tnt {
        /// -1 until primed.
        fuse: i32,
        power: f32,
        speed_factor: f32,
        /// Who set it off, for the explosion's damage.
        igniter: Option<i32>,
    },
    Command(Box<CommandCart>),
    /// The spawner it carries (`MinecartSpawner.spawner`), working at the block the cart is
    /// in (sim/spawners.rs `base_spawner_tick`).
    Spawner(Box<MobSpawner>),
}

/// One stretch of a cart's way along the track (`NewMinecartBehavior.MinecartStep`): Java
/// clients in a world with the `minecart_improvements` experiment draw the cart along these.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct CartStep {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// How much of the way between two updates this stretch takes (its length, as a rule).
    pub weight: f32,
}

/// A minecart's own state.
#[derive(Clone, Debug)]
pub struct Cart {
    pub on_rails: bool,
    /// The cart faces against the way it rolls (`flipped`).
    pub flipped: bool,
    pub cargo: Cargo,
    /// Explosions the tick asked for (TNT), each with the squared speed that sets its
    /// size; the simulation sets them off.
    pub explosions: Vec<f64>,
    /// An activator rail asked the command block to run.
    pub run_command: bool,
    /// Vanilla's `firstTick` (saved as `HasTicked`): true from being made until the end of
    /// its first tick; a cart read from data starts without it unless the data says so.
    pub first_tick: bool,
    /// Its data say that it shows air, which clients are told as "nothing of its own".
    pub shows_air: bool,
    /// The cart moves by the `minecart_improvements` experiment's rules (set every tick).
    pub experimental: bool,
    /// The stretches it went since the viewers were last told (experimental carts).
    pub steps: Vec<CartStep>,
    /// Where it was rolling when an activator rail threw its rider out: the cart only turns
    /// after that, and the rider lands beside it as it stood then.
    pub threw: Option<f32>,
}

impl Cart {
    /// `getMotionDirection` of a cart that faces `yaw`: a quarter turn clockwise from there (the
    /// other way round when it rolls backwards); with the experiment just where it faces.
    fn way(&self, yaw: f32) -> f32 {
        yaw + if self.experimental { 0.0 } else if self.flipped { 270.0 } else { 90.0 }
    }
}

pub fn cart(m: &Mob) -> Option<&Cart> {
    match &m.kind {
        Kind::Minecart(c) => Some(c),
        _ => None,
    }
}

pub fn cart_mut(m: &mut Mob) -> Option<&mut Cart> {
    match &mut m.kind {
        Kind::Minecart(c) => Some(c),
        _ => None,
    }
}

/// Whether a type is a minecart of any kind.
pub fn is_minecart(ty: u16) -> bool {
    super::super::types::get(ty).is_a(base::ABSTRACTMINECART)
}

/// `isRideable`.
pub fn rideable(m: &Mob) -> bool {
    m.ty == id::MINECART
}

/// `isFurnace`.
pub fn is_furnace(m: &Mob) -> bool {
    m.ty == id::FURNACE_MINECART
}

/// The item a broken cart drops (`getDropItem`): command block and spawner carts leave a
/// plain minecart.
pub fn drop_item(ty: u16) -> &'static str {
    match ty {
        id::CHEST_MINECART => "chest_minecart",
        id::HOPPER_MINECART => "hopper_minecart",
        id::FURNACE_MINECART => "furnace_minecart",
        id::TNT_MINECART => "tnt_minecart",
        _ => "minecart",
    }
}

/// The minecart type an item places, if it is a minecart item.
pub fn of_item(name: &str) -> Option<u16> {
    Some(match name {
        "minecart" => id::MINECART,
        "chest_minecart" => id::CHEST_MINECART,
        "hopper_minecart" => id::HOPPER_MINECART,
        "furnace_minecart" => id::FURNACE_MINECART,
        "tnt_minecart" => id::TNT_MINECART,
        "command_block_minecart" => id::COMMAND_BLOCK_MINECART,
        _ => return None,
    })
}

/// `getDefaultDisplayOffset`.
fn default_display_offset(ty: u16) -> i32 {
    match ty {
        id::CHEST_MINECART => 8,
        id::HOPPER_MINECART => 1,
        _ => 6,
    }
}

/// `setHasFuel`.
fn set_has_fuel(m: &mut Mob, on: bool) {
    if m.data.bool(meta::MINECART_FURNACE_ID_FUEL) != on {
        m.data.set_bool(meta::MINECART_FURNACE_ID_FUEL, on);
    }
}

/// `getMaxSpeed`: 0.4 blocks a tick, half that in water; furnace carts are slower.
fn max_speed(m: &Mob) -> f64 {
    cart_max_speed(m, if m.in_water() { 0.2 } else { 0.4 })
}

/// `AbstractMinecart.getMaxSpeed` from the behaviour's (`base`): furnace carts go slower.
pub fn cart_max_speed(m: &Mob, base: f64) -> f64 {
    if is_furnace(m) {
        if m.in_water() { base * 0.75 } else { base * 0.5 }
    } else {
        base
    }
}

/// `AbstractContainerMenu.getRedstoneSignalFromContainer`.
pub fn fullness(items: &[ItemStack]) -> i32 {
    let mut total = 0.0f32;
    for s in items {
        if !s.is_empty() {
            total += s.count as f32 / (s.max_stack() as i32).min(99) as f32;
        }
    }
    total /= items.len() as f32;
    // Mth.lerpDiscrete(total, 0, 15)
    (total * 14.0).floor() as i32 + (total > 0.0) as i32
}

/// `applyNaturalSlowdown`: rolling friction, by kind. `riderless`: the behaviour's
/// `getKnownMovement` of something nobody's client moves: its motion, for a cart never faster
/// than it can go.
pub fn known_motion(m: &Mob) -> [f64; 3] {
    match &m.kind {
        Kind::Minecart(c) if !c.experimental => [m.vel[0].clamp(-0.4, 0.4), m.vel[1], m.vel[2].clamp(-0.4, 0.4)],
        _ => m.vel,
    }
}

/// `getSlowdownFactor` for a cart nobody rides (0.96, or 0.975 with the experiment).
pub(super) fn natural_slowdown(m: &Mob, c: &mut Cart, v: [f64; 3], riderless: f64) -> [f64; 3] {
    let water = m.in_water();
    // AbstractMinecart.applyNaturalSlowdown
    let base = |v: [f64; 3]| -> [f64; 3] {
        let f = if m.passengers.is_empty() { riderless } else { 0.997 };
        let mut n = [v[0] * f, v[1] * 0.0, v[2] * f];
        if water {
            let w = 0.95_f32 as f64;
            n = [n[0] * w, n[1] * w, n[2] * w];
        }
        n
    };
    match &mut c.cargo {
        Cargo::Chest(chest) | Cargo::Hopper { chest, .. } => {
            let mut keep = 0.98f32;
            if chest.loot_table.is_none() {
                let emptiness = 15 - fullness(&chest.items);
                keep += emptiness as f32 * 0.001;
            }
            if water {
                keep *= 0.95;
            }
            [v[0] * keep as f64, v[1] * 0.0, v[2] * keep as f64]
        }
        Cargo::Furnace { push, .. } => {
            let len2 = |a: [f64; 3]| a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
            let n = if len2(*push) > 1.0e-7 {
                // calculateNewPushAlong: the push turns to follow the way the cart moves.
                if push[0] * push[0] + push[2] * push[2] > 1.0e-4 && hdist2(v) > 0.001 {
                    // push.projectedOn(v).normalize().scale(push.length())
                    let dot = push[0] * v[0] + push[1] * v[1] + push[2] * v[2];
                    let k = 1.0 / len2(v);
                    let p = [v[0] * dot * k, v[1] * dot * k, v[2] * dot * k];
                    let d = len2(p).sqrt();
                    let n = if d < 1.0e-5_f32 as f64 { [0.0; 3] } else { [p[0] / d, p[1] / d, p[2] / d] };
                    let l = len2(*push).sqrt();
                    *push = [n[0] * l, n[1] * l, n[2] * l];
                }
                let mut n = [v[0] * 0.8 + push[0], v[1] * 0.0 + push[1], v[2] * 0.8 + push[2]];
                if water {
                    n = [n[0] * 0.1, n[1] * 0.1, n[2] * 0.1];
                }
                n
            } else {
                [v[0] * 0.98, v[1] * 0.0, v[2] * 0.98]
            };
            base(n)
        }
        _ => base(v),
    }
}

/// What steers a cart on the rails: its first passenger's walking keys, when that is a
/// player (`getLastClientMoveIntent`), as a world direction (x, z).
pub type Intent = Option<[f64; 2]>;

/// `AbstractMinecart.move`: the move, then the blocks it is in and the fall it took.
fn cart_move(m: &mut Mob, cx: &mut Cx, d: [f64; 3]) {
    let old_y = m.pos[1];
    motion::do_move(m, cx, d);
    apply_effects(m, cx);
    motion::fall_after_move(m, cx, m.pos[1] - old_y);
}

/// What `AbstractMinecart.move` does besides the move when a piston moved it `dy` up or down.
/// (With the experiment: `Sim::piston_moves_cart`.)
pub fn piston_moved(m: &mut Mob, cx: &mut Cx, dy: f64) {
    if cart_mut(m).is_some() {
        apply_effects(m, cx);
        motion::fall_after_move(m, cx, dy);
    }
}

/// `AbstractMinecart.applyEffectsFromBlocks`: only the blocks the cart is in now count. A
/// cart that has just landed lands here, before the last stretch of its fall is counted.
fn apply_effects(m: &mut Mob, cx: &mut Cx) {
    let here = Move::straight(m.pos, m.pos);
    motion::block_effects_with(m, cx, Some(&[here]), true);
    m.moves.clear();
}

/// `OldMinecartBehavior.moveAlongTrack`.
fn move_along_track(m: &mut Mob, c: &mut Cart, cx: &mut Cx, p: [i32; 3], r: Rail, intent: Intent) {
    m.fall_distance = 0.0;
    let (mut x, mut y, mut z) = (m.pos[0], m.pos[1], m.pos[2]);
    let old_pos = track_pos(cx.view, x, y, z);
    y = p[1] as f64;
    let power_track = r.kind == RailKind::Powered && r.powered;
    let mut halt_track = r.kind == RailKind::Powered && !r.powered;
    let mut slide = 0.0078125;
    if m.in_water() {
        slide *= 0.2;
    }
    match r.shape {
        shape::ASCENDING_EAST => {
            m.vel[0] += -slide;
            y += 1.0;
        }
        shape::ASCENDING_WEST => {
            m.vel[0] += slide;
            y += 1.0;
        }
        shape::ASCENDING_NORTH => {
            m.vel[2] += slide;
            y += 1.0;
        }
        shape::ASCENDING_SOUTH => {
            m.vel[2] += -slide;
            y += 1.0;
        }
        _ => {}
    }
    let mv = m.vel;
    let (e0, e1) = EXITS[r.shape];
    let mut xd = (e1[0] - e0[0]) as f64;
    let mut zd = (e1[2] - e0[2]) as f64;
    let length = (xd * xd + zd * zd).sqrt();
    if mv[0] * xd + mv[2] * zd < 0.0 {
        xd = -xd;
        zd = -zd;
    }
    let pow = hdist(mv).min(2.0);
    m.vel = [pow * xd / length, mv[1], pow * zd / length];
    // A player on board nudges a slow cart the way it walks.
    if let Some(i) = intent {
        // moveIntent.lengthSqr() > 0 and its normal is not the zero vector.
        let l2 = i[0] * i[0] + i[1] * i[1];
        if l2 > 0.0 && l2.sqrt() >= 1.0e-5_f32 as f64 && hdist2(m.vel) < 0.01 {
            m.vel = [m.vel[0] + i[0] * 0.001, m.vel[1], m.vel[2] + i[1] * 0.001];
            halt_track = false;
        }
    }
    if halt_track {
        if hdist(m.vel) < 0.03 {
            m.vel = [0.0; 3];
        } else {
            m.vel = [m.vel[0] * 0.5, m.vel[1] * 0.0, m.vel[2] * 0.5];
        }
    }
    let x0 = p[0] as f64 + 0.5 + e0[0] as f64 * 0.5;
    let z0 = p[2] as f64 + 0.5 + e0[2] as f64 * 0.5;
    let x1 = p[0] as f64 + 0.5 + e1[0] as f64 * 0.5;
    let z1 = p[2] as f64 + 0.5 + e1[2] as f64 * 0.5;
    xd = x1 - x0;
    zd = z1 - z0;
    let progress = if xd == 0.0 {
        z - p[2] as f64
    } else if zd == 0.0 {
        x - p[0] as f64
    } else {
        ((x - x0) * xd + (z - z0) * zd) * 2.0
    };
    x = x0 + xd * progress;
    z = z0 + zd * progress;
    m.pos = [x, y, z];
    let scale = if m.passengers.is_empty() { 1.0 } else { 0.75 };
    let max = max_speed(m);
    let mv = m.vel;
    cart_move(m, cx, [(scale * mv[0]).clamp(-max, max), 0.0, (scale * mv[2]).clamp(-max, max)]);
    if e0[1] != 0 && floor(m.pos[0]) - p[0] == e0[0] && floor(m.pos[2]) - p[2] == e0[2] {
        m.pos[1] += e0[1] as f64;
    } else if e1[1] != 0 && floor(m.pos[0]) - p[0] == e1[0] && floor(m.pos[2]) - p[2] == e1[2] {
        m.pos[1] += e1[1] as f64;
    }
    m.vel = natural_slowdown(m, c, m.vel, 0.96);
    let new_pos = track_pos(cx.view, m.pos[0], m.pos[1], m.pos[2]);
    if let (Some(np), Some(op)) = (new_pos, old_pos) {
        // Rolling downhill speeds the cart up, uphill slows it.
        let speed = (op[1] - np[1]) * 0.05;
        let v = m.vel;
        let other = hdist(v);
        if other > 0.0 {
            let f = (other + speed) / other;
            m.vel = [v[0] * f, v[1], v[2] * f];
        }
        m.pos[1] = np[1];
    }
    let (xn, zn) = (floor(m.pos[0]), floor(m.pos[2]));
    if xn != p[0] || zn != p[2] {
        // Into the next block: all the speed goes the way it left.
        let v = m.vel;
        let other = hdist(v);
        m.vel = [other * (xn - p[0]) as f64, v[1], other * (zn - p[2]) as f64];
    }
    if power_track {
        let v = m.vel;
        let speed = hdist(v);
        if speed > 0.01 {
            m.vel = [v[0] + v[0] / speed * 0.06, v[1], v[2] + v[2] / speed * 0.06];
        } else {
            // A cart at rest starts away from a solid block at the rail's end.
            let conductor = |dx: i32, dz: i32| registry().info(cx.view.block(p[0] + dx, p[1], p[2] + dz)).has(bflag::CONDUCTOR);
            let (mut dx, mut dz) = (v[0], v[2]);
            if r.shape == shape::EAST_WEST {
                if conductor(-1, 0) {
                    dx = 0.02;
                } else if conductor(1, 0) {
                    dx = -0.02;
                }
            } else if r.shape == shape::NORTH_SOUTH {
                if conductor(0, -1) {
                    dz = 0.02;
                } else if conductor(0, 1) {
                    dz = -0.02;
                }
            } else {
                return;
            }
            m.vel = [dx, v[1], dz];
        }
    }
}

/// `AbstractMinecart.comeOffTrack`: off the rails a cart slides to a stop.
fn come_off_track(m: &mut Mob, cx: &mut Cx) {
    let max = max_speed(m);
    m.vel = [m.vel[0].clamp(-max, max), m.vel[1], m.vel[2].clamp(-max, max)];
    if m.on_ground {
        m.vel = [m.vel[0] * 0.5, m.vel[1] * 0.5, m.vel[2] * 0.5];
    }
    let v = m.vel;
    cart_move(m, cx, v);
    if !m.on_ground {
        let drag = 0.95_f32 as f64;
        m.vel = [m.vel[0] * drag, m.vel[1] * drag, m.vel[2] * drag];
    }
}

/// Whether this is a hopper cart that is switched on (no live activator rail under it).
/// A spawner minecart's spawner.
pub fn spawner_mut(m: &mut Mob) -> Option<&mut MobSpawner> {
    match cart_mut(m) {
        Some(Cart { cargo: Cargo::Spawner(s), .. }) => Some(s),
        _ => None,
    }
}

pub fn hopper_enabled(m: &Mob) -> bool {
    matches!(cart(m), Some(Cart { cargo: Cargo::Hopper { enabled: true, .. }, .. }))
}

/// `primeFuse`: a TNT cart starts its four seconds.
fn prime(m: &mut Mob, c: &mut Cart, cx: &mut Cx, source: Option<i32>) {
    if !cx.tnt_explodes {
        return;
    }
    if let Cargo::Tnt { fuse, igniter, .. } = &mut c.cargo {
        *fuse = 80;
        if source.is_some() && igniter.is_none() {
            *igniter = source;
        }
        cx.push(Action::EntityEvent { id: m.id, event: 70 });
        if !m.silent {
            cx.push(Action::Sound { java: "entity.tnt.primed", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 4, mob: None, block: 0 });
        }
    }
}

/// `activateMinecart`: what an activator rail under the cart does to it.
pub fn activate(m: &mut Mob, c: &mut Cart, cx: &mut Cx, powered: bool) {
    let mut threw = None;
    match &mut c.cargo {
        Cargo::Seat => {
            if powered {
                if !m.passengers.is_empty() {
                    threw = Some(c.way(m.yaw));
                    cx.push(Action::Eject { vehicle: m.id, at: m.pos });
                }
                if m.data.int(meta::VEHICLE_ENTITY_ID_HURT) == 0 {
                    let dir = m.data.int(meta::VEHICLE_ENTITY_ID_HURTDIR);
                    m.data.set_int(meta::VEHICLE_ENTITY_ID_HURTDIR, -dir);
                    m.data.set_int(meta::VEHICLE_ENTITY_ID_HURT, 10);
                    m.data.set_float(meta::VEHICLE_ENTITY_ID_DAMAGE, 50.0);
                    m.tracker.sync_velocity = true;
                }
            }
        }
        Cargo::Hopper { enabled, .. } => *enabled = !powered,
        Cargo::Tnt { fuse, .. } => {
            if powered && *fuse < 0 {
                prime(m, c, cx, None);
            }
        }
        Cargo::Command(cmd) => {
            if powered && m.age.wrapping_sub(cmd.last_activated) >= 4 {
                cmd.last_activated = m.age;
                c.run_command = true;
            }
        }
        _ => {}
    }
    c.threw = threw;
}

/// `setOldPosAndRot`, `tickCount++`.
pub fn turn_begins(m: &mut Mob) {
    m.old_pos = m.pos;
    m.old_yaw = m.yaw;
    m.age = m.age.wrapping_add(1);
}

/// The turn of a cart nobody rides, up to the pushes (`bumps`). False: it is over already.
pub fn rolls(m: &mut Mob, cx: &mut Cx) -> bool {
    turn_begins(m);
    let on = tick_start(m, cx);
    if on {
        tick_move(m, cx, None);
    }
    on
}

/// Whether what a cart carries has something to do after its turn (`Sim::cart_done`).
#[inline]
pub fn wants_more(m: &Mob) -> bool {
    cart(m).is_some_and(|c| !c.explosions.is_empty() || c.run_command || matches!(c.cargo, Cargo::Spawner(_) | Cargo::Hopper { enabled: true, .. }))
}

/// The start of `AbstractMinecart.tick`: the wobble fades, and a cart that fell out of the
/// world is gone. False when it is, or when it goes through a portal.
pub fn tick_start(m: &mut Mob, cx: &mut Cx) -> bool {
    super::tick_hurt(m);
    // checkBelowWorld -> onBelowWorld: discard.
    if m.pos[1] < (cx.dim.min_y - 64) as f64 {
        BEHAVIOR.removed(m, cx);
        return false;
    }
    !super::super::portal::handle(m, cx)
}

/// `AbstractMinecart.getDefaultGravity`.
pub fn gravity(m: &Mob) -> f64 {
    if m.in_water() { 0.005 } else { 0.04 }
}

pub fn apply_gravity(m: &mut Mob) {
    if !m.no_gravity {
        m.vel[1] += -gravity(m);
    }
}

/// `OldMinecartBehavior.tick` up to the turn of the cart: gravity, the rails (or the
/// ground), the blocks it ends in, and its facing.
pub fn tick_move(m: &mut Mob, cx: &mut Cx, intent: Intent) {
    let Kind::Minecart(mut c) = std::mem::take(&mut m.kind) else { return };
    apply_gravity(m);
    let p = rail_pos(m, cx.view);
    let r = rail(cx.view.block(p[0], p[1], p[2]));
    c.on_rails = r.is_some();
    match r {
        Some(r) => {
            move_along_track(m, &mut c, cx, p, r, intent);
            if r.kind == RailKind::Activator {
                activate(m, &mut c, cx, r.powered);
            }
        }
        None => {
            // The cart is whole while it moves: a TNT cart that lands may blow up.
            m.kind = Kind::Minecart(c);
            come_off_track(m, cx);
            apply_effects(m, cx);
            return settle(m);
        }
    }
    m.kind = Kind::Minecart(c);
    apply_effects(m, cx);
    settle(m);
    lie_on_rail(m, cx.view);
}

/// Turns and leans a cart as the plugin's rail goes that it is on. On the game's own a client works
/// that out by itself, whichever way the cart faces, and is told of no lean; it does not take a
/// plugin's for a rail, and draws the cart as it is told.
fn lie_on_rail(m: &mut Mob, view: &dyn BlockView) {
    /// `AbstractMinecartRenderer`: 73 times the arc tangent of the sine of 45 degrees.
    const LEAN: f32 = 44.93;
    m.pitch = 0.0;
    let [x, y, z] = rail_pos(m, view);
    let state = view.block(x, y, z);
    let Some(r) = rail(state).filter(|_| registry().is_custom(state)) else { return };
    let (a, b) = EXITS[r.shape];
    // (It faces along x at no degrees.) One that has moved faces the way it went; one that was put
    // there and never moved may stand across the rail.
    let along = ((b[2] - a[2]) as f32).atan2((b[0] - a[0]) as f32).to_degrees();
    let off = super::super::wrap_degrees(m.yaw - along);
    if (50.0..130.0).contains(&off.abs()) {
        m.yaw = along;
    }
    if shape::is_slope(r.shape) {
        // It leans back when it faces up the slope.
        let high = if a[1] > b[1] { a } else { b };
        let yaw = (m.yaw as f64).to_radians();
        m.pitch = if yaw.cos() * high[0] as f64 + yaw.sin() * high[2] as f64 >= 0.0 { LEAN } else { -LEAN };
    }
}

/// The end of `OldMinecartBehavior.tick`'s move: the cart faces the way it went.
fn settle(m: &mut Mob) {
    let Kind::Minecart(mut c) = std::mem::take(&mut m.kind) else { return };
    m.pitch = 0.0;
    let (xd, zd) = (m.old_pos[0] - m.pos[0], m.old_pos[2] - m.pos[2]);
    if xd * xd + zd * zd > 0.001 {
        m.yaw = (super::super::atan2(zd, xd) * 180.0 / std::f64::consts::PI) as f32;
        if c.flipped {
            m.yaw += 180.0;
        }
    }
    let rot_diff = super::super::wrap_degrees(m.yaw - m.old_yaw) as f64;
    if !(-170.0..170.0).contains(&rot_diff) {
        m.yaw += 180.0;
        c.flipped = !c.flipped;
    }
    m.pitch %= 360.0;
    m.yaw %= 360.0;
    m.head_yaw = m.yaw;
    m.kind = Kind::Minecart(c);
}

/// The end of the tick, after the cart pushed what it touches: the fluids it is in, lava,
/// and what its cargo does each tick (fuel burning down, the fuse).
pub fn tick_end(m: &mut Mob, cx: &mut Cx) {
    // (A summoned cart, or one from disk, has had its first tick already: `HasTicked` says the
    // opposite. In water it splashes at once.)
    let first = cart_mut(m).is_some_and(|c| std::mem::take(&mut c.first_tick));
    motion::update_fluid_interaction(m, cx, first);
    if m.in_lava() {
        motion::lava_ignite_and_hurt(m, cx);
        m.fall_distance *= 0.5;
    }
    if m.removed {
        return;
    }
    let Kind::Minecart(mut c) = std::mem::take(&mut m.kind) else { return };
    match &mut c.cargo {
        Cargo::Furnace { fuel, push } => {
            if *fuel > 0 {
                *fuel -= 1;
            }
            if *fuel <= 0 {
                *push = [0.0; 3];
            }
            let has = *fuel > 0;
            set_has_fuel(m, has);
        }
        Cargo::Tnt { fuse, .. } => {
            if *fuse > 0 {
                *fuse -= 1;
            } else if *fuse == 0 {
                c.explosions.push(hdist2(m.vel));
            }
            if m.h_collision {
                let speed2 = hdist2(m.vel);
                if speed2 >= 0.01_f32 as f64 {
                    c.explosions.push(speed2);
                }
            }
        }
        _ => {}
    }
    m.kind = Kind::Minecart(c);
}

// ----- pushing -----

/// `AbstractMinecart.push(entity)` for an entity that is not a cart: the cart rolls away
/// from it. Returns the push the entity gets back (x, z), a quarter as strong.
pub fn pushed_by(cart: &mut Mob, other: [f64; 3]) -> Option<[f64; 2]> {
    let (xa, za) = push_dir(cart.pos, other)?;
    cart.vel = [cart.vel[0] - xa, cart.vel[1], cart.vel[2] - za];
    cart.tracker.force = true;
    Some([xa / 4.0, za / 4.0])
}

/// The start of `AbstractMinecart.push`: the direction to the other entity, scaled.
fn push_dir(this: [f64; 3], other: [f64; 3]) -> Option<(f64, f64)> {
    let (mut xa, mut za) = (other[0] - this[0], other[2] - this[2]);
    let mut dd = xa * xa + za * za;
    if dd < 1.0e-4_f32 as f64 {
        return None;
    }
    dd = dd.sqrt();
    xa /= dd;
    za /= dd;
    let pow = (1.0 / dd).min(1.0);
    xa *= pow;
    za *= pow;
    xa *= 0.1_f32 as f64;
    za *= 0.1_f32 as f64;
    xa *= 0.5;
    za *= 0.5;
    Some((xa, za))
}

/// What of a cart matters when two of them push each other.
#[derive(Clone, Copy, Debug)]
pub struct Pushed {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    furnace: bool,
    /// Viewers have to be told how fast it goes (`needsSync`).
    pub force: bool,
}

impl Pushed {
    fn of(m: &Mob) -> Pushed {
        Pushed { pos: m.pos, vel: m.vel, yaw: m.yaw, furnace: is_furnace(m), force: false }
    }

    /// As the others see it.
    pub fn seen(e: &Ent) -> Pushed {
        Pushed { pos: e.pos, vel: e.vel, yaw: e.yaw, furnace: e.ty == id::FURNACE_MINECART, force: false }
    }

    fn goes_on(&self, m: &mut Mob) {
        m.vel = self.vel;
        m.tracker.force |= self.force;
    }

    fn add(&mut self, x: f64, z: f64) {
        if x.is_finite() && z.is_finite() {
            self.vel = [self.vel[0] + x, self.vel[1], self.vel[2] + z];
            self.force = true;
        }
    }
}

/// `this.push(other)` between two carts that are in the world.
pub fn push_cart(this: &mut Mob, other: &mut Mob, experimental: bool) {
    let (mut a, mut b) = (Pushed::of(this), Pushed::of(other));
    share_speed(&mut a, &mut b, experimental);
    a.goes_on(this);
    b.goes_on(other);
}

/// `this.push(other)` between two carts (`pushOtherMinecart`): when they meet along the
/// way `this` faces they share their speed, a furnace cart keeping most of its own. With
/// the experiment (`experimental`) they always do.
fn share_speed(this: &mut Pushed, other: &mut Pushed, experimental: bool) {
    let Some((xa, za)) = push_dir(this.pos, other.pos) else { return };
    if !experimental {
        let (xo, zo) = (other.pos[0] - this.pos[0], other.pos[2] - this.pos[2]);
        let l = (xo * xo + zo * zo).sqrt();
        let dir = if l < 1.0e-5_f32 as f64 { [0.0, 0.0] } else { [xo / l, zo / l] };
        let (fx, fz) = (super::super::cos(this.yaw * super::super::DEG) as f64, super::super::sin(this.yaw * super::super::DEG) as f64);
        let fl = (fx * fx + fz * fz).sqrt();
        let facing = if fl < 1.0e-5_f32 as f64 { [0.0, 0.0] } else { [fx / fl, fz / fl] };
        let dot = (dir[0] * facing[0] + dir[1] * facing[1]).abs();
        if dot < 0.8_f32 as f64 {
            return;
        }
    }
    let (mv, ev) = (this.vel, other.vel);
    if other.furnace && !this.furnace {
        this.vel = [mv[0] * 0.2, mv[1], mv[2] * 0.2];
        this.add(ev[0] - xa, ev[2] - za);
        other.vel = [ev[0] * 0.95, ev[1], ev[2] * 0.95];
    } else if !other.furnace && this.furnace {
        other.vel = [ev[0] * 0.2, ev[1], ev[2] * 0.2];
        other.add(mv[0] + xa, mv[2] + za);
        this.vel = [mv[0] * 0.95, mv[1], mv[2] * 0.95];
    } else {
        let xdd = (ev[0] + mv[0]) / 2.0;
        let zdd = (ev[2] + mv[2]) / 2.0;
        this.vel = [mv[0] * 0.2, mv[1], mv[2] * 0.2];
        this.add(xdd - xa, zdd - za);
        other.vel = [ev[0] * 0.2, ev[1], ev[2] * 0.2];
        other.add(xdd + xa, zdd + za);
    }
}

/// The other carts a cart that has rolled bumps into, each as the push leaves it (`bumps`).
pub type Bumped = smallvec::SmallVec<[(i32, Pushed); 4]>;

/// `pushAndPickupEntities` of a cart nobody rides that touches nobody but carts. It gets its
/// share of each push here; what the others get is for the caller to pass on. `None`: it touches
/// somebody else, or (`waits`) one who was shoved and doesn't know yet.
pub fn bumps(m: &mut Mob, scene: &Scene, waits: impl Fn(i32) -> bool) -> Option<Bumped> {
    let all = picks_up(m);
    let met = scene.bumped(&reach(m), m.id);
    let mut out = Bumped::new();
    if met.is_empty() {
        return Some(out);
    }
    if all && !scene.teams().rules.is_empty() || met.iter().any(|e| if is_minecart(e.ty) { waits(e.id) } else { all }) {
        return None;
    }
    let mut me = Pushed::of(m);
    for e in met.into_iter().filter(|e| is_minecart(e.ty) && e.pushable()) {
        let mut other = Pushed::seen(e);
        share_speed(&mut other, &mut me, false);
        out.push((e.id, other));
    }
    me.goes_on(m);
    Some(out)
}

/// `Entity.push(entity)` as a living entity (or a boat) at `this` does it to something at
/// `other`: the push each side would get, (x, z) for `this` and for `other`; the caller
/// applies each to the side that can be pushed.
pub fn entity_push(this: [f64; 3], other: [f64; 3]) -> Option<([f64; 2], [f64; 2])> {
    let (mut xa, mut za) = (other[0] - this[0], other[2] - this[2]);
    let mut dd = xa.abs().max(za.abs());
    if dd < 0.01_f32 as f64 {
        return None;
    }
    dd = dd.sqrt();
    xa /= dd;
    za /= dd;
    let pow = (1.0 / dd).min(1.0);
    xa *= pow;
    za *= pow;
    xa *= 0.05_f32 as f64;
    za *= 0.05_f32 as f64;
    Some(([-xa, -za], [xa, za]))
}

/// The box a cart reaches around itself for what it pushes or picks up
/// (`pushAndPickupEntities`).
pub fn reach(m: &Mob) -> Aabb {
    m.bb().inflate(0.2_f32 as f64, 0.0, 0.2_f32 as f64)
}

/// Whether the cart is rolling fast enough to scoop up mobs (and to shove players).
pub fn picks_up(m: &Mob) -> bool {
    rideable(m) && hdist2(m.vel) >= 0.01
}

// ----- the behaviour -----

pub struct CartBehavior;
pub static BEHAVIOR: CartBehavior = CartBehavior;

impl CartBehavior {
    /// `remove` with a reason that destroys (killed, discarded): a chest's contents spill.
    pub fn removed(&self, m: &mut Mob, cx: &mut Cx) {
        if let Kind::Minecart(mut c) = std::mem::take(&mut m.kind) {
            if let Cargo::Chest(chest) | Cargo::Hopper { chest, .. } = &mut c.cargo {
                chest.spill(m, cx);
            }
            m.kind = Kind::Minecart(c);
        }
        m.removed = true;
    }

    /// `destroy(level, source)`: broken into its item; a TNT cart broken by fire, an
    /// explosion or while rolling lights its fuse instead.
    fn destroy(&self, m: &mut Mob, cx: &mut Cx, d: &Damage) {
        if m.ty == id::TNT_MINECART {
            let speed2 = hdist2(m.vel);
            if ignites_tnt(d, cx) || speed2 >= 0.01_f32 as f64 {
                let Kind::Minecart(mut c) = std::mem::take(&mut m.kind) else { return };
                if matches!(c.cargo, Cargo::Tnt { fuse, .. } if fuse < 0) {
                    prime(m, &mut c, cx, d.attacker);
                    let short = m.rng.int(20) + m.rng.int(20);
                    if let Cargo::Tnt { fuse, .. } = &mut c.cargo {
                        *fuse = short;
                    }
                }
                m.kind = Kind::Minecart(c);
                return;
            }
        }
        super::heard(m, cx, GameEvent::EntityDie, Some(m.id));
        super::drop_item(m, cx, drop_item(m.ty));
        let chest = matches!(&m.kind, Kind::Minecart(c) if matches!(c.cargo, Cargo::Chest(_) | Cargo::Hopper { .. }));
        self.removed(m, cx);
        if chest {
            super::anger_piglins(cx, d);
        }
    }
}

/// `damageSourceIgnitesTnt`: a burning projectile, fire or an explosion.
fn ignites_tnt(d: &Damage, cx: &Cx) -> bool {
    match d.direct.and_then(|i| cx.scene.get(i)).filter(|e| super::super::projectile::is_flown(e.ty)) {
        Some(e) => e.has(Ent::ON_FIRE),
        None => d.kind.is_fire() || d.kind.is_explosion(),
    }
}

impl Behavior for CartBehavior {
    fn create(&self, m: &mut Mob) {
        let cargo = match m.ty {
            id::CHEST_MINECART => Cargo::Chest(Box::new(Chest::new(CHEST_SLOTS))),
            id::HOPPER_MINECART => Cargo::Hopper { chest: Box::new(Chest::new(HOPPER_SLOTS)), enabled: true },
            id::FURNACE_MINECART => Cargo::Furnace { fuel: 0, push: [0.0; 3] },
            id::TNT_MINECART => Cargo::Tnt { fuse: -1, power: 4.0, speed_factor: 1.0, igniter: None },
            id::COMMAND_BLOCK_MINECART => Cargo::Command(Box::default()),
            id::SPAWNER_MINECART => Cargo::Spawner(Box::new(MobSpawner::load(None))),
            _ => Cargo::Seat,
        };
        m.kind = Kind::Minecart(Box::new(Cart { on_rails: false, flipped: false, cargo, explosions: Vec::new(), run_command: false, first_tick: true, shows_air: false, experimental: false, threw: None, steps: Vec::new() }));
        super::define_data(m);
        m.data.define(meta::ABSTRACT_MINECART_ID_DISPLAY_OFFSET, super::super::data::Value::Int(default_display_offset(m.ty)));
        m.yaw = 0.0;
        m.head_yaw = 0.0;
        m.body_yaw = 0.0;
    }

    fn pushable(&self, _m: &Mob) -> bool {
        true
    }

    // ----- riding -----

    /// `getPassengerAttachmentPoint`: villagers and wandering traders sit on the floor of
    /// the cart.
    fn seat_for(&self, m: &Mob, index: usize, who: u16) -> [f64; 3] {
        if matches!(who, id::VILLAGER | id::WANDERING_TRADER) { [0.0; 3] } else { ride::default_seat(m, index) }
    }
    /// Only the plain minecart takes a passenger, and one at most.
    /// `getDismountLocationForPassenger`: a free spot beside the cart (to the right of the
    /// way it rolls first), on its level, a block up or a block down.
    fn dismount_to(&self, m: &Mob, v: &dyn BlockView, _yaw: f32, _width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        let offsets = ride::offsets_for(cart(m).map_or(m.yaw, |c| c.threw.unwrap_or_else(|| c.way(m.yaw))));
        let [bx, by, bz] = m.block_pos();
        for &(w, h, pose) in poses {
            let reach = (w.min(1.0)) / 2.0;
            // POSE_DISMOUNT_HEIGHTS: swimming (3) never tries the block below.
            let heights: &[i32] = if pose == 3 { &[0, 1] } else { &[0, 1, -1] };
            for &dy in heights {
                for o in offsets {
                    let (x, y, z) = (bx + o[0], by + dy, bz + o[1]);
                    let floor = ride::block_floor_height(v, x, y, z);
                    if !ride::floor_valid(floor) {
                        continue;
                    }
                    let at = [x as f64 + 0.5, y as f64 + floor, z as f64 + 0.5];
                    let b = Aabb { min: [at[0] - reach, at[1], at[2] - reach], max: [at[0] + reach, at[1] + h, at[2] + reach] };
                    if ride::can_dismount_to(v, &b) {
                        return Some((at, Some(pose)));
                    }
                }
            }
        }
        None
    }

    // ----- ticking: the simulation's cart pass does it all -----

    /// A TNT cart that lands after a fall of three blocks or more explodes
    /// (`MinecartTNT.causeFallDamage`).
    fn check_fall_damage(&self, m: &mut Mob, _cx: &mut Cx) -> bool {
        if m.on_ground && m.fall_distance >= 3.0 && m.ty == id::TNT_MINECART {
            let power = m.fall_distance / 10.0;
            if let Some(c) = cart_mut(m) {
                c.explosions.push(power * power);
            }
        }
        false
    }

    // ----- damage -----

    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> bool {
        let tnt = m.ty == id::TNT_MINECART;
        if tnt && !m.removed {
            // A burning arrow sets a TNT cart off at once.
            let arrow = d.direct.and_then(|i| cx.scene.get(i)).filter(|e| super::super::projectile::class(e.ty) == Some(super::super::projectile::Class::Arrow) && e.has(Ent::ON_FIRE));
            if let Some(a) = arrow {
                let speed2 = a.vel[0] * a.vel[0] + a.vel[1] * a.vel[1] + a.vel[2] * a.vel[2];
                // (An arrow that is nobody's is its own doer: `DamageSources.arrow`.)
                let by = d.attacker.or(d.direct);
                if let Some(c) = cart_mut(m) {
                    if let Cargo::Tnt { igniter, .. } = &mut c.cargo {
                        *igniter = by;
                    }
                    c.explosions.push(speed2);
                }
                cx.push(Action::VehicleBlast(m.id));
                // It is gone by the time the rest would be looked at.
                if cx.tnt_explodes || matches!(cart(m).map(|c| &c.cargo), Some(Cargo::Tnt { fuse, .. }) if *fuse >= 0) {
                    return true;
                }
            }
        }
        let destroys = tnt && ignites_tnt(&d, cx);
        match super::hurt(m, cx, &d, amount, destroys) {
            Hurt::No => false,
            Hurt::Wobble => true,
            Hurt::Broke { drop: false } => {
                self.removed(m, cx);
                true
            }
            Hurt::Broke { drop: true } => {
                self.destroy(m, cx, &d);
                true
            }
        }
    }

    /// `Entity.kill` (and `/kill`): gone, a chest's contents on the ground.
    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.removed(m, cx);
        super::heard(m, cx, GameEvent::EntityDie, Some(m.id));
        true
    }

    // ----- players -----

    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        let sneaking = player.has(Ent::CROUCHING);
        match m.ty {
            id::MINECART => {
                if !sneaking && m.passengers.is_empty() {
                    cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
                    Interact::Success
                } else {
                    Interact::Pass
                }
            }
            id::CHEST_MINECART | id::HOPPER_MINECART => {
                cx.push(Action::OpenVehicle { player: player.id, vehicle: m.id });
                Interact::Success
            }
            id::FURNACE_MINECART => {
                // addFuel: each coal or charcoal burns three minutes (the tank holds eight);
                // the cart then drives away from whoever fed it.
                let is_fuel = crate::data::items::tags().item("furnace_minecart_fuel").is_some_and(|t| t.contains(item.id));
                let pos = m.pos;
                let mut fed = false;
                if let Some(Cart { cargo: Cargo::Furnace { fuel, push }, .. }) = cart_mut(m) {
                    if is_fuel && *fuel + FUEL_PER_ITEM <= MAX_FUEL {
                        *fuel += FUEL_PER_ITEM;
                        if *fuel > 0 {
                            *push = [pos[0] - player.pos[0], 0.0, pos[2] - player.pos[2]];
                        }
                        fed = true;
                    }
                }
                if fed {
                    let mut left = item.clone();
                    left.shrink(1);
                    Interact::Consume(left)
                } else {
                    Interact::Success
                }
            }
            id::COMMAND_BLOCK_MINECART => {
                // canUseGameMasterBlocks: a Java client opens the screen itself, a Bedrock
                // one is told to (the operator half of the check is made there, and again
                // when the command is set).
                if player.has(Ent::CREATIVE) {
                    cx.push(Action::OpenVehicle { player: player.id, vehicle: m.id });
                    Interact::Success
                } else {
                    Interact::Pass
                }
            }
            _ => Interact::Pass,
        }
    }

    // ----- saving -----

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(cart) = cart(m) else { return };
        let display = m.data.get(meta::ABSTRACT_MINECART_ID_CUSTOM_DISPLAY_BLOCK);
        if let super::super::data::Value::State(s) = display {
            if *s != 0 || cart.shows_air {
                c.insert("DisplayState", crate::world::chunk::state_tag(*s));
            }
        }
        let offset = m.data.int(meta::ABSTRACT_MINECART_ID_DISPLAY_OFFSET);
        if offset != default_display_offset(m.ty) {
            c.insert("DisplayOffset", Tag::Int(offset));
        }
        c.insert("FlippedRotation", Tag::Byte(cart.flipped as i8));
        // `firstTick`, which vanilla saves under this name: true only until the first tick.
        c.insert("HasTicked", Tag::Byte(cart.first_tick as i8));
        match &cart.cargo {
            Cargo::Seat => {}
            Cargo::Chest(chest) => chest.save(c),
            Cargo::Hopper { chest, enabled } => {
                chest.save(c);
                c.insert("Enabled", Tag::Byte(*enabled as i8));
            }
            Cargo::Furnace { fuel, push } => {
                c.insert("PushX", Tag::Double(push[0]));
                c.insert("PushZ", Tag::Double(push[2]));
                c.insert("Fuel", Tag::Short(*fuel as i16));
            }
            Cargo::Tnt { fuse, power, speed_factor, .. } => {
                c.insert("fuse", Tag::Int(*fuse));
                if *power != 4.0 {
                    c.insert("explosion_power", Tag::Float(*power));
                }
                if *speed_factor != 1.0 {
                    c.insert("explosion_speed_factor", Tag::Float(*speed_factor));
                }
            }
            Cargo::Command(cmd) => {
                c.insert("Command", Tag::String(cmd.command.clone()));
                c.insert("SuccessCount", Tag::Int(cmd.success_count));
                c.insert("TrackOutput", Tag::Byte(cmd.track_output as i8));
                if cmd.track_output {
                    if let Some(o) = &cmd.last_output {
                        c.insert("LastOutput", o.clone());
                    }
                }
                c.insert("UpdateLastExecution", Tag::Byte(cmd.update_last_execution as i8));
                if cmd.update_last_execution && cmd.last_execution != -1 {
                    c.insert("LastExecution", Tag::Long(cmd.last_execution));
                }
            }
            // `BaseSpawner.save`.
            Cargo::Spawner(s) => {
                for (k, v) in s.save().0.iter() {
                    c.insert(k.clone(), v.clone());
                }
            }
        }
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        let display = c.get("DisplayState").and_then(crate::world::chunk::state_of);
        m.data.set(meta::ABSTRACT_MINECART_ID_CUSTOM_DISPLAY_BLOCK, super::super::data::Value::State(display.unwrap_or(0)));
        m.data.set_int(meta::ABSTRACT_MINECART_ID_DISPLAY_OFFSET, c.int("DisplayOffset").map_or(default_display_offset(m.ty), |v| v as i32));
        let flag = |k: &str, d: bool| c.bool(k).unwrap_or(d);
        let flipped = flag("FlippedRotation", false);
        let first_tick = flag("HasTicked", false);
        let Some(state) = cart_mut(m) else { return };
        state.flipped = flipped;
        state.first_tick = first_tick;
        state.shows_air = display == Some(0);
        match &mut state.cargo {
            Cargo::Seat => {}
            Cargo::Chest(chest) => chest.load(c),
            Cargo::Hopper { chest, enabled } => {
                chest.load(c);
                *enabled = flag("Enabled", true);
            }
            Cargo::Furnace { fuel, push } => {
                *push = [c.float("PushX").unwrap_or(0.0), 0.0, c.float("PushZ").unwrap_or(0.0)];
                // (Whether it burns is said with its next tick, not here.)
                *fuel = c.short("Fuel").unwrap_or(0) as i32;
            }
            Cargo::Tnt { fuse, power, speed_factor, .. } => {
                *fuse = c.int("fuse").map_or(-1, |v| v as i32);
                *power = (c.float("explosion_power").unwrap_or(4.0) as f32).clamp(0.0, 128.0);
                *speed_factor = (c.float("explosion_speed_factor").unwrap_or(1.0) as f32).clamp(0.0, 128.0);
            }
            Cargo::Command(cmd) => {
                cmd.command = c.str("Command").unwrap_or("").to_string();
                cmd.success_count = c.int("SuccessCount").unwrap_or(0) as i32;
                cmd.track_output = flag("TrackOutput", true);
                cmd.last_output = c.get("LastOutput").filter(|_| cmd.track_output).and_then(|t| crate::game::component_format::text(t).val);
                cmd.update_last_execution = flag("UpdateLastExecution", true);
                cmd.last_execution = if cmd.update_last_execution { c.long("LastExecution").unwrap_or(-1) } else { -1 };
            }
            // `BaseSpawner.load`, from the spawner's own keys of the cart's data.
            Cargo::Spawner(s) => {
                let mut kept = Compound::default();
                for k in ["Delay", "MinSpawnDelay", "MaxSpawnDelay", "SpawnCount", "MaxNearbyEntities", "RequiredPlayerRange", "SpawnRange", "SpawnData", "SpawnPotentials"] {
                    if let Some(v) = c.get(k) {
                        kept.insert(k, v.clone());
                    }
                }
                // `load` tells a spawner that has read nothing from one read from data by the
                // keys it is given; a cart that is loaded has always read.
                kept.insert("Delay", c.get("Delay").cloned().unwrap_or(Tag::Short(20)));
                **s = MobSpawner::load(Some(&kept));
            }
        }
        if let Some(Cart { cargo: Cargo::Command(cmd), .. }) = cart(m) {
            let (command, output) = (cmd.command.clone(), cmd.last_output.clone());
            sync_command(m, &command, output);
        }
    }
}

/// `MinecartCommandBase.onUpdated`: the command and its last output as clients see them
/// (the cart's screen shows both).
/// Data was read into the command cart `old`, which made `new` of it. What clients are told of its answer is
/// an empty text if there is none, and being told that makes it the cart's answer (`onSyncedDataUpdated`).
pub fn command_read(old: &Mob, new: &mut Mob) {
    let (Some(Cart { cargo: Cargo::Command(was), .. }), Some(Cart { cargo: Cargo::Command(cmd), .. })) = (cart(old), cart_mut(new)) else { return };
    let empty = Tag::String(String::new());
    if cmd.last_output.is_none() && was.last_output.as_ref().is_some_and(|t| *t != empty) {
        cmd.last_output = Some(empty);
    }
}

pub fn sync_command(m: &mut Mob, command: &str, output: Option<Tag>) {
    m.data.set(meta::MINECART_COMMAND_BLOCK_ID_COMMAND_NAME, super::super::data::Value::Str(command.into()));
    m.data.set(meta::MINECART_COMMAND_BLOCK_ID_LAST_OUTPUT, super::super::data::Value::Text(output.map(std::sync::Arc::new)));
}
