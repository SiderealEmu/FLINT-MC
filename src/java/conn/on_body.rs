//! Plugins' models on players' bodies, for this Java player (`game::on_body`): an item display for
//! each, which rides the player it is on. The client moves it with them, and the server turns it
//! as the body turns (`MobUpdate::Move`, like any entity's turn).
//!
//! Checked against the code of the 26.4.1 client (`Entity.positionRider`, `Avatar.POSES`,
//! `DisplayRenderer.ItemDisplayRenderer`).

use super::Play;
use super::sparks::{put_floats, put_int};
use crate::game::mob::types_gen::{id, meta, ser};
use crate::game::on_body::{Model, OnBody, Own};
use crate::java::packets::{JavaPut, angle, cb};
use crate::net::buf::Put;
use crate::plugin::{content, models};
use std::sync::Arc;
use uuid::Uuid;

/// In so many ticks a model is where it is to be when somebody bends down or turns.
const GLIDES: i32 = 3;

/// How a display lies for a model on a body: where its middle is from where it is seated, and its turn.
/// (`early`: see `Held::java_seat`.)
fn lies(on: &OnBody, m: &Model, early: bool) -> ([f32; 3], [f32; 4]) {
    let [x, y, z] = on.middle(m);
    let at = [x, y - on.held.java_seat(early) * on.size as f64, z];
    // (Its north is ahead, which is south for a display that looks there.)
    let turn = models::qmul(models::qmul(models::turn(0, on.held.lean() as f32), models::turn(1, 180.0)), models::left_rotation(m.pose, 1, 0.0));
    (at.map(|v| v as f32), turn)
}

impl Play {
    /// Whether this client has a player's body: its own, another's, or the person shown for one.
    fn has_body(&self, player: i32) -> bool {
        player == self.id || self.entities.contains(&player) || self.mobs.contains(&player)
    }

