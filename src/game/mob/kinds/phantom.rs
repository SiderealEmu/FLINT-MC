//! Phantoms (vanilla `Phantom`).
//!
//! A phantom circles an anchor point high above the ground, picks the highest player it can
//! attack within 64 blocks, circles above that player, then swoops down to bite and climbs
//! back up. A cat within 16 blocks hisses and scares it off the swoop. It steers itself
//! (`PhantomMoveControl`): it turns at most 4° a tick towards its target point and speeds
//! up while it flies straight. Size (0 to 64) scales the box and, once changed, the bite.

use crate::game::mob::scene::Kinds;
use super::super::data::Value;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::{Targeting, line_of_sight};
use super::super::nav::{LookKind, MoveKind};
use super::super::scene::Ent;
use super::super::types_gen::{attr, id as ty, meta};
use super::super::view::HM_MOTION_BLOCKING;
use super::super::{Action, Cx, DEG, Mob, cos, motion, sin, spawn, wrap_degrees};
use super::{Behavior, Kind, own_sound};
use crate::data::behavior::air;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Phantom;

pub static PHANTOM: Phantom = Phantom;

/// What a phantom keeps between ticks.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// `moveTargetPoint`: where it flies to.
    pub target_point: [f64; 3],
    /// `anchorPoint` ("anchor_pos"): what it circles.
    pub anchor: Option<[i32; 3]>,
    /// `attackPhase`: swooping at its target (true) or circling.
    pub swoop: bool,
    /// `PhantomMoveControl.speed`.
    speed: f32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Phantom(_)) {
        m.kind = Kind::Phantom(State { target_point: [0.0; 3], anchor: None, swoop: false, speed: 0.1 });
    }
    match &mut m.kind {
        Kind::Phantom(s) => s,
        _ => unreachable!(),
    }
}

pub fn state_of(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::Phantom(s) => Some(s),
        _ => None,
    }
}

/// `getPhantomSize`.
pub fn size(m: &Mob) -> i32 {
    match m.data.get(meta::PHANTOM_ID_SIZE) {
        Value::Int(s) => *s,
        _ => 0,
    }
}

/// `setPhantomSize`: clamped to 0..=64. Only a size that differs from the one it has
/// runs `updatePhantomSizeInfo` (vanilla's synced data tells nobody about an unchanged
/// value), so a size-0 phantom keeps the plain 2 attack damage.
pub fn set_size(m: &mut Mob, size: i32) {
    let size = size.clamp(0, 64);
    if size != self::size(m) {
        m.data.set_int(meta::PHANTOM_ID_SIZE, size);
        m.attrs.set_base(attr::ATTACK_DAMAGE, (6 + size) as f64);
    }
}

/// `Phantom.canAttack` with `TargetingConditions.DEFAULT`.
fn can_attack(m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
    Targeting::combat().test(m, cx, t)
}

fn target_ent(m: &Mob, cx: &Cx) -> Option<Ent> {
    m.target.and_then(|t| cx.scene.get(t)).cloned()
}

/// `Mth.approach`.
fn approach(current: f32, target: f32, step: f32) -> f32 {
    let step = step.abs();
    if current < target { (current + step).clamp(current, target) } else { (current - step).clamp(target, current) }
}

/// `Mth.approachDegrees`.
fn approach_degrees(current: f32, target: f32, step: f32) -> f32 {
    approach(current, current + wrap_degrees(target - current), step)
}

/// `PhantomAttackPlayerTargetGoal`: every 3 seconds, the highest player it can attack
/// within 16 blocks across and 64 up or down.
#[derive(Clone)]
struct AttackPlayerTarget {
    next_scan: i32,
}

impl Goal for AttackPlayerTarget {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.next_scan > 0 {
            self.next_scan -= 1;
            return false;
        }
        self.next_scan = reduced(60);
        let area = m.bb().inflate(16.0, 64.0, 16.0);
        let scan = Targeting::combat().range(64.0);
        let mut players: Vec<Ent> = cx.scene.near(&area).filter(|e| e.player).cloned().collect();
        players.retain(|p| scan.test(m, cx, p));
        players.sort_by(|a, b| b.pos[1].total_cmp(&a.pos[1]));
        for p in players {
            if can_attack(m, cx, &p) {
                m.set_target(Some(p.id));
                return true;
            }
        }
        false
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        target_ent(m, cx).is_some_and(|t| can_attack(m, cx, &t))
    }
    goal_any!();
}

/// `PhantomAttackStrategyGoal`: with a target, circle above it and swoop every 8 to 12
/// seconds (the first time after half a second).
#[derive(Clone)]
struct AttackStrategy {
    next_sweep: i32,
}

impl AttackStrategy {
    fn set_anchor_above_target(&self, m: &mut Mob, cx: &Cx) {
        if st(m).anchor.is_none() {
            return;
        }
        let Some(t) = target_ent(m, cx) else { return };
        let up = 20 + m.rng.int(20);
        let mut a = [t.pos[0].floor() as i32, t.pos[1].floor() as i32 + up, t.pos[2].floor() as i32];
        if a[1] < cx.sea_level {
            a[1] = cx.sea_level + 1;
        }
        st(m).anchor = Some(a);
    }
}

