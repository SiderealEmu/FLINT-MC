//! Long jumps of brains (vanilla `LongJumpToRandomPos`, `LongJumpToPreferredBlock`,
//! `LongJumpMidJump`, `LongJumpUtil`): frogs and goats crouch for two seconds, then leap to
//! a spot they could not simply walk to.

use super::memory::{Mem, Status, Tracker, Val};
use super::{Run, Task, timed};
use crate::data::behavior;
use crate::data::blocks::registry;
use crate::game::collide::Who;
use crate::game::effect;
use crate::game::mob::blocks::PathType;
use crate::game::mob::data::pose;
use crate::game::mob::goals;
use crate::game::mob::kinds::animal::BlockTag;
use crate::game::mob::types_gen::attr;
use crate::game::mob::{Cx, Mob, combat, motion, view};
use crate::game::physics::Aabb;

use Status::{Absent, Present, Registered};

/// How a type of mob jumps (the constructor arguments of `LongJumpToRandomPos`).
#[derive(Clone, Copy)]
pub struct Jumper {
    /// `timeBetweenLongJumps`, both ends included.
    pub cooldown: (i32, i32),
    pub max_height: i32,
    pub max_width: i32,
    /// `maxJumpVelocityMultiplier`: times the jump strength.
    pub max_velocity: f32,
    pub sound: fn(&Mob) -> (&'static str, &'static str),
    pub lands_on: fn(&Mob, &Cx, [i32; 3]) -> bool,
    /// `getDimensions(Pose.LONG_JUMPING)`: width and height.
    pub size: fn(&Mob) -> (f64, f64),
    /// `LongJumpToPreferredBlock`: blocks it would rather land on, and how often it looks
    /// for them first.
    pub prefers: Option<(&'static BlockTag, f32)>,
}

fn sample(m: &mut Mob, (min, max): (i32, i32)) -> i32 {
    min + m.rng.int(max - min + 1)
}

/// The mob is in the air of a long jump (`setDiscardFriction` is on until it lands).
pub fn mid_jump(m: &Mob) -> bool {
    m.ai.mind.has(Mem::LongJumpMidJump)
}

/// `LongJumpMidJump`.
#[derive(Clone)]
struct MidJump {
    cooldown: (i32, i32),
    land: (&'static str, &'static str),
}

pub fn long_jump_mid_jump(cooldown: (i32, i32), land: (&'static str, &'static str)) -> Box<dyn Task> {
    timed(MidJump { cooldown, land })
}

impl Run for MidJump {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Registered), (Mem::LongJumpMidJump, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 100)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.on_ground
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_pose(pose::LONG_JUMPING);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.on_ground {
            m.vel[0] *= 0.1_f32 as f64;
            m.vel[2] *= 0.1_f32 as f64;
            combat::sound_along(m, cx, self.land.0, self.land.1, 2.0, 1.0);
        }
        m.set_pose(pose::STANDING);
        m.ai.mind.erase(Mem::LongJumpMidJump);
        let wait = sample(m, self.cooldown);
        m.ai.mind.set(Mem::LongJumpCooldownTicks, Val::Int(wait));
    }
}

/// `LongJumpToRandomPos` and `LongJumpToPreferredBlock`.
#[derive(Clone)]
struct LongJump {
    how: Jumper,
    /// Blocks left to try, with their weights.
    candidates: Vec<([i32; 3], i32)>,
    not_preferred: Vec<[i32; 3]>,
    picky: bool,
    from: Option<[f64; 3]>,
    chosen: Option<[f64; 3]>,
    tries: i32,
    prepare_start: u64,
}

pub fn long_jump(how: Jumper) -> Box<dyn Task> {
    timed(LongJump { how, candidates: Vec::new(), not_preferred: Vec::new(), picky: false, from: None, chosen: None, tries: 0, prepare_start: 0 })
}

/// `LongJumpToRandomPos.defaultAcceptableLandingSpot`.
pub fn default_landing_spot(m: &Mob, cx: &Cx, [x, y, z]: [i32; 3]) -> bool {
    behavior::solid_render(cx.view.block(x, y - 1, z)) && m.ai.malus(walk_type(cx, [x, y, z])) == 0.0
}

