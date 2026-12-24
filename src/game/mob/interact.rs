//! A player's right click on a mob (vanilla `Mob.interact`, `Player.interactOn` and the
//! item side, `ItemStack.interactLivingEntity`).

use super::kinds::Interact;
use super::kinds::animal::ItemRef;
use super::scene::Ent;
use super::{Action, Cx, Mob, MobType, Spawned, combat, own, slot};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::nbt::Tag;
use std::sync::Arc;

static NAME_TAG: ItemRef = ItemRef::new("name_tag");

/// Whether an item goes on a mob's saddle slot when a player uses it on the mob (the
/// `equippable` component: slot `saddle` with `equip_on_interact`, which saddles have).
fn saddle_item(item: &ItemStack) -> bool {
    !item.is_empty() && super::decor::stand::made_for(item) == Some(slot::SADDLE) && super::gear::equips_on_interact(item)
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
        // (A name comes too late for the dying, but the arm moves.)
        let named = NAME_TAG.is(item.id) && m.t.has(MobType::SAVE) && m.t.has(MobType::LIVING) && item.component("custom_name").is_some();
        return if named { Interact::Success } else { Interact::Pass };
    }
    if NAME_TAG.is(item.id) {
        let r = name_tag(m, item);
        if r != Interact::Pass {
            return r;
        }
    }
    if own::hatched_by(item).is_some() {
        return spawn_egg(m, cx, player, item);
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
/// despawning. (Not a frame, a boat or anything else that does not live.)
fn name_tag(m: &mut Mob, item: &ItemStack) -> Interact {
    let Some(name) = item.component("custom_name") else { return Interact::Pass };
    if !m.t.has(MobType::SAVE) || !m.t.has(MobType::LIVING) {
        return Interact::Pass;
    }
    m.set_custom_name(Some(Arc::new(name.clone())));
    m.persistent = true;
    let mut left = item.clone();
    left.shrink(1);
    Interact::Consume(left)
}

/// Bedrock's side of a meal a player gave `m`, whose interaction pushed `out`: its clients play the
/// chewing themselves once they are told what it is (BDS 1.26.71). `grows`: it was young.
pub fn meal(id: i32, item: &ItemStack, grows: bool, out: &mut Vec<Action>) {
    for a in out.iter_mut() {
        if let Action::Sound { bedrock, .. } | Action::SoundFrom { bedrock, .. } = a
            && *bedrock == "eat"
        {
            *bedrock = "";
        }
    }
    out.push(Action::Fed { id, item: item.with_count(1), grows });
}

/// `Mob.checkAndHandleImportantInteractions`: an egg of the mob's own kind used on it makes
/// a baby.
fn spawn_egg(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    let Some(mut child) = super::from_item::egg_baby(m, cx, item) else { return Interact::Pass };
    m.b.egg_child(m, &mut child, player);
    super::kinds::animal::born_heard(&child, cx);
    if m.t.is_a(super::types_gen::base::ANIMAL) {
        cx.push(Action::Hearts { id: m.id });
    }
    cx.push(Action::Spawn(Spawned(Box::new(child))));
    let mut left = item.clone();
    left.shrink(1);
    Interact::Consume(left)
}
