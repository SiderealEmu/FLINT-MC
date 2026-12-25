//! Armour put on from the hand (`Equippable.swapWithEquipmentSlot`) and the sounds of what
//! a player puts on (`LivingEntity.onEquipItem`).

use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::decor::stand;
use crate::game::mob::slot;
use crate::nbt::Tag;

/// The slots whose changes are heard: feet, legs, chest, head and the other hand; and what
/// horses wear.
pub(in crate::game) const WORN: [usize; 7] =
    [inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD, inventory::OFFHAND, inventory::BODY, inventory::SADDLE];

/// The inventory slot for an equipment slot (`EquipmentSlot`), if players have it.
pub(super) fn inventory_slot(s: usize) -> Option<usize> {
    Some(match s {
        slot::HEAD => inventory::HEAD,
        slot::CHEST => inventory::CHEST,
        slot::LEGS => inventory::LEGS,
        slot::FEET => inventory::FEET,
        slot::OFFHAND => inventory::OFFHAND,
        slot::BODY => inventory::BODY,
        slot::SADDLE => inventory::SADDLE,
        _ => return None,
    })
}

/// `Equippable.canBeEquippedBy` a player.
fn for_players(stack: &ItemStack) -> bool {
    stand::made_for(stack).is_some_and(|s| mob::pickup::fits_player(stack, s as u8 + 1))
}

/// Where using this item puts it: the slot of an `equippable` component that is `swappable`
/// (vanilla's pumpkins, heads and shields are not).
fn swap_slot(stack: &ItemStack, selected: usize) -> Option<usize> {
    let mut to_hand = None;
    if let Some(Tag::Compound(c)) = stack.component("equippable") {
        // (Only packs make things for the main hand.)
        to_hand = matches!(c.get("slot"), Some(Tag::String(s)) if s == "mainhand").then_some(selected);
        if matches!(c.get("swappable"), Some(Tag::Byte(0))) {
            return None;
        }
    } else {
        let name = items::item(stack.acts_as()).name;
        if name == "shield" || name == "carved_pumpkin" || name.ends_with("_skull") || name.ends_with("_head") {
            return None;
        }
    }
    to_hand.or_else(|| stand::made_for(stack).and_then(inventory_slot))
}

impl Sim {
    /// `Equippable.equipOnTarget` with a player: an item made to go on with a click (packs
    /// make such) goes on whoever it is used on. False when it does not.
    pub(super) fn equip_other(&mut self, id: i32, target: i32, hand: u8) -> bool {
        let (Some(p), Some(t)) = (self.players.get(&id), self.players.get(&target)) else { return false };
        let from = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let held = p.inv.slots[from].clone();
        let made = for_players(&held) && mob::gear::equips_on_interact(&held);
        let Some(to) = stand::made_for(&held).filter(|_| made).map(|s| inventory_slot(s).unwrap_or(t.inv.selected)) else { return false };
        if !t.alive() || !t.inv.at(to).is_empty() {
            return false;
        }
        let creative = p.gamemode == 1;
        if let Some(t) = self.players.get_mut(&target) {
            t.inv.set(to, held.with_count(1));
        }
        if let Some(p) = self.players.get_mut(&id).filter(|_| !creative) {
            let mut left = held;
            left.shrink(1);
            p.inv.set(from, left);
        }
        self.entity_game_event_by(GameEvent::EntityInteract, target, Some(id));
        true
    }

    /// `Item.use` with something to wear: it changes places with what is worn. False when
    /// the item is not for wearing.
    pub(super) fn swap_equipment(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let from = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let held = p.inv.slots[from].clone();
        let Some(to) = swap_slot(&held, p.inv.selected) else { return false };
        let creative = p.gamemode == 1;
        let worn = p.inv.at(to).clone();
        // (Something made for others is not put on, and does nothing else either.)
        if !for_players(&held) {
            return true;
        }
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
                dropped = p.add_item(worn);
            }
        }
        // A piece of the same kind is still a change to hear.
        p.forget_worn(to);
        if !dropped.is_empty() {
            self.lets_go(id, dropped, false);
        }
        self.award_item_stat(id, crate::game::stats::USED, item, 1);
        self.swing(id);
        true
    }

    /// The sounds of newly worn items: Java's at the feet; on Mojang's Bedrock server at the
    /// height of the piece.
    pub(super) fn worn_changed(&self, id: i32, before: [u16; 7], now: [u16; 7]) {
        for (i, slot) in WORN.into_iter().enumerate() {
            if before[i] != now[i] {
                self.worn_sound(id, slot);
            }
        }
    }

    /// The sound of what is worn in this slot now, if it is made for it.
    fn worn_sound(&self, id: i32, slot: usize) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let stack = p.inv.at(slot);
        let place = |s| if s == slot::MAINHAND { Some(p.inv.selected) } else { inventory_slot(s) };
        if stack.is_empty() || stand::made_for(stack).and_then(place) != Some(slot) {
            return;
        }
        let Some((java, bedrock)) = stand::equip_sound(stack) else { return };
        // (A player's sound, also when the item makes the noise of something else.)
        self.broadcast_near(pos, 16.0, Event::MobSound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0, source: 7, entity: "minecraft:player", baby: false, block: 0 });
        let height = match slot {
            inventory::OFFHAND => return,
            _ if slot == p.inv.selected => return,
            inventory::HEAD => 1.52,
            inventory::FEET => 0.0,
            _ => 0.9,
        };
        self.broadcast_near(pos, 16.0, Event::PlayerSound { id, pos: [pos[0], pos[1] + height, pos[2]], name: bedrock, extra: -1 });
    }

    /// `LivingEntity.setItemSlot` by a command, which has put something in this slot in place of
    /// `old`: that is heard at once and each time, also when it is the same piece with something
    /// about it changed. (What players do themselves is heard at the end of their turn.)
    pub(super) fn worn_by_command(&mut self, id: i32, slot: usize, old: &ItemStack) {
        let Some(p) = self.players.get_mut(&id) else { return };
        // (Not in the first tick of a body.)
        if p.emit.armor.is_none() || p.inv.at(slot).stacks_with(old) {
            return;
        }
        p.hush_worn(slot);
        if p.laid_to_rest() || !p.stirs_blocks() {
            return;
        }
        let fits = stand::made_for(p.inv.at(slot)).is_some();
        self.worn_sound(id, slot);
        // What a hand holds is not worn (`Player.doesEmitEquipEvent`).
        if WORN[..4].contains(&slot) {
            self.entity_game_event(if fits { GameEvent::Equip } else { GameEvent::Unequip }, id);
        }
    }
}
