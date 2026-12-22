//! What an item gives the entity made with it (`EntityType.createDefaultStackConfig`): its
//! name, its custom data, the variant and colour components of its type
//! (`Entity.applyComponentsFromItemStack`), and its `entity_data`.

use super::kinds::{animal, villager};
use super::types_gen::{base, id as ty, meta};
use super::{Mob, decor, save};
use crate::game::{ItemStack, banner, spawner};
use crate::nbt::Tag;
use std::sync::Arc;

/// The components that pick an entry of a variant registry.
const VARIANTS: &[(u16, &str, &str, u8)] = &[
    (ty::COW, "cow/variant", "cow_variant", meta::COW_VARIANT),
    (ty::COW, "cow/sound_variant", "cow_sound_variant", meta::COW_SOUND_VARIANT),
    (ty::PIG, "pig/variant", "pig_variant", meta::PIG_VARIANT),
    (ty::PIG, "pig/sound_variant", "pig_sound_variant", meta::PIG_SOUND_VARIANT),
    (ty::CHICKEN, "chicken/variant", "chicken_variant", meta::CHICKEN_VARIANT),
    (ty::CHICKEN, "chicken/sound_variant", "chicken_sound_variant", meta::CHICKEN_SOUND_VARIANT),
    (ty::CAT, "cat/variant", "cat_variant", meta::CAT_VARIANT),
    (ty::CAT, "cat/sound_variant", "cat_sound_variant", meta::CAT_SOUND_VARIANT),
    (ty::WOLF, "wolf/variant", "wolf_variant", meta::WOLF_VARIANT),
    (ty::WOLF, "wolf/sound_variant", "wolf_sound_variant", meta::WOLF_SOUND_VARIANT),
];
const HORSES: [&str; 7] = ["white", "creamy", "chestnut", "brown", "black", "gray", "dark_brown"];
const LLAMAS: [&str; 4] = ["creamy", "white", "brown", "gray"];
const PARROTS: [&str; 5] = ["red_blue", "blue", "green", "yellow_blue", "gray"];

/// `Entity.applyComponentsFromItemStack`.
pub fn apply_components(m: &mut Mob, stack: &ItemStack) {
    if let Some(name) = stack.component("custom_name") {
        m.set_custom_name(Some(Arc::new(name.clone())));
    }
    if let Some(Tag::Compound(data)) = stack.component("custom_data") {
        m.custom_data = (!data.0.is_empty()).then(|| Box::new(data.clone()));
    }
    let Some(c) = &stack.components else { return };
    let b = m.b;
    for (key, value) in &c.0 {
        let Some(name) = key.strip_prefix("minecraft:") else { continue };
        if let Some(v) = value.as_str() {
            apply_look(m, name, v.strip_prefix("minecraft:").unwrap_or(v));
        }
        b.apply_component(m, name, value);
    }
}

/// The variants and colours that are plain fields (`applyImplicitComponent`); the types with
/// more to them do it in their own `Behavior::apply_component`.
fn apply_look(m: &mut Mob, component: &str, value: &str) {
    let of = |list: &[&str]| list.iter().position(|n| *n == value).map(|i| i as i32);
    match (m.ty, component) {
        (ty::SHEEP, "sheep/color") => {
            if let Some(c) = banner::dye_id(value) {
                animal::set_sheep_color(m, c);
            }
        }
        (ty::SHULKER, "shulker/color") => {
            if let Some(c) = banner::dye_id(value) {
                m.data.set_byte(meta::SHULKER_COLOR, c);
            }
        }
        (ty::WOLF, "wolf/collar") | (ty::CAT, "cat/collar") => {
            if let Some(c) = banner::dye_id(value) {
                m.data.set_int(if m.ty == ty::WOLF { meta::WOLF_COLLAR_COLOR } else { meta::CAT_COLLAR_COLOR }, c as i32);
            }
        }
        // The markings stay.
        (ty::HORSE, "horse/variant") => {
            if let Some(v) = of(&HORSES) {
                let old = m.data.int(meta::HORSE_ID_TYPE_VARIANT);
                m.data.set_int(meta::HORSE_ID_TYPE_VARIANT, old & !255 | v);
            }
        }
        (ty::LLAMA | ty::TRADER_LLAMA, "llama/variant") => {
            if let Some(v) = of(&LLAMAS) {
                m.data.set_int(meta::LLAMA_VARIANT, v);
            }
        }
        (ty::PARROT, "parrot/variant") => {
            if let Some(v) = of(&PARROTS) {
                m.data.set_int(meta::PARROT_VARIANT, v);
            }
        }
        (ty::PAINTING, "painting/variant") => {
            if let Some(v) = decor::variant_id(value) {
                decor::set_variant(m, v);
            }
        }
        (ty::VILLAGER | ty::ZOMBIE_VILLAGER, "villager/variant") => {
            if let Some(v) = of(&villager::TYPES) {
                villager::set(m, villager::Data { ty: v, ..villager::get(m) });
                villager::set_finalized(m, true);
            }
        }
        _ => {
            if let Some(r) = VARIANTS.iter().find(|r| r.0 == m.ty && r.1 == component)
                && let Some(v) = animal::variant_id(r.2, value)
            {
                m.data.set_int(r.3, v);
            }
        }
    }
}

