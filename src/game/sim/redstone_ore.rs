//! Redstone ore lighting up (`RedStoneOreBlock.interact`): whatever steps on it (players
//! and mobs that are not sneaking, dropped items, orbs, boats), a player starting to dig it
//! and a player clicking it. It goes out on a random tick (plants.rs `random_tick`).

use super::update::P;
use super::*;
use crate::game::kind::{self, Kind};

impl Sim {
    /// `RedStoneOreBlock.interact`: an unlit ore at `p` lights up (with block updates). The
    /// dust it gives off is drawn by the clients.
    pub(super) fn redstone_ore_interact(&mut self, p: P) {
        let state = self.bs(p);
        if is_redstone_ore(state) && !kind::get_bool(state, "lit") {
            self.set_and_update(p, kind::set_bool(state, "lit", true));
        }
    }
}

/// Redstone ore or deepslate redstone ore, lit or not.
pub(super) fn is_redstone_ore(state: u16) -> bool {
    kind::of(state) == Kind::RedstoneOre
}
