//! Dropped items that lie still. Vanilla works out all of an item's tick anew each time: which
//! fluids it is in, what it stands on, whether something is in its way. For one that lies on the
//! ground all of that comes to the same again and again, for as long as the few blocks around it
//! stay what they are: it only grows older, and its speed goes round in a circle of four ticks
//! (gravity pulls at it for three, and with the fourth it is moved and hits the ground).
//!
//! So a turn that found an item lying still notes what it read (`Resting`), and as long as that
//! holds the next ones only count on (`item_rests`). Whatever is not sure to come to the same is
//! left to a whole turn (`tick_item`, `tick_orb`): the test `resting_items_miss_nothing` holds the two to each
//! other. Something new that a lying item should feel has to be known here.
//!
//! An orb of experience on the ground is the same, but that it is moved in every tick, looks for others
//! once a second and for players always (`resting_orbs_miss_nothing`).

use super::item_motion::len2;
use super::stacks::LightPass;
use crate::game::physics::Whole;
use super::update::P;
use super::*;

/// Most blocks that a lying item can touch or stand on: two by two, three high.
const MOST: usize = 12;
/// What is slower than this is not held up by anything beside it (`Mth.equal`).
const HARDLY: f64 = 1.0e-5_f32 as f64;

/// What the last move of an item found that stayed where it was.
#[derive(Clone, Copy, Debug)]
pub(super) struct Resting {
    pos: [f64; 3],
    /// The blocks it touches, and those under it.
    around: [u16; MOST],
    /// How fast it was sideways, squared: a slower one does not get further.
    speed: f64,
    /// `getBlockSpeedFactor`, and the friction of the ground.
    factor: f64,
    ground: f64,
}

/// The blocks that matter to an item with this box: those it is in or touches, one more below for
/// what is higher than a block (fences), and those it would come to when it falls for four ticks.
fn around(bb: &Aabb, block: impl Fn(P) -> u16) -> Option<[u16; MOST]> {
    let lo = [bb.min[0] - 0.01, bb.min[1] - 0.2, bb.min[2] - 0.01].map(|c| c.below());
    let hi = bb.max.map(|c| (c + 0.01).below());
    let mut found = [u16::MAX; MOST];
    let mut n = 0;
    for y in lo[1] - 1..=hi[1] {
        for z in lo[2]..=hi[2] {
            for x in lo[0]..=hi[0] {
                *found.get_mut(n)? = block([x, y, z]);
                n += 1;
            }
        }
    }
    Some(found)
}

impl Sim {
    /// An item or an orb has had a whole turn with a move in it, which it began at `old` with a speed of
    /// `speed` sideways (squared): does it lie still?
    pub(super) fn item_settles(&mut self, id: i32, old: [f64; 3], speed: f64, factor: f64, ground: f64) {
        let Some(e) = self.entities.get(&id) else { return };
        let on = e.pos == old && e.on_ground && e.support.is_some() && !e.no_blocks && !e.no_physics && e.fall == 0.0 && e.vel[1] == 0.0 && e.stuck == [0.0; 3];
        let felt_nothing = e.felt_nothing && e.wet.is_dry() && matches!(e.moves[..], [m] if m.from == e.pos && m.to == e.pos && m.asked.is_none());
        let rest = (on && felt_nothing).then(|| around(&e.bb(), |p| self.bs(p))).flatten();
        let rest = rest.map(|around| Resting { pos: old, around, speed, factor, ground });
        if let Some(e) = self.entities.secretly_one(id) {
            e.rest = rest;
        }
    }

