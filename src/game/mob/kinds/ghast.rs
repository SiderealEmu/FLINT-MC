//! Ghasts (vanilla `Ghast`).
//!
//! A ghast drifts: every few ticks its move control pushes it towards a random point up to
//! 16 blocks away on each axis, and gives up when blocks are in the way. It sees players a
//! hundred blocks off, but only takes one within four blocks of its own height. With a
//! target within 64 blocks and in sight it charges for a second (the warning cry at half
//! time) and spits a large fireball, then rests for two seconds. It is immune to fire, its
//! own fireballs included, unless a player bats one back: that one kills it outright.

use super::super::combat;
use super::super::goal::{Goal, flag};
use super::super::goals::line_of_sight;
use super::super::goals::target::NearestAttackableTarget;
use super::super::nav::{MoveKind, Op};
use super::super::scene::Ent;
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, Spawned, motion, projectile as pj, view};
use super::{Behavior, Kind};
use crate::game::DamageKind;
use crate::game::physics::Aabb;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Ghast;

pub static GHAST: Ghast = Ghast;

/// What a ghast keeps between ticks.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// `GhastMoveControl.floatDuration`: ticks until the next push.
    float_duration: i32,
    /// "ExplosionPower": how strong its fireballs blow up.
    pub explosion_power: i32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Ghast(_)) {
        m.kind = Kind::Ghast(State { float_duration: 0, explosion_power: 1 });
    }
    match &mut m.kind {
        Kind::Ghast(s) => s,
        _ => unreachable!(),
    }
}

/// `getExplosionPower`.
pub fn explosion_power(m: &Mob) -> i32 {
    match &m.kind {
        Kind::Ghast(s) => s.explosion_power,
        _ => 1,
    }
}

/// `isCharging`: its mouth is open, the fireball is coming.
pub fn is_charging(m: &Mob) -> bool {
    m.data.bool(meta::GHAST_IS_CHARGING)
}

fn target_ent(m: &Mob, cx: &Cx) -> Option<Ent> {
    m.target.and_then(|t| cx.scene.get(t)).cloned()
}

pub fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1.0e-5_f32 as f64 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// `isReflectedFireball`: a large fireball a player sent (back) at it.
fn reflected_fireball(cx: &Cx, d: &Damage) -> bool {
    d.kind == DamageKind::Fireball
        && d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|a| a.player)
        && d.direct.and_then(|b| cx.scene.get(b)).is_none_or(|b| b.ty == ty::FIREBALL)
}

/// `Ghast.faceMovementDirection`: it faces where it drifts, or its target within 64 blocks.
pub fn face_movement_direction(m: &mut Mob, cx: &Cx) {
    let deg = 180.0 / std::f32::consts::PI;
    match target_ent(m, cx) {
        None => {
            m.yaw = -(super::super::atan2(m.vel[0], m.vel[2]) as f32) * deg;
            m.body_yaw = m.yaw;
        }
        Some(t) => {
            if m.dist_sqr(t.pos) < 4096.0 {
                let (xdd, zdd) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
                m.yaw = -(super::super::atan2(xdd, zdd) as f32) * deg;
                m.body_yaw = m.yaw;
            }
        }
    }
}

/// `RandomFloatAroundGoal(ghast, distanceToBlocks)`: with a distance (happy ghasts), only to
/// air that has a block that near above, below or beside it.
#[derive(Clone)]
pub struct RandomFloatAround(pub i32);

/// `chooseRandomPosition`: up to 16 blocks off on each axis.
fn random_position(m: &mut Mob) -> [f64; 3] {
    let mut roll = || ((m.rng.float() * 2.0 - 1.0) * 16.0) as f64;
    let (x, y, z) = (roll(), roll(), roll());
    [m.pos[0] + x, m.pos[1] + y, m.pos[2] + z]
}

/// `getSuitableFlyToPosition`.
fn fly_to_position(m: &mut Mob, cx: &Cx, distance: i32) -> [f64; 3] {
    let floor = |p: [f64; 3]| [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
    let air = |p: [i32; 3]| crate::data::blocks::registry().info(cx.view.block(p[0], p[1], p[2])).has(crate::data::blocks::flag::AIR);
    let good = |to: [f64; 3]| {
        let p = floor(to);
        distance <= 0
            || (air(p)
                && [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]]
                    .iter()
                    .any(|d| (1..distance).any(|i| !air([p[0] + d[0] * i, p[1] + d[1] * i, p[2] + d[2] * i]))))
    };
    let mut last = None;
    for _ in 0..64 {
        let to = random_position(m);
        last = m.within_home_exact(to).then_some(to);
        if last.is_some_and(good) {
            return to;
        }
    }
    let to = last.unwrap_or_else(|| random_position(m));
    let p = floor(to);
    let top = cx.view.height(view::HM_MOTION_BLOCKING, p[0], p[2]);
    if top < p[1] && top > cx.dim.min_y { [to[0], m.pos[1] - (m.pos[1] - to[1]).abs(), to[2]] } else { to }
}

impl Goal for RandomFloatAround {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        // (A ghastling's brain moves it.)
        if m.is_baby() {
            return false;
        }
        if !m.ai.mover.has_wanted() {
            return true;
        }
        let dd = m.dist_sqr(m.ai.mover.wanted);
        !(1.0..=3600.0).contains(&dd)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let to = fly_to_position(m, cx, self.0);
        m.ai.mover.set_wanted(to, 1.0);
    }
    goal_any!();
}

/// `GhastLookGoal`.
#[derive(Clone)]
struct GhastLook;

impl Goal for GhastLook {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        face_movement_direction(m, cx);
    }
    goal_any!();
}

