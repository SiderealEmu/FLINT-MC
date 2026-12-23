//! A player's camera in a plugin's hands (`game::scene`), for Java clients.
//!
//! The game can look through any entity, and it glides an entity of the display kind to each new
//! place it hears of over as many ticks as the entity says. So the camera is a display that shows
//! nothing and that only this client knows of. A client that looks through something else than its
//! player sends no moves and walks nowhere.
//!
//! It would still draw the hotbar, the hearts and the hand. A spectator has none of them, so the
//! client takes itself for one until the scene is over; the server knows better.
//!
//! Checked against the code of the 26.4.1 client (`Camera.alignWithEntity`, `Display`,
//! `LocalPlayer.sendPosition`, `Hud`).

use super::{Play, ser};
use crate::game::mob::types_gen::{id, meta};
use crate::game::scene::{Eye, Told};
use crate::java::packets::{JavaPut, angle, cb};
use crate::net::buf::Put;
use uuid::Uuid;

/// Ticks a client takes from one place to the next, which come every tick: enough to bridge a late
/// one, and too few to be noticed as a lag.
const GLIDE: i32 = 3;
const SPECTATOR: f32 = 3.0;

impl Play {
    pub(super) fn scene(&mut self, told: &Told) {
        match *told {
            Told::Cut { id, eye, before } => {
                if self.scene.replace(id).is_none() {
                    self.game_event(3, SPECTATOR); // change game mode
                }
                self.camera_at(id, eye);
                self.c.send(cb::SET_CAMERA, |b| b.var(id));
                self.camera_gone(before);
            }
            Told::Move { id, eye } => self.glide(id, eye),
            Told::Fly { .. } => {} // Bedrock's
            Told::End { id, eyes } => {
                self.c.send(cb::SET_CAMERA, |b| b.var(eyes));
                self.camera_gone(id);
                if self.scene.take().is_some() {
                    self.game_event(3, self.gamemode as f32);
                    self.abilities();
                }
            }
        }
    }

    fn camera_at(&mut self, id: i32, eye: Eye) {
        self.entities.insert(id);
        self.c.send(cb::ADD_ENTITY, |b| {
            b.var(id);
            b.uuid(&Uuid::new_v4());
            b.var(self::id::ITEM_DISPLAY as i32);
            eye.pos.iter().for_each(|v| b.f64_be(*v));
            b.u8(0); // velocity (LpVec3 zero)
            b.u8(angle(eye.pitch));
            b.u8(angle(eye.yaw));
            b.u8(angle(eye.yaw));
            b.var(0);
        });
        // The angles again, now whole ones, before it takes its time to turn.
        self.glide(id, eye);
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            b.u8(meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION);
            b.var(ser::INT);
            b.var(GLIDE);
            b.u8(0xff);
        });
    }

    fn glide(&mut self, id: i32, eye: Eye) {
        self.c.send(cb::ENTITY_POSITION_SYNC, |b| {
            b.var(id);
            b.var(0); // PositionPath::Linear
            eye.pos.iter().for_each(|v| b.f64_be(*v));
            b.f32_be(eye.yaw);
            b.f32_be(eye.pitch);
            b.f32_be(eye.yaw);
            b.bool(false); // not on the ground
        });
    }

    fn camera_gone(&mut self, id: Option<i32>) {
        let Some(id) = id else { return };
        self.entities.remove(&id);
        self.c.send(cb::REMOVE_ENTITIES, |b| {
            b.var(1);
            b.var(id);
        });
    }
}
