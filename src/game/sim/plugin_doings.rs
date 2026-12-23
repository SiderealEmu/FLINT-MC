//! What players do with their bodies, for plugins (plugin API 0.63): jumping, sprinting, flying,
//! gliding, armour put on and worn out, effects, healing, experience and shots. As in
//! `plugin_news.rs`, what a plugin may stop is asked at once, and what it only hears of waits for
//! the plugins' turn in the tick.

use super::plugins::{api_effect, api_stack};
use super::*;
use crate::game::effect::{self, Effect};
use crate::game::mob::projectile::proj;
use crate::plugin::{self as pl, Ev, HealCause, News};

/// In the order of `Player::equipment` and `Event::ItemBroke`.
const SLOTS: [pl::EquipmentSlot; 6] = [
    pl::EquipmentSlot::MainHand,
    pl::EquipmentSlot::OffHand,
    pl::EquipmentSlot::Feet,
    pl::EquipmentSlot::Legs,
    pl::EquipmentSlot::Chest,
    pl::EquipmentSlot::Head,
];

/// Whether one is another item than the other: how many there are and how worn they are does
/// not count.
fn other(a: &ItemStack, b: &ItemStack) -> bool {
    let plain = |s: &ItemStack| {
        let mut s = s.with_count(1);
        s.set_damage(0);
        s
    };
    a.id != b.id || (a != b && plain(a) != plain(b))
}

impl Sim {
    // ---------- moving ----------

