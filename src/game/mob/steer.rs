//! Players steering living mounts: saddled horses and camels, pigs and striders with
//! something on a stick, harnessed ghasts (vanilla `LivingEntity.travelRidden`,
//! `ServerGamePacketListenerImpl.handleMoveVehicle`, `PlayerRideableJumping`).
//!
//! A Java client moves the mount it steers itself and tells the server where it went; the
//! server walks the mount there (`client_moves`) and otherwise only turns it and plays its
//! part of the ride. A Bedrock client leaves the moving to the server, as Mojang's own
//! server has it: the mount then runs the same rules here that a Java client runs there,
//! from the stick and the jump key the rider holds (`travel_ridden`).

use super::kinds::Kind;
use super::scene::Ent;
use super::types_gen::{id, meta};
use super::vehicle::boat::key;
use super::{Action, Cx, Mob, motion, sin, wrap_degrees};
use crate::nbt::{Compound, Tag};

/// Where a client that steers a vehicle says it went (Java `MOVE_VEHICLE`).
#[derive(Clone, Copy, Debug)]
pub struct ClientMove {
    pub player: i32,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// None: the client does not say (Bedrock), the server's own finding stands.
    pub on_ground: Option<bool>,
}

/// What a player steering a living mount asked for since the mount's last tick.
#[derive(Clone, Debug)]
pub struct Steer {
    pub moves: Vec<ClientMove>,
    /// `START_RIDING_JUMP`: the client let go of the jump key with this charge (0 to 100).
    pub jump: Option<i32>,
    /// How long a Bedrock rider has held the jump key (-1: not held).
    pub held: i32,
}

impl Default for Steer {
    fn default() -> Self {
        Steer { moves: Vec::new(), jump: None, held: -1 }
    }
}

/// The keys of a player who rides something (`ToGame::Input`).
#[derive(Clone, Copy, Debug, Default)]
pub struct RideInput {
    pub player: i32,
    /// `boat::key` bits.
    pub keys: u8,
    /// Sideways (left is positive) and ahead, -1 to 1.
    pub stick: [f32; 2],
    /// The client leaves moving its mount to the server.
    pub server: bool,
}

/// The player steering a mount, as the mount's tick sees it.
pub struct Rider {
    pub ent: Ent,
    pub input: RideInput,
}

/// The player steering this mob (`getControllingPassenger() instanceof Player`).
pub fn rider(m: &Mob, cx: &Cx) -> Option<Rider> {
    m.steer.as_ref()?;
    let ent = m.controller.filter(|_| !m.controlled_by_mob).and_then(|c| cx.scene.get(c))?.clone();
    let input = cx.scene.riders.iter().find(|r| r.player == ent.id).copied().unwrap_or(RideInput { player: ent.id, ..RideInput::default() });
    Some(Rider { ent, input })
}

/// One step of `handleMoveVehicle`: the vehicle moves through the world to where the client
/// says it is. A client that ends up more than a quarter block from where the server gets,
/// or inside something the vehicle was not inside before, is put back and told where the
/// vehicle is. `first_good` is where the vehicle was at the start of the tick. Whether the
/// move was taken.
pub fn follow(m: &mut Mob, cx: &mut Cx, mv: &ClientMove, first_good: [f64; 3]) -> bool {
    let old = m.pos;
    let far = [mv.pos[0] - first_good[0], mv.pos[1] - first_good[1], mv.pos[2] - first_good[2]];
    let moved2 = far[0] * far[0] + far[1] * far[1] + far[2] * far[2];
    let vel2 = m.vel[0] * m.vel[0] + m.vel[1] * m.vel[1] + m.vel[2] * m.vel[2];
    if moved2 - vel2 > 100.0 {
        // "moved too quickly"
        cx.push(Action::VehiclePos { player: mv.player, vehicle: m.id });
        return false;
    }
    let old_box = m.bb();
    let was_clear = motion::colliders_at(m, cx.view, cx.scene, &old_box).is_empty();
    motion::do_move(m, cx, [mv.pos[0] - old[0], mv.pos[1] - old[1], mv.pos[2] - old[2]]);
    // The vertical difference is never held against the client (vanilla's check
    // `yDist > -0.5 || yDist < 0.5` is always true).
    let (xd, zd) = (mv.pos[0] - m.pos[0], mv.pos[2] - m.pos[2]);
    let fail = xd * xd + zd * zd > 0.0625;
    // isEntityCollidingWithAnythingNew: something in the box the client asks for that the
    // old box did not touch.
    let new_box = motion::deflate(&m.bb_at(mv.pos), 1.0e-5_f32 as f64);
    let old_small = motion::deflate(&old_box, 1.0e-5_f32 as f64);
    let new_hit = motion::colliders_at(m, cx.view, cx.scene, &new_box).iter().any(|o| !o.intersects(&old_small));
    m.yaw = wrap_degrees(mv.yaw);
    m.pitch = wrap_degrees(mv.pitch);
    if (fail && was_clear) || new_hit {
        m.pos = old;
        m.moves.pop();
        cx.push(Action::VehiclePos { player: mv.player, vehicle: m.id });
        return false;
    }
    m.pos = mv.pos;
    m.on_ground = mv.on_ground.unwrap_or(m.on_ground);
    true
}

/// The start of a steered mount's tick: the jump and the moves its rider's client sent.
/// (The way down counts as a fall when the tick applies the blocks along these moves.)
pub fn client_moves(m: &mut Mob, cx: &mut Cx) {
    let Some(s) = m.steer.as_mut() else { return };
    let jump = s.jump.take();
    let moves = std::mem::take(&mut s.moves);
    if let Some(scale) = jump {
        let b = m.b;
        if scale > 0 && b.can_ride_jump(m) {
            b.ride_jump(m, cx, scale);
        }
    }
    let first_good = m.pos;
    for mv in moves {
        if m.controller == Some(mv.player) {
            follow(m, cx, &mv, first_good);
        }
    }
}

