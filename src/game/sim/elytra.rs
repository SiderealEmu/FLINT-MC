//! Elytra gliding for players, ported from vanilla 26.4.1 `Player.tryToStartFallFlying`,
//! `LivingEntity.canGlide`, `canGlideUsing` and `updateFallFlying`.
//!
//! The client glides and moves itself; the server decides whether it may (a glider worn in
//! its slot, in the air, not riding, swimming, flying or levitating), keeps the gliding flag
//! that others see (shared flag 7, Bedrock's `GLIDING`), wears the elytra down a point
//! every second, and caps the fall distance while gliding so a landing glider isn't hurt
//! for the whole drop.

use super::*;
use crate::data::items::slot as item_slot;
use crate::nbt::Tag;

/// Whether a stack lets its wearer glide from an armor slot (`LivingEntity.canGlideUsing`):
/// it has the `glider` component (elytra do unless it was removed), it is worn in its
/// equippable slot, and the next point of wear won't break it.
pub(crate) fn can_glide_using(s: &ItemStack, slot: usize) -> bool {
    glider_slot(s) == Some(slot) && !breaks_next(s)
}

/// The same for any slot by its name (a mob's hands, body and saddle count, too).
pub(crate) fn glides_in(s: &ItemStack, slot: &str) -> bool {
    glider_place(s) == Some(slot) && !breaks_next(s)
}

/// `nextDamageWillBreak`.
fn breaks_next(s: &ItemStack) -> bool {
    s.is_damageable() && s.component("unbreakable").is_none() && s.damage() + 1 >= s.max_damage()
}

/// The armor slot in which a stack lets its wearer glide, broken or not.
pub(crate) fn glider_slot(s: &ItemStack) -> Option<usize> {
    match glider_place(s)? {
        "feet" => Some(inventory::FEET),
        "legs" => Some(inventory::LEGS),
        "chest" => Some(inventory::CHEST),
        "head" => Some(inventory::HEAD),
        _ => None,
    }
}

/// The name of the slot in which a stack lets its wearer glide.
fn glider_place(s: &ItemStack) -> Option<&'static str> {
    if s.is_empty() {
        return None;
    }
    let removed = s.components.as_ref().is_some_and(|c| c.get("!minecraft:glider").is_some());
    let glider = s.component("glider").is_some() || s.info().name == "elytra" && !removed || crate::plugin::item_uses::glides(s);
    if !glider {
        return None;
    }
    match s.component("equippable") {
        Some(Tag::Compound(c)) => {
            let slot = c.str("slot")?.trim_start_matches("minecraft:");
            crate::game::mob::slot::NAMES.into_iter().find(|n| *n == slot)
        }
        _ => match s.info().equip_slot {
            item_slot::FEET => Some("feet"),
            item_slot::LEGS => Some("legs"),
            item_slot::CHEST => Some("chest"),
            item_slot::HEAD => Some("head"),
            _ => None,
        },
    }
}

/// The armor slots holding gliders that work.
fn glider_slots(p: &Player) -> Vec<usize> {
    [inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD].into_iter().filter(|&i| can_glide_using(&p.inv.slots[i], i)).collect()
}

/// `Player.canGlide`: in the air, not riding, not levitating, not flying, with a working
/// glider on.
fn can_glide(p: &Player) -> bool {
    !p.dead && !p.on_ground() && p.vehicle.is_none() && !p.flying && p.effect(crate::game::effect::LEVITATION).is_none() && !glider_slots(p).is_empty()
}

impl Sim {
    /// `START_FALL_FLYING` (Bedrock `StartGliding`): `tryToStartFallFlying`, else
    /// `stopFallFlying`, which tells the client to stop. A Bedrock `StopGliding` just ends it.
    pub(super) fn player_glide(&mut self, id: i32, on: bool) {
        let liquid = self.players.get(&id).is_some_and(|p| {
            let (x, y, z) = (p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32);
            let b = self.world.get_block(x, y, z);
            p.env.in_water || crate::data::behavior::fluid(b).0 != 0
        });
        let starts = on && !liquid && self.players.get(&id).is_some_and(|p| !p.fall_flying && can_glide(p)) && self.plugin_glide(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        if !on {
            if p.fall_flying {
                p.fall_flying = false;
                p.effects_dirty = true;
                self.plugin_glided(id);
            }
            return;
        }
        if starts {
            p.fall_flying = true;
            p.effects_dirty = true;
            return;
        }
        // Refused: the flag goes out again, off, so the client stops gliding. (Java's server
        // ends a glide that is asked for twice.)
        p.flags_again = true;
        if p.fall_flying && p.snap.edition == Edition::Java {
            p.fall_flying = false;
            self.plugin_glided(id);
        }
    }

    /// `LivingEntity.updateFallFlying`, each tick: gliding stops once the player can't
    /// (landed, took the elytra off...); every 20 ticks of gliding a glider wears down a
    /// point, and the fall so far counts as at most a block while gliding.
    pub(super) fn player_fall_flying(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if !p.fall_flying {
            p.fall_fly_ticks = 0;
            return;
        }
        if !can_glide(p) {
            p.fall_flying = false;
            p.fall_fly_ticks = 0;
            p.effects_dirty = true;
            self.plugin_glided(id);
            return;
        }
        // `checkFallDistanceAccumulation` (a player's server-side motion is never falling fast).
        if p.fall_distance > 1.0 {
            p.fall_distance = 1.0;
        }
        p.fall_fly_ticks += 1;
        if p.fall_fly_ticks % 20 == 0 && p.survival_like() {
            let slots = glider_slots(p);
            let slot = slots[fastrand::usize(..slots.len())];
            super::damage_item(p, slot, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;

    #[test]
    fn elytra_glide_from_the_chest_until_nearly_broken() {
        let mut e = ItemStack::new(item_id("elytra").unwrap(), 1);
        assert!(can_glide_using(&e, inventory::CHEST));
        assert!(!can_glide_using(&e, inventory::LEGS));
        e.set_damage(e.max_damage() - 2);
        assert!(can_glide_using(&e, inventory::CHEST));
        e.set_damage(e.max_damage() - 1);
        assert!(!can_glide_using(&e, inventory::CHEST), "the next point would break it");
        // Any wearable item with the glider component glides.
        let mut helmet = ItemStack::new(item_id("leather_helmet").unwrap(), 1);
        assert!(!can_glide_using(&helmet, inventory::HEAD));
        helmet.set_component("glider", Tag::Compound(crate::nbt::Compound::new()));
        assert!(can_glide_using(&helmet, inventory::HEAD));
    }
}
