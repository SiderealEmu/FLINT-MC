//! Boats, chest boats and rafts (vanilla `AbstractBoat`, `Boat`, `Raft`, `AbstractChestBoat`).
//!
//! A boat with a player at the oars is moved by that player's client (the server checks
//! each move, `client_move`); any other boat floats, sinks and drifts here, with vanilla's
//! numbers. Boats pull mobs that bump into them on board, eject everyone after 60 ticks
//! under water or on a downward bubble column, and break into their item after enough hits.

use super::super::kinds::{Behavior, Interact, Kind};
use super::super::scene::Ent;
use super::super::types_gen::{base, meta};
use super::super::view::{self, BlockView};
use super::super::{Action, Cx, Damage, Mob, fluid, motion};
use super::{Chest, Hurt};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::physics::Aabb;
use crate::nbt::Compound;

/// `AbstractBoat.Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    InWater,
    UnderWater,
    UnderFlowingWater,
    OnLand,
    InAir,
}

/// Ticks under water (or on a downward bubble column) before everyone is thrown out.
const TIME_TO_EJECT: f32 = 60.0;
const BUBBLE_TIME: i32 = 60;
const PADDLE_SPEED: f32 = std::f32::consts::PI / 8.0;
const PADDLE_SOUND_TIME: f32 = std::f32::consts::PI / 4.0;
/// `getDefaultGravity`.
const GRAVITY: f64 = 0.04;
/// Slots of a chest boat.
pub const CHEST_SLOTS: usize = 27;

/// A move the steering player's client made (Java `MOVE_VEHICLE`, Bedrock's vehicle part of
/// `PlayerAuthInput`), waiting for the boat's tick.
#[derive(Clone, Copy, Debug)]
pub struct ClientMove {
    pub player: i32,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// On the ground as the client saw it; `None` leaves it to the server's own collision
    /// check (Bedrock's flag is unreliable in a vehicle).
    pub on_ground: Option<bool>,
}

/// Steering keys (vanilla's `inputLeft`/`inputRight`/`inputUp`/`inputDown`).
pub mod key {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const UP: u8 = 4;
    pub const DOWN: u8 = 8;
    /// Held too, for plugins that steer vehicles of their own.
    pub const JUMP: u8 = 16;
    pub const SPRINT: u8 = 32;
}

/// A boat's own state.
#[derive(Clone, Debug)]
pub struct Boat {
    pub status: Option<Status>,
    old_status: Option<Status>,
    pub out_of_control: f32,
    water_level: f64,
    land_friction: f32,
    last_yd: f64,
    above_bubble: bool,
    bubble_down: bool,
    paddle: [f32; 2],
    /// Chest boats: their slots.
    pub chest: Option<Box<Chest>>,
    /// Moves from the steering client since the last tick, oldest first.
    pub moves: Vec<ClientMove>,
    /// The keys a player holds whose client leaves the boat to the server (a Bedrock client
    /// that does not predict its vehicle): the server then runs vanilla's client-side
    /// `controlBoat` itself. `None` while the steering client moves the boat.
    pub steer: Option<(i32, u8)>,
    delta_rotation: f32,
}

impl Boat {
    fn new(chest: bool) -> Boat {
        Boat {
            status: None,
            old_status: None,
            out_of_control: 0.0,
            water_level: 0.0,
            land_friction: 0.0,
            last_yd: 0.0,
            above_bubble: false,
            bubble_down: false,
            paddle: [0.0; 2],
            chest: chest.then(|| Box::new(Chest::new(CHEST_SLOTS))),
            moves: Vec::new(),
            steer: None,
            delta_rotation: 0.0,
        }
    }
}

pub fn boat(m: &Mob) -> Option<&Boat> {
    match &m.kind {
        Kind::Boat(b) => Some(b),
        _ => None,
    }
}

pub fn boat_mut(m: &mut Mob) -> Option<&mut Boat> {
    match &mut m.kind {
        Kind::Boat(b) => Some(b),
        _ => None,
    }
}

