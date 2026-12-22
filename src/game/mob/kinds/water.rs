//! What the water animals share (`WaterAnimal`, `AgeableWaterCreature`, and the swimming of
//! guardians): choking on land, swimming at their own pace, and flopping about.

use crate::game::DamageKind;
use crate::game::mob::blocks::PathType;
use crate::game::mob::{Cx, Damage, Mob, combat, motion};

/// `WaterAnimal.AMBIENT_SOUND_INTERVAL`.
pub const AMBIENT_INTERVAL: i32 = 120;

/// The `WaterAnimal` and `AgeableWaterCreature` constructors: water costs nothing to cross.
pub fn at_home_in_water(m: &mut Mob) {
    m.ai.set_malus(PathType::Water, 0.0);
}

/// `WaterAnimal.handleAirSupply`: out of water the air runs out (`before`: what there was
/// before the tick), and once it has, every breath hurts; in water it is always full.
pub fn choke_on_land(m: &mut Mob, cx: &mut Cx, before: i32) {
    choke_on_land_of(m, cx, before, DamageKind::Drown);
}

/// `choke_on_land` with the kind of damage it does (nautiluses dry out).
pub fn choke_on_land_of(m: &mut Mob, cx: &mut Cx, before: i32, kind: DamageKind) {
    if m.alive() && !m.in_water() {
        motion::set_air(m, before - 1);
        if m.air <= -20 {
            motion::set_air(m, 0);
            combat::hurt(m, cx, Damage::of(kind), 2.0);
        }
    } else {
        motion::set_air(m, 300);
    }
}

/// `travelInWater` of fish, dolphins and guardians: push at `speed`, a tenth of the motion
/// lost each tick, and a slow sinking (`sink`) while they have nothing to chase. False out of
/// water, where they move like anyone else.
pub fn swim(m: &mut Mob, cx: &mut Cx, input: [f64; 3], speed: f32, sink: bool) -> bool {
    if !m.in_water() {
        return false;
    }
    motion::move_relative(m, speed, input);
    let v = m.vel;
    motion::do_move(m, cx, v);
    m.vel = m.vel.map(|a| a * 0.9);
    if sink {
        m.vel[1] -= 0.005;
    }
    true
}

/// A stranded swimmer throws itself about: `side` sideways at most, `up` into the air.
pub fn flop(m: &mut Mob, side: f32, up: f64) {
    let x = (m.rng.float() * 2.0 - 1.0) * side;
    let z = (m.rng.float() * 2.0 - 1.0) * side;
    m.vel = [m.vel[0] + x as f64, m.vel[1] + up, m.vel[2] + z as f64];
    m.on_ground = false;
    m.mark_moved();
}
