//! A player's right click on a mob (vanilla `Mob.interact`, `Player.interactOn` and the
//! item side, `ItemStack.interactLivingEntity`).

use super::kinds::Interact;
use super::kinds::animal::{BABY_START_AGE, ItemRef};
use super::scene::Ent;
use super::types_gen::base;
use super::{Action, Cx, Mob, MobType, Spawned};
use crate::game::ItemStack;
use std::sync::Arc;

static NAME_TAG: ItemRef = ItemRef::new("name_tag");

/// `Mob.interact` with what `Player.interactOn` does when the mob passes: `player` clicked
/// `m` holding `item` in `hand`.
pub fn interact(m: &mut Mob, cx: &mut Cx, player: &Ent, hand: u8, item: &ItemStack, at: [f32; 3]) -> Interact {
    if !m.alive() {
        return Interact::Pass;
    }
    // checkAndHandleImportantInteractions
    if NAME_TAG.is(item.id) {
        let r = name_tag(m, item);
        if r != Interact::Pass {
            return r;
        }
    }
    if let Some(egg) = item.info().name.strip_suffix("_spawn_egg") {
        return spawn_egg(m, cx, player, item, egg);
    }
    // mobInteract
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
fn spawn_egg(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack, egg: &str) -> Interact {
    if super::types::by_name(egg) != Some(m.ty) {
        return Interact::Pass;
    }
    // Only ageable mobs have babies so far (zombie-like babies come with those types).
    if !m.t.is_a(base::AGEABLEMOB) {
        return Interact::Pass;
    }
    let b = m.b;
    let Some(mut child) = b.offspring(m, None, cx) else { return Interact::Pass };
    child.set_baby_age(BABY_START_AGE);
    child.pos = m.pos;
    child.old_pos = m.pos;
    if let Some(name) = item.component("custom_name") {
        child.set_custom_name(Some(Arc::new(name.clone())));
    }
    cx.push(Action::Spawn(Spawned(Box::new(child))));
    let _ = player;
    let mut left = item.clone();
    left.shrink(1);
    Interact::Consume(left)
}
