//! A player's right click on a mob (vanilla `Mob.interact`, `Player.interactOn` and the
//! item side, `ItemStack.interactLivingEntity`).

use super::kinds::Interact;
use super::kinds::animal::ItemRef;
use super::scene::Ent;
use super::types_gen::base;
use super::{Action, Cx, Mob, MobType, Spawned, combat, own, slot};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::nbt::Tag;
use std::sync::Arc;

static NAME_TAG: ItemRef = ItemRef::new("name_tag");

/// Whether an item goes on a mob's saddle slot when a player uses it on the mob (the
/// `equippable` component: slot `saddle` with `equip_on_interact`, which saddles have).
fn saddle_item(item: &ItemStack) -> bool {
    match item.component("equippable") {
        Some(Tag::Compound(c)) => {
            c.str("slot").is_some_and(|s| s.strip_prefix("minecraft:").unwrap_or(s) == "saddle") && c.get("equip_on_interact").is_some_and(|t| matches!(t, Tag::Byte(1)))
        }
        Some(_) => false,
        None => !item.is_empty() && item.info().equip_slot as usize == slot::SADDLE + 1,
    }
}

/// `Equippable.equipOnTarget` for saddles, the last thing pigs and striders try in
/// `mobInteract`: a grown mob that wears none puts the saddle on (it always drops again)
/// with the type's own saddle sound.
pub fn saddle(m: &mut Mob, cx: &mut Cx, item: &ItemStack, sound: &'static str) -> Interact {
    if !saddle_item(item) || !m.alive() || m.is_baby() || !m.equipment[slot::SADDLE].is_empty() {
        return Interact::Pass;
    }
    let mut one = item.clone();
    one.count = 1;
    m.set_item(slot::SADDLE, one);
    m.drop_chances[slot::SADDLE] = 2.0;
    combat::mob_sound(m, cx, sound, "saddle", 1.0, 1.0);
    cx.push(Action::GameEvent { event: GameEvent::Equip, pos: m.pos, by: Some(m.id), state: None });
    let mut left = item.clone();
    left.shrink(1);
    Interact::Consume(left)
}

/// `Mob.interact` with what `Player.interactOn` does when the mob passes: `player` clicked
/// `m` holding `item` in `hand`. The simulation calls the two halves itself, with the
/// leads (`Entity.interact`) in between.
pub fn interact(m: &mut Mob, cx: &mut Cx, player: &Ent, hand: u8, item: &ItemStack, at: [f32; 3]) -> Interact {
    let r = important(m, cx, player, item);
    if r != Interact::Pass {
        return r;
    }
    mob_interact(m, cx, player, hand, item, at)
}

/// `checkAndHandleImportantInteractions`: name tags and spawn eggs come before anything
/// else a click could mean.
pub fn important(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    if !m.alive() {
        return Interact::Pass;
    }
    if NAME_TAG.is(item.id) {
        let r = name_tag(m, item);
        if r != Interact::Pass {
            return r;
        }
    }
    if let Some(egg) = own::hatched_by(item) {
        return spawn_egg(m, cx, player, item, egg);
    }
    Interact::Pass
}

/// `mobInteract`: what the type itself does with the click.
pub fn mob_interact(m: &mut Mob, cx: &mut Cx, player: &Ent, hand: u8, item: &ItemStack, at: [f32; 3]) -> Interact {
    if !m.alive() {
        return Interact::Pass;
    }
    let b = m.b;
    let r = b.interact_at(m, cx, player, hand, item, at);
    if r != Interact::Pass {
        return r;
    }
    // ItemStack.interactLivingEntity (name tags were tried first, as vanilla's
    // checkAndHandleImportantInteractions does).
    Interact::Pass
}

/// `NameTagItem.interactLivingEntity`: a named tag names the mob and keeps it from
/// despawning.
fn name_tag(m: &mut Mob, item: &ItemStack) -> Interact {
    let Some(name) = item.component("custom_name") else { return Interact::Pass };
    if !m.t.has(MobType::SAVE) {
        return Interact::Pass;
    }
    m.set_custom_name(Some(Arc::new(name.clone())));
    m.persistent = true;
    let mut left = item.clone();
    left.shrink(1);
    Interact::Consume(left)
}

/// `SpawnEggItem.spawnOffspringFromSpawnEgg`: an egg of the mob's own kind used on it makes
/// a baby.
fn spawn_egg(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack, egg: (u16, Option<&'static own::OwnMob>)) -> Interact {
    if egg.0 != m.ty || egg.1 != m.own {
        return Interact::Pass;
    }
    // Only ageable mobs have babies so far (zombie-like babies come with those types).
    if !m.t.is_a(base::AGEABLEMOB) {
        return Interact::Pass;
    }
    let b = m.b;
    let Some(mut child) = b.offspring(m, None, cx) else { return Interact::Pass };
    own::like(m, &mut child);
    child.set_baby_age(child.b.baby_start_age());
    child.pos = m.pos;
    child.old_pos = m.pos;
    if let Some(name) = item.component("custom_name") {
        child.set_custom_name(Some(Arc::new(name.clone())));
    }
    b.egg_child(m, &mut child, player);
    cx.push(Action::Spawn(Spawned(Box::new(child))));
    let mut left = item.clone();
    left.shrink(1);
    Interact::Consume(left)
}
