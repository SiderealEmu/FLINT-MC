//! Bats (vanilla `Bat`): they flutter about aimlessly, hang from a solid block now and
//! then, and take off again when a player comes within four blocks or the block goes.

use super::super::combat;
use super::super::goals::Targeting;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::meta;
use super::super::{Action, Cx, Damage, Mob, SpawnReason, wrap_degrees};
use super::{Behavior, Kind};
use crate::data::blocks::{flag as bflag, registry};
use crate::nbt::{Compound, Tag};

/// Where a bat is fluttering to (`targetPosition`).
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    target: Option<[i32; 3]>,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Bat(_)) {
        m.kind = Kind::Bat(State::default());
    }
    match &mut m.kind {
        Kind::Bat(s) => s,
        _ => unreachable!(),
    }
}

/// `isResting`.
pub fn is_resting(m: &Mob) -> bool {
    m.data.byte(meta::BAT_ID_FLAGS) & 1 != 0
}

fn set_resting(m: &mut Mob, on: bool) {
    m.data.set_flag(meta::BAT_ID_FLAGS, 1, on);
}

/// It lets go: level event 1025, the takeoff sound.
fn take_off(m: &mut Mob, cx: &mut Cx) {
    set_resting(m, false);
    if !m.silent {
        cx.push(Action::LevelEvent { pos: m.block_pos(), java: 1025, bedrock: 0, data: 0 });
        // Java clients make the sound themselves.
        combat::mob_sound(m, cx, "", "takeoff", 0.05, 1.0);
    }
}

fn conductor(state: u16) -> bool {
    registry().info(state).has(bflag::CONDUCTOR)
}

fn air(cx: &Cx, p: [i32; 3]) -> bool {
    registry().info(cx.view.block(p[0], p[1], p[2])).has(bflag::AIR)
}

pub struct Bat;
pub static BAT: Bat = Bat;

impl Behavior for Bat {
    fn create(&self, m: &mut Mob) {
        st(m);
        set_resting(m, true);
    }
    /// A summoned bat flies: the command reads it from data, where it does not say it rests.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.spawn_reason == SpawnReason::Command {
            set_resting(m, false);
        }
        finalize_base(m, cx, group);
    }
    fn is_flapping(&self, m: &Mob) -> bool {
        !is_resting(m) && m.age % 10 == 0
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.1
    }
    fn voice_pitch(&self, m: &mut Mob) -> f32 {
        combat::default_voice_pitch(m) * 0.95
    }
    /// Three times in four a hanging bat keeps quiet.
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if is_resting(m) && m.rng.int(4) != 0 { ("", "") } else { ("entity.bat.ambient", "ambient") }
    }
    fn pushable(&self, _m: &Mob) -> bool {
        false
    }
    fn causes_fall_damage(&self, _m: &Mob) -> bool {
        false
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if is_resting(m) {
            m.vel = [0.0; 3];
            m.pos[1] = m.pos[1].floor() + 1.0 - m.height();
        } else {
            m.vel[1] *= 0.6;
        }
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        let p = m.block_pos();
        let above = cx.view.block(p[0], p[1] + 1, p[2]);
        if is_resting(m) {
            if !conductor(above) {
                take_off(m, cx);
                return;
            }
            if m.rng.int(200) == 0 {
                m.head_yaw = m.rng.int(360) as f32;
            }
            // `BAT_RESTING_TARGETING`: any player it notices within four blocks.
            let cond = Targeting::non_combat().range(4.0);
            let scene = cx.scene;
            if scene.players().any(|e| cond.test(m, cx, e)) {
                take_off(m, cx);
            }
            return;
        }
        let to = st(m).target.filter(|&t| air(cx, t) && t[1] > cx.dim.min_y);
        let near = |t: [i32; 3], m: &Mob| m.dist_sqr([t[0] as f64 + 0.5, t[1] as f64 + 0.5, t[2] as f64 + 0.5]) < 4.0;
        let to = match to {
            Some(t) if m.rng.int(30) != 0 && !near(t, m) => t,
            _ => {
                let mut roll = |n| (m.rng.int(n)) as f64;
                let (x, y, z) = (roll(7) - roll(7), roll(6) - 2.0, roll(7) - roll(7));
                [(m.pos[0] + x).floor() as i32, (m.pos[1] + y).floor() as i32, (m.pos[2] + z).floor() as i32]
            }
        };
        st(m).target = Some(to);
        let d = [to[0] as f64 + 0.5 - m.pos[0], to[1] as f64 + 0.1 - m.pos[1], to[2] as f64 + 0.5 - m.pos[2]];
        let sign = |a: f64| if a == 0.0 { 0.0 } else { a.signum() };
        let step = 0.1_f32 as f64;
        m.vel[0] += (sign(d[0]) * 0.5 - m.vel[0]) * step;
        m.vel[1] += (sign(d[1]) * 0.7_f32 as f64 - m.vel[1]) * step;
        m.vel[2] += (sign(d[2]) * 0.5 - m.vel[2]) * step;
        let yaw = (m.vel[2].atan2(m.vel[0]) * 180.0_f32 as f64 / std::f32::consts::PI as f64) as f32 - 90.0;
        m.zza = 0.5;
        m.yaw += wrap_degrees(yaw - m.yaw);
        if m.rng.int(100) == 0 && conductor(above) {
            set_resting(m, true);
        }
    }
    /// `hurtServer`: a blow wakes it.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        if combat::invulnerable_to_source(m, cx, &d) {
            return Some(false);
        }
        set_resting(m, false);
        None
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("BatFlags", Tag::Byte(m.data.byte(meta::BAT_ID_FLAGS) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set_byte(meta::BAT_ID_FLAGS, c.int("BatFlags").unwrap_or(0) as u8);
    }
}