/// Whether a type is a boat, chest boat or raft.
pub fn is_boat(ty: u16) -> bool {
    super::super::types::get(ty).is_a(base::ABSTRACTBOAT)
}

fn is_chest(m: &Mob) -> bool {
    m.t.is_a(base::ABSTRACTCHESTBOAT)
}

fn is_raft(m: &Mob) -> bool {
    matches!(m.t.class, "Raft" | "ChestRaft")
}

/// `getMaxPassengers`.
pub fn max_passengers(m: &Mob) -> usize {
    if is_chest(m) { 1 } else { 2 }
}

/// A player steers and their client moves the boat (`isClientAuthoritative`): the first
/// passenger is a player (`getControllingPassenger`) whose client predicts its vehicle.
fn client_driven(m: &Mob, b: &Boat) -> bool {
    m.controller.is_some() && !m.controlled_by_mob && b.steer.is_none()
}

/// `setPaddleState`.
pub fn set_paddles(m: &mut Mob, left: bool, right: bool) {
    m.data.set_bool(meta::ABSTRACT_BOAT_ID_PADDLE_LEFT, left);
    m.data.set_bool(meta::ABSTRACT_BOAT_ID_PADDLE_RIGHT, right);
}

/// `getPaddleState`: a paddle moves only while someone steers.
fn paddling(m: &Mob, side: usize) -> bool {
    m.data.bool(if side == 0 { meta::ABSTRACT_BOAT_ID_PADDLE_LEFT } else { meta::ABSTRACT_BOAT_ID_PADDLE_RIGHT }) && m.controller.is_some()
}

#[inline]
fn floor(v: f64) -> i32 {
    v.floor() as i32
}
#[inline]
fn ceil(v: f64) -> i32 {
    v.ceil() as i32
}

/// The water at a block, if any, and its height (`FluidState.getHeight`).
#[inline]
fn water_at(v: &dyn BlockView, x: i32, y: i32, z: i32) -> Option<(fluid::Fluid, f32)> {
    let f = fluid::of(v.block(x, y, z));
    f.is_water().then(|| (f, motion::fluid_height(v, f, x, y, z)))
}

/// `isUnderwater`: water stands above the boat's top. Flowing water there counts as its own
/// state (it pushes the boat down gently instead of floating it up).
fn underwater(bb: &Aabb, v: &dyn BlockView) -> Option<Status> {
    let max_y = bb.max[1] + 0.001;
    let mut under = false;
    for x in floor(bb.min[0])..ceil(bb.max[0]) {
        for y in floor(bb.max[1])..ceil(max_y) {
            for z in floor(bb.min[2])..ceil(bb.max[2]) {
                if let Some((f, h)) = water_at(v, x, y, z) {
                    // Vanilla adds the height to the block's Y as floats.
                    if max_y < (y as f32 + h) as f64 {
                        if !f.is_source() {
                            return Some(Status::UnderFlowingWater);
                        }
                        under = true;
                    }
                }
            }
        }
    }
    under.then_some(Status::UnderWater)
}

/// `checkInWater`: whether water reaches the boat's bottom, and the highest water surface
/// among the blocks at its bottom.
fn check_in_water(bb: &Aabb, v: &dyn BlockView) -> (bool, f64) {
    let mut in_water = false;
    let mut level = -f64::MAX;
    for x in floor(bb.min[0])..ceil(bb.max[0]) {
        for y in floor(bb.min[1])..ceil(bb.min[1] + 0.001) {
            for z in floor(bb.min[2])..ceil(bb.max[2]) {
                if let Some((_, h)) = water_at(v, x, y, z) {
                    let height = y as f32 + h;
                    level = level.max(height as f64);
                    in_water |= bb.min[1] < height as f64;
                }
            }
        }
    }
    (in_water, level)
}