/// `EntityType.updateCustomEntityTag`: the item's `entity_data` is merged into the entity it
/// makes, as `/data merge` would. Falling blocks and the carts that run commands or spawn
/// mobs only take it from an operator (`op`).
pub fn apply_entity_data(m: Mob, stack: &ItemStack, op: bool) -> Mob {
    let Some(Tag::Compound(data)) = stack.component("entity_data") else { return m };
    let own = data.str("id").is_none_or(|n| n.strip_prefix("minecraft:").unwrap_or(n) == m.t.name);
    if !own || !data.0.iter().any(|(k, _)| k != "id") || (!op && matches!(m.ty, ty::FALLING_BLOCK | ty::COMMAND_BLOCK_MINECART | ty::SPAWNER_MINECART)) {
        return m;
    }
    let mut c = save::save(&m);
    let id = c.get("id").cloned();
    spawner::merge(&mut c, data);
    if let Some(id) = id {
        c.insert("id", id);
    }
    let Some(mut loaded) = save::read(&c, m.id) else { return m };
    loaded.uuid = m.uuid;
    loaded.spawn_reason = m.spawn_reason;
    loaded
}

/// The type an item's `entity_data` names, if it has one (Some(None): one Flint does not know).
pub fn data_type(stack: &ItemStack) -> Option<Option<u16>> {
    let id = stack.component("entity_data").and_then(|t| t.as_compound()).and_then(|c| c.str("id"))?;
    Some(super::types::by_name(id.strip_prefix("minecraft:").unwrap_or(id)))
}

/// `TypedEntityData.getType`: the type a spawn egg makes, which its `entity_data` can change.
pub fn egg_type(stack: &ItemStack) -> Option<u16> {
    data_type(stack).unwrap_or_else(|| super::types::by_name(stack.info().name.strip_suffix("_spawn_egg")?))
}

/// Whether an egg used on the mob would make a baby of its kind.
pub fn egg_has_baby(m: &Mob, stack: &ItemStack) -> bool {
    !stack.is_empty()
        && stack.info().name.ends_with("_spawn_egg")
        && egg_type(stack) == Some(m.ty)
        && match m.ty {
            // (Their eggs give no offspring at all.)
            ty::PARROT | ty::CAMEL_HUSK | ty::ZOMBIE_NAUTILUS => false,
            ty::PIGLIN | ty::ZOGLIN => true,
            _ => m.t.is_a(base::ZOMBIE) || (m.t.is_a(base::AGEABLEMOB) && m.b.can_be_a_baby(m)),
        }
}

/// `SpawnEggItem.spawnOffspringFromSpawnEgg`: the baby an egg of its own kind gives a mob;
/// None for the types that have none. Not yet in the world.
pub fn egg_baby(m: &mut Mob, cx: &mut super::Cx, stack: &ItemStack) -> Option<Mob> {
    if egg_type(stack) != Some(m.ty) {
        return None;
    }
    let b = m.b;
    let mut child = if m.t.is_a(base::AGEABLEMOB) { b.offspring(m, None, cx)? } else { Mob::new(m.ty, 0, m.pos, super::SpawnReason::SpawnItemUse) };
    super::convert::set_baby(&mut child, true);
    if !child.is_baby() {
        return None;
    }
    child.pos = m.pos;
    child.old_pos = m.pos;
    apply_components(&mut child, stack);
    Some(child)
}
