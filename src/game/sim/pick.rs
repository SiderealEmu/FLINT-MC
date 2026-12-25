//! Picking what a player looks at (the middle mouse button): the item of a block (vanilla
//! `BlockBehaviour.getCloneItemStack`) or of an entity (`Entity.getPickResult`), with the
//! block entity's data if a creative player asks for it, and where it goes in the inventory
//! (`ServerGamePacketListenerImpl.tryPickItem`; Mojang's Bedrock server fills the hotbar from
//! the left instead of from the hand).

use super::update::P;
use super::*;
use crate::game::block_data;
use crate::game::inventory::Inventory;
use crate::nbt::{Compound, Tag};
use crate::plugin::Picked;

/// A block's item when it is not the item that places it.
fn other_item(state: u16) -> Option<&'static str> {
    let b = registry().block_of(state);
    Some(match b.name {
        "attached_melon_stem" => "melon_seeds",
        "attached_pumpkin_stem" => "pumpkin_seeds",
        "bamboo_sapling" => "bamboo",
        "big_dripleaf_stem" => "big_dripleaf",
        "cave_vines" | "cave_vines_plant" => "glow_berries",
        "kelp_plant" => "kelp",
        "lava_cauldron" | "powder_snow_cauldron" | "water_cauldron" => "cauldron",
        "piston_head" if registry().prop(state, "type") == Some("sticky") => "sticky_piston",
        "piston_head" => "piston",
        "tall_seagrass" => "seagrass",
        "twisting_vines_plant" => "twisting_vines",
        "weeping_vines_plant" => "weeping_vines",
        n if n == "candle_cake" || n.ends_with("_candle_cake") => "cake",
        _ => return None,
    })
}

/// The `block_state` component with one property of a state.
fn remember(stack: &mut ItemStack, state: u16, prop: &str) {
    let mut c = Compound::new();
    c.insert(prop, Tag::String(registry().prop(state, prop).unwrap_or("").to_string()));
    stack.set_component("block_state", Tag::Compound(c));
}

impl Sim {
    /// `getCloneItemStack`, and with `data` what `addBlockDataToItem` adds.
    pub(super) fn clone_item(&mut self, pos: P, data: bool) -> ItemStack {
        let state = self.bs(pos);
        // A plugin block is what its stack carries (each is the same vanilla item below).
        if let Some(s) = crate::plugin::content::get().and_then(|c| Some(c.block_item(c.block_at(state)?))) {
            return s;
        }
        let item = match crate::game::blockfx::tables::potted(state) {
            Some(p) => Some(p.item),
            None => other_item(state).and_then(items::item_id).or_else(|| items::item_for_block(registry().block_index(state))),
        };
        let Some(item) = item else { return ItemStack::EMPTY };
        let mut stack = ItemStack::new(item, 1);
        let name = registry().block_of(state).name;
        let ty = crate::data::block_entities::of_block(name);
        // These give their data without being asked.
        let own = matches!(ty, Some("banner" | "copper_golem_statue"));
        match ty {
            Some(ty) if data || own || ty == "decorated_pot" => {
                let be = self.block_entity_data(pos).unwrap_or_default();
                if ty == "decorated_pot" && !data {
                    if let Some(t) = block_data::component(ty, &be, "pot_decorations") {
                        stack.set_component("pot_decorations", t);
                    }
                } else {
                    for (k, v) in block_data::collect(ty, &be).0 {
                        stack.set_component(k.strip_prefix("minecraft:").unwrap_or(&k), v);
                    }
                }
                if let Some(t) = block_data::rest(ty, &be).filter(|_| data) {
                    stack.set_component("block_entity_data", t);
                }
            }
            _ => {}
        }
        match name {
            "light" => remember(&mut stack, state, "level"),
            "test_block" => remember(&mut stack, state, "mode"),
            "beehive" | "bee_nest" if data => remember(&mut stack, state, "honey_level"),
            // Standing is how the item places it anyway.
            n if n.ends_with("copper_golem_statue") && kind::value(state, "copper_golem_pose") != Some("standing") => remember(&mut stack, state, "copper_golem_pose"),
            _ => {}
        }
        stack
    }

