//! Squid and glow squid (vanilla `Squid`, `GlowSquid`).
//!
//! A squid pushes itself along with its tentacles: they close and open in a steady rhythm,
//! and in the last quarter of closing it shoots off along the way it last picked. It picks a
//! new way now and then, flees whoever hurt it, and squirts ink when hit. A glow squid that
//! was hurt goes dark for five seconds.

use super::super::combat;
use super::super::goal::{Goal, reduced};
use super::super::motion::{self, air_drag, gravity};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, DEG, Damage, Mob, cos, fluid, sin};
use super::animal::{ageable_interact, baby_dims};
use super::{Behavior, Interact, Kind, water};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::ItemStack;
use crate::game::effect;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

const PI: f32 = std::f32::consts::PI;
const TWO_PI: f32 = std::f32::consts::PI * 2.0;

/// What a squid keeps between ticks.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// `xBodyRot`: how far its body is tipped (degrees), and last tick's.
    pub tilt: f32,
    old_tilt: f32,
    /// `yBodyRotO`.
    old_yaw: f32,
    /// `tentacleMovement`: 0 to a full turn; the first half closes them.
    tentacles: f32,
    tentacle_speed: f32,
    /// `movementVector`: where it pushes itself.
    pub way: [f64; 3],
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Squid(_)) {
        let tentacle_speed = beat(m);
        m.kind = Kind::Squid(State { tilt: 0.0, old_tilt: 0.0, old_yaw: 0.0, tentacles: 0.0, tentacle_speed, way: [0.0; 3] });
    }
    match &mut m.kind {
        Kind::Squid(s) => s,
        _ => unreachable!(),
    }
}

/// How fast the tentacles move, rolled anew now and then.
fn beat(m: &mut Mob) -> f32 {
    1.0 / (m.rng.float() + 1.0) * 0.2
}

fn is_glow(m: &Mob) -> bool {
    m.ty == ty::GLOW_SQUID
}

/// `SquidRandomMovementGoal`.
#[derive(Clone)]
struct RandomMovement;

impl Goal for RandomMovement {
    fn can_use(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if m.no_action_time > 100 {
            st(m).way = [0.0; 3];
            return;
        }
        let new = m.rng.int(reduced(50)) == 0 || !m.in_water() || {
            let w = st(m).way;
            w[0] * w[0] + w[1] * w[1] + w[2] * w[2] <= 1.0e-5_f32 as f64
        };
        if new {
            let angle = m.rng.float() * TWO_PI;
            let y = -0.1 + m.rng.float() * 0.2;
            st(m).way = [(cos(angle) * 0.2) as f64, y as f64, (sin(angle) * 0.2) as f64];
        }
    }
    goal_any!();
}

/// `SquidFleeGoal`: away from whoever hurt it, as long as they are within ten blocks.
#[derive(Clone)]
struct Flee;

impl Flee {
    fn from(m: &Mob, cx: &Cx) -> Option<[f64; 3]> {
        m.last_hurt_by_mob.and_then(|id| cx.scene.get(id)).map(|e| e.pos)
    }
}

impl Goal for Flee {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.in_water() && Flee::from(m, cx).is_some_and(|p| m.dist_sqr(p) < 100.0)
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = Flee::from(m, cx) else { return };
        let mut to = [m.pos[0] - p[0], m.pos[1] - p[1], m.pos[2] - p[2]];
        let at = [0, 1, 2].map(|i: usize| (m.pos[i] + to[i]).floor() as i32);
        let state = cx.view.block(at[0], at[1], at[2]);
        let air = registry().info(state).has(bflag::AIR);
        if !air && !fluid::of(state).is_water() {
            return;
        }
        let length = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
        if length > 0.0 {
            // Three times as far as its hurter is, less from five blocks on.
            let speed = if length > 5.0 { 3.0 - (length - 5.0) / 5.0 } else { 3.0 };
            if speed > 0.0 {
                to = to.map(|a| a * speed);
            }
        }
        if air {
            to[1] = 0.0;
        }
        st(m).way = to.map(|a| a / 20.0);
    }
    goal_any!();
}

/// `rotateVector`: a vector of the squid's body, tipped and turned as it was last tick.
fn turned(s: &State, v: [f64; 3]) -> [f64; 3] {
    let (c, i) = (cos(s.old_tilt * DEG) as f64, sin(s.old_tilt * DEG) as f64);
    let v = [v[0], v[1] * c + v[2] * i, v[2] * c - v[1] * i];
    let (c, i) = (cos(-s.old_yaw * DEG) as f64, sin(-s.old_yaw * DEG) as f64);
    [v[0] * c + v[2] * i, v[1], v[2] * c - v[0] * i]
}

