//! What plugins have players wear on their bodies (`wear-model`, `game::on_body`). It belongs to
//! the player: nobody else is asked when it changes, and clients hear of it at the end of the tick,
//! with the rest of how players look.

use super::Sim;
use crate::game::Event;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::id as ty;
use crate::game::on_body::{Held, MOST, Model, OnBody};
use crate::game::player::Player;
use crate::plugin as pl;
use std::sync::Arc;

impl Player {
    /// What others see on their body now. True if it is something else than before; a turn of the
    /// body alone goes to `java`.
    pub(super) fn show_on_body(&mut self, now: u64, java: &mut Vec<MobUpdate>) -> bool {
        let pos = self.snap.pos;
        let held = if self.wears.all.is_empty() || self.dead { None } else { Held::of(&self.snap.look, pos.pitch, self.env.in_water) };
        let Some(held) = held else { return self.snap.on_body.take().is_some() };
        let swings = self.swinging.is_some_and(|(since, ticks)| (now.saturating_sub(since) as i64) < ticks as i64);
        let yaw = self.wears.turn(pos, swings);
        let size = self.attr(super::attribute::SCALE) as f32;
        let as_told = |on: &OnBody| on.held == held && on.size == size && on.models.iter().eq(self.wears.all.iter().map(|(.., m)| m));
        if !self.snap.on_body.as_deref().is_some_and(as_told) {
            let models = self.wears.all.iter().map(|(.., m)| m.clone()).collect();
            self.wears.tells();
            self.snap.on_body = Some(Arc::new(OnBody { models, held, size, yaw }));
            java.extend(self.turns(yaw));
            return true;
        }
        if self.wears.tells() {
            self.snap.on_body.iter_mut().for_each(|on| Arc::make_mut(on).yaw = yaw);
            java.extend(self.turns(yaw));
        }
        false
    }

    /// The turn of each of them, for Java clients.
    fn turns(&self, yaw: f32) -> impl Iterator<Item = MobUpdate> + '_ {
        self.wears.all.iter().map(move |(.., m)| MobUpdate::Move {
            id: m.id,
            ty: ty::ITEM_DISPLAY,
            from: [0.0; 3],
            to: [0.0; 3],
            pos: false,
            rot: true,
            sync: false,
            near: false,
            yaw,
            pitch: 0.0,
            head_yaw: 0.0,
            on_ground: false,
            path: Default::default(),
        })
    }
}

impl Sim {
    /// Everybody who sees a player's body hears what is on it. (Who is disguised wears it where
    /// only they see themself.)
    pub(super) fn tell_on_body(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let ev = Event::OnBody { id, on: p.snap.on_body.clone() };
        if self.plugins.disguises.get(&id).is_some_and(|c| !c.face) { p.send(ev) } else { self.broadcast(ev) }
    }

    /// Have a player wear a model under a plugin's name for it, or take it off.
    pub(super) fn plug_wear_model(&mut self, plugin: &str, player: i32, name: &str, worn: Option<&pl::WornModel>) -> Result<(), String> {
        let Some(p) = self.players.get(&player) else { return Err(pl::fails::NO_PLAYER.into()) };
        let at = p.wears.all.iter().position(|(of, n, _)| of == plugin && n == name);
        let Some(worn) = worn else {
            if let (Some(at), Some(p)) = (at, self.players.get_mut(&player)) {
                p.wears.all.remove(at);
            }
            return Ok(());
        };
        if at.is_none() && p.wears.all.iter().filter(|(of, ..)| of == plugin).count() >= MOST {
            return Err(format!("a player can wear at most {MOST} models of one plugin"));
        }
        // (The same entity while it is the same model: clients have it glide to where it goes.)
        let id = match at.map(|at| &p.wears.all[at].2).filter(|m| m.model == worn.model) {
            Some(m) => m.id,
            None => self.alloc_id(),
        };
        let pose = [worn.pose.x, worn.pose.y].map(pl::models::wrap);
        let offset = [worn.offset.x, worn.offset.y, worn.offset.z].map(|v| v as f32);
        let new = Model { id, model: worn.model.clone(), offset, pose, scale: worn.scale };
        let Some(p) = self.players.get_mut(&player) else { return Ok(()) };
        match at {
            Some(at) => p.wears.all[at].2 = new,
            None => p.wears.all.push((plugin.into(), name.into(), new)),
        }
        Ok(())
    }

    /// What a plugin has a player wear, by its names.
    pub(super) fn plug_worn_models(&self, plugin: &str, player: i32) -> Vec<(String, pl::WornModel)> {
        let all = self.players.get(&player).map_or(&[][..], |p| &p.wears.all);
        let worn = |m: &Model| pl::WornModel {
            model: m.model.clone(),
            part: pl::WornOn::Body,
            offset: pl::Vec3 { x: m.offset[0] as f64, y: m.offset[1] as f64, z: m.offset[2] as f64 },
            pose: pl::ModelPose { x: m.pose[0], y: m.pose[1] },
            scale: m.scale,
        };
        all.iter().filter(|(of, ..)| of == plugin).map(|(_, name, m)| (name.clone(), worn(m))).collect()
    }

    /// Take off what these plugins had players wear.
    pub(super) fn plug_undress(&mut self, whose: impl Fn(&str) -> bool) {
        self.each_level(|s| s.players.values_mut().for_each(|p| p.wears.all.retain(|(of, ..)| !whose(of))));
    }
}