    pub(super) fn pick_block(&mut self, id: i32, pos: P, data: bool) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || p.gamemode == 3 || !in_reach(p, pos[0], pos[1], pos[2], self.s.combat.block_reach_buffer) {
            return;
        }
        let at = super::plugins::api_pos(pos, self.dim());
        if !self.plugin_pick(id, data, |_| Some(Picked::Block(at))) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let (data, bedrock) = (data && p.gamemode == 1, p.snap.edition == Edition::Bedrock);
        let mut stack = self.clone_item(pos, data);
        if stack.is_empty() {
            return;
        }
        if bedrock && data && stack.components.is_some() {
            // Mojang's Bedrock server marks it so.
            stack.set_component("lore", Tag::List(8, vec![Tag::String("(+DATA)".into())]));
        }
        self.give_pick(id, stack);
    }

    /// `handlePickItemFromEntity`.
    pub(super) fn pick_entity(&mut self, id: i32, target: i32, data: bool) {
        let target = self.dragon_part(target).map_or(target, |(d, _)| d);
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || p.gamemode == 3 {
            return;
        }
        let bb = match self.mobs.list.get(&target) {
            Some(m) if !m.removed => m.bb(),
            Some(_) => return,
            None => match self.players.get(&target) {
                Some(t) => t.bb(),
                None => return,
            },
        };
        // (Bedrock clients pick from further away in creative mode.)
        let more = if p.snap.edition == Edition::Bedrock && p.gamemode == 1 { (12.0 - p.entity_reach()).max(0.0) } else { 0.0 };
        if !p.reaches_entity(&bb, 3.0 + more) || !self.plugin_pick(id, data, |s| s.api_entity(target).map(Picked::Entity)) {
            return;
        }
        if let Some(m) = self.mobs.list.get(&target) {
            let stack = mob::decor::pick_item(m);
            if !stack.is_empty() {
                self.give_pick(id, stack);
            }
        }
        if data && self.game_master(id) {
            self.show_profile(id, target);
        }
    }

    /// `tryPickItem`: hold it if the player has it, or give it to a creative player.
    fn give_pick(&mut self, id: i32, stack: ItemStack) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let bedrock = p.snap.edition == Edition::Bedrock;
        let was = p.inv.selected;
        let inv = &mut p.inv;
        let room = suitable_slot(inv, bedrock);
        let has = (0..36).find(|&i| !inv.slots[i].is_empty() && inv.slots[i].stacks_with(&stack));
        match has {
            Some(i) if i < 9 => inv.selected = i,
            Some(i) => take_up(inv, i, room),
            None if p.gamemode == 1 => {
                // `addAndPickItem`: what was there moves to a free slot, or is gone.
                if !inv.slots[room].is_empty()
                    && let Some(free) = (0..36).find(|&i| inv.slots[i].is_empty())
                {
                    let old = inv.slots[room].clone();
                    inv.set(free, old);
                }
                inv.set(room, stack);
                inv.selected = room;
            }
            None if bedrock => return,
            None => {}
        }
        p.send(Event::SelectSlot(p.inv.selected as u8));
        self.plugin_hold_slot(id, was);
    }

    /// `pickSlot`: what lies in a slot of the inventory comes into the hand.
    pub(super) fn pick_slot(&mut self, id: i32, slot: usize) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.gamemode == 3 {
            return;
        }
        let was = p.inv.selected;
        let room = suitable_slot(&p.inv, false);
        take_up(&mut p.inv, slot, room);
        p.send(Event::SelectSlot(p.inv.selected as u8));
        self.plugin_hold_slot(id, was);
    }
}

/// `getSuitableHotbarSlot`: where in the hotbar something that is picked goes.
fn suitable_slot(inv: &Inventory, bedrock: bool) -> usize {
    let from = if bedrock { 0 } else { inv.selected };
    let mut order = (0..9).map(|i| (from + i) % 9);
    let empty = order.clone().find(|&i| inv.slots[i].is_empty());
    let plain = |i: &usize| bedrock || inv.slots[*i].component("enchantments").is_none_or(|e| matches!(e, Tag::Compound(c) if c.0.is_empty()));
    empty.or_else(|| if bedrock { None } else { order.find(plain) }).unwrap_or(inv.selected)
}

/// Two slots change what they hold, and the hand goes to the second.
fn take_up(inv: &mut Inventory, i: usize, room: usize) {
    let (a, b) = (inv.slots[i].clone(), inv.slots[room].clone());
    inv.set(room, a);
    inv.set(i, b);
    inv.selected = room;
}