/// `spawnInk`.
fn squirt(m: &mut Mob, cx: &mut Cx) {
    if is_glow(m) {
        combat::make_sound(m, cx, "entity.glow_squid.squirt", "squid.ink_squirt");
    } else {
        combat::make_sound(m, cx, "entity.squid.squirt", "squid.ink_squirt");
    }
    let s = *st(m);
    let from = turned(&s, [0.0, -1.0, 0.0]);
    let pos = [m.pos[0] + from[0], m.pos[1] + from[1] + 0.5, m.pos[2] + from[2]];
    let name = if is_glow(m) { "glow_squid_ink" } else { "squid_ink" };
    // `SQUID_FLEEING`: a Bedrock client draws the cloud (BDS 1.26.71).
    cx.push(Action::ActorEvent { id: m.id, event: 15, data: 0 });
    let near: f32 = if m.is_baby() { 0.1 } else { 0.3 };
    for _ in 0..30 {
        let (x, z) = (m.rng.float() as f64 * 0.6 - 0.3, m.rng.float() as f64 * 0.6 - 0.3);
        let dir = turned(&s, [x, -1.0, z]);
        let far = (near + m.rng.float() * 2.0) as f64;
        cx.push(Action::Particles { name, item: "", pos, spread: dir.map(|a| (a * far) as f32), speed: 0.1, count: 0 });
    }
}

/// `Squid` and `GlowSquid`.
pub struct Squid;

pub static SQUID: Squid = Squid;
pub static GLOW_SQUID: Squid = Squid;

impl Behavior for Squid {
    fn create(&self, m: &mut Mob) {
        water::at_home_in_water(m);
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, RandomMovement);
        m.ai.goals.add(1, Flee);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if !group.started {
            *group = Group::ageable(true, 0.05);
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.5, 0.5, 0.37))
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.4
    }
    /// `travel`: it only drifts along its motion.
    fn travel(&self, m: &mut Mob, cx: &mut Cx, _input: [f64; 3]) -> bool {
        let v = m.vel;
        motion::do_move(m, cx, v);
        true
    }
    /// `aiStep`: the tentacles beat, and with them the squid moves.
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        let yaw = m.body_yaw;
        let s = st(m);
        (s.old_tilt, s.old_yaw) = (s.tilt, yaw);
        s.tentacles += s.tentacle_speed;
        if s.tentacles as f64 > std::f64::consts::PI * 2.0 {
            s.tentacles -= TWO_PI;
            if m.rng.int(10) == 0 {
                let b = beat(m);
                st(m).tentacle_speed = b;
            }
            cx.push(Action::EntityEvent { id: m.id, event: 19 });
        }
        let s = *st(m);
        if m.in_water() {
            if s.tentacles < PI {
                if (s.tentacles / PI) as f64 > 0.75 {
                    m.vel = s.way;
                }
            } else {
                m.vel = m.vel.map(|a| a * 0.9);
            }
            let v = m.vel;
            let along = (v[0] * v[0] + v[2] * v[2]).sqrt();
            let deg = 180.0 / PI;
            m.body_yaw += (-(super::super::atan2(v[0], v[2]) as f32) * deg - m.body_yaw) * 0.1;
            m.yaw = m.body_yaw;
            st(m).tilt += (-(super::super::atan2(along, v[1]) as f32) * deg - s.tilt) * 0.1;
        } else {
            let y = match m.effect(effect::LEVITATION) {
                Some(e) => 0.05 * (e.amplifier as f64 + 1.0),
                None => m.vel[1] - gravity(m),
            };
            m.vel = [0.0, y * air_drag(m) as f64, 0.0];
            st(m).tilt += (-90.0 - s.tilt) * 0.02;
        }
        let tilt = st(m).tilt;
        m.data.set_tilt(tilt);
        if is_glow(m) {
            let dark = m.data.int(meta::GLOW_SQUID_DARK_TICKS_REMAINING);
            if dark > 0 {
                m.data.set_int(meta::GLOW_SQUID_DARK_TICKS_REMAINING, dark - 1);
            }
        }
    }
    /// `hurtServer`: ink for whoever hit it, and a glow squid goes dark.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        let hurt = combat::living_hurt(m, cx, d, amount) && m.last_hurt_by_mob.is_some();
        if hurt {
            squirt(m, cx);
            if is_glow(m) {
                m.data.set_int(meta::GLOW_SQUID_DARK_TICKS_REMAINING, 100);
            }
        }
        Some(hurt)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        ageable_interact(m, cx, player, item)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if is_glow(m) {
            c.insert("DarkTicksRemaining", Tag::Int(m.data.int(meta::GLOW_SQUID_DARK_TICKS_REMAINING)));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if is_glow(m) {
            m.data.set_int(meta::GLOW_SQUID_DARK_TICKS_REMAINING, c.int("DarkTicksRemaining").unwrap_or(0) as i32);
        }
    }
}
