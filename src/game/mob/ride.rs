//! Riding geometry: where passengers sit (vanilla `EntityAttachments`, `positionRider`) and
//! where they get off (`getDismountLocationForPassenger`, `DismountHelper`). The bookkeeping
//! (who rides what, ticking, packets) is in `sim/riding.rs`.

use super::Mob;
use super::view::{BlockView, has_collision, has_shape, shape_top};
use crate::game::physics::Aabb;

/// `Avatar.DEFAULT_VEHICLE_ATTACHMENT`: a player sits this far below a seat.
pub const PLAYER_VEHICLE: [f64; 3] = [0.0, 0.6, 0.0];

/// The same of a player of another size (`EntityAttachments.scale`).
pub fn player_vehicle(scale: f64) -> [f64; 3] {
    PLAYER_VEHICLE.map(|v| v * scale as f32 as f64)
}

/// Player sizes by pose for dismount checks: standing, crouching, swimming
/// (`Player.getDismountPoses` order) as (width, height).
pub const PLAYER_POSES: [(f64, f64, i32); 3] = [(0.6, 1.8, 0), (0.6, 1.5, 5), (0.6, 0.6, 3)];

/// `EntityAttachments.transformPoint`: an attachment point turned with the entity
/// (`Vec3.yRot(-yRot)`).
pub fn rotate(p: [f64; 3], yaw: f32) -> [f64; 3] {
    let a = -yaw * super::DEG;
    let (s, c) = (super::sin(a) as f64, super::cos(a) as f64);
    [p[0] * c + p[2] * s, p[1], p[2] * c - p[0] * s]
}

/// The seat of the young of these kinds (`BABY_DIMENSIONS`' attachments), before the `scale`
/// attribute. The others' is the grown one's made smaller, or the top of their head.
fn young_seat(m: &Mob) -> Option<[f64; 3]> {
    use super::types_gen::id as ty;
    let h = m.t.height;
    // (Vanilla adds in floats and multiplies in doubles.)
    let by = |v: f32, less: f32| v as f64 * less as f64;
    let (y, z) = match m.ty {
        ty::CAT | ty::OCELOT | ty::DOLPHIN => (0.3125, 0.0),
        ty::CHICKEN | ty::FOX => (0.375, 0.0),
        ty::COW | ty::MOOSHROOM => (0.75, 0.0),
        ty::HOGLIN | ty::ZOGLIN => (0.875, 0.0),
        ty::PANDA | ty::SHEEP => (0.5625, 0.0),
        ty::PIG | ty::NAUTILUS => (0.5, 0.0),
        ty::AXOLOTL => (0.1875, 0.0),
        ty::GOAT => (0.53125, 0.0),
        ty::POLAR_BEAR => (0.625, 0.0),
        ty::STRIDER => (0.65625, 0.0),
        ty::WOLF => (0.4375, 0.0),
        ty::TURTLE => (by(h, 0.3), by(-0.25, 0.3)),
        ty::HORSE => (by(h - 0.125, 0.7), 0.0),
        ty::SKELETON_HORSE | ty::ZOMBIE_HORSE => (by(h - 0.25, 0.7), 0.0),
        ty::DONKEY | ty::MULE => (by(h + 0.03125, 0.5), by(-0.3125, 0.5)),
        ty::LLAMA | ty::TRADER_LLAMA => (by(h - 0.25, 0.5), by(-0.3, 0.5)),
        _ => return None,
    };
    Some([0.0, y, z])
}

/// Whether the size a mob has now is its type's made larger or smaller, points and all
/// (`EntityDimensions.scale`), and not one of its own.
fn resized(m: &Mob) -> bool {
    use super::types_gen::id as ty;
    matches!(m.ty, ty::PHANTOM | ty::SALMON | ty::PUFFERFISH | ty::HAPPY_GHAST | ty::ARMADILLO)
}

/// How many seats `getAttachments()` has for a mob the way it is now.
pub fn seat_count(m: &Mob) -> usize {
    if m.is_baby() && young_seat(m).is_some() { 1 } else { m.t.passenger.len().max(1) }
}

/// Seat `index` of a mob the way it is now (the last one for higher indices), scaled but not
/// turned.
pub fn seat_at(m: &Mob, index: usize) -> [f64; 3] {
    let scale = m.scale();
    if let Some(p) = m.is_baby().then(|| young_seat(m)).flatten() {
        // (These sizes leave out the usual half of the young.)
        return p.map(|v| v * scale / m.b.age_scale(m));
    }
    let seats = m.t.passenger;
    let grown = if seats.is_empty() { [0.0, m.t.height, 0.0] } else { seats[index.min(seats.len() - 1)] };
    // (Vanilla has a mere height as a float, a point as doubles, none with more than five digits.)
    let point = grown[0] != 0.0 || grown[2] != 0.0;
    let grown = grown.map(|v| if point { (v as f64 * 1e6).round() / 1e6 } else { v as f64 });
    // (A shulker's lid is no part of its size.)
    let h = m.b.dimensions(m).1;
    if h == m.t.height || m.ty == super::types_gen::id::SHULKER {
        grown.map(|v| v * scale)
    } else if resized(m) {
        grown.map(|v| v * scale * (h / m.t.height) as f64)
    } else {
        [0.0, h as f64 * scale, 0.0]
    }
}

/// `getDefaultPassengerAttachmentPoint`: seat `index`, scaled with the mob and turned with it.
pub fn default_seat(m: &Mob, index: usize) -> [f64; 3] {
    rotate(seat_at(m, index), m.yaw)
}