/// `getGroundFriction`: the mean slipperiness of the blocks the boat's bottom rests on
/// (lily pads don't count); NaN in the air, as in vanilla (0 / 0).
fn ground_friction(bb: &Aabb, v: &dyn BlockView) -> f32 {
    let probe = Aabb { min: [bb.min[0], bb.min[1] - 0.001, bb.min[2]], max: [bb.max[0], bb.min[1], bb.max[2]] };
    let (x0, x1) = (floor(probe.min[0]) - 1, ceil(probe.max[0]) + 1);
    let (y0, y1) = (floor(probe.min[1]) - 1, ceil(probe.max[1]) + 1);
    let (z0, z1) = (floor(probe.min[2]) - 1, ceil(probe.max[2]) + 1);
    let reg = registry();
    let mut friction = 0.0f32;
    let mut count = 0;
    for x in x0..x1 {
        for z in z0..z1 {
            let edges = (x == x0 || x == x1 - 1) as i32 + (z == z0 || z == z1 - 1) as i32;
            if edges == 2 {
                continue;
            }
            for y in y0..y1 {
                if edges > 0 && (y == y0 || y == y1 - 1) {
                    continue;
                }
                let s = v.block(x, y, z);
                let info = reg.info(s);
                let shape = &reg.shapes[info.shape as usize];
                if shape.is_empty() || reg.block_of(s).name == "lily_pad" {
                    continue;
                }
                let touches = shape.iter().any(|b| {
                    let o = Aabb {
                        min: [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64],
                        max: [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64],
                    };
                    o.intersects(&probe)
                });
                if touches {
                    friction += crate::data::items::block_extra(reg.block_index(s)).friction;
                    count += 1;
                }
            }
        }
    }
    friction / count as f32
}

/// `getWaterLevelAbove`: the first water surface from the boat's top up (as a float, like
/// vanilla).
fn water_level_above(bb: &Aabb, last_yd: f64, v: &dyn BlockView) -> f32 {
    let (min_y, max_y) = (floor(bb.max[1]), ceil(bb.max[1] - last_yd));
    'rows: for y in min_y..max_y {
        let mut height = 0.0f32;
        for x in floor(bb.min[0])..ceil(bb.max[0]) {
            for z in floor(bb.min[2])..ceil(bb.max[2]) {
                if let Some((_, h)) = water_at(v, x, y, z) {
                    height = height.max(h);
                }
                if height >= 1.0 {
                    continue 'rows;
                }
            }
        }
        if height < 1.0 {
            return y as f32 + height;
        }
    }
    (max_y + 1) as f32
}

/// `getStatus`.
fn status(m: &Mob, b: &mut Boat, v: &dyn BlockView) -> Status {
    let bb = m.bb();
    if let Some(s) = underwater(&bb, v) {
        b.water_level = bb.max[1];
        return s;
    }
    let (in_water, level) = check_in_water(&bb, v);
    b.water_level = level;
    if in_water {
        return Status::InWater;
    }
    let friction = ground_friction(&bb, v);
    if friction > 0.0 {
        b.land_friction = friction;
        Status::OnLand
    } else {
        Status::InAir
    }
}

/// `floatBoat`: gravity, buoyancy and drag by where the boat is.
fn float_boat(m: &mut Mob, b: &mut Boat, cx: &Cx) {
    let mut vspeed = -if m.no_gravity { 0.0 } else { GRAVITY };
    let mut buoyancy = 0.0f64;
    let inv_friction: f32;
    let height = m.height() as f32;
    let st = b.status.unwrap_or(Status::InAir);
    if b.old_status == Some(Status::InAir) && st != Status::InAir && st != Status::OnLand {
        // Just landed on water: sit right on the surface.
        b.water_level = m.pos[1] + m.height();
        let target = (water_level_above(&m.bb(), b.last_yd, cx.view) - height) as f64 + 0.101;
        if !view::has_collision(cx.view, &m.bb_at([m.pos[0], target, m.pos[2]])) {
            m.pos[1] = target;
            m.vel[1] = 0.0;
            b.last_yd = 0.0;
        }
        b.status = Some(Status::InWater);
        return;
    }
    match st {
        Status::InWater => {
            buoyancy = (b.water_level - m.pos[1]) / height as f64;
            inv_friction = 0.9;
        }
        Status::UnderFlowingWater => {
            vspeed = -7.0e-4;
            inv_friction = 0.9;
        }
        Status::UnderWater => {
            buoyancy = 0.01_f32 as f64;
            inv_friction = 0.45;
        }
        Status::InAir => inv_friction = 0.9,
        Status::OnLand => {
            // (A boat a player steers halves its land friction here, on that player's
            // client: the server does not float those.)
            inv_friction = b.land_friction;
        }
    }
    let f = inv_friction as f64;
    m.vel = [m.vel[0] * f, m.vel[1] + vspeed, m.vel[2] * f];
    b.delta_rotation *= inv_friction;
    if buoyancy > 0.0 {
        m.vel[1] = (m.vel[1] + buoyancy * (GRAVITY / 0.65)) * 0.75;
    }
}

