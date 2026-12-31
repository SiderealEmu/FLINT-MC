//! Arm swings. Since 26.4 a Java client tells the server only about swings at nothing or at
//! something it attacks: the swing of a right click that did something is the server's to
//! send (`handleUseItemOn`, `handleUseItem`, `handleInteract`, each ending in
//! `swingAndResetAttackStrength`). What the client foresaw (vanilla `SUCCESS`) is shown to
//! the others only, what only the server can know (`SUCCESS_SERVER`) to the player as well.
//! Bedrock clients report every swing themselves.

use super::*;
use crate::game::mob::kinds::Interact;
use crate::game::mob::types_gen::id as ty;

/// How an arm moves (`SwingAnimation`): the type's id (0 none, 1 whack, 2 stab) and its ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Motion {
    pub kind: u8,
    pub ticks: i32,
}

impl Default for Motion {
    fn default() -> Self {
        Motion { kind: 1, ticks: 6 }
    }
}

impl Motion {
    /// `getModifiedSwingDuration`: Haste (or Conduit Power) of a level shortens it, Mining
    /// Fatigue draws it out.
    pub fn lasting(self, dig: i32, tired: i32) -> i32 {
        if dig > 0 { self.ticks - dig } else { self.ticks + tired * 2 }
    }

    fn of(stack: &ItemStack, component: &str) -> Option<Motion> {
        let Some(crate::nbt::Tag::Compound(c)) = stack.component(component) else { return None };
        let kind = match c.get("type").and_then(crate::nbt::Tag::as_str) {
            Some("none") => 0,
            Some("stab") => 2,
            _ => 1,
        };
        Some(Motion { kind, ticks: c.int("duration").unwrap_or(6) as i32 })
    }

    /// `ItemStack.getAttackAnimation`.
    pub fn attack(stack: &ItemStack) -> Motion {
        // `Item.Properties.spear`: a stab as long as its recharge.
        let spear = || match stack.info().name {
            "wooden_spear" => 13,
            "golden_spear" | "iron_spear" => 19,
            "stone_spear" => 15,
            "copper_spear" => 17,
            "diamond_spear" => 21,
            "netherite_spear" => 23,
            _ => 0,
        };
        if stack.is_empty() {
            return Motion::default();
        }
        if let Some((kind, ticks)) = crate::plugin::item_uses::swing(stack) {
            return Motion {
                kind,
                ticks: ticks as i32,
            };
        }
        Motion::of(stack, "attack_animation").unwrap_or_else(|| match spear() {
            0 => Motion::default(),
            ticks => Motion { kind: 2, ticks },
        })
    }

    /// `ItemStack.getInteractAnimation`.
    pub fn interact(stack: &ItemStack) -> Motion {
        Motion::of(stack, "interact_animation").unwrap_or_default()
    }
}

/// The hand of the click being handled and how it moves (read before the item changes).
#[derive(Clone, Copy, Default)]
pub(super) struct Click {
    offhand: bool,
    motion: Motion,
    /// Whether it did something (`InteractionResult.Success`).
    pub done: bool,
    /// Whether it was the item that did it, and not the block clicked.
    pub item: bool,
    /// Whether the block took it, whatever was in the hand.
    pub by_block: bool,
    /// Whether a plugin refused it (and may have done something of its own).
    pub refused: bool,
    /// Whether it put a block there, as its client knew it would.
    pub placed: bool,
}

impl Sim {
    /// A right click with `hand` begins.
    pub(super) fn arm_click(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get(&id) else { return };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        self.click = Click { offhand: hand != 0, motion: Motion::interact(&p.inv.slots[slot]), ..Default::default() };
    }

    /// The swing of a click its client foresaw (vanilla `SUCCESS`): the others see it.
    pub(super) fn swing(&mut self, id: i32) {
        self.click_swing(id, false);
    }

    /// The swing of a click only the server knew the outcome of (vanilla `SUCCESS_SERVER`).
    pub(super) fn swing_server(&mut self, id: i32) {
        self.click_swing(id, true);
    }

