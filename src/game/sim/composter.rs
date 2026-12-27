//! Composters (vanilla `ComposterBlock`): compostable items add layers by chance, a full
//! composter ripens a second later, and a click (or a hopper below) takes the bone meal.
//! Hoppers and droppers above feed it through the same rules.

use super::interact::Use;
use super::update::P;
use super::*;
use crate::game::item_ways::Compost;
use crate::game::predicate::int_provider;
use super::commands::predicate::LootCtx;

const LEVELS: [&str; 9] = ["0", "1", "2", "3", "4", "5", "6", "7", "8"];

fn level(state: u16) -> usize {
    registry().prop(state, "level").and_then(|l| l.parse().ok()).unwrap_or(0)
}

/// What hoppers see at a composter (vanilla `ComposterBlock.getContainer`), as an
/// inventory type of hopper.rs: one that gives its bone meal downwards when ripe, one with
/// no slots while it ripens, else one that takes compostable items from above.
pub(super) fn container_of(state: u16) -> Option<&'static str> {
    if super::interact::ib(state) != super::interact::Ib::Composter {
        return None;
    }
    Some(match level(state) {
        8 => "composter_out",
        7 => "composter_full",
        _ => "composter_in",
    })
}

/// The slots a hopper reaches through a face of a composter's inventory.
pub(super) fn container_slots(ty: &str, up: bool, down: bool) -> Option<&'static [usize]> {
    match ty {
        "composter_in" => Some(if up { &[0] } else { &[] }),
        "composter_out" => Some(if down { &[0] } else { &[] }),
        "composter_full" => Some(&[]),
        _ => None,
    }
}

impl Sim {
    /// `ComposterBlock.useItemOn`, then `useWithoutItem` for the main hand.
    pub(super) fn composter_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16) -> Use {
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let stack = p.inv.slots[slot].clone();
        let fill = level(state);
        if fill < 8 && let Some(compost) = stack.compost() {
            if fill < 7 {
                self.composter_add(pos, state, compost, Some(id));
                self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
                self.consume_one(id, slot);
            }
            self.swing(id);
            return Use::Done;
        }
        if hand != 0 || fill != 8 {
            return Use::Pass;
        }
        self.composter_extract(pos, state, id);
        self.swing(id);
        Use::Bare
    }

    /// `addLayer` and the level event that follows it everywhere: an empty composter always
    /// takes a layer, otherwise the item's chance decides. The composter's new state.
    fn composter_add(&mut self, pos: P, state: u16, compost: Compost, by: Option<i32>) -> u16 {
        let new = self.composter_layer(pos, state, compost, by);
        self.composter_fill_effects(pos, new != state);
        new
    }

    /// `ComposterBlock.addLayer` alone: an empty composter always takes a layer, otherwise
    /// the item's chance decides. The composter's new state.
    pub(super) fn composter_layer(&mut self, pos: P, state: u16, compost: Compost, by: Option<i32>) -> u16 {
        let fill = level(state);
        let layers = match compost {
            Compost::Chance(chance) => (fill == 0 || fastrand::u8(..100) < chance) as i32,
            Compost::Layers(t) => int_provider(t).map_or(0, |p| {
                let origin = Some(pos.map(|c| c as f64 + 0.5));
                self.get_int(&p, &LootCtx { origin, block: Some((state, pos)), interacting: by, ..Default::default() }, 0)
            }),
        };
        if layers <= 0 {
            return state;
        }
        let to = (fill as i32).saturating_add(layers).min(7) as usize;
        let new = registry().with_prop(state, "level", LEVELS[to]);
        self.set_block(pos[0], pos[1], pos[2], new, true);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(by, new));
        if to == 7 {
            self.schedule_block(pos, registry().block_index(state), 20, 0);
        }
        new
    }

    /// Level event 1500 (the fill sound and particles; `added`: a layer went in). Java's is
    /// both; Bedrock gets each by itself.
    pub(super) fn composter_fill_effects(&mut self, pos: P, added: bool) {
        let [x, y, z] = pos;
        self.broadcast(Event::LevelEvent { x, y, z, java: 1500, bedrock: 0, data: added as i32 });
        self.broadcast(Event::LevelEvent { x, y, z, java: 0, bedrock: 2005, data: 0 });
        self.play(pos, "", if added { "block.composter.fill_success" } else { "block.composter.fill" }, 1.0, 1.0);
    }

    /// `extractProduce`: the bone meal pops out of the top and the composter is empty again.
    pub(super) fn composter_extract(&mut self, pos: P, state: u16, by: i32) {
        let at = [pos[0] as f64 + 0.5 + (fastrand::f32() as f64 - 0.5) * 0.7, pos[1] as f64 + 1.01, pos[2] as f64 + 0.5 + (fastrand::f32() as f64 - 0.5) * 0.7];
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        if let Some(bone_meal) = items::item_id("bone_meal") {
            self.spawn_entity(at, vel, Body::Item { stack: ItemStack::new(bone_meal, 1), pickup_delay: 10 });
        }
        self.composter_empty(pos, state, Some(by));
        self.play(pos, "block.composter.empty", "block.composter.empty", 1.0, 1.0);
    }

    fn composter_empty(&mut self, pos: P, state: u16, by: Option<i32>) {
        let new = registry().with_prop(state, "level", "0");
        self.set_block(pos[0], pos[1], pos[2], new, true);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(by, new));
    }

    /// The scheduled tick of a full composter: a second after its last layer it is ripe.
    pub(super) fn composter_tick(&mut self, state: u16, pos: P) {
        if level(state) == 7 {
            self.set_block(pos[0], pos[1], pos[2], registry().with_prop(state, "level", "8"), true);
            self.play(pos, "block.composter.ready", "block.composter.ready", 1.0, 1.0);
        }
    }

    /// `onPlace`: a composter put down full starts ripening.
    pub(super) fn composter_on_place(&mut self, state: u16, pos: P) {
        if level(state) == 7 {
            self.schedule_block(pos, registry().block_index(state), 20, 0);
        }
    }

    // ---------- as hoppers see it ----------

    /// The stack in a composter inventory's one slot: the bone meal of a ripe composter.
    pub(super) fn composter_stack(&self, pos: P, ty: &str) -> ItemStack {
        if ty == "composter_out" && level(self.bs(pos)) == 8 {
            if let Some(bone_meal) = items::item_id("bone_meal") {
                return ItemStack::new(bone_meal, 1);
            }
        }
        ItemStack::EMPTY
    }

    /// `InputContainer.canPlaceItemThroughFace`: a compostable item, while there is room.
    pub(super) fn composter_accepts(&self, pos: P, ty: &str, s: &ItemStack) -> bool {
        ty == "composter_in" && s.compost().is_some() && container_of(self.bs(pos)) == Some("composter_in")
    }

    /// A hopper put a stack into the slot (it composts at once) or took the bone meal out
    /// (`InputContainer.setChanged`, `OutputContainer.setChanged`).
    pub(super) fn composter_put(&mut self, pos: P, ty: &str, new: ItemStack) {
        let state = self.bs(pos);
        match ty {
            "composter_in" if !new.is_empty() && container_of(state) == Some("composter_in") => {
                if let Some(compost) = new.compost() {
                    self.composter_add(pos, state, compost, None);
                }
            }
            "composter_out" if new.is_empty() && level(state) == 8 => self.composter_empty(pos, state, None),
            _ => {}
        }
    }
}