/// `controlBoat`, which vanilla runs on the steering player's client: turn and row by the
/// keys held.
fn control_boat(m: &mut Mob, b: &mut Boat, keys: u8) {
    if m.passengers.is_empty() {
        return;
    }
    let (left, right, up, down) = (keys & key::LEFT != 0, keys & key::RIGHT != 0, keys & key::UP != 0, keys & key::DOWN != 0);
    let mut acceleration = 0.0f32;
    if left {
        b.delta_rotation -= 1.0;
    }
    if right {
        b.delta_rotation += 1.0;
    }
    if right != left && !up && !down {
        acceleration += 0.005;
    }
    m.yaw += b.delta_rotation;
    if up {
        acceleration += 0.04;
    }
    if down {
        acceleration -= 0.005;
    }
    let rad = m.yaw * super::super::DEG;
    m.vel[0] += (super::super::sin(-rad) * acceleration) as f64;
    m.vel[2] += (super::super::cos(rad) * acceleration) as f64;
    set_paddles(m, right && !left || up, left && !right || up);
}

/// `tickBubbleColumn` (server side): a minute of bubbles under the boat, then it is flung
/// up, or pulled down with everyone thrown out.
fn tick_bubble_column(m: &mut Mob, b: &mut Boat, cx: &mut Cx) {
    if !b.above_bubble {
        m.data.set_int(meta::ABSTRACT_BOAT_ID_BUBBLE_TIME, 0);
    }
    let mut t = m.data.int(meta::ABSTRACT_BOAT_ID_BUBBLE_TIME);
    if t > 0 {
        t -= 1;
        m.data.set_int(meta::ABSTRACT_BOAT_ID_BUBBLE_TIME, t);
        let diff = BUBBLE_TIME - t - 1;
        if diff > 0 && t == 0 {
            if b.bubble_down {
                cx.push(Action::Eject { vehicle: m.id });
                cx.push(Action::EntityEvent { id: m.id, event: 71 });
            } else {
                cx.push(Action::EntityEvent { id: m.id, event: 72 });
            }
            // handleBubbleColumnEffect where the server moves the boat: always on the way
            // down (everyone was thrown out first); on the way up a steering client does it
            // itself on the event.
            if b.bubble_down {
                m.vel[1] -= 0.7;
            } else if !client_driven(m, b) {
                m.vel[1] = 0.6;
            }
        }
        b.above_bubble = false;
    }
}

