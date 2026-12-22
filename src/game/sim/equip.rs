//! Armour put on from the hand (`Equippable.swapWithEquipmentSlot`) and the sounds of what
//! a player puts on (`LivingEntity.onEquipItem`).

use super::*;
use crate::game::mob::decor::stand;
use crate::game::mob::slot;
use crate::nbt::Tag;

/// The slots whose changes are heard: feet, legs, chest, head and the other hand.
pub(super) const WORN: [usize; 5] = [inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD, inventory::OFFHAND];

/// The inventory slot for an equipment slot (`EquipmentSlot`), if players have it.
fn inventory_slot(s: usize) -> Option<usize> {
    Some(match s {
        slot::HEAD => inventory::HEAD,
        slot::CHEST => inventory::CHEST,
        slot::LEGS => inventory::LEGS,
        slot::FEET => inventory::FEET,
        slot::OFFHAND => inventory::OFFHAND,
        _ => return None,
    })
}

/// Where using this item puts it: the slot of an `equippable` component that is `swappable`
/// (vanilla's pumpkins, heads and shields are not).
fn swap_slot(stack: &ItemStack) -> Option<usize> {
    if let Some(Tag::Compound(c)) = stack.component("equippable") {
        if matches!(c.get("swappable"), Some(Tag::Byte(0))) {
            return None;
        }
        let player = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s) == "player";
        match c.get("allowed_entities") {
            Some(Tag::String(s)) if !player(s) => return None,
            Some(Tag::List(_, l)) if !l.iter().any(|t| matches!(t, Tag::String(s) if player(s))) => return None,
            _ => {}
        }
    } else {
        let name = stack.info().name;
        if name == "shield" || name == "carved_pumpkin" || name.ends_with("_skull") || name.ends_with("_head") {
            return None;
        }
    }
    stand::made_for(stack).and_then(inventory_slot)
}

impl Sim {
    /// `Item.use` with something to wear: it changes places with what is worn. False when
    /// the item is not for wearing.
    pub(super) fn swap_equipment(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let from = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let held = p.inv.slots[from].clone();
        let Some(to) = swap_slot(&held) else { return false };
        let creative = p.gamemode == 1;
        let worn = p.inv.slots[to].clone();
        // `PREVENT_ARMOR_CHANGE` (Curse of Binding); the same piece again does nothing.
        if to == from || !creative && crate::game::enchant_fx::prevents_change(&worn) || worn.with_count(1) == held.with_count(1) {
            return true;
        }
        let item = held.id;
        let mut left = held.clone();
        if !creative {
            left.shrink(1);
        }
        p.inv.set(to, held.with_count(1));
        let mut dropped = ItemStack::EMPTY;
        if held.count <= 1 {
            p.inv.set(from, if worn.is_empty() { left } else { worn });
        } else {
            p.inv.set(from, left);
            if !worn.is_empty() {
                dropped = p.inv.add(worn);
            }
        }
        // A piece of the same kind is still a change to hear.
        if let (Some(a), Some(i)) = (p.emit.armor.as_mut(), WORN.iter().position(|s| *s == to)) {
            a[i] = 0;
        }
        if !dropped.is_empty() {
            self.throw_from(id, dropped, false);
        }
        self.award_item_stat(id, crate::game::stats::USED, item, 1);
        self.swing_java(id);
        true
    }

    /// The sounds of newly worn items: Java's at the feet; on Mojang's Bedrock server at the
    /// height of the piece.
    pub(super) fn worn_changed(&self, id: i32, before: [u16; 5], now: [u16; 5]) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        for (i, slot) in WORN.into_iter().enumerate() {
            let stack = &p.inv.slots[slot];
            if before[i] == now[i] || stack.is_empty() || stand::made_for(stack).and_then(inventory_slot) != Some(slot) {
                continue;
            }
            let (java, bedrock) = stand::equip_sound(stack);
            self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
            let height = match slot {
                inventory::OFFHAND => continue,
                inventory::HEAD => 1.52,
                inventory::FEET => 0.0,
                _ => 0.9,
            };
            self.broadcast_near(pos, 16.0, Event::PlayerSound { id, pos: [pos[0], pos[1] + height, pos[2]], name: bedrock, extra: -1 });
        }
    }
}
