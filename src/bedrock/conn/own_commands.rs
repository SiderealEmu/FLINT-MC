//! What the commands do that only Bedrock has (`game::sim::commands::bedrock_own`): its packets,
//! laid out as Mojang's server (1.26.71) sends them.

use super::super::packets::{ANIMATE_ENTITY, BedrockPut, CAMERA_AIM_ASSIST, CAMERA_INSTRUCTION, CAMERA_SHAKE, CONTROL_SCHEME_SET, LEVEL_EVENT_GENERIC, LOCK_JUMP, LOCK_WALK, ON_SCREEN_TEXTURE_ANIMATION, SET_HUD, UPDATE_CLIENT_INPUT_LOCKS};
use super::Conn;
use crate::game::command_out::{CameraWord, ForBedrock, TitleKind};
use crate::net::buf::Put;
use std::time::Instant;

/// The names of the ways to gather speed, which an angle of view goes by.
const EASES: [&str; 32] = [
    "linear",
    "spring",
    "in_quad",
    "out_quad",
    "in_out_quad",
    "in_cubic",
    "out_cubic",
    "in_out_cubic",
    "in_quart",
    "out_quart",
    "in_out_quart",
    "in_quint",
    "out_quint",
    "in_out_quint",
    "in_sine",
    "out_sine",
    "in_out_sine",
    "in_expo",
    "out_expo",
    "in_out_expo",
    "in_circ",
    "out_circ",
    "in_out_circ",
    "in_bounce",
    "out_bounce",
    "in_out_bounce",
    "in_back",
    "out_back",
    "in_out_back",
    "in_elastic",
    "out_elastic",
    "in_out_elastic",
];

/// A value that may be left out.
fn maybe<T>(b: &mut Vec<u8>, v: &Option<T>, put: impl FnOnce(&mut Vec<u8>, &T)) {
    b.bool(v.is_some());
    if let Some(v) = v {
        put(b, v);
    }
}

fn point(b: &mut Vec<u8>, p: &[f64; 3]) {
    let [x, y, z] = p.map(|v| v as f32);
    b.vec3(x, y, z);
}

/// `CameraInstruction`: put or move the camera, over, a colour, something to follow, that no
/// more, the angle of view, a curve to fly along, tied to somebody, and untied.
fn camera(b: &mut Vec<u8>, w: &CameraWord) {
    match w {
        CameraWord::Clear => {
            b.bytes(&[0, 1, 1]);
            b.bytes(&[0; 7]);
        }
        CameraWord::Target(Some((id, middle))) => {
            b.bytes(&[0; 3]);
            b.bool(true);
            maybe(b, middle, |b, [x, y, z]| b.vec3(*x, *y, *z));
            b.i64_le(*id as i64);
            b.bytes(&[0; 5]);
        }
        CameraWord::Target(None) => {
            b.bytes(&[0; 4]);
            b.bytes(&[1, 1]);
            b.bytes(&[0; 4]);
        }
        CameraWord::Tie(Some(id)) => {
            b.bytes(&[0; 7]);
            b.bool(true);
            b.i64_le(*id as i64);
            b.bool(false);
        }
        CameraWord::Tie(None) => {
            b.bytes(&[0; 8]);
            b.bytes(&[1, 1]);
        }
        CameraWord::Set { preset, ease, pos, rot, facing, view, entity, default } => {
            b.bool(true);
            b.i32_le(*preset as i32);
            maybe(b, ease, |b, (kind, seconds)| {
                b.uvar(*kind as u32);
                b.f32_le(*seconds);
            });
            maybe(b, pos, point);
            let two = |b: &mut Vec<u8>, v: &[f32; 2]| v.iter().for_each(|v| b.f32_le(*v));
            maybe(b, rot, two);
            maybe(b, facing, point);
            maybe(b, view, two);
            maybe(b, entity, |b, [x, y, z]| b.vec3(*x, *y, *z));
            maybe(b, &default.then_some(()), |b, _| b.bool(true));
            b.bool(false); // it starts as the preset does
            b.bytes(&[0; 8]);
        }
        CameraWord::Fade { times, color } => {
            b.bytes(&[0; 2]);
            b.bool(true);
            maybe(b, times, |b, t| t.iter().for_each(|t| b.f32_le(*t)));
            maybe(b, color, |b, c| {
                let [r, g, bl] = c.map(|c| c as f32 / 255.0);
                b.vec3(r, g, bl);
            });
            b.bytes(&[0; 6]);
        }
        CameraWord::Angle { degrees, seconds, ease } => {
            b.bytes(&[0; 5]);
            b.bool(true);
            b.f32_le(degrees.unwrap_or(0.0));
            b.f32_le(*seconds);
            b.str(EASES.get(*ease as usize).unwrap_or(&EASES[0]));
            b.bool(degrees.is_none());
            b.bytes(&[0; 3]);
        }
    }
}

