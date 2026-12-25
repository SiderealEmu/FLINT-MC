//! Who is in the liquids of plugins' own, as their plugins hear of it (`on-fluid-touch`).
//!
//! To the game a plugin's liquid is water where it is deep and nothing where it flows
//! (`fluid::felt`). What else it does to whoever gets into it is for its plugin to say: acid hurts,
//! honey holds on to them.

use super::plugins::api_pos;
use super::*;
use crate::data::behavior::FIRST_OWN;
use crate::plugin as pl;
use crate::plugin::Ev;

/// How many ticks go by until plugins hear again of someone who is still in it.
const EVERY: u64 = 10;

/// Somebody in a liquid: the block of it they stand in, its id, and whether their eyes are under.
type Bather = (pl::Entity, pl::BlockPos, &'static str, bool);

impl Sim {
    /// Tell plugins of a tenth of all entities each tick, if those are in a plugin's liquid.
    pub(super) fn plugin_liquids_tick(&mut self) {
        if !self.plugins.wants(Ev::FluidTouch) || crate::data::blocks::fluids().is_empty() {
            return;
        }
        let turn = self.worlds.overworld.game_time() % EVERY;
        let back = self.place();
        let mut found: Vec<Bather> = Vec::new();
        for d in self.open_levels() {
            let mut here: Vec<(i32, Bather)> = Vec::new();
            self.in_each_area(d, |s| {
                let players = s.players.values().filter(|p| p.gamemode != 3).map(|p| p.snap.id);
                let mobs = s.mobs.list.iter().filter(|(_, m)| !m.removed).map(|(&id, _)| id);
                let ids = players.chain(mobs).chain(s.entities.keys().copied()).filter(|id| id.rem_euclid(EVERY as i32) as u64 == turn);
                here.extend(ids.filter_map(|id| Some((id, s.bather(id)?))));
            });
            here.sort_unstable_by_key(|b| b.0);
            found.extend(here.into_iter().map(|b| b.1));
        }
        self.go_back(back);
        for (entity, at, liquid, under) in &found {
            self.with_plugins(|rt, h| rt.on_fluid_touch(h, entity, *at, liquid, *under));
        }
    }

    /// An entity of the active level, if it is in a plugin's liquid.
    pub(super) fn bather(&self, id: i32) -> Option<Bather> {
        let e = self.ent(id).filter(|e| e.alive)?;
        let cell = |v: f64| v.floor() as i32;
        // How high the liquid stands at a place, and which one it is.
        let at = |p: [i32; 3]| {
            let f = crate::game::fluid::of(self.bs(p));
            let above = || crate::game::fluid::of(self.bs([p[0], p[1] + 1, p[2]])).kind == f.kind;
            (f.kind >= FIRST_OWN).then(|| (f.kind, p[1] as f64 + if above() { 1.0 } else { f.own_height() as f64 }))
        };
        let half = e.width / 2.0 - 0.001;
        let [x, y, z] = e.pos;
        // The block it stands in the middle of goes before those it only reaches into.
        let around = || (cell(z - half)..=cell(z + half)).flat_map(|bz| (cell(x - half)..=cell(x + half)).map(move |bx| [bx, bz]));
        let columns = || std::iter::once([cell(x), cell(z)]).chain(around());
        let touched = (cell(y)..=cell(y + e.height - 0.001)).flat_map(|by| columns().map(move |[bx, bz]| [bx, by, bz]));
        let (p, kind) = touched.filter_map(|p| at(p).filter(|(_, top)| y < *top).map(|(kind, _)| (p, kind))).next()?;
        let eyes = y + e.eye;
        let under = at([cell(x), cell(eyes), cell(z)]).is_some_and(|(there, top)| there == kind && eyes < top);
        Some((self.api_entity(id)?, api_pos(p, self.dim()), crate::game::fluid::id_of(kind), under))
    }
}
