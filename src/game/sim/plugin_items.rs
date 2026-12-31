//! Items in use, for plugins: their own items that are held in use and let go (bows, wands
//! that charge), wear, cooldowns, and shooting.

use super::plugins::{api_hand, api_stack, game_stack};
use super::*;
use crate::game::mob::projectile::{self as pj, Class, Pickup, Shooter};
use crate::plugin::{self as pl, Ev, content, item_uses};

/// The fastest something may be shot, in blocks a tick, and how wild.
const MAX_SPEED: f32 = 10.0;
const MAX_SPREAD: f32 = 100.0;

/// An item somebody is letting go of: the item, the hand and since how many ticks.
type LetGo = (ItemStack, u8, u32);

fn in_hand(p: &Player, hand: u8) -> &ItemStack {
    if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }
}

impl Sim {
    /// Whether the item in this hand is on cooldown (`ServerPlayerGameMode.useItem`).
    pub(super) fn item_cools(&self, id: i32, hand: u8) -> bool {
        self.players.get(&id).is_some_and(|p| self.on_cooldown(id, in_hand(p, hand)))
    }

    /// Right click with a plugin's item that is held in use: the use begins. False when the
    /// item is not one.
    pub(super) fn hold_item(&mut self, id: i32, hand: u8) -> bool {
        let start = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return false };
        let stack = in_hand(p, hand);
        if item_uses::held(stack).is_none() {
            return false;
        }
        if p.using.is_none() {
            p.using = Some(Using { hand, start, item: stack.id });
            self.broadcast(Event::Using { id, hand: Some(hand) });
        }
        true
    }

    /// A plugin did not let the player use what is in their hand: if it is held in use,
    /// their game shows it so already and has to be told that it is not.
    pub(super) fn refuse_held_item(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.using.is_none() && item_uses::held(in_hand(p, hand)).is_some() {
            p.inv.dirty |= 1u64 << if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
            p.send(Event::Using { id, hand: None });
        }
    }

    /// Each tick of an item in use that vanilla has no rule for: a plugin's ends by itself
    /// when its time is over.
    pub(super) fn held_item_tick(&mut self, id: i32, used: u64) {
        let lasts = self.players.get(&id).and_then(|p| item_uses::held(in_hand(p, p.using.as_ref()?.hand))?.lasts);
        if lasts.is_some_and(|t| used >= t as u64) {
            self.used_up_time(id);
        }
    }

    /// What is in use was held for as long as it can be, and is put down.
    pub(super) fn used_up_time(&mut self, id: i32) {
        let let_go = self.item_let_go(id);
        if let Some(p) = self.players.get_mut(&id) {
            p.using = None;
        }
        self.broadcast(Event::Using { id, hand: None });
        self.plugin_item_release(id, let_go, true);
    }

    /// The item a player is using, if they still hold it.
    fn used_item(&self, id: i32) -> Option<LetGo> {
        let p = self.players.get(&id)?;
        let u = p.using.as_ref()?;
        let stack = in_hand(p, u.hand);
        (!stack.is_empty() && stack.id == u.item).then(|| (stack.clone(), u.hand, self.tick.saturating_sub(u.start) as u32))
    }

    /// The item a player is about to let go of, if a plugin wants to hear of that.
    pub(super) fn item_let_go(&self, id: i32) -> Option<LetGo> {
        if self.plugins.wants(Ev::ItemRelease) { self.used_item(id) } else { None }
    }

    /// Tell plugins that a player let go of an item.
    pub(super) fn plugin_item_release(&mut self, id: i32, let_go: Option<LetGo>, finished: bool) {
        let Some((stack, hand, ticks)) = let_go else { return };
        let (Some(p), Some(item)) = (self.api_player(id), api_stack(&stack)) else { return };
        self.with_plugins(|rt, h| rt.on_item_release(h, &p, &item, api_hand(hand), ticks, finished));
    }

    // ---------- what plugins ask for ----------

    pub(super) fn plug_item_in_use(&self, id: i32) -> Option<pl::ItemUse> {
        let (stack, hand, ticks) = self.used_item(id)?;
        Some(pl::ItemUse { hand: api_hand(hand), item: api_stack(&stack)?, ticks })
    }

    pub(super) fn plug_wear_item(&mut self, id: i32, hand: pl::Hand, amount: u16) -> Result<bool, String> {
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        let slot = if hand == pl::Hand::MainHand { p.inv.selected } else { inventory::OFFHAND };
        let stack = &p.inv.slots[slot];
        if stack.is_empty() {
            return Err("the hand is empty".into());
        }
        if stack.max_damage() == 0 {
            return Err("the item does not wear".into());
        }
        if p.gamemode == 1 {
            return Ok(false);
        }
        // (What plugins do themselves they are not asked about.)
        let asks = std::mem::take(&mut p.wear_asks);
        damage_item(p, slot, amount);
        p.wear_asks = asks;
        Ok(p.inv.slots[slot].is_empty())
    }

    pub(super) fn plug_set_cooldown(&mut self, id: i32, item: &str, ticks: u32) -> Result<(), String> {
        if !self.players.contains_key(&id) {
            return Err(pl::fails::NO_PLAYER.into());
        }
        let key = content::cooldown_named(item).ok_or_else(|| crate::plugin::near::item(item))?;
        self.start_group_cooldown(id, key, ticks.min(i32::MAX as u32) as i32);
        Ok(())
    }

    pub(super) fn plug_cooldown(&self, id: i32, item: &str) -> u32 {
        let until = content::cooldown_named(item).and_then(|key| self.item_cooldowns.get(&(id, key)));
        until.map_or(0, |t| t.saturating_sub(self.tick) as u32)
    }

    pub(super) fn plug_shoot(&mut self, shooter: i32, shot: &pl::Shot) -> Result<i32, String> {
        let short = shot.kind.strip_prefix("minecraft:").unwrap_or(&shot.kind);
        let ty = mob::types::by_name(short).ok_or_else(|| crate::plugin::near::entity(&shot.kind))?;
        let class = pj::class(ty)
            .filter(|c| matches!(c, Class::Arrow | Class::Throwable | Class::Hurting))
            .ok_or_else(|| format!("{} is nothing to shoot or throw", shot.kind))?;
        let arrow = matches!(short, "arrow" | "spectral_arrow");
        let within = |v: f32, max: f32| (0.0..=max).contains(&v);
        if !within(shot.speed, MAX_SPEED) {
            return Err(format!("the speed must be 0 to {MAX_SPEED} blocks a tick"));
        }
        if !within(shot.spread, MAX_SPREAD) {
            return Err(format!("the spread must be 0 to {MAX_SPREAD}"));
        }
        if shot.damage.is_some_and(|d| !arrow || !within(d, 10_000.0)) {
            return Err("only an arrow does a damage of one's own, 0 to 10,000".into());
        }
        let to = shot.direction.map(|d| [d.x, d.y, d.z]);
        if to.is_some_and(|d| !d.iter().all(|v| v.is_finite()) || d.iter().map(|v| v * v).sum::<f64>().sqrt() < 1.0e-4) {
            return Err("the direction has no length".into());
        }
        let item = match &shot.item {
            Some(s) => game_stack(s)?,
            None => ItemStack::EMPTY,
        };
        if !self.plug_find(shooter) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        let from = match self.shooter(shooter) {
            Some(s) => s,
            None => {
                self.mobs.list.get(&shooter).filter(|m| m.t.has(mob::MobType::LIVING)).map(|m| Shooter::of_mob(m)).ok_or("only a player or a mob shoots")?
            }
        };
        let mut m = pj::from_shooter(ty, &from, item.clone(), None);
        match to {
            Some(d) => pj::shoot(&mut m, d, shot.speed, shot.spread),
            None => pj::shoot_from_rotation(&mut m, &from, from.pitch, from.yaw, 0.0, shot.speed, shot.spread),
        }
        if class == Class::Arrow && shot.critical {
            pj::set_crit(&mut m, true);
        }
        if let Some(p) = pj::proj_mut(&mut m) {
            match class {
                Class::Arrow => {
                    if let Some(d) = shot.damage.filter(|_| shot.speed > 0.0) {
                        // (Vanilla rounds speed times this up: a hair less, or 8 becomes 9.)
                        p.base_damage = (d as f64 - 1.0e-3).max(0.0) / shot.speed as f64;
                    }
                    p.pickup = if shot.pickup { Pickup::Allowed } else { Pickup::Disallowed };
                    if ty == mob::types_gen::id::TRIDENT && !item.is_empty() {
                        // A thrown trident is its own weapon.
                        p.weapon = Some(item);
                    }
                }
                // What it gains each tick is what the air takes: v = (v + a) x 0.95.
                Class::Hurting if p.acceleration > 0.0 => p.acceleration = shot.speed as f64 / 19.0,
                _ => {}
            }
        }
        Ok(self.add_mob(m))
    }
}