impl Conn {
    pub(super) fn own_command(&mut self, what: &ForBedrock) {
        match what {
            ForBedrock::Shake { stop, intensity, seconds, turning } => self.send(CAMERA_SHAKE, |b| {
                b.f32_le(*intensity);
                b.f32_le(*seconds);
                b.u8(*turning as u8);
                b.u8(*stop as u8);
            }),
            ForBedrock::Camera(w) => {
                match w {
                    CameraWord::Angle { degrees, .. } => self.other_angle = degrees.is_some(),
                    CameraWord::Clear => self.other_angle = false,
                    _ => {}
                }
                self.send(CAMERA_INSTRUCTION, |b| camera(b, w))
            }
            ForBedrock::Fogs(list) => self.typed_fogs(list.clone()),
            ForBedrock::Hud { parts, shown } => {
                for p in parts {
                    self.hidden_hud = if *shown { self.hidden_hud & !(1 << p) } else { self.hidden_hud | 1 << p };
                }
                self.send(SET_HUD, |b| {
                    b.uvar(parts.len() as u32);
                    parts.iter().for_each(|p| b.zz32(*p as i32));
                    b.zz32(*shown as i32);
                });
            }
            ForBedrock::Locks(bits) => {
                self.locks = *bits;
                self.tell_locks();
            }
            ForBedrock::OnScreen(effect) => self.send(ON_SCREEN_TEXTURE_ANIMATION, |b| b.i32_le(*effect)),
            ForBedrock::Scheme(n) => self.send(CONTROL_SCHEME_SET, |b| b.u8(*n)),
            ForBedrock::NoAimAssist => self.send(CAMERA_AIM_ASSIST, |b| {
                b.str("");
                b.f32_le(30.0);
                b.f32_le(45.0);
                b.f32_le(5.7);
                b.bytes(&[0, 1, 0]); // by angle, off, nothing drawn
            }),
            ForBedrock::Music { event, body } => self.send(LEVEL_EVENT_GENERIC, |b| {
                b.zz32(*event);
                b.bytes(body);
            }),
            ForBedrock::Animation { ids, name, next, until, controller, blend } => self.send(ANIMATE_ENTITY, |b| {
                b.str(name);
                b.str(next);
                b.str(until);
                b.i32_le(1);
                b.str(controller);
                b.f32_le(*blend);
                b.uvar(ids.len() as u32);
                ids.iter().for_each(|id| b.uvar64(*id as u64));
            }),
            ForBedrock::Raw { kind: None, json } => self.typed_text(9, json),
            ForBedrock::Raw { kind: Some(kind), json } => {
                let action = match kind {
                    TitleKind::Title => 6,
                    TitleKind::Subtitle => 7,
                    TitleKind::ActionBar => 8,
                };
                if *kind != TitleKind::ActionBar
                    && let Some(times) = self.titles.title(Instant::now())
                {
                    self.title(5, "", times);
                }
                self.title(action, json, [-1; 3]);
            }
        }
    }

    /// What the player's keys can't do: by `/inputpermission`, and while a plugin holds them.
    pub(super) fn tell_locks(&mut self) {
        let held = if self.flight.still { LOCK_WALK | LOCK_JUMP } else { 0 };
        let all = self.locks | held;
        self.send(UPDATE_CLIENT_INPUT_LOCKS, |b| b.uvar(all));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client that is told anything else leaves: as long as what Mojang's server sends.
    #[test]
    fn camera_words_are_as_long_as_mojangs() {
        let long = |w: CameraWord| {
            let mut b = Vec::new();
            camera(&mut b, &w);
            b.len()
        };
        let set = |ease, pos, rot, facing| CameraWord::Set { preset: 3, ease, pos, rot, facing, view: None, entity: None, default: false };
        assert_eq!(long(set(None, Some([0.0; 3]), Some([30.0, 90.0]), None)), 41);
        assert_eq!(long(set(Some((0, 1.0)), Some([0.0; 3]), Some([0.0; 2]), None)), 46);
        assert_eq!(long(CameraWord::Fade { times: Some([0.5, 1.0, 0.5]), color: Some([255, 0, 0]) }), 35);
        assert_eq!(long(CameraWord::Clear), 10);
        assert_eq!(long(CameraWord::Angle { degrees: Some(40.0), seconds: 1.0, ease: 0 }), 5 + 1 + 8 + 7 + 1 + 3);
    }
}
