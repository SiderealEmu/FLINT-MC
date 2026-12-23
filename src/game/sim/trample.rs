//! What feet do to the ground (vanilla `Block.stepOn` and `Block.fallOn` where they change the
//! block): farmland trampled back to dirt and turtle eggs crushed, by players and by mobs,
//! and burning mobs lowering the water in a cauldron. Mobs roll their own dice where they
//! move (mob/motion.rs) and ask for the change with `Action::Trample`.

use super::gameevent::GameCtx;
use super::update::P;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::blocks::{Special, special};

impl Sim {
    /// `FarmlandBlock.fallOn` and `TurtleEggBlock.fallOn` for a player that fell `fell`
    /// blocks onto the block at `p` (not under spawn protection).
    pub(super) fn player_landed_on(&mut self, id: i32, p: P, fell: f64) {
        if !self.players.get(&id).is_some_and(Player::stirs_blocks) {
            return;
        }
        match special(self.bs(p)) {
            Special::Farmland => {
                if ((fastrand::f32() as f64) < fell - 0.5) && !self.under_spawn_protection(id, p) {
                    self.trample_farmland(p, id);
                }
            }
            Special::TurtleEgg => {
                if !self.under_spawn_protection(id, p) {
                    self.turtle_egg_trample(p, 3);
                }
            }
            _ => {}
        }
    }

    /// `Action::Trample`: a mob whose dice said so stands on farmland or turtle eggs.
    pub(super) fn mob_tramples(&mut self, p: P, by: i32) {
        match special(self.bs(p)) {
            Special::Farmland => self.trample_farmland(p, by),
            Special::TurtleEgg => self.turtle_egg_trample(p, 1),
            _ => {}
        }
    }

    /// `FarmlandBlock.turnToBaseBlock` under the feet of `by`.
    fn trample_farmland(&mut self, p: P, by: i32) {
        self.turn_to_dirt(p);
        let state = self.bs(p);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::by_block(Some(by), state));
    }

    /// `LayeredCauldronBlock.handleEntityOnFireInside`: the water puts out what burns in it,
    /// and sinks. Powder snow melts to water first.
    pub(super) fn doused_in_cauldron(&mut self, p: P) {
        let state = self.bs(p);
        if special(state) == Special::WaterCauldron {
            let water = kind::set_int(kind::default_state("water_cauldron"), "level", kind::get_int(state, "level"));
            self.lower_cauldron(p, water);
        }
    }
}
