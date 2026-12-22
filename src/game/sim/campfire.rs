//! Campfires and soul campfires, ported from vanilla 26.4.1 `CampfireBlock` and
//! `CampfireBlockEntity`: up to four foods cook on a lit campfire and drop off when done,
//! shovels and water put it out, flint and steel and fire charges light it (and candles),
//! and standing in a lit one burns.

use super::*;
use crate::game::machine::{self, Machine};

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

impl Sim {
    /// One tick of a campfire: vanilla `cookTick` while lit, `cooldownTick` while out.
    pub(super) fn tick_campfire(&mut self, pos: [i32; 3]) {
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let r = registry();
        if !is_campfire(r.block_of(state).name) {
            return;
        }
        let lit = r.prop(state, "lit") == Some("true");
        // As often as Mojang's Bedrock server (Java clients crackle by themselves).
        if lit && fastrand::u8(..50) == 0 {
            self.bedrock_sound(pos, "block.campfire.crackle");
        }
        let Some(c) = self.containers.get_mut(&pos) else { return };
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
                    let item = std::mem::take(&mut c.items[i]);
                    cooked.push(machine::campfire_recipe(&item).map_or(item, |(result, _)| result));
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
            for item in cooked {
                self.drop_at([x as f64, y as f64, z as f64], item);
            }
            self.campfire_updated(pos);
        }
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
    pub(super) fn campfire_place_food(&mut self, pos: [i32; 3], food: &ItemStack) -> bool {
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
                if self.campfire_place_food(pos, &stack) {
                    self.award_custom(id, crate::game::stats::custom::INTERACT_WITH_CAMPFIRE, 1);
                    if let Some(p) = self.players.get_mut(&id) {
                        if p.gamemode != 1 {
                            let mut s = stack;
                            s.shrink(1);
                            p.inv.set(slot, s);
                        }
                    }
                    self.broadcast(Event::Swing { id });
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
        if in_block_tag("candles", state) && r.prop(state, "lit") == Some("true") && slot == p.inv.selected && stack.is_empty() {
            let [x, y, z] = pos;
            self.set_block(x, y, z, r.with_prop(state, "lit", "false"), true);
            self.broadcast_near(pos_f(pos), 16.0, Event::Sound { java: "block.candle.extinguish", bedrock: "extinguish.candle", pos: pos_f(pos), volume: 1.0, pitch: 1.0 });
            self.broadcast(Event::Swing { id });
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
        self.used_stat(id, slot);
        if let Some(p) = self.players.get_mut(&id) {
            if p.survival_like() && p.inv.slots[slot].is_damageable() {
                damage_item(p, slot, 1);
            }
        }
        self.broadcast(Event::Swing { id });
    }

    /// Items used on a block that light or put out fire blocks: flint and steel and fire
    /// charges light campfires, candles and candle cakes; shovels douse campfires. True when
    /// the item acted.
    pub(super) fn item_on_fire_block(&mut self, id: i32, slot: usize, pos: [i32; 3], state: u16, face: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let stack = p.inv.slots[slot].clone();
        let class = crate::game::place::tool_class(stack.info().name, stack.info().class);
        let r = registry();
        let [x, y, z] = pos;
        match class {
            "FlintAndSteelItem" | "FireChargeItem" if can_light(state) => {
                let (java, bedrock, pitch) = if class == "FlintAndSteelItem" {
                    ("item.flintandsteel.use", "ignite", fastrand::f32() * 0.4 + 0.8)
                } else {
                    ("item.firecharge.use", "", (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0)
                };
                self.broadcast_near(pos_f(pos), 16.0, Event::Sound { java, bedrock, pos: pos_f(pos), volume: 1.0, pitch });
                if class == "FireChargeItem" {
                    // Bedrock plays the fire charge through a level event (blaze fireball).
                    self.broadcast(Event::LevelEvent { x, y, z, java: 0, bedrock: 1009, data: 0 });
                }
                self.set_block(x, y, z, r.with_prop(state, "lit", "true"), true);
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
                self.broadcast(Event::Swing { id });
                true
            }
            "FlintAndSteelItem" | "FireChargeItem" => {
                // Nothing to light: fire goes against the clicked face.
                let flint = class == "FlintAndSteelItem";
                let forward = place::horizontal(p.snap.pos.yaw);
                if self.ignite_from_item(update::rel(pos, face), forward, flint) {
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
                    self.broadcast(Event::Swing { id });
                }
                true
            }
            "ShovelItem" if face != 0 && is_campfire(r.block_of(state).name) && r.prop(state, "lit") == Some("true") => {
                self.douse_campfire(id, slot, pos, state);
                true
            }
            _ => false,
        }
    }

    /// Standing in a lit campfire burns (vanilla `CampfireBlock.entityInside`: 1 damage, 2 for
    /// a soul campfire, every tick the hurt cooldown allows).
    pub(super) fn campfire_burns(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || !p.survival_like() {
            return;
        }
        let b = Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT);
        let lo = b.min.map(|v| (v + 1e-5).floor() as i32);
        let hi = b.max.map(|v| (v - 1e-5).floor() as i32);
        let r = registry();
        let mut burn = 0.0f32;
        for bx in lo[0]..=hi[0] {
            for by in lo[1]..=hi[1] {
                for bz in lo[2]..=hi[2] {
                    let s = self.world.get_block(bx, by, bz);
                    let n = r.block_of(s).name;
                    if is_campfire(n) && r.prop(s, "lit") == Some("true") {
                        burn = burn.max(if n == "soul_campfire" { 2.0 } else { 1.0 });
                    }
                }
            }
        }
        if burn > 0.0 {
            self.hurt(id, burn, DamageKind::Campfire, None, 0.0);
        }
    }
}