/// `getVehicleAttachmentPoint`: where on itself a mob sits on a seat (scaled, turned).
pub fn default_vehicle_point(m: &Mob) -> [f64; 3] {
    use super::types_gen::id as ty;
    let h = m.b.dimensions(m).1;
    let y = match m.ty {
        _ if h == m.t.height || matches!(m.ty, ty::SHULKER | ty::MANNEQUIN) => m.t.vehicle[1] as f64,
        _ if resized(m) => (m.t.vehicle[1] * (h / m.t.height)) as f64,
        ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::FROSTBITE | ty::ZOMBIFIED_PIGLIN | ty::PIGLIN => 0.1875,
        ty::ZOMBIE_VILLAGER => 0.125,
        _ => 0.0,
    };
    [0.0, y * m.scale(), 0.0]
}

/// Animals have seats of their own in boats and on camels.
pub fn is_animal(who: u16) -> bool {
    super::types::get(who).is_a(super::types_gen::base::ANIMAL)
}

/// `Entity.positionRider`: a passenger's position from its vehicle's seat and its own
/// vehicle attachment point.
#[cfg(test)]
pub fn riding_position(vehicle: &Mob, index: usize, passenger_point: [f64; 3]) -> [f64; 3] {
    riding_position_of(vehicle, index, passenger_point, super::types_gen::id::PLAYER)
}

/// `riding_position` for a passenger of a type (boats and carts seat some of them apart).
pub fn riding_position_of(vehicle: &Mob, index: usize, passenger_point: [f64; 3], who: u16) -> [f64; 3] {
    let seat = vehicle.b.seat_for(vehicle, index, who);
    [vehicle.pos[0] + seat[0] - passenger_point[0], vehicle.pos[1] + seat[1] - passenger_point[1], vehicle.pos[2] + seat[2] - passenger_point[2]]
}

/// `Entity.getDismountLocationForPassenger`: on top of the vehicle.
pub fn dismount_on_top(vehicle: &Mob) -> [f64; 3] {
    [vehicle.pos[0], vehicle.bb().max[1], vehicle.pos[2]]
}

/// `BlockGetter.getBlockFloorHeight`: the top of a block's collision shape, or of the one
/// below it minus a block (negative infinity when there is no floor to stand on).
pub fn block_floor_height<V: BlockView + ?Sized>(v: &V, x: i32, y: i32, z: i32) -> f64 {
    let s = v.block(x, y, z);
    if has_shape(s) {
        return shape_top(s);
    }
    let below = v.block(x, y - 1, z);
    let h = if has_shape(below) { shape_top(below) } else { 0.0 };
    if h >= 1.0 { h - 1.0 } else { f64::NEG_INFINITY }
}

/// `DismountHelper.isBlockFloorValid`.
pub fn floor_valid(h: f64) -> bool {
    h.is_finite() && h < 1.0
}

/// `DismountHelper.canDismountTo`: the box is free of blocks and inside the world border.
pub fn can_dismount_to<V: BlockView + ?Sized>(v: &V, body: &Aabb) -> bool {
    !has_collision(v, &body.inflate(-1.0e-7, -1.0e-7, -1.0e-7)) && v.border().contains_box(body)
}

/// `DismountHelper.offsetsForDirection`: the cells around a vehicle facing `yaw` in the
/// order a passenger tries them (right, left, back corners, front corners, back, front).
pub fn offsets_for(yaw: f32) -> [[i32; 2]; 8] {
    // Direction.fromYRot: south 0, west 1, north 2, east 3 (by quarter turns of yaw).
    let q = ((yaw as f64 / 90.0 + 0.5).floor() as i32).rem_euclid(4);
    let step = |d: i32| -> [i32; 2] {
        match d.rem_euclid(4) {
            0 => [0, 1],
            1 => [-1, 0],
            2 => [0, -1],
            _ => [1, 0],
        }
    };
    let (f, r, l, b) = (step(q), step(q + 1), step(q + 3), step(q + 2));
    let add = |a: [i32; 2], c: [i32; 2]| [a[0] + c[0], a[1] + c[1]];
    [r, l, add(b, r), add(b, l), add(f, r), add(f, l), b, f]
}

/// `Animal.getDismountLocationForPassenger`: the first free cell beside the vehicle with a
/// floor, trying each of the passenger's poses (width, height, pose id); the chosen pose is
/// returned with the spot. Falls back to the top of the vehicle.
pub fn dismount_beside<V: BlockView + ?Sized>(v: &V, vehicle: &Mob, poses: &[(f64, f64, i32)]) -> ([f64; 3], Option<i32>) {
    let offsets = offsets_for(vehicle.yaw);
    let [bx, by, bz] = vehicle.block_pos();
    for &(w, h, pose) in poses {
        for o in offsets {
            let (x, z) = (bx + o[0], bz + o[1]);
            let floor = block_floor_height(v, x, by, z);
            if !floor_valid(floor) {
                continue;
            }
            let at = [x as f64 + 0.5, by as f64 + floor, z as f64 + 0.5];
            if can_dismount_to(v, &Aabb::at(at, w, h)) {
                return (at, Some(pose));
            }
        }
    }
    (dismount_on_top(vehicle), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_and_offsets() {
        // A chicken's seat (0, 0.7, -0.1) turned a quarter (facing west, yaw 90).
        let p = rotate([0.0, 0.7, -0.1], 90.0);
        assert!((p[0] - 0.1).abs() < 1e-6 && p[2].abs() < 1e-6, "{p:?}");
        // Facing south: right is west, left is east.
        assert_eq!(offsets_for(0.0), [[-1, 0], [1, 0], [-1, -1], [1, -1], [-1, 1], [1, 1], [0, -1], [0, 1]]);
        assert_eq!(offsets_for(180.0)[0], [1, 0]);
    }
}
