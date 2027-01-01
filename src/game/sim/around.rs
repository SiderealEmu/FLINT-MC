//! Which entities are around a place, for pistons, shulker boxes and the like.

use super::sections::turn;
use super::*;
use crate::game::mob::scene::{Ent, Scene};

/// All that something may run into on its way by `d`, with room to spare.
pub(super) fn around_move(b: &Aabb, d: [f64; 3]) -> Aabb {
    let r = d.iter().fold(1.0, |r: f64, c| r.max(c.abs())) + 1.0;
    b.inflate(r, r, r)
}

impl Sim {
    /// Ids and boxes of the items, experience orbs and mobs whose box touches `area`, in the
    /// order vanilla finds them; without those that nothing moves (`getPistonPushReaction` is
    /// `IGNORE_ENTITY`).
    pub(super) fn entities_in_box(&self, area: &Aabb) -> Vec<(i32, Aabb)> {
        let fixed = |m: &mob::Mob| mob::decor::display::is_inert(m.ty, m.t.base) || m.ty == mob::types_gen::id::AREA_EFFECT_CLOUD;
        let mut out: Vec<_> = self.entities.near(area).into_iter().map(|e| (turn(&e.listed, e.pos), e.listed.id, e.bb())).collect();
        let light = out.len();
        out.extend(self.mobs.list.near(area).into_iter().filter(|m| !fixed(m)).map(|m| (turn(&m.listed, m.pos), m.id, m.bb())));
        if light > 0 && light < out.len() {
            out.sort_by_key(|e| e.0);
        }
        out.into_iter().map(|(_, id, b)| (id, b)).collect()
    }

    /// The boxes of the mobs in `area` that others cannot walk through, each with the bottom of
    /// the stack it is in.
    pub(super) fn solids_in_box(&self, area: &Aabb) -> Vec<(i32, Aabb)> {
        let solid = |id: i32| self.mobs.list.get(&id).is_some_and(|m| m.solid && m.alive());
        self.entities_in_box(area).into_iter().filter(|e| solid(e.0)).map(|(id, b)| (self.root_vehicle(id), b)).collect()
    }

    /// A scene with only what is in `area`, what that rides on, and the mob `id` with what it
    /// rides on: enough for a mob's move.
    pub(super) fn scene_in_box(&self, id: i32, area: &Aabb) -> Scene {
        let now = self.world.game_time();
        let mut ents: Vec<Ent> = self.players.values().map(|p| mobs::player_ent(p, now)).filter(|e| e.bb.intersects(area)).collect();
        let mut ids: Vec<i32> = self.entities_in_box(area).into_iter().map(|e| e.0).chain([id]).chain(ents.iter().map(|e| e.id)).collect();
        for i in 0..ids.len() {
            let mut on = self.vehicle_of(ids[i]);
            while let Some(v) = on.filter(|v| !ids.contains(v)) {
                ids.push(v);
                on = self.vehicle_of(v);
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ents.extend(ids.iter().filter_map(|id| self.mobs.list.get(id)).map(|m| mobs::mob_ent(m)));
        let mut scene = Scene::new(ents);
        scene.set_ships(self.ships());
        scene
    }
}
