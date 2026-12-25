//! Mobs drinking or eating the item in their hand (vanilla `LivingEntity.updateUsingItem`
//! and `completeUsingItem` with the item's `Consumable`): a sound every fourth tick once a
//! little over a fifth of the time has passed, then the item's effects (`onConsume`) and
//! what is left of it (an empty bottle, a bucket) in the hand. Wandering traders drink
//! this way; witches keep their own drinking (kinds/witch.rs). Java clients draw the
//! drops of the drink themselves from the "using an item" flag.

use super::{Action, Cx, Mob, combat};
use crate::game::ItemStack;
use crate::game::effect::{self, Consume};
use crate::game::gameevent::GameEvent;

/// `Consumable.shouldEmitParticlesAndSounds` for an item taking `consume_ticks` with
/// `remaining` ticks left (counted before this tick's step).
pub fn should_emit(consume_ticks: i32, remaining: i32) -> bool {
    let used = consume_ticks - remaining;
    used > (consume_ticks as f32 * 0.21875) as i32 && remaining % 4 == 0
}

/// `LivingEntity.updatingUsingItem`: while the same item stays in the hand, one tick less
/// to go (`Mob::update_using_item`); a consumable sounds now and then (`onUseTick`) and is
/// consumed when the time is up.
pub fn update_using_item(m: &mut Mob, cx: &mut Cx) {
    let consumable = m
        .using
        .filter(|u| m.equipment[u.slot].id == u.item && !m.equipment[u.slot].is_empty())
        .map(|u| (u, m.equipment[u.slot].clone()))
        .filter(|(_, s)| s.consume_ticks().is_some());
    if let Some((u, stack)) = &consumable
        && should_emit(stack.consume_ticks().unwrap_or(0) as i32, u.remaining)
    {
        emit(m, cx, stack);
    }
    m.update_using_item();
    if consumable.is_some() && m.using.is_some_and(|u| u.remaining == 0) {
        complete(m, cx);
    }
}

/// `Consumable.emitParticlesAndSounds`: the drinking or eating sound (the mob's own if it
/// has one, `getConsumeSoundOverride`).
fn emit(m: &mut Mob, cx: &mut Cx, stack: &ItemStack) {
    let drink = stack.is_drunk();
    let Some((java, bedrock)) = m.b.consume_sound(m, stack).or_else(|| Some((stack.consume_sound()?, ""))) else { return };
    let (volume, pitch) = if drink {
        (0.5, m.rng.between(0.9, 1.0))
    } else {
        let volume = if m.rng.bool() { 0.5 } else { 1.0 };
        (volume, m.rng.triangle(1.0, 0.2) as f32)
    };
    combat::mob_sound(m, cx, java, bedrock, volume, pitch);
}

/// `completeUsingItem` with `Consumable.onConsume`: the last sound, the potion's effects
/// and the item's own consume effects (milk clears every effect), and the stack shrinks
/// to what it leaves behind (`use_remainder`: a glass bottle, a bucket).
fn complete(m: &mut Mob, cx: &mut Cx) {
    let Some(u) = m.using else { return };
    let stack = m.equipment[u.slot].clone();
    m.equipment[u.slot] = finish(m, cx, stack);
    m.equipment_dirty = true;
    m.stop_using_item();
}

/// `ItemStack.finishUsingItem` for something eaten or drunk: what is left of the stack.
pub fn finish(m: &mut Mob, cx: &mut Cx, stack: ItemStack) -> ItemStack {
    emit(m, cx, &stack);
    if matches!(stack.info().name, "potion" | "milk_bucket") {
        cx.push(Action::Drank { id: m.id, milk: stack.info().name == "milk_bucket" });
    }
    if let Some(contents) = stack.component("potion_contents") {
        let scale = stack.component("potion_duration_scale").and_then(crate::nbt::Tag::as_f64).unwrap_or(1.0) as f32;
        for e in effect::potion_effects(Some(contents), scale) {
            combat::take_potion_effect(m, cx, e);
        }
    }
    let list = stack.on_consume();
    run_effects(m, cx, list);
    let rest = stack.use_remainder();
    let mut left = stack;
    left.count = left.count.saturating_sub(1);
    if left.count == 0 {
        left = rest.unwrap_or(ItemStack::EMPTY);
    }
    left
}

/// Carry out consume (or death protection) effects.
pub fn run_effects(m: &mut Mob, cx: &mut Cx, list: Vec<Consume>) {
    for c in list {
        match c {
            Consume::Apply { effects, probability } => {
                if m.rng.float() < probability {
                    for e in effects {
                        combat::add_effect(m, e);
                    }
                }
            }
            Consume::Remove(ids) => {
                for id in ids {
                    combat::remove_effect(m, id);
                }
            }
            Consume::ClearAll => {
                combat::remove_all_effects(m);
            }
            Consume::Teleport { diameter, directional } => teleport_randomly(m, cx, diameter as f64, directional),
            Consume::Sound(s) => {
                if let Some(java) = crate::game::item_ways::kept_sound(s.strip_prefix("minecraft:").unwrap_or(&s)) {
                    combat::mob_sound(m, cx, java, "", 1.0, 1.0);
                }
            }
        }
    }
}

/// `TeleportRandomlyConsumeEffect` (chorus fruit): up to 16 tries somewhere around.
fn teleport_randomly(m: &mut Mob, cx: &mut Cx, diameter: f64, directional: bool) {
    let mark = cx.out.len();
    for _ in 0..16 {
        let x = m.pos[0] + (m.rng.double() - 0.5) * diameter;
        let (lo, hi) = (cx.dim.min_y as f64, (cx.dim.min_y + cx.dim.height) as f64 - 1.0);
        let y = (m.pos[1] + (m.rng.double() - 0.5) * diameter).clamp(lo, hi);
        let z = m.pos[2] + (m.rng.double() - 0.5) * diameter;
        let from = m.pos;
        if super::teleport::random_teleport(m, cx, x, y, z, true, |_| false) {
            if m.vehicle.is_some() {
                cx.push(Action::Unseat { id: m.id });
            }
            cx.push(Action::GameEvent { event: GameEvent::Teleport, pos: from, by: Some(m.id), state: None });
            let java = if m.ty == super::types_gen::id::FOX { "entity.fox.teleport" } else { "item.chorus_fruit.teleport" };
            combat::mob_sound(m, cx, java, "teleport", 1.0, 1.0);
            if directional {
                let block = |v: [f64; 3]| v.map(|c| c.floor() as i32);
                let origin = block(from);
                cx.push(Action::LevelEvent { pos: origin, java: 2017, bedrock: 0, data: crate::game::effect::pack_difference(origin, block(m.pos)) });
            }
            m.fall_distance = 0.0;
            super::teleport::ask(m, cx, from, None, mark);
            return;
        }
    }
    // (It is out of its seat all the same.)
    if m.vehicle.is_some() {
        cx.push(Action::Dismount { id: m.id });
    }
}

#[cfg(test)]
mod tests {
    use super::should_emit;

    #[test]
    fn a_drink_sounds_every_fourth_tick_after_the_first_seven() {
        // 32 ticks: 0.21875 of them is 7, so from 8 ticks in, on multiples of four left.
        let at: Vec<i32> = (1..=32).rev().filter(|&left| should_emit(32, left)).collect();
        assert_eq!(at, [24, 20, 16, 12, 8, 4]);
    }
}
