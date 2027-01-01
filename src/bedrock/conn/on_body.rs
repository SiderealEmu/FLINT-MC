//! Plugins' models on players' bodies, for this Bedrock player (`game::on_body`): the model's own
//! actor for each, which the player it is on carries as they carry a parrot on the shoulder.

use super::super::mobs;
use super::super::packets::*;
use super::{Conn, Pos};
use crate::game::on_body::{Model, OnBody, Own};
use crate::net::buf::Put;
use crate::plugin::content;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Those this client has on one body.
pub(super) type Shown = Vec<Model>;

impl Conn {
    /// What a player wears is this from now on (`delay`: the player is new to this client, which
    /// needs a moment before the seat link).
    pub(super) fn dress(&mut self, player: i32, on: Option<&Arc<OnBody>>, pos: Pos, delay: bool) {
        if player == self.id {
            self.own_models = Own::of(on.map(|on| &**on), self.pos.pitch);
        }
        if on.is_none() && !self.on_bodies.contains_key(&player) {
            return;
        }
        let mut old = self.on_bodies.remove(&player).unwrap_or_default();
        let c = content::get();
        let mut now = Shown::new();
        for m in on.iter().flat_map(|on| &on.models) {
            let (Some(on), Some(model)) = (on, c.and_then(|c| c.model(&m.model))) else { continue };
            let hidden = player == self.id && self.own_models.hides(m.id);
            match old.iter().position(|o| o.id == m.id) {
                Some(i) => {
                    old.swap_remove(i);
                    let data = mobs::on_body_moves(on, m, model, hidden);
                    self.send(SET_ACTOR_DATA, |b| b.extend_from_slice(&data));
                }
                None => {
                    let (add, link) = mobs::add_on_body(player, on, m, model, [pos.x as f32, pos.y as f32, pos.z as f32], hidden);
                    self.send(ADD_ACTOR, |b| b.extend_from_slice(&add));
                    if delay {
                        self.delayed_links.push((Instant::now() + Duration::from_millis(500), m.id, link));
                    } else {
                        self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&link));
                    }
                }
            }
            now.push(m.clone());
        }
        self.take_off(old);
        if !now.is_empty() {
            self.on_bodies.insert(player, now);
        }
    }

    /// The client's own player looks up or down: what they would see from inside goes, or comes back.
    pub(super) fn sees_own(&mut self) {
        if self.own_models.looks(self.pos.pitch)
            && let Some(on) = &self.my_on_body
            && let Some(shown) = self.on_bodies.get(&self.id)
        {
            let c = content::get();
            let all = shown.iter().filter_map(|m| Some(mobs::on_body_moves(on, m, c?.model(&m.model)?, self.own_models.hides(m.id))));
            for data in all.collect::<Vec<_>>() {
                self.send(SET_ACTOR_DATA, |b| b.extend_from_slice(&data));
            }
        }
    }

    fn take_off(&mut self, old: Shown) {
        for m in old {
            self.delayed_links.retain(|d| d.1 != m.id);
            self.send(REMOVE_ACTOR, |b| b.zz64(m.id as i64));
        }
    }

    /// A body is gone from this client, or is drawn anew.
    pub(super) fn undress(&mut self, player: i32) {
        if let Some(old) = self.on_bodies.remove(&player) {
            self.take_off(old);
        }
    }

    pub(super) fn undress_all(&mut self) {
        std::mem::take(&mut self.on_bodies).into_values().for_each(|old| self.take_off(old));
    }

    /// The same for the client's own player, who is new to it.
    pub(super) fn dress_own(&mut self) {
        let on = self.my_on_body.clone();
        self.dress(self.id, on.as_ref(), self.pos, true);
    }
}