/// `WalkNodeEvaluator.getPathTypeStatic`.
pub fn walk_type(cx: &Cx, [x, y, z]: [i32; 3]) -> PathType {
    cx.view.walk_type(x, y, z, cx.dim.min_y)
}

impl LongJump {
    fn put_off(&self, m: &mut Mob) {
        let wait = sample(m, self.how.cooldown) / 2;
        m.ai.mind.set(Mem::LongJumpCooldownTicks, Val::Int(wait));
    }

    /// `WeightedRandom.getRandomItem`, and the item is used up.
    fn random_candidate(&mut self, m: &mut Mob) -> Option<[i32; 3]> {
        let total: i32 = self.candidates.iter().map(|c| c.1).sum();
        if total == 0 {
            return None;
        }
        let mut pick = m.rng.int(total);
        let i = self.candidates.iter().position(|c| {
            pick -= c.1;
            pick < 0
        })?;
        Some(self.candidates.remove(i).0)
    }

    /// `getJumpCandidate`.
    fn next_candidate(&mut self, m: &mut Mob, cx: &Cx) -> Option<[i32; 3]> {
        let Some((tag, _)) = self.how.prefers.filter(|_| self.picky) else { return self.random_candidate(m) };
        while let Some(p) = self.random_candidate(m) {
            if tag.has(registry().block_index(cx.view.block(p[0], p[1] - 1, p[2]))) {
                return Some(p);
            }
            self.not_preferred.push(p);
        }
        // (Vanilla looks at these only while `jumpCandidates` still held something, so one of
        // them at most is tried.)
        if self.not_preferred.is_empty() { None } else { Some(self.not_preferred.remove(0)) }
    }

    /// `pickCandidate`.
    fn pick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let here = m.block_pos();
        while !self.candidates.is_empty() {
            let Some(p) = self.next_candidate(m, cx) else { continue };
            if (p[0], p[2]) == (here[0], here[2]) || !(self.how.lands_on)(m, cx, p) {
                continue;
            }
            let center = p.map(|c| c as f64 + 0.5);
            let Some(jump) = self.best_vector(m, cx, center) else { continue };
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
            let path = goals::nav(m, |n, m| n.create_path_within(m, cx, p, 0, 8.0));
            if !path.is_some_and(|p| p.reached) {
                self.chosen = Some(jump);
                self.prepare_start = cx.tick;
                return;
            }
        }
    }

    /// `calculateOptimalJumpVector`: the first of the angles, in any order, that works.
    fn best_vector(&self, m: &mut Mob, cx: &Cx, to: [f64; 3]) -> Option<[f64; 3]> {
        let mut angles = [65, 70, 75, 80];
        for i in (1..angles.len()).rev() {
            let j = m.rng.int(i as i32 + 1) as usize;
            angles.swap(i, j);
        }
        let max = (m.attr(attr::JUMP_STRENGTH) * self.how.max_velocity as f64) as f32;
        let size = (self.how.size)(m);
        angles.into_iter().find_map(|a| jump_vector(m, cx, to, max, a, Some(size)))
    }
}

impl Run for LongJump {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Registered), (Mem::LongJumpCooldownTicks, Absent), (Mem::LongJumpMidJump, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (200, 200)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let p = m.block_pos();
        let sticky = registry().block_of(cx.view.block(p[0], p[1], p[2])).name == "honey_block";
        let ok = m.on_ground && !m.in_liquid() && !sticky;
        if !ok {
            self.put_off(m);
        }
        ok
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        let ok = self.from == Some(m.pos) && self.tries > 0 && !m.in_water() && (self.chosen.is_some() || !self.candidates.is_empty());
        if !ok && !mid_jump(m) {
            self.put_off(m);
            m.ai.mind.erase(Mem::LookTarget);
        }
        ok
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.chosen = None;
        self.tries = 20;
        self.from = Some(m.pos);
        let (w, h) = (self.how.max_width, self.how.max_height);
        let [x, y, z] = m.block_pos();
        self.candidates.clear();
        // `BlockPos.betweenClosed`: x runs fastest, then y, then z.
        for dz in -w..=w {
            for dy in -h..=h {
                for dx in -w..=w {
                    if (dx, dy, dz) != (0, 0, 0) {
                        self.candidates.push(([x + dx, y + dy, z + dz], dx * dx + dy * dy + dz * dz));
                    }
                }
            }
        }
        self.not_preferred.clear();
        self.picky = self.how.prefers.is_some_and(|(_, chance)| m.rng.float() < chance);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(jump) = self.chosen else {
            self.tries -= 1;
            self.pick(m, cx);
            return;
        };
        if cx.tick - self.prepare_start < 40 {
            return;
        }
        m.yaw = m.body_yaw;
        let len = (jump[0] * jump[0] + jump[1] * jump[1] + jump[2] * jump[2]).sqrt();
        let boost = m.effect(effect::JUMP_BOOST).map_or(0.0, |e| 0.1 * (e.amplifier as f32 + 1.0)) as f64;
        push_off(m, jump.map(|v| v * ((len + boost) / len)));
        m.ai.mind.set(Mem::LongJumpMidJump, Val::Bool(true));
        let (java, bedrock) = (self.how.sound)(m);
        combat::sound_along(m, cx, java, bedrock, 1.0, 1.0);
    }
}