    /// `ServerPlayer.swingAndResetAttackStrength`. Not for Bedrock players: their game swings at
    /// blocks and with items by itself and says so (`ToGame::SwingFor`), and Mojang's server
    /// tells the others no more than that; their shield goes down all the same.
    fn click_swing(&mut self, id: i32, own: bool) {
        self.click.done = true;
        if self.players.get(&id).is_none_or(|p| p.snap.edition != Edition::Java) {
            self.swing_lowers_shield(id);
            return;
        }
        if self.arm_swing(id, self.click.offhand, self.click.motion, own) {
            if let Some(p) = self.players.get_mut(&id) {
                p.attack_ticker = 0;
            }
        }
    }

    /// `LivingEntity.swing`: false during the first half of a swing under way, which goes on.
    /// `own`: a Java player's own client did not foresee it and is told too.
    pub(super) fn arm_swing(&mut self, id: i32, offhand: bool, motion: Motion, own: bool) -> bool {
        let begins = self.arm_begins(id, motion);
        if begins {
            self.broadcast(Event::Swing { id, offhand, motion, own });
            self.disguise_swings(id, offhand, Some(motion));
        }
        begins
    }

    /// `SwingState.startIfAble` for a player (Bedrock clients report their own swings).
    pub(super) fn arm_begins(&mut self, id: i32, motion: Motion) -> bool {
        let now = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return false };
        if p.snap.edition == Edition::Java {
            if p.swinging.is_some_and(|(since, ticks)| now > since && (now - since) as i64 <= ticks as i64 / 2) {
                return false;
            }
            let dig = p.effect_level(effect::HASTE).max(p.effect_level(effect::CONDUIT_POWER)) as i32;
            let tired = p.effect_level(effect::MINING_FATIGUE) as i32;
            p.swinging = Some((now, motion.lasting(dig, tired)));
        }
        true
    }

    /// Whether what a click on an entity did is something its client could not foresee
    /// (`SUCCESS_SERVER` in the entities' `interact` and `mobInteract`). `before`: whether it
    /// was tame, and its love time.
    pub(super) fn click_unforeseen(&self, id: i32, target: i32, item: &ItemStack, r: &Interact, lead: bool, before: (bool, i32)) -> bool {
        let name = item.info().name;
        let Some(m) = self.mobs.list.get(&target) else { return false };
        if lead {
            // Tied to the player or, by a sneaking player, to the entity clicked.
            let to_player = m.leash.and_then(|l| l.holder()) == Some(id);
            return to_player || (matches!(r, Interact::Success) && name != "shears" && self.players.get(&id).is_some_and(|p| p.env.sneaking));
        }
        let used = matches!(r, Interact::Consume(_));
        if name.ends_with("_spawn_egg") {
            return used;
        }
        if used && matches!(name, "name_tag" | "golden_dandelion") {
            return false;
        }
        let wore = matches!(r, Interact::Damage(_));
        match m.ty {
            ty::ARMOR_STAND | ty::MINECART | ty::WANDERING_TRADER | ty::CUSHION => true,
            ty::COPPER_GOLEM => used || (wore && name != "shears"),
            ty::SULFUR_CUBE => wore && name != "shears" || used && !m.is_baby(),
            ty::SHEEP if wore => true,
            ty::WOLF if used && name == "bone" => true,
            ty::NAUTILUS | ty::ZOMBIE_NAUTILUS if used && !before.0 && !m.is_baby() => true,
            ty::PANDA | ty::ZOMBIE_VILLAGER => used,
            ty::HORSE | ty::DONKEY | ty::MULE | ty::SKELETON_HORSE | ty::ZOMBIE_HORSE | ty::LLAMA | ty::TRADER_LLAMA | ty::CAMEL | ty::CAMEL_HUSK => {
                used && m.b.is_food(m, item)
            }
            _ => used && before.1 == 0 && m.in_love > 0,
        }
    }
}
