//! The fight for the End, as plugins see it and start it again.

use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::plugin as pl;

impl Sim {
    pub(super) fn plug_dragon_fight(&mut self, d: pl::Dimension) -> Option<pl::DragonState> {
        self.plug_enter(d).ok()?;
        let f = self.fight.as_ref()?;
        let mut players = f.bar_players.clone();
        players.sort_unstable();
        let (dragon, exit, dimension) = (f.dragon, f.exit, plugins::api_dim(self.dim()));
        Some(pl::DragonState {
            dragon: self.mobs.list.of_kind(ty::ENDER_DRAGON).find(|m| m.alive() && Some(m.uuid) == dragon).map(|m| m.id),
            beaten: f.killed,
            beaten_before: f.previously_killed,
            returning: f.stage.is_some(),
            crystals: self.crystals_on_pillars() as u32,
            players,
            exit: exit.map(|[x, y, z]| pl::BlockPos { x, y, z, dimension }),
        })
    }

    pub(super) fn plug_respawn_dragon(&mut self, d: pl::Dimension) -> Result<(), String> {
        self.plug_enter(d)?;
        let Some(f) = &self.fight else { return Err("there is no fight with a dragon here, or nobody has been here yet".into()) };
        if !f.killed {
            return Err("the dragon lives".into());
        }
        if f.stage.is_some() {
            return Err("it is on its way".into());
        }
        if !self.arena_active() || !self.arena_loaded() {
            return Err("nobody is near the middle of the End".into());
        }
        self.call_dragon_back().ok_or_else(|| "the crystals found no place around the exit".into())
    }
}
