//! Mobs picking up dropped items: the "looting" end of vanilla `Mob.aiStep`, `pickUpItem`,
//! `equipItemIfPossible` and the rules for swapping gear for better gear.
//!
//! A mob only asks (`Action::PickUp`). The sim hands the items over once every mob has
//! ticked, first asker first, so two mobs never take the same item.

use super::decor::stand;
use super::kinds::animal::entity_in;
use super::kinds::sulfur_cube;

use super::types_gen::id as ty;
use super::{Action, Cx, Mob, combat, slot};
use crate::game::attribute;
use crate::game::gameevent::GameEvent;
use crate::game::item::ItemStack;
use crate::nbt::Tag;

/// `Mob.aiStep` "looting": ask for every dropped item in reach that the mob wants.
pub fn look_for_loot(m: &mut Mob, cx: &mut Cx) {
    if !m.b.can_pick_up_loot(m) || !m.alive() || !cx.mob_griefing || cx.scene.no_items() {
        return;
    }
    let b = m.b;
    let reach = b.pickup_reach(m);
    let area = m.bb().inflate(reach[0], reach[1], reach[2]);
    let scene = cx.scene;
    for it in scene.items_near(&area) {
        if !it.delayed && b.wants_to_pick_up(m, cx, &it.stack) {
            cx.push(Action::PickUp { id: m.id, item: it.id });
        }
    }
}

/// `Mob.pickUpItem`: wear or hold the item when it is better than what the mob has. The
/// stack shrinks by what was taken.
pub fn pick_up_item(m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
    let equipped = equip_item_if_possible(m, cx, stack.clone());
    if !equipped.is_empty() {
        stack.shrink(equipped.count);
    }
}

/// Armour slots (`EquipmentSlot.isArmor`): what a mob wears, body armour included.
pub fn is_armor(s: usize) -> bool {
    (slot::FEET..=slot::BODY).contains(&s)
}

/// `getEquipmentSlotForItem`: the slot an item is made for, else the main hand. A sulfur cube
/// swallows blocks.
pub fn slot_for_item(m: &Mob, item: &ItemStack) -> usize {
    if m.ty == ty::SULFUR_CUBE && sulfur_cube::swallowable(item.id) {
        return slot::BODY;
    }
    match stand::made_for(item) {
        Some(s) if m.b.can_use_slot(m, s) => s,
        _ => slot::MAINHAND,
    }
}

/// `Equippable.canBeEquippedBy`: saddles and body armour name the mobs that can wear them.
/// (What a stack itself says about it counts before what its item does.)
fn allowed(mob: u16, item: &ItemStack, s: usize) -> bool {
    if let Ok(own) = item.own_equippable() {
        let is = |t: &str| match t.strip_prefix('#') {
            Some(tag) => entity_in(mob, tag.strip_prefix("minecraft:").unwrap_or(tag)),
            None => t.strip_prefix("minecraft:").unwrap_or(t) == crate::game::mob::types::get(mob).name,
        };
        return match own.get("allowed_entities") {
            Some(Tag::String(t)) => is(t),
            Some(Tag::List(_, l)) => l.iter().any(|t| matches!(t, Tag::String(t) if is(t))),
            _ => true,
        };
    }
    let name = item.info().name;
    let tagged = |t| entity_in(mob, t);
    match s {
        slot::SADDLE => tagged("can_equip_saddle"),
        slot::BODY if name.ends_with("_horse_armor") => tagged("can_wear_horse_armor"),
        slot::BODY if name == "wolf_armor" => mob == ty::WOLF,
        slot::BODY if name.ends_with("_carpet") => mob == ty::LLAMA || mob == ty::TRADER_LLAMA,
        slot::BODY if name.ends_with("_harness") => tagged("can_equip_harness"),
        slot::BODY if name.ends_with("_nautilus_armor") => tagged("can_wear_nautilus_armor"),
        _ => true,
    }
}

/// Whether a mob of this type wears the item in this slot, whatever its state
/// (`Equippable.canBeEquippedBy` for the slot the item is made for).
pub fn worn_by(mob: u16, item: &ItemStack, s: usize) -> bool {
    stand::made_for(item) == Some(s) && allowed(mob, item, s)
}

/// Whether a player may wear it in this slot (as `items::slot` numbers).
pub fn fits_player(item: &ItemStack, kind: u8) -> bool {
    worn_by(ty::PLAYER, item, kind as usize - 1)
}

/// `isEquippableInSlot`.
pub fn equippable_in_slot(m: &Mob, item: &ItemStack, s: usize) -> bool {
    if m.ty == ty::SULFUR_CUBE && s == slot::BODY {
        return sulfur_cube::swallowable(item.id);
    }
    match stand::made_for(item) {
        None => s == slot::MAINHAND && m.b.can_use_slot(m, slot::MAINHAND),
        Some(made) => s == made && m.b.can_use_slot(m, made) && allowed(m.ty, item, made),
    }
}