    /// What a player wears is this from now on.
    pub(super) fn dress(&mut self, player: i32, on: Option<&Arc<OnBody>>) {
        if player == self.id {
            self.my_on_body = on.cloned();
            self.own_models = Own::of(on.map(|on| &**on), self.pos.pitch);
        }
        let on = on.filter(|_| self.has_body(player));
        let Some(c) = content::get().filter(|_| on.is_some() || self.on_bodies.contains_key(&player)) else { return };
        let had = self.on_bodies.remove(&player);
        let old = had.as_deref().map_or(&[][..], |o| &o.models);
        let new: Vec<&Model> = on.iter().flat_map(|on| &on.models).filter(|m| self.has_pack && c.model(&m.model).is_some()).collect();
        let gone: Vec<i32> = old.iter().map(|m| m.id).filter(|id| new.iter().all(|m| m.id != *id) && self.entities.remove(id)).collect();
        self.forget_entities(gone);
        let Some(on) = on else { return };
        let mut came = false;
        let none = Own::default();
        let own = if player == self.id { &self.own_models } else { &none };
        for m in new {
            let was = old.iter().find(|o| o.id == m.id);
            let first = self.entities.insert(m.id);
            if first {
                came = true;
                // (Anywhere the client has land: it goes to its player as soon as it rides.)
                let at = [self.pos.x, self.pos.y, self.pos.z];
                self.c.send(cb::ADD_ENTITY, |b| {
                    b.var(m.id);
                    b.uuid(&Uuid::new_v4());
                    b.var(crate::java::mobs::entity_type(id::ITEM_DISPLAY));
                    at.iter().for_each(|v| b.f64_be(*v));
                    b.u8(0); // velocity (LpVec3 zero)
                    b.u8(0);
                    b.u8(angle(on.yaw));
                    b.u8(0);
                    b.var(0);
                });
            }
            let (at, turn) = lies(on, m, self.c.protocol() < crate::java::older::V1_20_2);
            let stack = c.model(&m.model).filter(|_| first || was.is_none_or(|w| w.model != m.model)).map(|own| {
                let look = models::Look { model: own.id.clone(), pose: [0.0; 2], axis: 1, spin: 0.0 };
                own.stack(c.carrier, &look)
            });
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(m.id);
                put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, 0);
                put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, if first { 0 } else { GLIDES });
                put_int(b, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, GLIDES);
                put_floats(b, meta::DISPLAY_TRANSLATION, ser::VECTOR3, &at);
                put_floats(b, meta::DISPLAY_SCALE, ser::VECTOR3, &[if own.hides(m.id) { 0.0 } else { on.scale(m) }; 3]);
                put_floats(b, meta::DISPLAY_LEFT_ROTATION, ser::QUATERNION, &turn);
                put_floats(b, meta::DISPLAY_RIGHT_ROTATION, ser::QUATERNION, &models::RIGHT_ROTATION);
                if let Some(stack) = &stack {
                    b.u8(meta::ITEM_DISPLAY_ITEM_STACK);
                    b.var(ser::ITEM_STACK);
                    stack.write_java_plain(b);
                }
                b.u8(0xff);
            });
        }
        self.on_bodies.insert(player, on.clone());
        if came {
            self.seat_all(player);
        }
    }

    /// The client's own player looks up or down: what they would see from inside goes, or comes back.
    pub(super) fn sees_own(&mut self) {
        if !self.own_models.looks(self.pos.pitch) {
            return;
        }
        let Some(on) = self.on_bodies.get(&self.id) else { return };
        for m in &on.models {
            let scale = if self.own_models.hides(m.id) { 0.0 } else { on.scale(m) };
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(m.id);
                // (At once.)
                put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, 0);
                put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, 0);
                put_floats(b, meta::DISPLAY_SCALE, ser::VECTOR3, &[scale; 3]);
                b.u8(0xff);
            });
        }
    }

    /// Somebody else rides a player, or nobody any more: the client's list has them and what is worn.
    pub(super) fn seats(&mut self, player: i32, riders: &[i32]) {
        if riders.is_empty() { drop(self.riders.remove(&player)) } else { drop(self.riders.insert(player, riders.to_vec())) }
        self.seat_all(player);
    }

    fn seat_all(&mut self, player: i32) {
        let mut all = self.riders.get(&player).cloned().unwrap_or_default();
        let worn = self.on_bodies.get(&player);
        all.extend(worn.iter().flat_map(|on| &on.models).map(|m| m.id).filter(|id| self.entities.contains(id)));
        self.c.send(crate::java::mobs::id::SET_PASSENGERS, |b| crate::java::mobs::passengers(b, player, &all));
    }

    /// Some bodies are gone from this client: so is what was on them.
    pub(super) fn undress(&mut self, players: &[i32]) {
        if self.on_bodies.is_empty() && self.riders.is_empty() {
            return;
        }
        for player in players {
            self.riders.remove(player);
            let worn = self.on_bodies.remove(player);
            let gone: Vec<i32> = worn.iter().flat_map(|on| &on.models).map(|m| m.id).filter(|id| self.entities.remove(id)).collect();
            self.forget_entities(gone);
        }
    }

    /// The client's own player has a new body.
    pub(super) fn dress_anew(&mut self) {
        let riders = self.riders.remove(&self.id);
        self.undress(&[self.id]);
        self.riders.extend(riders.map(|r| (self.id, r)));
        let on = self.my_on_body.take();
        self.dress(self.id, on.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::on_body::Held;

    #[test]
    fn a_model_has_its_north_ahead() {
        let on = |held| OnBody { models: Vec::new(), held, size: 1.0, yaw: 0.0 };
        let m = |pose| Model { id: 1, model: "t:pack".into(), offset: [0.0; 3], pose, scale: 1.0 };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.002);
        let way = |held, pose, v| crate::plugin::shapes::turned(lies(&on(held), &m(pose), false).1, v);
        let north = [0.0, 0.0, -1.0];
        // A display that looks south: ahead is +z, and the right hand -x.
        assert!(near(way(Held::Up, [0.0; 2], north), [0.0, 0.0, 1.0]));
        assert!(near(way(Held::Up, [0.0; 2], [1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]));
        assert!(near(way(Held::Up, [0.0, 90.0], north), [-1.0, 0.0, 0.0]), "turned to the right");
        assert!(near(way(Held::Up, [90.0, 0.0], north), [0.0, -1.0, 0.0]), "tipped over");
        // On their belly the head, which was up, is ahead.
        assert!(near(way(Held::Flat { ahead: 90.0, low: false }, [0.0; 2], [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]));
        let (at, _) = lies(&on(Held::Up), &m([0.0; 2]), false);
        assert!(near(at, [0.0, -0.628, 0.0]), "{at:?}");
        let (at, _) = lies(&on(Held::Sneaking), &m([0.0; 2]), false);
        assert!(near(at, [0.0, -0.612, -0.112]), "{at:?}");
    }
}
