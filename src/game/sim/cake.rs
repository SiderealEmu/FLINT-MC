//! Cake and candle cake (vanilla `CakeBlock`, `CandleCakeBlock`): a candle goes on an
//! uneaten cake, a click eats a slice, a lit candle is pinched out from above.

use super::interact::Use;
use super::update::P;
use super::*;

const BITES: [&str; 7] = ["0", "1", "2", "3", "4", "5", "6"];

impl Sim {
    /// `CakeBlock.useItemOn`, then `useWithoutItem` for the main hand.
    pub(super) fn cake_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16) -> Use {
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let stack = p.inv.slots[slot].clone();
        let r = registry();
        if r.prop(state, "bites") == Some("0") && tags().item("candles").is_some_and(|t| t.contains(stack.id)) {
            // Each candle has its cake (`CandleCakeBlock.byCandle`).
            if let Some(cake) = r.block(&format!("{}_cake", stack.info().name)) {
                self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
                self.consume_one(id, slot);
                self.play(pos, "block.cake.add_candle", "cake.add_candle", 1.0, 1.0);
                self.set_block(pos[0], pos[1], pos[2], cake.default, true);
                self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
                self.broadcast(Event::Swing { id });
                return Use::Done;
            }
        }
        if hand != 0 {
            return Use::Pass;
        }
        self.cake_eat(id, pos, state)
    }

    /// `CakeBlock.eat`: a slice for a player who can eat (hungry, or in creative).
    fn cake_eat(&mut self, id: i32, pos: P, state: u16) -> Use {
        let Some(p) = self.players.get_mut(&id) else { return Use::Pass };
        if p.gamemode != 1 && p.food >= 20 {
            return Use::Pass;
        }
        // `FoodData.eat(2, 0.1)`: 2 food, 2 * 0.1 * 2 saturation.
        p.food = (p.food + 2).min(20);
        p.saturation = (p.saturation + 0.4).clamp(0.0, p.food as f32);
        p.health_dirty = true;
        self.award_custom(id, crate::game::stats::custom::EAT_CAKE_SLICE, 1);
        let r = registry();
        let bites: usize = r.prop(state, "bites").and_then(|b| b.parse().ok()).unwrap_or(0);
        self.game_event_at(GameEvent::Eat, pos, GameCtx::by(id));
        if bites < 6 {
            self.set_block(pos[0], pos[1], pos[2], r.with_prop(state, "bites", BITES[bites + 1]), true);
        } else {
            self.remove_block(pos, false);
            self.game_event_at(GameEvent::BlockDestroy, pos, GameCtx::by(id));
        }
        // Bedrock players hear a burp; Java's cake is silent.
        self.play(pos, "", "burp", 1.0, 1.0);
        self.broadcast(Event::Swing { id });
        Use::Bare
    }

    /// `CandleCakeBlock.useItemOn`, then `useWithoutItem` for the main hand.
    pub(super) fn candle_cake_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16, cursor: [f32; 3]) -> Use {
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let stack = p.inv.slots[slot].clone();
        let r = registry();
        // Flint and steel and fire charges light the candle themselves.
        if matches!(stack.info().name, "flint_and_steel" | "fire_charge") {
            return Use::Pass;
        }
        if cursor[1] > 0.5 && stack.is_empty() && r.prop(state, "lit") == Some("true") {
            // `AbstractCandleBlock.extinguish`.
            self.set_block(pos[0], pos[1], pos[2], r.with_prop(state, "lit", "false"), true);
            self.play(pos, "block.candle.extinguish", "extinguish.candle", 1.0, 1.0);
            self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
            self.broadcast(Event::Swing { id });
            return Use::Done;
        }
        if hand != 0 {
            return Use::Pass;
        }
        // Eaten as a whole cake: what is left is a cake with one bite, and the candle drops.
        let Some(cake) = r.block("cake") else { return Use::Pass };
        let eaten = self.cake_eat(id, pos, cake.default);
        if eaten == Use::Bare {
            self.drop_block_resources(state, pos);
        }
        eaten
    }
}
