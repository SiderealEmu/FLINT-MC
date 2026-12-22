//! Which entities are around a place, for pistons, shulker boxes and the like. While many blocks
//! move, the pistons' turn keeps a grid of where everything is, so that each of them looks at its
//! own neighbourhood instead of at every entity in the level.

use super::*;
use crate::game::mob::scene::{Ent, Scene};
use rustc_hash::FxHashMap;

/// From how many moving blocks on the grid is worth its making.
const WORTH: usize = 4;
/// The side of its cells, as a shift.
const CELL: i32 = 3;

/// Dropped items, orbs, falling blocks, TNT and mobs by the cells their boxes touch. One that
/// has moved since may be in more cells than it should, never in fewer.
pub struct Around {
    cells: FxHashMap<[i32; 3], Vec<i32>>,
    /// The first id given to an entity after this was made.
    next: i32,
}

impl Around {
    fn cells_of(b: &Aabb) -> impl Iterator<Item = [i32; 3]> + use<> {
        let lo = b.min.map(|c| c.floor() as i32 >> CELL);
        let hi = b.max.map(|c| c.floor() as i32 >> CELL);
        (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
    }

    fn put(&mut self, id: i32, b: &Aabb) {
        for c in Self::cells_of(b) {
            let cell = self.cells.entry(c).or_default();
            if !cell.contains(&id) {
                cell.push(id);
            }
        }
    }
}

/// All that something may run into on its way by `d`, with room to spare.
pub(super) fn around_move(b: &Aabb, d: [f64; 3]) -> Aabb {
    let r = d.iter().fold(1.0, |r: f64, c| r.max(c.abs())) + 1.0;
    b.inflate(r, r, r)
}

impl Sim {
    /// The pistons' turn begins, with so many blocks to move.
    pub(super) fn look_around(&mut self, moving: usize) {
        self.eng.pistons.around = None;
        if moving < WORTH {
            return;
        }
        let mut a = Around { cells: FxHashMap::default(), next: self.next_id };
        for id in self.entities.keys().chain(self.mobs.list.keys()) {
            if let Some(b) = self.pushable_box(*id) {
                a.put(*id, &b);
            }
        }
        self.eng.pistons.around = Some(a);
    }

    /// An entity is somewhere else now.
    pub(super) fn moved_around(&mut self, id: i32) {
        if let Some(b) = self.pushable_box(id)
            && let Some(a) = &mut self.eng.pistons.around
        {
            a.put(id, &b);
        }
    }

    /// An entity's box, unless nothing moves it (`getPistonPushReaction` is `IGNORE_ENTITY`).
    fn pushable_box(&self, id: i32) -> Option<Aabb> {
        if let Some(e) = self.entities.get(&id) {
            return Some(e.bb());
        }
        let m = self.mobs.list.get(&id)?;
        let fixed = m.removed || mob::decor::display::is_inert(m.ty, m.t.base) || m.t.name == "area_effect_cloud";
        (!fixed).then(|| m.bb())
    }

    /// Ids and boxes of the items, experience orbs and mobs whose box touches `area`, the
    /// oldest first.
    pub(super) fn entities_in_box(&self, area: &Aabb) -> Vec<(i32, Aabb)> {
        let touching = |id: i32| self.pushable_box(id).filter(|b| b.intersects(area)).map(|b| (id, b));
        let mut out: Vec<(i32, Aabb)> = match &self.eng.pistons.around {
            Some(a) => {
                let old = Around::cells_of(area).filter_map(|c| a.cells.get(&c)).flatten().copied();
                old.chain(a.next..self.next_id).filter_map(touching).collect()
            }
            None => self.entities.keys().chain(self.mobs.list.keys()).copied().filter_map(touching).collect(),
        };
        out.sort_unstable_by_key(|e| e.0);
        out.dedup_by_key(|e| e.0);
        out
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
        Scene::new(ents)
    }
}

#[cfg(test)]
mod tests {
    use super::super::redstone_tests::sim;
    use super::*;

    /// With the grid and without it: the same answers, also about what moved, came or went.
    #[test]
    fn the_grid_finds_what_a_look_at_everything_finds() {
        let mut s = sim("around");
        let mut ids = Vec::new();
        let place = |i: i32| [(i * 37 % 61) as f64 * 0.7 - 20.0, -60.0 + (i % 9) as f64, (i * 53 % 59) as f64 * 0.7 - 20.0];
        for i in 0..150 {
            let kind = ["pig", "minecart", "ghast", "armor_stand"][i as usize % 4];
            ids.push(s.summon_nbt(kind, place(i), &Default::default()).unwrap());
            ids.push(s.spawn_primed_tnt(place(i + 200), None, Some(400)));
        }
        s.look_around(WORTH);
        for (n, id) in ids.iter().enumerate().filter(|(n, _)| n % 5 == 0) {
            let to = place(n as i32 + 400);
            if let Some(e) = s.entities.get_mut(id) {
                e.pos = to;
            } else if let Some(m) = s.mobs.list.get_mut(id) {
                m.pos = to;
            }
            s.moved_around(*id);
        }
        s.spawn_primed_tnt([0.5, -58.0, 0.5], None, Some(400));
        s.remove_light(ids[3]);
        let mut found = 0;
        for i in 0..200 {
            let p = place(i * 7 + 3);
            let area = Aabb { min: p, max: [p[0] + 1.0 + (i % 5) as f64, p[1] + 1.5, p[2] + 1.0] };
            let ids = |v: Vec<(i32, Aabb)>| v.into_iter().map(|e| e.0).collect::<Vec<_>>();
            let near = ids(s.entities_in_box(&area));
            let grid = s.eng.pistons.around.take();
            assert!(grid.is_some());
            assert_eq!(near, ids(s.entities_in_box(&area)));
            s.eng.pistons.around = grid;
            found += near.len();
        }
        assert!(found > 50, "{found}");
    }
}