/// The steering client's moves, checked as `ServerGamePacketListenerImpl.handleMoveVehicle`
/// does: the boat is moved through the world by each step, and a client that ends up more
/// than a quarter block from where the server gets, or inside something it was not inside
/// before, is put back and told where the boat is.
fn client_moves(m: &mut Mob, b: &mut Boat, cx: &mut Cx, moves: Vec<ClientMove>) {
    let first_good = m.pos;
    for mv in moves {
        if m.controller != Some(mv.player) {
            continue;
        }
        let old = m.pos;
        let far = [mv.pos[0] - first_good[0], mv.pos[1] - first_good[1], mv.pos[2] - first_good[2]];
        let moved2 = far[0] * far[0] + far[1] * far[1] + far[2] * far[2];
        let vel2 = m.vel[0] * m.vel[0] + m.vel[1] * m.vel[1] + m.vel[2] * m.vel[2];
        if moved2 - vel2 > 100.0 {
            // "moved too quickly"
            cx.push(Action::VehiclePos { player: mv.player, vehicle: m.id });
            continue;
        }
        let old_box = m.bb();
        let was_clear = motion::colliders_at(m, cx.view, cx.scene, &old_box).is_empty();
        motion::do_move(m, cx, [mv.pos[0] - old[0], mv.pos[1] - old[1], mv.pos[2] - old[2]]);
        // The vertical difference is never held against the client (vanilla's check
        // `yDist > -0.5 || yDist < 0.5` is always true).
        let (xd, zd) = (mv.pos[0] - m.pos[0], mv.pos[2] - m.pos[2]);
        let fail = xd * xd + zd * zd > 0.0625;
        // isEntityCollidingWithAnythingNew: something in the box the client asks for that
        // the old box did not touch.
        let new_box = motion::deflate(&m.bb_at(mv.pos), 1.0e-5_f32 as f64);
        let old_small = motion::deflate(&old_box, 1.0e-5_f32 as f64);
        let new_hit = motion::colliders_at(m, cx.view, cx.scene, &new_box).iter().any(|o| !o.intersects(&old_small));
        m.yaw = super::super::wrap_degrees(mv.yaw);
        m.pitch = super::super::wrap_degrees(mv.pitch);
        if (fail && was_clear) || new_hit {
            m.pos = old;
            m.moves.pop();
            cx.push(Action::VehiclePos { player: mv.player, vehicle: m.id });
            continue;
        }
        m.pos = mv.pos;
        let on_ground = mv.on_ground.unwrap_or(m.on_ground);
        m.on_ground = on_ground;
        // updateFallDistanceAndCheckFallDamageForClientControlledEntity -> checkFallDamage.
        b.last_yd = m.vel[1];
        let dy = m.pos[1] - old[1];
        if dy < 0.0 {
            m.fall_distance -= dy;
        }
        if on_ground {
            m.fall_distance = 0.0;
        }
    }
    // absSnapTo: where the client put it is where the tick starts.
    m.old_pos = m.pos;
    m.old_yaw = m.yaw;
}

/// `AbstractBoat.push`: boats shove only what floats at their height (other boats below
/// their top, anything else no higher than their bottom).
fn pushes(m: &Mob, e: &Ent) -> bool {
    let bb = m.bb();
    if is_boat(e.ty) { e.bb.min[1] < bb.max[1] } else { e.bb.min[1] <= bb.min[1] }
}

/// The end of `tick`: everything pushable that touches the boat either climbs aboard (mobs,
/// when no player steers and there is room) or shoves it.
fn touch_entities(m: &mut Mob, cx: &mut Cx) {
    let area = m.bb().inflate(0.2_f32 as f64, -0.01_f32 as f64, 0.2_f32 as f64);
    let board = boat(m).is_none_or(|b| !client_driven(m, b));
    let mut seats = max_passengers(m).saturating_sub(m.passengers.len());
    let root = cx.scene.root(m.id, m.vehicle);
    let width = m.width();
    let mut push = [0.0f64; 2];
    for e in cx.scene.near(&area) {
        if e.id == m.id || !e.pushable() || !e.bb.intersects(&area) {
            continue;
        }
        // hasPassenger(this): what the boat itself rides.
        if m.vehicle == Some(e.id) {
            continue;
        }
        let e_width = e.bb.max[0] - e.bb.min[0];
        if board && seats > 0 && e.vehicle.is_none() && e_width < width && e.living() && !super::super::types::is(e.ty, "cannot_be_pushed_onto_boats") {
            // entity.startRiding(this): the sim checks cooldowns and room again.
            cx.push(Action::Mount { passenger: e.id, vehicle: m.id, force: false });
            seats -= 1;
            continue;
        }
        // Entity.push(entity): nothing between a mount and its riders, and a boat with
        // someone aboard is not shoved.
        if !pushes(m, e) || cx.scene.root(e.id, e.vehicle) == root {
            continue;
        }
        let (xa, za) = (e.pos[0] - m.pos[0], e.pos[2] - m.pos[2]);
        let mut dd = xa.abs().max(za.abs());
        if dd < 0.01_f32 as f64 {
            continue;
        }
        dd = dd.sqrt();
        let pow = (1.0 / dd).min(1.0);
        let k = pow / dd * 0.05_f32 as f64;
        let (xa, za) = (xa * k, za * k);
        if is_boat(e.ty) {
            // Both boats move at once, as in vanilla: the other one carries the shove into
            // its own move if it ticks later (`Sim::tick_mobs` hands it over before that),
            // and shoves back by the same rule in its own tick.
            if m.passengers.is_empty() {
                push[0] -= xa;
                push[1] -= za;
            }
            if !e.has(Ent::RIDDEN) && e.pushable() {
                cx.push(Action::Push { target: e.id, vel: [xa, 0.0, za] });
            }
        } else if m.passengers.is_empty() {
            // A mob moves itself by the same rule in its own tick and shoves the boat back
            // then (`push_entities`), so both halves of the boat's share land here.
            push[0] -= xa * 2.0;
            push[1] -= za * 2.0;
        }
    }
    m.vel = [m.vel[0] + push[0], m.vel[1], m.vel[2] + push[1]];
}