    /// The turn of an item or an orb that lies still, if that is all there is to it. False: it needs a whole
    /// one.
    pub(super) fn item_rests(&mut self, id: i32, pass: &LightPass) -> bool {
        let Some(e) = self.entities.get(&id) else { return false };
        let Some(rest) = &e.rest else { return false };
        let ticks = e.ticks.wrapping_add(1);
        let is_orb = match &e.body {
            // (With the last tick of its delay mobs see that they may take it.)
            Body::Item { stack, pickup_delay } if !stack.is_empty() && *pickup_delay != 1 => false,
            Body::Xp { .. } if e.following.is_none() => true,
            _ => return false,
        };
        let same = e.pos == rest.pos && e.on_ground && !e.no_physics && !e.no_gravity && e.stuck == [0.0; 3] && e.fall == 0.0;
        let loose = e.ride.is_none() && e.portal.inside.is_none() && e.portal.cooldown <= 0;
        let cold = e.fire <= 0 && !e.on_fire && !e.visual_fire;
        // (It looks for others to join every other second, an orb every second, and goes after five minutes.)
        let alone = if is_orb { ticks % 20 != 1 } else { !ticks.is_multiple_of(40) };
        let unlimited = e.age == entity_save::UNLIMITED_AGE && !is_orb;
        let young = alone && (unlimited || e.age + 1 < DESPAWN_AGE);
        if !(same && loose && cold && young) {
            return false;
        }
        let before = e.vel;
        let mut vel = [before[0], before[1] - e.gravity(), before[2]];
        let speed = vel[0] * vel[0] + vel[2] * vel[2];
        if speed > 1.0e-5_f32 as f64 {
            return false;
        }
        let moves = is_orb || (ticks as i64 + id as i64) % 4 == 0;
        // (It has to fall far enough to be sure to come down, and an orb no further than to stay there.)
        let falls = if is_orb { before[1] == 0.0 } else { vel[1] < -0.03 && vel[1] > -0.19 };
        if moves && !(speed <= rest.speed && vel[0].abs() < HARDLY && vel[2].abs() < HARDLY && falls) {
            return false;
        }
        if is_orb && self.players.iter().any(|(_, p)| len2([e.pos[0] - p.snap.pos.x, e.pos[1] - p.snap.pos.y, e.pos[2] - p.snap.pos.z]) < 65.0) {
            return false;
        }
        let bb = e.bb();
        if !self.nothing_comes(&bb, pass) || around(&bb, |p| self.bs(p)) != Some(rest.around) {
            return false;
        }
        if moves {
            vel = [vel[0] * rest.factor * rest.ground, 0.0, vel[2] * rest.factor * rest.ground];
        }
        // (Vanilla throws these dice whether it needs them or not.)
        fastrand::f32();
        let Some(e) = self.entities.secretly_one(id) else { return false };
        e.vel = vel;
        e.ticks = ticks;
        e.invulnerable_time -= (e.invulnerable_time > 0) as i32;
        e.extinguish_cooldown -= 1;
        if let Body::Item { pickup_delay, .. } = &mut e.body
            && *pickup_delay > 0
            && *pickup_delay != 32767
        {
            *pickup_delay -= 1;
        }
        if moves {
            e.told.hit = [true, false];
        }
        e.told.due |= !is_orb && len2([vel[0] - before[0], vel[1] - before[1], vel[2] - before[2]]) > 0.01;
        if !unlimited {
            e.age += 1;
        }
        true
    }

    /// Nothing but blocks is near an item: no boat, no ship of a plugin, no lid of a shulker box, no
    /// piston, not the world's border.
    fn nothing_comes(&self, bb: &Aabb, pass: &LightPass) -> bool {
        if !self.mobs.moving.is_empty() || self.passes_are_watched() {
            return false;
        }
        let area = bb.inflate(2.0, 2.0, 2.0);
        let mut free = true;
        self.world.each_lid(|min, max| free &= !Aabb { min, max }.intersects(&area));
        self.world.moved_near(area.min, area.max, |_, _, _| free = false);
        free && self.world.border().distance(bb.min[0], bb.min[2]) > 4.0 && (!pass.solids() || self.solids_in_box(&area).is_empty())
    }
}