    pub(super) fn plugin_jump(&mut self, id: i32) {
        if self.plugins.subscribed(Ev::Jump)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::Jump(p));
        }
    }

    pub(super) fn plugin_sprint(&mut self, id: i32, on: bool) {
        if self.plugins.subscribed(Ev::ToggleSprint)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::Sprint(p, on));
        }
    }

    /// A player's client says that they fly now, or do not any more.
    pub(super) fn player_flies(&mut self, id: i32, on: bool) {
        // `handlePlayerAbilities`: only when the abilities allow flying.
        let Some(p) = self.players.get(&id) else { return };
        let on = on && p.may_fly();
        if on != p.flying && !self.plugin_flight(id, on) {
            if let Some(p) = self.players.get(&id) {
                p.send_flight();
            }
        } else if let Some(p) = self.players.get_mut(&id) {
            p.flying = on;
        }
    }

    fn plugin_flight(&mut self, id: i32, on: bool) -> bool {
        if !self.plugins.wants(Ev::ToggleFlight) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        self.with_plugins(|rt, h| rt.on_toggle_flight(h, &p, on)).unwrap_or(true)
    }

    /// A player is about to glide: false when a plugin keeps them from it.
    pub(super) fn plugin_glide(&mut self, id: i32) -> bool {
        if !self.plugins.wants(Ev::ToggleGlide) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        self.with_plugins(|rt, h| rt.on_toggle_glide(h, &p, true)).unwrap_or(true)
    }

    pub(super) fn plugin_glided(&mut self, id: i32) {
        if self.plugins.subscribed(Ev::ToggleGlide)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::Landed(p));
        }
    }

    // ---------- what they wear ----------

    /// Before `Player::dress`: the armour and the off hand that are others than a tick ago.
    pub(super) fn plugin_wears(&mut self, id: i32) {
        if !self.plugins.subscribed(Ev::Wear) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let now = p.equipment();
        let changed: Vec<_> = (1..6).filter(|&i| other(&now[i], &p.worn[i])).map(|i| (SLOTS[i], api_stack(&now[i]), api_stack(&p.worn[i]))).collect();
        for (slot, item, was) in changed {
            if let Some(p) = self.api_player(id) {
                self.plugins.news.push(News::Wear(p, slot, item, was));
            }
        }
    }

    /// Something in a hand or an armour slot (as `Event::ItemBroke` counts them) is worn out.
    pub(super) fn plugin_broke(&mut self, id: i32, slot: u8, item: &ItemStack) {
        let (told, worn) = (self.plugins.subscribed(Ev::ItemBreak), slot != 0 && self.plugins.subscribed(Ev::Wear));
        if !told && !worn {
            return;
        }
        let (Some(p), Some(item), Some(&slot)) = (self.api_player(id), api_stack(item), SLOTS.get(slot as usize)) else { return };
        if told {
            self.plugins.news.push(News::ItemBreak(p.clone(), item.clone()));
        }
        if worn {
            self.plugins.news.push(News::Wear(p, slot, None, Some(item)));
        }
    }

    // ---------- effects and healing ----------

    /// A player is about to get an effect: false when a plugin will not have it. One they have
    /// as strong already is not asked about.
    pub(super) fn plugin_effect(&mut self, id: i32, new: &Effect, source: Option<i32>) -> bool {
        if !self.plugins.wants(Ev::Effect) {
            return true;
        }
        if self.players.get(&id).is_none_or(|p| p.dead || p.effects.iter().any(|e| e.id == new.id && e.amplifier >= new.amplifier)) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let effect = api_effect(new);
        self.with_plugins(|rt, h| rt.on_effect(h, &p, &effect, source)).unwrap_or(true) && self.players.contains_key(&id)
    }

    pub(super) fn plugin_effect_end(&mut self, id: i32, which: u8) {
        if self.plugins.subscribed(Ev::EffectEnd)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::EffectEnd(p, format!("minecraft:{}", effect::name(which))));
        }
    }

    /// How much health a player gets back, after plugins had their say.
    fn plugin_heal(&mut self, id: i32, amount: f32, cause: HealCause) -> f32 {
        if amount <= 0.0 || !self.plugins.wants(Ev::Heal) || self.players.get(&id).is_none_or(|p| p.health >= p.max_health()) {
            return amount;
        }
        let Some(p) = self.api_player(id) else { return amount };
        self.with_plugins(|rt, h| rt.on_heal(h, &p, amount, cause)).unwrap_or(Some(amount)).unwrap_or(0.0)
    }

    /// `LivingEntity.heal`, which does nothing for the dead. True when they got some.
    pub(super) fn heal_player(&mut self, id: i32, amount: f32, cause: HealCause) -> bool {
        if self.players.get(&id).is_none_or(|p| p.dead || p.health <= 0.0) {
            return false;
        }
        let amount = self.plugin_heal(id, amount, cause);
        // (They may be gone or dead by the plugin's hand.)
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.dead && p.health > 0.0) else { return false };
        p.health = (p.health + amount.max(0.0)).min(p.max_health());
        p.health_dirty = true;
        amount > 0.0
    }

    // ---------- experience ----------

    /// Players took orbs worth this much: they get it, or what plugins make of it.
    pub(super) fn plugin_experience(&mut self, gained: Vec<(i32, i32)>) {
        for (id, points) in gained {
            let mut points = points;
            if let Some(p) = self.api_player(id) {
                points = self.with_plugins(|rt, h| rt.on_experience(h, &p, points as u32)).map_or(points, |n| n.min(i32::MAX as u32) as i32);
            }
            if let Some(p) = self.players.get_mut(&id).filter(|p| points > 0 && !p.dead) {
                p.give_xp(points);
            }
        }
    }

    // ---------- shots ----------

    /// Somebody shot or threw this, which is in the world now: gone again when a plugin will not
    /// have it.
    pub(super) fn plugin_launch(&mut self, id: i32) {
        if !self.plugins.wants(Ev::Launch) {
            return;
        }
        let Some(by) = self.mobs.list.get(&id).filter(|m| !m.removed).and_then(|m| proj(m)).map(|p| p.owner_id).filter(|&o| o != 0) else { return };
        let (Some(shot), Some(by)) = (self.api_entity(id), self.api_entity(by)) else { return };
        if !self.with_plugins(|rt, h| rt.on_launch(h, &shot, &by)).unwrap_or(true)
            && let Some(m) = self.mobs.list.get_mut(&id)
        {
            m.removed = true;
        }
    }
}