impl Goal for AttackStrategy {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        target_ent(m, cx).is_some_and(|t| can_attack(m, cx, &t))
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.next_sweep = adjusted(self, 10);
        st(m).swoop = false;
        self.set_anchor_above_target(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(a) = st(m).anchor {
            let up = 10 + m.rng.int(20);
            st(m).anchor = Some([a[0], cx.view.height(HM_MOTION_BLOCKING, a[0], a[2]) + up, a[2]]);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if st(m).swoop {
            return;
        }
        self.next_sweep -= 1;
        if self.next_sweep <= 0 {
            st(m).swoop = true;
            self.set_anchor_above_target(m, cx);
            self.next_sweep = adjusted(self, (8 + m.rng.int(4)) * 20);
            let pitch = 0.95 + m.rng.float() * 0.1;
            if !m.silent {
                cx.push(own_sound(m, "entity.phantom.swoop", "swoop", 10.0, pitch));
            }
        }
    }
    goal_any!();
}

/// `PhantomMoveTargetGoal.touchingTarget`.
fn touching_target(m: &mut Mob) -> bool {
    let p = st(m).target_point;
    m.dist_sqr(p) < 4.0
}

/// `PhantomCircleAroundAnchorGoal`: fly in a circle 5 to 15 blocks wide around the anchor,
/// a step of 15° each time the point is reached, changing height and width now and then.
#[derive(Clone)]
struct CircleAroundAnchor {
    angle: f32,
    distance: f32,
    height: f32,
    clockwise: f32,
}

impl CircleAroundAnchor {
    fn select_next(&mut self, m: &mut Mob) {
        let anchor = match st(m).anchor {
            Some(a) => a,
            None => {
                let b = m.block_pos();
                st(m).anchor = Some(b);
                b
            }
        };
        self.angle += self.clockwise * 15.0 * DEG;
        st(m).target_point = [
            anchor[0] as f64 + (self.distance * cos(self.angle)) as f64,
            anchor[1] as f64 + (-4.0 + self.height) as f64,
            anchor[2] as f64 + (self.distance * sin(self.angle)) as f64,
        ];
    }
}

impl Goal for CircleAroundAnchor {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_none() || !st(m).swoop
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.distance = 5.0 + m.rng.float() * 10.0;
        self.height = -4.0 + m.rng.float() * 9.0;
        self.clockwise = if m.rng.bool() { 1.0 } else { -1.0 };
        self.select_next(m);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.rng.int(adjusted(self, 350)) == 0 {
            self.height = -4.0 + m.rng.float() * 9.0;
        }
        if m.rng.int(adjusted(self, 250)) == 0 {
            self.distance += 1.0;
            if self.distance > 15.0 {
                self.distance = 5.0;
                self.clockwise = -self.clockwise;
            }
        }
        if m.rng.int(adjusted(self, 450)) == 0 {
            self.angle = m.rng.float() * 2.0 * std::f32::consts::PI;
            self.select_next(m);
        }
        if touching_target(m) {
            self.select_next(m);
        }
        let b = m.block_pos();
        if st(m).target_point[1] < m.pos[1] && !air(cx.view.block(b[0], b[1] - 1, b[2])) {
            self.height = self.height.max(1.0);
            self.select_next(m);
        }
        if st(m).target_point[1] > m.pos[1] && !air(cx.view.block(b[0], b[1] + 1, b[2])) {
            self.height = self.height.min(-1.0);
            self.select_next(m);
        }
    }
    goal_any!();
}

/// `PhantomSweepAttackGoal`: fly at the target and bite it, unless a cat is near.
#[derive(Clone)]
struct SweepAttack {
    scared_of_cat: bool,
    cat_search: i32,
}

impl Goal for SweepAttack {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_some() && st(m).swoop
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = target_ent(m, cx) else { return false };
        if !t.alive() || (t.player && (t.has(Ent::SPECTATOR) || t.has(Ent::CREATIVE))) || !self.can_use(m, cx) {
            return false;
        }
        if m.age as i32 > self.cat_search {
            self.cat_search = m.age as i32 + 20;
            let area = m.bb().inflate(16.0, 16.0, 16.0);
            let cats: Vec<Ent> = cx.scene.near_of(&area, Kinds::One(ty::CAT)).filter(|e| e.ty == ty::CAT && e.alive()).cloned().collect();
            for cat in &cats {
                // `Cat.hiss`.
                if !cat.has(Ent::SILENT) {
                    let base = if cat.has(Ent::BABY) { 1.5 } else { 1.0 };
                    let pitch = (m.rng.float() - m.rng.float()) * 0.2 + base;
                    cx.push(Action::Sound {
                        java: "entity.cat.hiss",
                        bedrock: "",
                        pos: cat.pos,
                        volume: 1.0,
                        pitch,
                        source: 6,
                        mob: Some((ty::CAT, cat.has(Ent::BABY))),
                        block: 0,
                    });
                }
            }
            self.scared_of_cat = !cats.is_empty();
        }
        !self.scared_of_cat
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_target(None);
        st(m).swoop = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target_ent(m, cx) else { return };
        st(m).target_point = [t.pos[0], t.pos[1] + (t.bb.max[1] - t.bb.min[1]) * 0.5, t.pos[2]];
        let reach = 0.2_f32 as f64;
        if m.bb().inflate(reach, reach, reach).intersects(&t.bb) {
            st(m).swoop = false;
            if line_of_sight(m, cx, &t) {
                let b = m.b;
                b.do_hurt_target(m, cx, t.id);
                if !m.silent {
                    // The bite sound: level event 1039 for Java, the phantom's attack sound
                    // for Bedrock.
                    cx.push(Action::LevelEvent { pos: m.block_pos(), java: 1039, bedrock: 0, data: 0 });
                    cx.push(own_sound(m, "", "attack", 1.0, 1.0));
                }
            }
        } else if m.h_collision || m.hurt_time > 0 {
            st(m).swoop = false;
        }
    }
    goal_any!();
}

