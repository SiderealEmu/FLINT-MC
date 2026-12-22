//! What an item gives the entity made with it (`EntityType.createDefaultStackConfig`): its
//! name, its custom data, the variant and colour components of its type
//! (`Entity.applyComponentsFromItemStack`), and its `entity_data`. And the other way round, the
//! components an entity shows (`Entity.get`).

use super::kinds::{animal, fish, villager};
use super::types_gen::{base, id as ty, meta};
use super::{Mob, decor, own, save};
use crate::game::{ItemStack, banner, spawner};
use crate::nbt::{Compound, Tag};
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

const AXOLOTLS: [&str; 5] = ["lucy", "wild", "gold", "cyan", "blue"];
const RABBITS: [&str; 6] = ["brown", "white", "black", "white_splotched", "gold", "salt"];

/// The components an entity has values for, read from its saved data (`ty`: None for what is no
/// mob, such as a dropped item).
pub fn components(ty: Option<u16>, saved: &Compound) -> Vec<(&'static str, Tag)> {
    let mut out = vec![("custom_data", Tag::Compound(saved.compound("data").cloned().unwrap_or_default()))];
    if let Some(name) = saved.get("CustomName") {
        out.push(("custom_name", name.clone()));
    }
    let Some(ty) = ty else { return out };
    let mut from = |component, t: Option<Tag>| out.extend(t.map(|t| (component, t)));
    let text = |s: &str| Some(Tag::String(s.to_string()));
    let own = |key: &str| saved.get(key).cloned();
    let number = |key: &str| saved.int(key).unwrap_or(0) as i32;
    let one = |names: &[&str], key: &str| text(names[(number(key) & 255).clamp(0, names.len() as i32 - 1) as usize]);
    let dye = |i: i32| banner::DYES.get(i as usize).and_then(|d| text(d));
    for v in VARIANTS.iter().filter(|v| v.0 == ty) {
        from(v.1, own(if v.1.ends_with("/sound_variant") { "sound_variant" } else { "variant" }));
    }
    match ty {
        ty::AXOLOTL => from("axolotl/variant", one(&AXOLOTLS, "Variant")),
        ty::CAT => from("cat/collar", dye(number("CollarColor"))),
        ty::WOLF => from("wolf/collar", dye(number("CollarColor"))),
        ty::CUSHION => from("cushion/color", own("color")),
        ty::FOX => from("fox/variant", own("Type")),
        ty::MOOSHROOM => from("mooshroom/variant", own("Type")),
        ty::SALMON => from("salmon/size", own("type")),
        ty::FROG => from("frog/variant", own("variant")),
        ty::ZOMBIE_NAUTILUS => from("zombie_nautilus/variant", own("variant")),
        ty::PAINTING => from("painting/variant", own("variant")),
        ty::HORSE => from("horse/variant", one(&HORSES, "Variant")),
        ty::LLAMA | ty::TRADER_LLAMA => from("llama/variant", one(&LLAMAS, "Variant")),
        ty::PARROT => from("parrot/variant", one(&PARROTS, "Variant")),
        ty::RABBIT => from("rabbit/variant", if number("RabbitType") == 99 { text("evil") } else { one(&RABBITS, "RabbitType") }),
        ty::SHEEP => from("sheep/color", dye(number("Color"))),
        // (16: never dyed.)
        ty::SHULKER => from("shulker/color", dye(number("Color"))),
        ty::TROPICAL_FISH => {
            let (pattern, base, over) = fish::tropical_look(number("Variant"));
            from("tropical_fish/pattern", text(pattern));
            from("tropical_fish/base_color", dye(base as i32));
            from("tropical_fish/pattern_color", dye(over as i32));
        }
        ty::VILLAGER | ty::ZOMBIE_VILLAGER => from("villager/variant", saved.compound("VillagerData").and_then(|d| d.get("type").cloned())),
        ty::AREA_EFFECT_CLOUD => {
            from("potion_contents", own("potion_contents").or(Some(Tag::Compound(Compound::new()))));
            from("potion_duration_scale", own("potion_duration_scale").or(Some(Tag::Float(1.0))));
        }
        ty::MANNEQUIN => from("profile", own("profile").or(Some(Tag::Compound(Compound::new())))),
        _ => {}
    }
    out
}

/// `Entity.applyComponentsFromItemStack`.
pub fn apply_components(m: &mut Mob, stack: &ItemStack) {
    if let Some(name) = stack.component("custom_name") {
        m.set_custom_name(Some(Arc::new(name.clone())));
    }
    if let Some(Tag::Compound(data)) = stack.component("custom_data") {
        // (Which plugin's item it was is the item's alone.)
        let mut data = data.clone();
        data.remove(crate::plugin::content::MARK);
        m.custom_data = (!data.0.is_empty()).then(|| Box::new(data));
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
    let its = data.str("id").is_none_or(|n| own::named(n) == Some((m.ty, m.own)));
    if !its || !data.0.iter().any(|(k, _)| k != "id") || (!op && matches!(m.ty, ty::FALLING_BLOCK | ty::COMMAND_BLOCK_MINECART | ty::SPAWNER_MINECART)) {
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

/// Whether an egg used on the mob would make a baby of its kind.
pub fn egg_has_baby(m: &Mob, stack: &ItemStack) -> bool {
    !stack.is_empty()
        && own::hatched_by(stack) == Some((m.ty, m.own))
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
    if own::hatched_by(stack) != Some((m.ty, m.own)) {
        return None;
    }
    let b = m.b;
    let mut child = if m.t.is_a(base::AGEABLEMOB) { b.offspring(m, None, cx)? } else { Mob::new(m.ty, 0, m.pos, super::SpawnReason::SpawnItemUse) };
    own::like(m, &mut child);
    super::convert::set_baby(&mut child, true);
    if !child.is_baby() {
        return None;
    }
    child.pos = m.pos;
    child.old_pos = m.pos;
    apply_components(&mut child, stack);
    Some(child)
}
