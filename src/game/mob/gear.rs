//! What mounts wear: saddles, horse and nautilus armour, harnesses and llama carpets, put on
//! by a click, a dispenser or the mount's own screen and shorn off again, and the slots of
//! that screen (vanilla `Equippable.equipOnTarget`, `LivingEntity.onEquipItem`,
//! `Mob.attemptToShearEquipment`, `AbstractMountInventoryMenu`).

use super::decor::stand;
use super::kinds::Interact;
use super::types_gen::{base, id};
use super::{Action, Cx, Mob, combat, pickup, slot};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::nbt::{Compound, Tag};

/// Slots of a mount's screen before its chest's: the saddle and the armour (or carpet).
pub const GEAR_SLOTS: usize = 2;
pub const SLOTS: [usize; GEAR_SLOTS] = [slot::SADDLE, slot::BODY];

/// `Saddleable.getSaddleEquipSound`.
pub fn saddle_sound(m: &Mob) -> &'static str {
    match m.ty {
        id::PIG => "entity.pig.saddle",
        id::STRIDER => "entity.strider.saddle",
        id::CAMEL => "entity.camel.saddle",
        id::CAMEL_HUSK => "entity.camel_husk.saddle",
        id::NAUTILUS | id::ZOMBIE_NAUTILUS if m.under_water() => "item.nautilus_saddle_underwater_equip",
        id::NAUTILUS | id::ZOMBIE_NAUTILUS => "item.nautilus_saddle_equip",
        _ => "entity.horse.saddle",
    }
}