/// `LocalPlayer.aiStep` for a rider whose jump key the server reads: holding it charges the
/// jump, letting go makes it. The charge is full after ten ticks (Mojang's Bedrock server;
/// Java clients lose a little of it again when they hold on).
fn charge_jump(m: &mut Mob, cx: &mut Cx, keys: u8) {
    let b = m.b;
    let ready = b.can_ride_jump(m) && b.jump_cooldown(m) == 0;
    let Some(s) = m.steer.as_mut() else { return };
    if !ready {
        s.held = -1;
        return;
    }
    if keys & key::JUMP != 0 {
        s.held += 1;
        return;
    }
    if s.held < 0 {
        return;
    }
    let scale = (s.held.min(10) as f32 * 0.1 * 100.0).floor() as i32;
    s.held = -1;
    b.rider_jumps(m, scale);
    if scale > 0 {
        b.ride_jump(m, cx, scale);
    }
}

/// `LivingEntity.travelRidden`: the mount turns with its rider; where the server moves it,
/// it also walks and jumps by the rider's keys.
pub fn travel_ridden(m: &mut Mob, cx: &mut Cx, r: &Rider) {
    let b = m.b;
    let server = r.input.server;
    if server {
        charge_jump(m, cx, r.input.keys);
    }
    let input = b.ridden_input(m, r);
    let (yaw, pitch) = b.ridden_rotation(m, r);
    // Mojang's Bedrock server turns a mount an eighth of the way each tick.
    let yaw = if server { m.yaw + wrap_degrees(yaw - m.yaw) / 8.0 } else { yaw };
    m.yaw = wrap_degrees(yaw);
    m.pitch = pitch;
    (m.old_yaw, m.body_yaw, m.head_yaw) = (m.yaw, m.yaw, m.yaw);
    b.tick_ridden(m, cx, r, input);
    if server {
        m.tracker.steered = true;
        m.speed = b.ridden_speed(m, r);
        motion::travel(m, cx, input);
    } else {
        m.vel = [0.0; 3];
    }
}

/// `ItemBasedSteering`: a pig or strider spurred on by the carrot or fungus on a stick its
/// rider waves. How long the spurt lasts is the mob's boost time data (clients speed the
/// mount up by it themselves).
#[derive(Clone, Copy, Debug, Default)]
pub struct Boost {
    pub on: bool,
    pub time: i32,
}

/// The boost of a pig or strider, and the index of its length in the mob's data.
fn boost_of(m: &mut Mob) -> &mut Boost {
    if !matches!(m.kind, Kind::Boost(_)) {
        m.kind = Kind::Boost(Boost::default());
    }
    match &mut m.kind {
        Kind::Boost(b) => b,
        _ => unreachable!(),
    }
}

fn boost_now(m: &Mob) -> Boost {
    if let Kind::Boost(b) = m.kind { b } else { Boost::default() }
}

/// Where a pig or strider keeps `DATA_BOOST_TIME`.
pub fn boost_index(ty: u16) -> Option<u8> {
    match ty {
        id::PIG => Some(meta::PIG_BOOST_TIME),
        id::STRIDER => Some(meta::STRIDER_BOOST_TIME),
        _ => None,
    }
}

/// `ItemSteerable.boost`: starts a spurt of 7 to 35 seconds; not while one lasts.
pub fn boost(m: &mut Mob) -> bool {
    let Some(at) = boost_index(m.ty) else { return false };
    if boost_now(m).on {
        return false;
    }
    let total = m.rng.int(700 - 140 + 1) + 140;
    *boost_of(m) = Boost { on: true, time: 0 };
    m.data.set_int(at, total);
    true
}

/// `tickBoost`, each tick a player steers it.
pub fn tick_boost(m: &mut Mob) {
    let Some(at) = boost_index(m.ty).filter(|_| boost_now(m).on) else { return };
    let total = m.data.int(at);
    let b = boost_of(m);
    let was = b.time;
    b.time += 1;
    if was > total {
        b.on = false;
        m.data.set_int(at, 0);
    }
}

/// `boostFactor`: up to 2.15 times as fast halfway through.
pub fn boost_factor(m: &Mob) -> f32 {
    let b = boost_now(m);
    match boost_index(m.ty) {
        Some(at) if b.on => 1.0 + 1.15 * sin(b.time as f32 / m.data.int(at) as f32 * std::f32::consts::PI),
        _ => 1.0,
    }
}

pub fn save_boost(m: &Mob, c: &mut Compound) {
    let b = boost_now(m);
    let mut s = Compound::new();
    s.insert("boosting", Tag::Byte(b.on as i8));
    s.insert("boost_time", Tag::Int(b.time));
    s.insert("boost_time_total", Tag::Int(boost_index(m.ty).map_or(0, |at| m.data.int(at))));
    c.insert("item_based_steering", Tag::Compound(s));
}

pub fn load_boost(m: &mut Mob, c: &Compound) {
    let Some(at) = boost_index(m.ty) else { return };
    let s = c.compound("item_based_steering");
    let int = |k| s.and_then(|s| s.int(k)).unwrap_or(0) as i32;
    let b = Boost { on: int("boosting") != 0, time: int("boost_time") };
    m.data.set_int(at, if b.on { int("boost_time_total") } else { 0 });
    *boost_of(m) = b;
}