impl Behavior for Phantom {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 5;
        m.ai.mover.kind = MoveKind::Custom;
        m.ai.look.kind = LookKind::Custom;
        st(m);
    }
    /// Once in 25 ticks, each phantom at its own time (clients make the sound, sculk hears it).
    fn is_flapping(&self, m: &Mob) -> bool {
        (m.id as i64 * 3 + m.age as i64) % 25 == 0
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(1, AttackStrategy { next_sweep: 0 });
        m.ai.goals.add(2, SweepAttack { scared_of_cat: false, cat_search: 0 });
        m.ai.goals.add(3, CircleAroundAnchor { angle: 0.0, distance: 0.0, height: 0.0, clockwise: 0.0 });
        m.ai.targets.add(1, AttackPlayerTarget { next_scan: reduced(20) });
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut spawn::Group) {
        let b = m.block_pos();
        st(m).anchor = Some([b[0], b[1] + 5, b[2]]);
        set_size(m, 0);
        spawn::finalize_base(m, cx, group);
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let s = 1.0 + 0.15 * size(m) as f32;
        (m.t.width * s, m.t.height * s, m.t.eye * s)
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
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        // `travelFlying(input, 0.2)`: 0.02 in fluids.
        motion::travel_flying(m, cx, input, 0.02, 0.2);
        true
    }
    /// `PhantomLookControl`: the head never turns by itself.
    fn look_tick(&self, _m: &mut Mob, _cx: &mut Cx) {}
    /// `PhantomMoveControl.tick`.
    fn move_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if m.h_collision {
            m.yaw += 180.0;
            st(m).speed = 0.1;
        }
        let p = st(m).target_point;
        let (mut tdx, tdy, mut tdz) = (p[0] - m.pos[0], p[1] - m.pos[1], p[2] - m.pos[2]);
        let mut sd = (tdx * tdx + tdz * tdz).sqrt();
        if sd.abs() <= 1.0e-5_f32 as f64 {
            return;
        }
        let y_scale = 1.0 - (tdy * 0.7_f32 as f64).abs() / sd;
        tdx *= y_scale;
        tdz *= y_scale;
        sd = (tdx * tdx + tdz * tdz).sqrt();
        let sd2 = (tdx * tdx + tdz * tdz + tdy * tdy).sqrt();
        let prev = m.yaw;
        let angle = super::super::atan2(tdz, tdx) as f32;
        let a = wrap_degrees(m.yaw + 90.0);
        let b = wrap_degrees(angle * (180.0 / std::f32::consts::PI));
        m.yaw = approach_degrees(a, b, 4.0) - 90.0;
        m.body_yaw = m.yaw;
        let speed = st(m).speed;
        st(m).speed = if wrap_degrees(m.yaw - prev).abs() < 3.0 { approach(speed, 1.8, 0.005 * (1.8 / speed)) } else { approach(speed, 0.2, 0.025) };
        let speed = st(m).speed;
        let x_rot = -super::super::angle_of(-tdy, sd);
        m.pitch = x_rot;
        let move_angle = m.yaw + 90.0;
        let txd = (speed * cos(move_angle * DEG)) as f64 * (tdx / sd2).abs();
        let tzd = (speed * sin(move_angle * DEG)) as f64 * (tdz / sd2).abs();
        let tyd = (speed * sin(x_rot * DEG)) as f64 * (tdy / sd2).abs();
        let v = m.vel;
        m.vel = [v[0] + (txd - v[0]) * 0.2, v[1] + (tyd - v[1]) * 0.2, v[2] + (tzd - v[2]) * 0.2];
    }
    /// `PhantomBodyRotationControl`: the head follows the body, the body the heading.
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        m.head_yaw = m.old_yaw;
        m.body_yaw = m.yaw;
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(a) = state_of(m).and_then(|s| s.anchor) {
            c.insert("anchor_pos", Tag::IntArray(a.to_vec()));
        }
        c.insert("size", Tag::Int(size(m)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        st(m).anchor = match c.get("anchor_pos") {
            Some(Tag::IntArray(p)) if p.len() == 3 => Some([p[0], p[1], p[2]]),
            _ => None,
        };
        set_size(m, c.int("size").unwrap_or(0) as i32);
    }
}
