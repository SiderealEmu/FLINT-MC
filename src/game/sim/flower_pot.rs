//! Flower pots (vanilla `FlowerPotBlock`): a plant goes into an empty pot, any other click
//! with the main hand takes the plant out again.

use super::interact::Use;
use super::update::P;
use super::*;
use crate::game::blockfx::tables;

impl Sim {
    /// `FlowerPotBlock.useItemOn`, then `useWithoutItem` for the main hand.
    pub(super) fn flower_pot_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16) -> Use {
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let stack = p.inv.slots[slot].clone();
        let plant = tables::potted(state);
        if let Some(new) = tables::potted_by_item(stack.id).filter(|_| !stack.is_empty()) {
            if plant.is_some() {
                // A full pot takes the click and nothing happens.
                return Use::Done;
            }
            self.set_block(pos[0], pos[1], pos[2], new.state, true);
            self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
            self.award_custom(id, crate::game::stats::custom::POT_FLOWER, 1);
            self.consume_one(id, slot);
            self.broadcast(Event::Swing { id });
            return Use::Done;
        }
        if hand != 0 {
            return Use::Pass;
        }
        let Some(plant) = plant else { return Use::Done };
        // The plant goes back to the player (`addItem`, else dropped at their feet); in
        // creative what does not fit is gone.
        let Some(p) = self.players.get_mut(&id) else { return Use::Done };
        let creative = p.gamemode == 1;
        let rest = p.inv.add(ItemStack::new(plant.item, 1));
        if !rest.is_empty() && !creative {
            self.throw_from(id, rest, false);
        }
        if let Some(pot) = registry().block("flower_pot") {
            self.set_block(pos[0], pos[1], pos[2], pot.default, true);
            self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
        }
        self.broadcast(Event::Swing { id });
        Use::Done
    }
}