/// Its warning, and its shot: a level event on Java, a sound of the ghast's own on Bedrock
/// (BDS 1.26.71). Both are heard as far as a level event is told.
fn cry(m: &Mob, cx: &mut Cx, java: i32, bedrock: &'static str) {
    cx.push(Action::LevelEvent { pos: m.block_pos(), java, bedrock: 0, data: 0 });
    cx.push(Action::Sound { java: "", bedrock, pos: m.pos, volume: 4.0, pitch: 1.0, source: m.b.sound_source(m), mob: Some((m.ty, m.is_baby())), block: 0 });
}

/// `GhastShootFireballGoal`.
#[derive(Clone)]
struct ShootFireball {
    charge_time: i32,
}

impl Goal for ShootFireball {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_some()
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.charge_time = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.data.set_bool(meta::GHAST_IS_CHARGING, false);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target_ent(m, cx) else { return };
        if m.dist_sqr(t.pos) < 4096.0 && line_of_sight(m, cx, &t) {
            self.charge_time += 1;
            if self.charge_time == 10 && !m.silent {
                cry(m, cx, 1015, "warn");
            }
            if self.charge_time == 20 {
                let half = |b: &Aabb| b.min[1] + (b.max[1] - b.min[1]) * 0.5;
                let own = half(&m.bb());
                // `getViewVector(1.0)`: where the head points.
                let look = motion::view_vector(m.pitch, m.head_yaw);
                let from = [m.pos[0] + look[0] * 4.0, own + 0.5, m.pos[2] + look[2] * 4.0];
                let dir = normalize([t.pos[0] - from[0], half(&t.bb) - (0.5 + own), t.pos[2] - from[2]]);
                if !m.silent {
                    cry(m, cx, 1016, "shoot");
                }
                let mut ball = pj::large_fireball(&pj::Shooter::of_mob(m), dir, explosion_power(m));
                ball.pos = from;
                cx.push(Action::Spawn(Spawned(Box::new(ball))));
                self.charge_time = -40;
            }
        } else if self.charge_time > 0 {
            self.charge_time -= 1;
        }
        m.data.set_bool(meta::GHAST_IS_CHARGING, self.charge_time > 10);
    }
    goal_any!();
}

/// `GhastMoveControl.canReach` for a ghast (not careful): nothing solid in the way of its
/// box. The box is stepped along the way a block at a time, which a box four blocks wide
/// cannot slip past anything with; blocks it already touches at the start don't count.
fn can_reach(m: &Mob, cx: &Cx, travel: [f64; 3]) -> bool {
    let len = (travel[0] * travel[0] + travel[1] * travel[1] + travel[2] * travel[2]).sqrt();
    let step = normalize(travel);
    let start = m.bb();
    let steps = len.ceil() as i32;
    for i in 1..=steps {
        let f = (i as f64).min(len);
        let d = [step[0] * f, step[1] * f, step[2] * f];
        let b =
            Aabb { min: [start.min[0] + d[0], start.min[1] + d[1], start.min[2] + d[2]], max: [start.max[0] + d[0], start.max[1] + d[1], start.max[2] + d[2]] };
        if !motion::no_collision(m, cx, &b) {
            return false;
        }
    }
    true
}

impl Behavior for Ghast {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 5;
        m.ai.mover.kind = MoveKind::Custom;
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(5, RandomFloatAround(0));
        m.ai.goals.add(7, GhastLook);
        m.ai.goals.add(7, ShootFireball { charge_time: 0 });
        // Players within four blocks of its own height, checked every ten ticks.
        m.ai.targets.add(1, NearestAttackableTarget::players(true).interval(10).selector(|m, _, e| (e.pos[1] - m.pos[1]).abs() <= 4.0));
    }
    /// `checkFallDamage` does nothing.
    fn causes_fall_damage(&self, _m: &Mob) -> bool {
        false
    }
    fn climbing(&self, _m: &Mob) -> Option<bool> {
        Some(false)
    }
    /// `SoundSource.HOSTILE` (it is no `Monster`).
    fn sound_source(&self, _m: &Mob) -> u8 {
        5
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        5.0
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        // `travelFlying(input, 0.02)`.
        motion::travel_flying(m, cx, input, 0.02, 0.02);
        true
    }
    /// `GhastMoveControl.tick`: a push towards the wanted point every two to six ticks.
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ai.mover.op != Op::MoveTo {
            return;
        }
        let due = st(m).float_duration <= 0;
        st(m).float_duration -= 1;
        if !due {
            return;
        }
        st(m).float_duration += m.rng.int(5) + 2;
        let w = m.ai.mover.wanted;
        let travel = [w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]];
        if can_reach(m, cx, travel) {
            let push = m.attr(attr::FLYING_SPEED) * 5.0 / 3.0;
            let n = normalize(travel);
            m.vel = [m.vel[0] + n[0] * push, m.vel[1] + n[1] * push, m.vel[2] + n[2] * push];
        } else {
            m.ai.mover.set_wait();
        }
    }
    /// `isInvulnerableTo`: a fireball a player batted back gets past everything but the
    /// Invulnerable tag.
    fn invulnerable_to(&self, m: &Mob, cx: &Cx, d: &Damage) -> Option<bool> {
        reflected_fireball(cx, d).then(|| m.removed || (m.is_invulnerable() && !d.kind.bypasses_invulnerability()))
    }
    /// `hurtServer`: its own fireball, returned, does 1000 damage.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        if reflected_fireball(cx, &d) {
            combat::living_hurt(m, cx, d, 1000.0);
            return Some(true);
        }
        let _ = amount;
        None
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("ExplosionPower", Tag::Byte(explosion_power(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        st(m).explosion_power = c.byte("ExplosionPower").map_or(1, i32::from);
    }
}
