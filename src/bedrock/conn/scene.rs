//! A player's camera in a plugin's hands, and a colour over the screen (`game::scene`), for Bedrock
//! clients: the game does both itself, as with `/camera`.
//!
//! The packets' layout was held to what Mojang's server (1.26.71) sends for `/camera`, byte by byte.

use super::super::packets::{BedrockPut, CAMERA_INSTRUCTION, SET_HUD};
use super::Conn;
use crate::game::scene::{Curve, Eye, Fade, Told};
use crate::net::buf::Put;

/// `minecraft:free` among the presets (`bedrock::camera`).
const FREE: i32 = 3;
/// Everything `/hud` can hide: from the paper doll and the hotbar to the name of the held item.
const HUD: u32 = 13;
/// The hearts of what the player rides (`horse_health`).
const MOUNT_HEARTS: u32 = 10;

/// A time in seconds.
fn seconds(ticks: u32) -> f32 {
    ticks as f32 / 20.0
}

/// `CameraInstruction` that puts the camera somewhere, or has it fly there.
fn put_camera(b: &mut Vec<u8>, eye: &Eye, flight: Option<(u32, Curve)>) {
    b.bool(true);
    b.i32_le(FREE);
    b.bool(flight.is_some());
    if let Some((ticks, curve)) = flight {
        b.uvar(match curve {
            Curve::Linear => 0,
            Curve::SpeedUp => 14,
            Curve::SlowDown => 15,
            Curve::Smooth => 16,
        });
        b.f32_le(seconds(ticks));
    }
    b.bool(true);
    let [x, y, z] = eye.pos.map(|v| v as f32);
    b.vec3(x, y, z);
    b.bool(true);
    b.f32_le(eye.pitch);
    b.f32_le(eye.yaw);
    // No point to face, offsets, or back to the default camera; the preset's own start is used.
    b.bytes(&[0; 5]);
    // Not over, no colour, nothing to follow or to follow no more, no field of view, no curve
    // through points, and tied to nobody nor untied.
    b.bytes(&[0; 8]);
}

/// The end of a camera's flights.
fn put_clear(b: &mut Vec<u8>) {
    b.bool(false);
    b.bool(true);
    b.bool(true);
    b.bytes(&[0; 7]);
}

fn put_fade(b: &mut Vec<u8>, f: &Fade) {
    b.bytes(&[0; 2]);
    b.bool(true);
    // The times may be left out, and so may the colour.
    b.bool(true);
    for t in [f.fade_in, f.stay, f.fade_out] {
        b.f32_le(seconds(t));
    }
    b.bool(true);
    let part = |shift: u32| (f.color >> shift & 255) as f32 / 255.0;
    b.vec3(part(16), part(8), part(0));
    b.bytes(&[0; 6]);
}

impl Conn {
    pub(super) fn scene(&mut self, told: &Told) {
        match told {
            Told::Cut { eye, .. } => {
                if !std::mem::replace(&mut self.in_scene, true) {
                    self.hud(false);
                }
                self.send(CAMERA_INSTRUCTION, |b| put_camera(b, eye, None));
            }
            Told::Fly { to, ticks, curve } => self.send(CAMERA_INSTRUCTION, |b| put_camera(b, to, Some((*ticks, *curve)))),
            Told::Move { .. } => {} // Java's
            Told::End { .. } => self.scene_over(),
        }
    }

    /// The player sees through their own eyes again.
    pub(super) fn scene_over(&mut self) {
        if std::mem::take(&mut self.in_scene) {
            self.send(CAMERA_INSTRUCTION, put_clear);
            self.hud(true);
        }
    }

    /// (What `/hud` hid stays so after a scene.)
    fn hud(&mut self, shown: bool) {
        let hidden = if shown { self.hud_off() } else { 0 };
        self.put_hud((0..HUD).filter(|e| hidden & (1 << e) == 0), shown);
    }

    /// What of the screen stays hidden outside a scene, a bit for each part: what `/hud` hid, and
    /// the hearts of a seat.
    pub(super) fn hud_off(&self) -> u32 {
        self.hidden_hud | (self.on_seat as u32) << MOUNT_HEARTS
    }

    pub(super) fn put_hud(&mut self, parts: impl Iterator<Item = u32> + Clone, shown: bool) {
        if parts.clone().next().is_none() {
            return;
        }
        self.send(SET_HUD, |b| {
            b.uvar(parts.clone().count() as u32);
            parts.for_each(|e| b.zz32(e as i32));
            b.zz32(shown as i32); // 0 hides, 1 puts it back
        });
    }

    /// The player sits down on something that isn't alive, or no longer does. A display is an
    /// armor stand or a fox to the client (`display::bedrock_type`), which would show its hearts
    /// over the food as those of a mount.
    pub(super) fn seat_hearts(&mut self, on_seat: bool) {
        let before = self.hud_off();
        self.on_seat = on_seat;
        // (In a scene nothing shows, and its end knows what stays hidden.)
        if self.hud_off() != before && !self.in_scene {
            self.put_hud(std::iter::once(MOUNT_HEARTS), !on_seat);
        }
    }

    pub(super) fn fade(&mut self, f: &Fade) {
        self.send(CAMERA_INSTRUCTION, |b| put_fade(b, f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Mojang's server (1.26.71) has them, for `/camera @a fade time 0.5 1 0.25 color 255 51 0`
    /// and `/camera @a clear`: a client that is told anything else leaves.
    #[test]
    fn colours_and_ends_are_mojangs() {
        let mut fade = Vec::new();
        put_fade(&mut fade, &Fade { fade_in: 10, stay: 20, fade_out: 5, color: 0xff3300, done: 0 });
        let parts: [&[u8]; 5] =
            [&[0, 0, 1], &[1, 0, 0, 0, 0x3f, 0, 0, 0x80, 0x3f, 0, 0, 0x80, 0x3e], &[1, 0, 0, 0x80, 0x3f, 0xcd, 0xcc, 0x4c, 0x3e, 0, 0, 0, 0], &[0; 5], &[0]];
        assert_eq!(fade, parts.concat());
        let mut clear = Vec::new();
        put_clear(&mut clear);
        assert_eq!(clear, [0, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
        // A camera put somewhere, and one that flies there, are as long as Mojang's.
        let eye = Eye { pos: [1000.5, -55.0, 1500.5], yaw: 30.0, pitch: 20.0 };
        let long = |flight| {
            let mut b = Vec::new();
            put_camera(&mut b, &eye, flight);
            b.len()
        };
        assert_eq!([long(None), long(Some((20, Curve::Smooth)))], [41, 46]);
    }
}
