//! Campfires and soul campfires, ported from vanilla 26.4.1 `CampfireBlock` and
//! `CampfireBlockEntity`: up to four foods cook on a lit campfire and drop off when done,
//! shovels and water put it out, flint and steel and fire charges light it (and candles),
//! and standing in a lit one burns.

use super::gameevent::GameCtx;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::machine::{self, Machine};
use crate::plugin::Say;

pub(super) fn is_campfire(name: &str) -> bool {
    name == "campfire" || name == "soul_campfire"
}

fn in_block_tag(tag: &str, state: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

/// Vanilla `CampfireBlock.canLight`, `CandleBlock.canLight` and `CandleCakeBlock.canLight`.
pub(super) fn can_light(state: u16) -> bool {
    let r = registry();
    let unlit = r.prop(state, "lit") == Some("false");
    let dry = r.prop(state, "waterlogged") != Some("true");
    unlit && ((in_block_tag("campfires", state) && dry) || (in_block_tag("candles", state) && dry) || in_block_tag("candle_cakes", state))
}

/// What lies on a campfire when it is done.
pub(super) fn cooks_to(raw: &ItemStack) -> ItemStack {
    machine::campfire_recipe(raw).map_or_else(|| raw.clone(), |(result, _)| result)
}

impl Sim {
    /// One tick of a campfire: vanilla `cookTick` while lit, `cooldownTick` while out.
    pub(super) fn tick_campfire(&mut self, pos: [i32; 3]) {
        let [x, y, z] = pos;
        let state = self.bs(pos);
        let r = registry();
        if !is_campfire(r.block_of(state).name) {
            return;
        }
        let lit = r.prop(state, "lit") == Some("true");
        if lit && self.campfire_crackles(pos) {
            let at = [x as f64 + 0.5, y as f64 + 0.2, z as f64 + 0.5];
            self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "block.campfire.crackle", extra: -1, state: 0, entity: "" });
        }
        let mut says = self.campfire_says(pos, lit);
        let Some(c) = self.containers.machine(&pos) else { return };
        let Some(Machine::Campfire(f)) = &mut c.machine else { return };
        let mut changed = false;
        let mut cooked = Vec::new();
        for i in 0..4 {
            if lit {
                if c.items[i].is_empty() {
                    continue;
                }
                changed = true;
                f.progress[i] += 1;
                if f.progress[i] >= f.total[i] {
                    let made = match std::mem::replace(&mut says[i], Say::Usual) {
                        Say::Nothing => {
                            f.progress[i] = 0;
                            continue;
                        }
                        Say::Usual => vec![cooks_to(&c.items[i])],
                        Say::Other(list) => list,
                    };
                    cooked.push((std::mem::take(&mut c.items[i]), made));
                }
            } else if f.progress[i] > 0 {
                changed = true;
                f.progress[i] = (f.progress[i] - 2).clamp(0, f.total[i].max(0));
            }
        }
        if changed {
            c.machine_dirty = true;
        }
        if !cooked.is_empty() {
            c.version = c.version.wrapping_add(1);
            for (raw, made) in cooked {
                self.plugin_made(pos, || (vec![raw], made.clone()));
                for item in made {
                    self.drop_at([x as f64, y as f64, z as f64], item);
                }
                self.game_event_at(GameEvent::BlockChange, pos, GameCtx::block(state));
            }
            self.campfire_updated(pos);
        }
    }

    /// Whether a lit campfire is heard in this turn: in one of 50, as often and as low as on Mojang's
    /// Bedrock server (Java clients crackle by themselves). The dice are thrown until they hit, and
    /// the round in which they do is kept: up to then there is no need to ask.
    fn campfire_crackles(&mut self, pos: [i32; 3]) -> bool {
        let round = self.tickers.round();
        let Some(Machine::Campfire(f)) = self.containers.machine(&pos).and_then(|c| c.machine.as_mut()) else { return false };
        let misses = || (0..).take_while(|_| fastrand::u8(..50) != 0).count() as u64;
        // (A round that went by while it was out says nothing about this one.)
        if f.crackles < round {
            f.crackles = round + misses();
        }
        let now = f.crackles == round;
        if now {
            f.crackles = round + 1 + misses();
        }
        now
    }

    /// The campfire at place `i` in the order has had its turn: it sleeps until something is done or
    /// it is heard, or somebody touches it. One that is out sleeps until somebody does.
    pub(super) fn campfire_rests(&mut self, i: usize, pos: [i32; 3]) {
        let state = self.bs(pos);
        let r = registry();
        if !is_campfire(r.block_of(state).name) {
            return;
        }
        let lit = r.prop(state, "lit") == Some("true");
        let round = self.tickers.round();
        let Some(c) = self.containers.machine(&pos) else { return };
        let Some(Machine::Campfire(f)) = &mut c.machine else { return };
        let (mut turns, counts) = f.only_counts(&c.items, lit);
        if lit {
            // (Lit in this very turn, it has not thrown its dice yet.)
            turns = turns.min((f.crackles.saturating_sub(round).min(1000) as i32) - 1);
        }
        if turns <= 0 {
            return;
        }
        if counts {
            self.containers.only_counts(&pos, i, lit);
        }
        self.rests_for(&tickers::Rest::beside(pos), lit.then(|| turns.saturating_add(1)));
    }

    /// Write a campfire's items back and show them to everyone (vanilla `sendBlockUpdated`).
    fn campfire_updated(&mut self, pos: [i32; 3]) {
        self.store_container(pos, false);
        let [x, y, z] = pos;
        if let Some(be) = self.world.block_entity(x, y, z) {
            let state = self.world.get_block(x, y, z);
            // Block changes go out first, as vanilla sends them before block entity data.
            self.send_block_changes();
            self.broadcast(Event::BlockEntityData { x, y, z, state, ty: "campfire", data: Arc::new(be) });
        }
    }

    /// Vanilla `CampfireBlockEntity.placeFood`: whether the food went on (a free slot).
    pub(super) fn campfire_place_food(&mut self, by: Option<i32>, pos: [i32; 3], food: &ItemStack) -> bool {
        let Some((_, time)) = machine::campfire_recipe(food) else { return false };
        self.load_container(pos);
        let Some(c) = self.containers.get_mut(&pos) else { return false };
        let Some(Machine::Campfire(f)) = &mut c.machine else { return false };
        let Some(i) = c.items.iter().position(|s| s.is_empty()) else { return false };
        f.total[i] = time;
        f.progress[i] = 0;
        c.items[i] = food.with_count(1);
        c.version = c.version.wrapping_add(1);
        c.machine_dirty = true;
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(by, self.bs(pos)));
        self.campfire_updated(pos);
        true
    }

    /// One of a campfire's four places is set from outside (a plugin): food starts to cook
    /// there, an empty stack clears it. False for what does not cook on a campfire.
    pub(super) fn campfire_set(&mut self, pos: [i32; 3], place: usize, food: ItemStack) -> bool {
        let time = match machine::campfire_recipe(&food) {
            Some((_, time)) => time,
            None if food.is_empty() => 0,
            None => return false,
        };
        let Some(c) = self.containers.get_mut(&pos) else { return false };
        let Some(Machine::Campfire(f)) = &mut c.machine else { return false };
        f.total[place] = time;
        f.progress[place] = 0;
        c.items[place] = food;
        c.version = c.version.wrapping_add(1);
        c.machine_dirty = true;
        self.campfire_updated(pos);
        true
    }

    /// Right-clicking a campfire or candle with or without an item (vanilla
    /// `CampfireBlock.useItemOn` and `CandleBlock.useWithoutItem`). True when the click was
    /// used up; false lets the held item act (placing a block against it, say).
    pub(super) fn use_on_fire_block(&mut self, id: i32, slot: usize, pos: [i32; 3], state: u16) -> bool {
        let r = registry();
        let name = r.block_of(state).name;
        let Some(p) = self.players.get(&id) else { return false };
        let stack = p.inv.slots[slot].clone();
        if is_campfire(name) {
            if machine::campfire_recipe(&stack).is_some() {
                if self.campfire_place_food(Some(id), pos, &stack) {
                    // (Java's game does not sound this.)
                    let [x, y, z] = pos;
                    self.broadcast(Event::LevelEvent { x, y, z, java: 0, bedrock: 1040, data: 0 });
                    self.award_custom(id, crate::game::stats::custom::INTERACT_WITH_CAMPFIRE, 1);
                    if let Some(p) = self.players.get_mut(&id) {
                        if p.gamemode != 1 {
                            let mut s = stack;
                            s.shrink(1);
                            p.inv.set(slot, s);
                        }
                    }
                    self.swing_server(id);
                }
                return true;
            }
            if r.prop(state, "lit") == Some("true") && tags().item("douses_campfires").is_some_and(|t| t.contains(stack.id)) {
                self.douse_campfire(id, slot, pos, state);
                return true;
            }
            return false;
        }
        // A lit candle goes out when clicked with an empty main hand.
        if in_block_tag("candles", state) && r.prop(state, "lit") == Some("true") && stack.is_empty() && p.gamemode != 2 {
            let [x, y, z] = pos;
            self.set_block(x, y, z, r.with_prop(state, "lit", "false"), true);
            self.broadcast_near(pos_f(pos), 16.0, Event::Sound { java: "block.candle.extinguish", bedrock: "extinguish.candle", pos: pos_f(pos), volume: 1.0, pitch: 1.0 });
            self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
            self.swing(id);
            return true;
        }
        false
    }

    /// Put a lit campfire out with a shovel (level event 1009 and the item worn by 1).
    fn douse_campfire(&mut self, id: i32, slot: usize, pos: [i32; 3], state: u16) {
        let [x, y, z] = pos;
        self.broadcast(Event::LevelEvent { x, y, z, java: 1009, bedrock: 0, data: 0 });
        self.broadcast_near(pos_f(pos), 16.0, Event::Sound { java: "", bedrock: "extinguish.fire", pos: pos_f(pos), volume: 0.5, pitch: 2.6 });
        self.set_block(x, y, z, registry().with_prop(state, "lit", "false"), true);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(Some(id), self.bs(pos)));
        self.used_stat(id, slot);
        if let Some(p) = self.players.get_mut(&id) {
            if p.survival_like() && p.inv.slots[slot].is_damageable() {
                damage_item(p, slot, 1);
            }
        }
        self.swing(id);
    }

    /// Items used on a block that light fires: flint and steel and fire charges light campfires,
    /// candles and candle cakes. Whether the item acted; None if it is not for this block. (A
    /// shovel puts a campfire out by the block's own use, so not while sneaking.)
    pub(super) fn item_on_fire_block(&mut self, id: i32, slot: usize, pos: [i32; 3], state: u16, face: u8) -> Option<bool> {
        let p = self.players.get(&id)?;
        let stack = p.inv.slots[slot].clone();
        let kind = crate::data::items::item(stack.acts_as());
        let class = crate::game::place::tool_class(kind.name, kind.class);
        let r = registry();
        let [x, y, z] = pos;
        match class {
            "FlintAndSteelItem" | "FireChargeItem" if can_light(state) => {
                let (java, pitch) = if class == "FlintAndSteelItem" {
                    ("item.flintandsteel.use", fastrand::f32() * 0.4 + 0.8)
                } else {
                    ("item.firecharge.use", (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0)
                };
                self.broadcast_near(pos_f(pos), 16.0, Event::Sound { java, bedrock: "ignite", pos: pos_f(pos), volume: 1.0, pitch });
                if class == "FireChargeItem" {
                    self.fire_charge_heard(pos);
                }
                self.set_block(x, y, z, r.with_prop(state, "lit", "true"), true);
                self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
                self.used_stat(id, slot);
                if let Some(p) = self.players.get_mut(&id) {
                    if p.survival_like() {
                        if class == "FlintAndSteelItem" {
                            damage_item(p, slot, 1);
                        } else {
                            let mut s = stack;
                            s.shrink(1);
                            p.inv.set(slot, s);
                        }
                    }
                }
                self.swing(id);
                Some(true)
            }
            "FlintAndSteelItem" | "FireChargeItem" => {
                // Nothing to light: fire goes against the clicked face.
                let flint = class == "FlintAndSteelItem";
                let forward = place::horizontal(p.snap.pos.yaw);
                let at = update::rel(pos, face);
                let lit = self.ignite_from_item(at, forward, flint);
                if lit {
                    self.game_event_at(GameEvent::BlockPlace, if flint { pos } else { at }, GameCtx::by(id));
                    if flint {
                        self.adv_block_used(id, commands::triggers::kind::PLACED_BLOCK, at, &stack);
                    }
                    self.used_stat(id, slot);
                    if let Some(p) = self.players.get_mut(&id) {
                        if p.survival_like() {
                            if flint {
                                damage_item(p, slot, 1);
                            } else {
                                let mut s = stack;
                                s.shrink(1);
                                p.inv.set(slot, s);
                            }
                        }
                    }
                    self.swing(id);
                }
                Some(lit)
            }
            _ => None,
        }
    }
}
