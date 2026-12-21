//! What villagers do to blocks (mob/brain/village.rs decides, this applies): farmers
//! planting crops and using composters.

use super::update::P;
use super::*;
use crate::game::blockfx::tables::compost_chance;
use crate::game::mob::kinds::villager;

/// `WorkAtComposter.COMPOSTABLE_ITEMS`.
const COMPOSTABLE: [&str; 2] = ["wheat_seeds", "beetroot_seeds"];

impl Sim {
    /// `HarvestFarmland`'s planting: the crop goes in with a place game event and the
    /// planting sound (Java's `item.crop.plant` at the block's corner; Bedrock places the
    /// block with its own sound).
    pub(super) fn mob_plant(&mut self, by: i32, pos: P, state: u16) {
        if !crate::data::behavior::air(self.bs(pos)) {
            return;
        }
        self.set_and_update(pos, state);
        self.game_event_at(GameEvent::BlockPlace, pos, GameCtx::by_block(Some(by), state));
        let corner = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
        self.broadcast_near(corner, 16.0, Event::Sound { java: "item.crop.plant", bedrock: "", pos: corner, volume: 1.0, pitch: 1.0 });
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "place", extra: -1, state, entity: "" });
    }

    /// `WorkAtComposter.compostItems`: a ripe composter is emptied first (its bone meal pops
    /// out); then up to 20 seeds go in, never leaving the villager fewer than 10 of a kind
    /// (counted over its slots from the last), until the composter is full.
    pub(super) fn villager_compost(&mut self, id: i32, pos: P) {
        let mut state = self.bs(pos);
        if registry().block_of(state).name != "composter" {
            return;
        }
        let Some(mut inv) = self.mobs.list.get(&id).and_then(|m| villager::state(m)).map(|s| s.inventory.clone()) else { return };
        let fill = |s: u16| registry().prop(s, "level").and_then(|l| l.parse::<i32>().ok()).unwrap_or(0);
        if fill(state) == 8 {
            self.composter_extract(pos, state, id);
            state = self.bs(pos);
        }
        let before = state;
        let mut left = 20;
        let mut seen = [0i32; COMPOSTABLE.len()];
        'slots: for i in (0..inv.len()).rev() {
            if left <= 0 {
                break;
            }
            let stack = &mut inv[i];
            let Some(kind) = (!stack.is_empty()).then(|| COMPOSTABLE.iter().position(|n| *n == stack.info().name)).flatten() else { continue };
            let count = stack.count as i32;
            seen[kind] += count;
            let using = (seen[kind] - 10).min(left).min(count);
            if using <= 0 {
                continue;
            }
            left -= using;
            let chance = compost_chance(stack.id);
            for _ in 0..using {
                // `ComposterBlock.insertItem`.
                if fill(state) < 7 && chance > 0 {
                    state = self.composter_layer(pos, state, chance, Some(id));
                    stack.shrink(1);
                }
                if fill(state) == 7 {
                    break 'slots;
                }
            }
        }
        if let Some(m) = self.mobs.list.get_mut(&id) {
            villager::st(m).inventory = inv;
        }
        self.composter_fill_effects(pos, state != before);
    }
}