/// `Mob.getApproximateAttributeWith`: an attribute's base value with one item's modifiers.
fn approximate(m: &Mob, item: &ItemStack, a: u8, s: usize) -> f64 {
    let base = if m.attrs.has(a) { m.attrs.base(a) } else { 0.0 };
    let mut v = base;
    attribute::item_modifiers(item, slot::NAMES[s], s as u8 + 1, &mut |attr, _, amount, op| {
        if attr == a {
            v += match op {
                1 => amount * base,
                2 => amount * v,
                _ => amount,
            };
        }
    });
    v
}

fn enchantments(item: &ItemStack) -> usize {
    let Some(Tag::Compound(e)) = item.component("enchantments") else { return 0 };
    e.compound("levels").unwrap_or(e).0.len()
}

/// `Mob.canReplaceEqualItem`: more enchantments, else less wear, else a name.
pub fn can_replace_equal_item(new: &ItemStack, current: &ItemStack) -> bool {
    let (n, c) = (enchantments(new), enchantments(current));
    if n != c {
        return n > c;
    }
    if new.damage() != current.damage() {
        return new.damage() < current.damage();
    }
    new.component("custom_name").is_some() && current.component("custom_name").is_none()
}

/// An item that cannot be taken off (`PREVENT_ARMOR_CHANGE`: Curse of Binding).
pub fn prevents_armor_change(item: &ItemStack) -> bool {
    crate::game::enchant_fx::prevents_change(item)
}

fn compare_armor(m: &Mob, new: &ItemStack, current: &ItemStack, s: usize) -> bool {
    if prevents_armor_change(current) {
        return false;
    }
    let (new_defense, old_defense) = (approximate(m, new, attribute::ARMOR, s), approximate(m, current, attribute::ARMOR, s));
    if new_defense != old_defense {
        return new_defense > old_defense;
    }
    let (new_toughness, old_toughness) = (approximate(m, new, attribute::ARMOR_TOUGHNESS, s), approximate(m, current, attribute::ARMOR_TOUGHNESS, s));
    if new_toughness != old_toughness {
        return new_toughness > old_toughness;
    }
    can_replace_equal_item(new, current)
}

fn compare_weapons(m: &Mob, new: &ItemStack, current: &ItemStack, s: usize) -> bool {
    if let Some(preferred) = m.b.preferred_weapon_type(m) {
        let (has, gets) = (preferred.has(current.id), preferred.has(new.id));
        if has != gets {
            return gets;
        }
    }
    let (new_damage, old_damage) = (approximate(m, new, attribute::ATTACK_DAMAGE, s), approximate(m, current, attribute::ATTACK_DAMAGE, s));
    if new_damage != old_damage {
        return new_damage > old_damage;
    }
    can_replace_equal_item(new, current)
}

/// `Mob.canReplaceCurrentItem`: better armour, a better weapon, or anything into a free slot.
pub fn can_replace_current_item(m: &Mob, new: &ItemStack, current: &ItemStack, s: usize) -> bool {
    if current.is_empty() {
        true
    } else if is_armor(s) {
        compare_armor(m, new, current, s)
    } else if s == slot::MAINHAND {
        compare_weapons(m, new, current, s)
    } else {
        false
    }
}

/// `setItemSlot` with `onEquipItem`: an item put where it is made for is heard, and sculk
/// hears every change.
pub fn set_slot(m: &mut Mob, cx: &mut Cx, s: usize, stack: ItemStack) {
    super::gear::set(m, cx, s, stack);
}

/// `Mob.setItemSlotAndDropWhenKilled`.
pub fn set_slot_and_drop_when_killed(m: &mut Mob, cx: &mut Cx, s: usize, stack: ItemStack) {
    set_slot(m, cx, s, stack);
    m.drop_chances[s] = 2.0;
}

/// `Mob.equipItemIfPossible`: put the item on when it is better than what the slot holds
/// (the old item may drop). Returns what was put on, empty when nothing was.
pub fn equip_item_if_possible(m: &mut Mob, cx: &mut Cx, mut item: ItemStack) -> ItemStack {
    let mut s = slot_for_item(m, &item);
    if !equippable_in_slot(m, &item, s) {
        return ItemStack::EMPTY;
    }
    let b = m.b;
    let mut can_replace = b.can_replace_current_item(m, &item, &m.equipment[s], s);
    if is_armor(s) && !can_replace {
        s = slot::MAINHAND;
        can_replace = m.equipment[s].is_empty();
    }
    if !can_replace || !b.can_hold_item(m, &item) {
        return ItemStack::EMPTY;
    }
    let current = m.equipment[s].clone();
    if !current.is_empty() && (m.rng.float() - 0.1).max(0.0) < m.drop_chances[s] {
        combat::drop_item(m, cx, current);
    }
    // `EquipmentSlot.limit`: hands take the whole stack, every other slot one item.
    let equip = if s == slot::MAINHAND || s == slot::OFFHAND { item } else { item.split(1) };
    set_slot_and_drop_when_killed(m, cx, s, equip.clone());
    m.persistent = true;
    equip
}