pub struct BoatBehavior;
pub static BOAT: BoatBehavior = BoatBehavior;

impl Behavior for BoatBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Boat(Box::new(Boat::new(is_chest(m))));
        // canBeCollidedWith: other entities stand on boats and bump into them.
        m.solid = true;
        m.yaw = 0.0;
        m.head_yaw = 0.0;
        m.body_yaw = 0.0;
    }

    fn pushable(&self, _m: &Mob) -> bool {
        true
    }
    fn player_controlled(&self, _m: &Mob) -> bool {
        true
    }

    // ----- riding -----

    /// `getPassengerAttachmentPoint`: one passenger sits in the middle (a little forward in
    /// a chest boat); two sit front and back, animals a little further forward.
    fn seat_for(&self, m: &Mob, index: usize, animal: bool) -> [f64; 3] {
        let mut offset = if is_chest(m) { 0.15f32 } else { 0.0 };
        if m.passengers.len() > 1 {
            offset = if index == 0 { 0.2 } else { -0.6 };
            if animal {
                offset += 0.2;
            }
        }
        // rideHeight: a third of the way up a boat, 8/9 up a raft.
        let (_, h, _) = self.dimensions(m);
        let ride = if is_raft(m) { (h * 0.8888889) as f64 } else { (h / 3.0) as f64 };
        super::super::ride::rotate([0.0, ride, offset as f64], m.yaw)
    }
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        self.seat_for(m, index, false)
    }
    /// `canAddPassenger`: room left and the boat is not under water.
    fn can_add_passenger(&self, m: &Mob) -> bool {
        m.passengers.len() < max_passengers(m) && !m.water.eyes
    }
    /// `positionRider`/`clampRotation` for mobs: they face the way the boat does, animals
    /// in a full boat sideways.
    fn rider_yaw(&self, m: &Mob, rider: &Mob) -> Option<f32> {
        if rider.tagged("can_turn_in_boats") {
            return None;
        }
        let sideways = rider.t.is_a(base::ANIMAL) && m.passengers.len() == max_passengers(m);
        Some(if sideways { m.yaw + if rider.id % 2 == 0 { 90.0 } else { 270.0 } } else { m.yaw })
    }
    /// `getDismountLocationForPassenger`: step off to the side the passenger looks at, onto
    /// the block there or the one below it, unless that is water.
    fn dismount_to(&self, m: &Mob, v: &dyn BlockView, yaw: f32, width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        // getCollisionHorizontalEscapeVector(boat width * sqrt 2, passenger width, yaw)
        let collider = (m.width() as f32 * std::f32::consts::SQRT_2) as f64;
        let dist = (collider + width + 1.0e-5_f32 as f64) / 2.0;
        let dx = -super::super::sin(yaw * super::super::DEG);
        let dz = super::super::cos(yaw * super::super::DEG);
        let scale = dx.abs().max(dz.abs());
        let (tx, tz) = (m.pos[0] + dx as f64 * dist / scale as f64, m.pos[2] + dz as f64 * dist / scale as f64);
        let (bx, by, bz) = (floor(tx), floor(m.bb().max[1]), floor(tz));
        if fluid::of(v.block(bx, by - 1, bz)).is_water() {
            return None;
        }
        let mut targets: Vec<[f64; 3]> = Vec::with_capacity(2);
        for y in [by, by - 1] {
            let h = super::super::ride::block_floor_height(v, bx, y, bz);
            if super::super::ride::floor_valid(h) {
                targets.push([tx, y as f64 + h, tz]);
            }
        }
        for &(w, h, pose) in poses {
            for t in &targets {
                // DismountHelper.canDismountTo: the passenger fits there.
                if !view::has_collision(v, &Aabb::at(*t, w, h).inflate(-1.0e-7, -1.0e-7, -1.0e-7)) {
                    return Some((*t, Some(pose)));
                }
            }
        }
        None
    }

    // ----- ticking -----

    /// The part of `AbstractBoat.tick` before `super.tick()`, after the moves the steering
    /// client made since the last tick (vanilla handles those packets before entities tick).
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        let Kind::Boat(mut b) = std::mem::take(&mut m.kind) else { return };
        let moves = std::mem::take(&mut b.moves);
        if b.steer.is_some_and(|(player, _)| m.controller != Some(player) || m.controlled_by_mob) {
            b.steer = None;
        }
        if m.controller.is_none() {
            b.delta_rotation = 0.0;
        }
        if client_driven(m, &b) && !moves.is_empty() {
            client_moves(m, &mut b, cx, moves);
        }
        b.old_status = b.status;
        let st = status(m, &mut b, cx.view);
        b.status = Some(st);
        if matches!(st, Status::UnderWater | Status::UnderFlowingWater) {
            b.out_of_control += 1.0;
        } else {
            b.out_of_control = 0.0;
        }
        if b.out_of_control >= TIME_TO_EJECT && !m.passengers.is_empty() {
            cx.push(Action::Eject { vehicle: m.id });
        }
        m.kind = Kind::Boat(b);
        super::tick_hurt(m);
    }

    /// The rest of `AbstractBoat.tick`.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        let Kind::Boat(mut b) = std::mem::take(&mut m.kind) else { return };
        let driven = client_driven(m, &b);
        if !driven {
            let first_is_player = m.passengers.first().and_then(|p| cx.scene.get(*p)).is_some_and(|e| e.player);
            if !first_is_player {
                set_paddles(m, false, false);
            }
            float_boat(m, &mut b, cx);
            if let Some((_, keys)) = b.steer {
                control_boat(m, &mut b, keys);
            }
            let v = m.vel;
            motion::do_move(m, cx, v);
        } else {
            m.vel = [0.0; 3];
        }
        m.kind = Kind::Boat(b);
        // applyEffectsFromBlocks twice, as vanilla does: along the recorded moves (the
        // server counts the fall only when it moves the boat itself), then from where the
        // tick started to where it ends.
        motion::block_effects_with(m, cx, None, !driven);
        let whole = vec![(m.old_pos, m.pos)];
        motion::block_effects_with(m, cx, Some(whole), false);
        if m.removed {
            return;
        }
        let Kind::Boat(mut b) = std::mem::take(&mut m.kind) else { return };
        tick_bubble_column(m, &mut b, cx);
        for side in 0..2 {
            if paddling(m, side) {
                let p = b.paddle[side];
                if !m.silent && p % std::f32::consts::TAU <= PADDLE_SOUND_TIME && (p + PADDLE_SPEED) % std::f32::consts::TAU >= PADDLE_SOUND_TIME {
                    // getPaddleSound asks for the status anew.
                    let sound = match status(m, &mut b, cx.view) {
                        Status::InWater | Status::UnderWater | Status::UnderFlowingWater => Some("entity.boat.paddle_water"),
                        Status::OnLand => Some("entity.boat.paddle_land"),
                        Status::InAir => None,
                    };
                    if let Some(java) = sound {
                        let view = motion::view_vector(m.pitch, m.yaw);
                        let (dx, dz) = if side == 1 { (-view[2], view[0]) } else { (view[2], -view[0]) };
                        let pitch = 0.8 + 0.4 * m.rng.float();
                        // Bedrock clients play the paddle sounds themselves.
                        cx.push(Action::Sound { java, bedrock: "", pos: [m.pos[0] + dx, m.pos[1], m.pos[2] + dz], volume: 1.0, pitch, source: 6, mob: None, block: 0 });
                    }
                }
                b.paddle[side] = p + PADDLE_SPEED;
            } else {
                b.paddle[side] = 0.0;
            }
        }
        m.kind = Kind::Boat(b);
        touch_entities(m, cx);
    }

    /// `checkFallDamage`: boats take no fall damage; they remember how fast they fell (the
    /// water surface search uses it).
    fn check_fall_damage(&self, m: &mut Mob, _cx: &mut Cx) -> bool {
        let vy = m.vel[1];
        if let Some(b) = boat_mut(m) {
            b.last_yd = vy;
        }
        if m.vehicle.is_none() && m.on_ground {
            m.fall_distance = 0.0;
        }
        true
    }

    /// `onAboveBubbleColumn`: the boat starts to wobble instead of being pushed.
    fn above_bubble_column(&self, m: &mut Mob, _cx: &mut Cx, down: bool) -> bool {
        if let Some(b) = boat_mut(m) {
            b.above_bubble = true;
            b.bubble_down = down;
        }
        if m.data.int(meta::ABSTRACT_BOAT_ID_BUBBLE_TIME) == 0 {
            m.data.set_int(meta::ABSTRACT_BOAT_ID_BUBBLE_TIME, BUBBLE_TIME);
        }
        true
    }

    // ----- damage -----

    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> bool {
        match super::hurt(m, cx, &d, amount, false) {
            Hurt::No => false,
            Hurt::Wobble => true,
            Hurt::Broke { drop } => {
                if drop {
                    super::drop_item(m, cx, m.t.name);
                }
                let chest = matches!(&m.kind, Kind::Boat(b) if b.chest.is_some());
                self.destroyed(m, cx);
                if drop && chest {
                    super::anger_piglins(cx, &d);
                }
                true
            }
        }
    }

    /// `Entity.kill` (and `/kill`): gone, with the chest's contents on the ground.
    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.destroyed(m, cx);
        true
    }

    // ----- players -----

    /// `AbstractBoat.interact` and `AbstractChestBoat.interact`: get in; a chest boat that
    /// cannot take the player (or a sneaking player) opens its chest instead.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, _item: &ItemStack) -> Interact {
        let sneaking = player.has(Ent::CROUCHING);
        let out_of_control = boat(m).is_none_or(|b| b.out_of_control >= TIME_TO_EJECT);
        let room = self.can_add_passenger(m);
        if !sneaking && !out_of_control && room && player.vehicle != Some(m.id) {
            cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
            return Interact::Success;
        }
        if is_chest(m) && (!room || sneaking) {
            cx.push(Action::OpenVehicle { player: player.id, vehicle: m.id });
            return Interact::Success;
        }
        Interact::Pass
    }

    // ----- saving -----

    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(chest) = boat(m).and_then(|b| b.chest.as_ref()) {
            chest.save(c);
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(chest) = boat_mut(m).and_then(|b| b.chest.as_mut()) {
            chest.load(c);
        }
    }
}

impl BoatBehavior {
    /// `remove` with a reason that destroys: the chest spills, then the boat is gone.
    fn destroyed(&self, m: &mut Mob, cx: &mut Cx) {
        // `AbstractBoat.remove`: a leashed boat leaves its lead behind.
        crate::game::mob::leash::drop(m, cx, true);
        if let Kind::Boat(mut b) = std::mem::take(&mut m.kind) {
            if let Some(chest) = b.chest.as_mut() {
                chest.spill(m, cx);
            }
            m.kind = Kind::Boat(b);
        }
        m.removed = true;
    }
}