/// The item's own `equippable` component, when it carries one that replaces the usual.
fn component(item: &ItemStack) -> Option<&Compound> {
    match item.component("equippable") {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}

/// `equippable.equipOnInteract`: using the item on the mob puts it on (saddles, harnesses
/// and nautilus armour; horse armour and carpets are the horse's own doing).
pub fn equips_on_interact(item: &ItemStack) -> bool {
    if let Some(c) = component(item) {
        return matches!(c.get("equip_on_interact"), Some(Tag::Byte(1)));
    }
    let name = item.info().name;
    name == "saddle" || name.ends_with("_harness") || name.ends_with("_nautilus_armor")
}

/// `equippable.canBeSheared`, and the sound of the shears (Java, Bedrock).
fn sheared_off(item: &ItemStack) -> Option<(&'static str, &'static str)> {
    let (own, name) = (component(item), item.info().name);
    if own.is_some_and(|c| !matches!(c.get("can_be_sheared"), Some(Tag::Byte(1)))) {
        return None;
    }
    // (Bedrock's as BDS 1.26.71 plays them.)
    let usual = match name {
        "saddle" => ("item.saddle.unequip", "unsaddle"),
        "wolf_armor" => ("item.armor.unequip_wolf", "armor.unequip_wolf"),
        _ if name.ends_with("_horse_armor") => ("item.horse_armor.unequip", "armor.unequip_generic"),
        _ if name.ends_with("_nautilus_armor") => ("item.armor.unequip_nautilus", "armor.unequip_generic"),
        _ if name.ends_with("_harness") => ("entity.happy_ghast.unequip", "armor.unequip_generic"),
        _ if name.ends_with("_carpet") => ("item.llama_carpet.unequip", "unsaddle"),
        _ if own.is_some() => ("", "shear"),
        _ => return None,
    };
    // What the data says it sounds like: nothing, if it does not say.
    Some(own.map_or(usual, |c| (c.get("shearing_sound").and_then(crate::game::item_ways::heard).unwrap_or(""), usual.1)))
}

/// `setItemSlot` with `onEquipItem`: an item put where it is made for is heard (a saddle
/// with the mount's own sound), and sculk hears every change.
pub fn set(m: &mut Mob, cx: &mut Cx, s: usize, stack: ItemStack) {
    let old = m.equipment[s].clone();
    m.set_item(s, stack);
    let new = m.equipment[s].clone();
    if old.id == new.id && old.components == new.components {
        return;
    }
    let made = stand::made_for(&new);
    if made == Some(s) {
        match stand::equip_sound(&new) {
            Some(("entity.horse.saddle", _)) if s == slot::SADDLE => combat::mob_sound(m, cx, saddle_sound(m), "saddle", 1.0, 1.0),
            Some((java, bedrock)) => {
                combat::mob_sound(m, cx, java, bedrock, 1.0, 1.0);
                // BDS 1.26.71 plays two for the armour and carpets of mounts.
                match java {
                    "entity.horse.armor" | "entity.llama.swag" => combat::mob_sound(m, cx, "", "armor.equip_generic", 1.0, 1.0),
                    "item.armor.equip_nautilus" => combat::mob_sound(m, cx, "", "armor", 1.0, 1.0),
                    _ => {}
                }
            }
            None => {}
        }
    }
    let event = if made.is_some() { GameEvent::Equip } else { GameEvent::Unequip };
    cx.push(Action::GameEvent { event, pos: m.pos, by: Some(m.id), state: None });
}

/// `setItemSlotAndDropWhenKilled` with one of the held items: what stays in the hand.
pub fn put_on(m: &mut Mob, cx: &mut Cx, s: usize, item: &ItemStack) -> ItemStack {
    let mut one = item.clone();
    one.count = 1;
    set(m, cx, s, one);
    m.drop_chances[s] = 2.0;
    let mut left = item.clone();
    left.shrink(1);
    left
}

/// `ItemStack.interactLivingEntity` for items that go on with a click
/// (`Equippable.equipOnTarget`).
pub fn equip_on_target(m: &mut Mob, cx: &mut Cx, item: &ItemStack) -> Interact {
    if item.is_empty() || !equips_on_interact(item) || !m.alive() {
        return Interact::Pass;
    }
    match stand::made_for(item) {
        Some(s) if m.equipment[s].is_empty() && pickup::equippable_in_slot(m, item, s) => Interact::Consume(put_on(m, cx, s, item)),
        _ => Interact::Pass,
    }
}

/// `canShearEquipment`: nobody rides it (a tame wolf's armour: only its owner may).
pub fn can_shear(m: &Mob, player: uuid::Uuid) -> bool {
    match m.ty {
        id::WOLF => m.owner == Some(player),
        id::VILLAGER | id::WANDERING_TRADER => false,
        _ => m.t.is_a(base::MOB) && m.passengers.is_empty(),
    }
}

/// `Mob.attemptToShearEquipment`: shears take the first thing off the mob that comes off by
/// shears. The caller checked `canShearEquipment` (nobody rides it) and wears the shears;
/// it gets the item for the advancement.
pub fn shear(m: &mut Mob, cx: &mut Cx, player: i32, creative: bool) -> Option<ItemStack> {
    for s in 0..slot::COUNT {
        let st = m.equipment[s].clone();
        if st.is_empty() || stand::made_for(&st) != Some(s) || (pickup::prevents_armor_change(&st) && !creative) {
            continue;
        }
        let Some((java, bedrock)) = sheared_off(&st) else { continue };
        // The average of the seats, unturned (`getAttachments().getAverage(PASSENGER)`).
        let mut at = m.pos;
        let seats = super::ride::seat_count(m);
        for i in 0..seats {
            for (a, v) in at.iter_mut().zip(super::ride::seat_at(m, i)) {
                *a += v / seats as f64;
            }
        }
        set(m, cx, s, ItemStack::EMPTY);
        cx.push(Action::GameEvent { event: GameEvent::Shear, pos: m.pos, by: Some(player), state: None });
        cx.push(Action::DropItem { pos: at, stack: st.clone(), vel: None });
        combat::mob_sound(m, cx, java, bedrock, 1.0, 1.0);
        return Some(st);
    }
    None
}

/// `Mob.hasValidEquippableItemForSlot` (`isSaddled`, `isWearingBodyArmor`): something in the
/// slot that belongs there on a mob like this one: a wild or young mount's saddle does not count.
pub fn wears(m: &Mob, s: usize) -> bool {
    let item = &m.equipment[s];
    !item.is_empty() && pickup::equippable_in_slot(m, item, s)
}

/// `canEquipWithDispenser`: the slot a dispenser may put this item in, when it is free
/// (`canDispenserEquipIntoSlot`: the gear of mounts, and anything on a mob that picks
/// things up).
pub fn dispenser_slot(m: &Mob, item: &ItemStack) -> Option<usize> {
    if !m.alive() || !m.t.is_a(base::MOB) {
        return None;
    }
    let s = stand::made_for(item)?;
    let gear = s == slot::BODY || s == slot::SADDLE;
    let open = match m.ty {
        id::ALLAY => false,
        id::HAPPY_GHAST | id::SULFUR_CUBE => s == slot::BODY,
        id::DOLPHIN | id::FOX | id::PANDA => s == slot::MAINHAND && m.can_pick_up_loot,
        id::PIG | id::STRIDER if s == slot::SADDLE => true,
        _ if gear && m.t.is_a(base::ABSTRACTNAUTILUS) => true,
        _ if gear && m.t.is_a(base::ABSTRACTHORSE) && m.tame() => true,
        _ => m.can_pick_up_loot,
    };
    (open && m.equipment[s].is_empty() && pickup::equippable_in_slot(m, item, s)).then_some(s)
}

// ----- the mount's screen -----

/// `getInventoryColumns`: how many columns of three its chest has.
pub fn columns(m: &Mob) -> usize {
    super::kinds::horse::chest(m).map_or(0, |c| c.items.len() / 3)
}

/// Whether the mob has a screen of its own (`HasCustomInventoryScreen`; chest boats have
/// theirs elsewhere).
pub fn has_screen(ty: u16) -> bool {
    let t = super::types::get(ty);
    t.is_a(base::ABSTRACTHORSE) || t.is_a(base::ABSTRACTNAUTILUS)
}

/// The slots of the screen: saddle, armour, then the chest.
pub fn items(m: &Mob) -> Vec<ItemStack> {
    let mut v = vec![m.equipment[slot::SADDLE].clone(), m.equipment[slot::BODY].clone()];
    if let Some(c) = super::kinds::horse::chest(m) {
        v.extend(c.items.iter().cloned());
    }
    v
}

/// Changes whenever the screen's contents do.
pub fn version(m: &Mob) -> u32 {
    m.gear_version.wrapping_add(super::kinds::horse::chest(m).map_or(0, |c| c.version))
}

/// Set one slot of the screen. Gear put on this way always drops again
/// (`EquipmentSlot` container: `setItemSlot`, a guaranteed drop, persistence).
pub fn set_screen_item(m: &mut Mob, cx: &mut Cx, i: usize, stack: ItemStack) {
    if i < GEAR_SLOTS {
        let s = SLOTS[i];
        if m.equipment[s] == stack {
            return;
        }
        let worn = !stack.is_empty();
        set(m, cx, s, stack);
        if worn {
            m.drop_chances[s] = 2.0;
            m.persistent = true;
        }
    } else if let Some(c) = super::kinds::horse::chest_mut(m)
        && let Some(it) = c.items.get_mut(i - GEAR_SLOTS)
        && *it != stack
    {
        *it = stack;
        c.version = c.version.wrapping_add(1);
    }
}