/// `Entity.setDeltaMovement`: what is no number changes nothing. Such is the leap to the very spot
/// it stands on.
pub fn push_off(m: &mut Mob, v: [f64; 3]) {
    if v.iter().all(|v| v.is_finite()) {
        m.vel = v;
    }
}

/// `LongJumpUtil.calculateJumpVectorForAngle`: the push that lands the mob half a block
/// short of `to` when it leaves at `angle` degrees. None when that takes more than `max`, or
/// when `size` (width, height) is given and something is in the way.
pub fn jump_vector(m: &Mob, cx: &Cx, to: [f64; 3], max: f32, angle: i32, size: Option<(f64, f64)>) -> Option<[f64; 3]> {
    let (dx, dz) = (to[0] - m.pos[0], to[2] - m.pos[2]);
    let flat = (dx * dx + dz * dz).sqrt();
    // (`Vec3.normalize`: nothing for next to nothing.)
    let (ux, uz) = if flat < 1.0e-5_f32 as f64 { (0.0, 0.0) } else { (dx / flat, dz / flat) };
    let d = [dx - ux * 0.5, to[1] - m.pos[1], dz - uz * 0.5];
    let rad = angle as f32 * std::f32::consts::PI / 180.0;
    let around = d[2].atan2(d[0]);
    let r2 = d[0] * d[0] + d[2] * d[2];
    let r = r2.sqrt();
    let g = motion::gravity(m);
    let (sin, cos) = ((rad as f64).sin(), (rad as f64).cos());
    let (sin_around, cos_around) = (around.sin(), around.cos());
    let v0_sqr = r2 * g / (r * ((2.0 * rad) as f64).sin() - 2.0 * d[1] * (cos * cos));
    if v0_sqr < 0.0 {
        return None;
    }
    let v0 = v0_sqr.sqrt();
    if v0 > max as f64 {
        return None;
    }
    let (along, up) = (v0 * cos, v0 * sin);
    if let Some(size) = size {
        let samples = (r / along).ceil() as i32 * 2;
        let mut ri = 0.0;
        let mut before: Option<[f64; 3]> = None;
        for _ in 0..samples - 1 {
            ri += r / samples as f64;
            let yi = sin / cos * ri - ri * ri * g / (2.0 * v0_sqr * (cos * cos));
            let p = [m.pos[0] + ri * cos_around, m.pos[1] + yi, m.pos[2] + ri * sin_around];
            if before.is_some_and(|b| !clear_transition(m, cx, size, b, p)) {
                return None;
            }
            before = Some(p);
        }
    }
    Some([along * cos_around, up, along * sin_around].map(|v| v * 0.95_f32 as f64))
}

/// `isClearTransition`.
fn clear_transition(m: &Mob, cx: &Cx, (w, h): (f64, f64), from: [f64; 3], to: [f64; 3]) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let min = w.min(h);
    let checks = (len / min).ceil() as i32;
    let u = if len < 1.0e-5_f32 as f64 { [0.0; 3] } else { d.map(|v| v / len) };
    let step = min * 0.9_f32 as f64;
    let mut p = from;
    (0..checks).all(|i| {
        p = if i == checks - 1 { to } else { [p[0] + u[0] * step, p[1] + u[1] * step, p[2] + u[2] * step] };
        !view::has_collision_for(cx.view, &Who::mob(m), &Aabb::at(p, w, h))
    })
}
