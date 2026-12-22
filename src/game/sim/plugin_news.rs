//! Things that happen and that plugins hear of or may stop (plugin API 0.44): beds, teleports,
//! hotbar slots, levels, hunger, crafting, enchanting, trading, advancements, containers,
//! taming, breeding, riding, mobs' targets and the weather.
//!
//! What a plugin may stop is asked at once. What it only hears of is kept (`News`) and told
//! in order when the plugins have their turn in the tick, so no plugin runs in the middle
//! of, say, a crafting click or a fight; it finds the world as it is by then.

use super::plugins::{api_dim, api_pos, api_stack};
use super::*;
use crate::game::menu::{MenuKind, Store};
use crate::plugin::{self as pl, Ev, News, Weather};
use crate::world::dim::Dim;

/// How long a mob that was told to leave someone alone does not ask about them again.
const LEFT_ALONE: u64 = 100;

impl Sim {
    /// Plugins hear what happened since their last turn.
    pub(super) fn plugin_news(&mut self) {
        for news in std::mem::take(&mut self.plugins.news) {
            if news.player().is_some_and(|p| !self.players.all_ids().any(|&id| id == p)) {
                continue;
            }
            let young = match &news {
                News::Breed { child: Some(id), .. } if self.plug_find(*id) => self.api_entity(*id),
                _ => None,
            };
            self.with_plugins(|rt, h| match &news {
                News::Wake(p, bed) => rt.on_wake(h, p, *bed),
                News::HoldSlot(p, slot, was) => rt.on_hold_slot(h, p, *slot, *was),
                News::Level(p, level, was) => rt.on_level_change(h, p, *level, *was),
                News::Craft(p, item, recipe) => rt.on_craft(h, p, item, recipe),
                News::Enchant(p, item, levels) => rt.on_enchant(h, p, item, *levels),
                News::Trade(p, trader, item) => rt.on_trade(h, p, trader, item),
                News::Advancement(p, id, title) => rt.on_advancement(h, p, id, title.as_deref()),
                News::Close(p, screen, block, entity) => rt.on_close_container(h, p, screen, *block, *entity),
                News::Tame(p, entity) => rt.on_tame(h, p, entity),
                News::Breed { by, parent, other, .. } => rt.on_breed(h, by.as_ref(), parent, other, young.as_ref()),
                News::Dismount(rider, vehicle) => rt.on_dismount(h, rider, vehicle.as_ref()),
            });
        }
    }

    // ---------- beds ----------

    /// A player lies down in the bed at `bed`: false when a plugin keeps them up.
    pub(super) fn plugin_sleep(&mut self, id: i32, bed: [i32; 3]) -> bool {
        if !self.plugins.wants(Ev::Sleep) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let at = api_pos(bed, self.dim());
        self.with_plugins(|rt, h| rt.on_sleep(h, &p, at)).unwrap_or(true)
    }

    pub(super) fn plugin_wake(&mut self, id: i32, bed: [i32; 3]) {
        if self.plugins.subscribed(Ev::Wake)
            && let Some(p) = self.api_player(id)
        {
            let at = api_pos(bed, self.dim());
            self.plugins.news.push(News::Wake(p, at));
        }
    }

    // ---------- what players do ----------

    /// A player is about to be teleported: false when a plugin keeps them where they are.
    /// The level they are in is the active one, before and after.
    pub(in crate::game::sim) fn plugin_teleport(&mut self, id: i32, dim: Dim, to: [f64; 3], cause: pl::TeleportCause) -> bool {
        if !self.plugins.wants(Ev::Teleport) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let to = pl::Location { dimension: api_dim(dim), x: to[0], y: to[1], z: to[2], ..p.location };
        self.with_plugins(|rt, h| rt.on_teleport(h, &p, to, cause)).unwrap_or(true) && self.players.contains_key(&id)
    }

    /// A player's hand is at another hotbar slot than before (`was`).
    pub(super) fn plugin_hold_slot(&mut self, id: i32, was: usize) {
        if !self.plugins.subscribed(Ev::HoldSlot) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let slot = p.inv.selected;
        if slot != was
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::HoldSlot(p, slot as u32, was as u32));
        }
    }

    /// A player's level is not what plugins last heard (`was`).
    pub(super) fn plugin_level(&mut self, id: i32, level: i32, was: i32) {
        if self.plugins.subscribed(Ev::LevelChange)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::Level(p, level.max(0) as u32, was.max(0) as u32));
        }
    }

    /// A player with no saturation left is about to lose a point of food: false when a
    /// plugin will not have it.
    pub(super) fn plugin_hunger(&mut self, id: i32) -> bool {
        if !self.plugins.wants(Ev::Hunger) {
            return true;
        }
        let due = |p: &Player| p.survival_like() && p.exhaustion > 4.0 && p.saturation <= 0.0 && p.food > 0;
        let Some(food) = self.players.get(&id).filter(|p| due(p)).map(|p| p.food as u32 - 1) else { return true };
        let Some(p) = self.api_player(id) else { return true };
        self.with_plugins(|rt, h| rt.on_hunger(h, &p, food)).unwrap_or(true)
    }

    pub(super) fn plugin_craft(&mut self, id: i32, item: &ItemStack, recipe: &str) {
        if self.plugins.subscribed(Ev::Craft)
            && let (Some(p), Some(item)) = (self.api_player(id), api_stack(item))
        {
            self.plugins.news.push(News::Craft(p, item, recipe.to_string()));
        }
    }

    pub(super) fn plugin_enchant(&mut self, id: i32, item: &ItemStack, levels: i32) {
        if self.plugins.subscribed(Ev::Enchant)
            && let (Some(p), Some(item)) = (self.api_player(id), api_stack(item))
        {
            self.plugins.news.push(News::Enchant(p, item, levels.max(0) as u32));
        }
    }

    pub(super) fn plugin_trade(&mut self, id: i32, trader: i32, item: &ItemStack) {
        if self.plugins.subscribed(Ev::Trade)
            && let (Some(p), Some(trader), Some(item)) = (self.api_player(id), self.api_entity(trader), api_stack(item))
        {
            self.plugins.news.push(News::Trade(p, trader, item));
        }
    }

    pub(in crate::game::sim) fn plugin_advancement(&mut self, id: i32, advancement: &str, title: Option<String>) {
        if self.plugins.subscribed(Ev::Advancement)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(News::Advancement(p, advancement.to_string(), title));
        }
    }

    // ---------- containers ----------

    /// A player is about to look into a block or an entity: false when a plugin keeps it
    /// shut (or they are gone after it had its say).
    pub(super) fn plugin_open(&mut self, id: i32, kind: MenuKind, block: Option<[i32; 3]>, entity: Option<i32>) -> bool {
        if !self.plugins.wants(Ev::OpenContainer) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let at = block.map(|b| api_pos(b, self.dim()));
        self.with_plugins(|rt, h| rt.on_open_container(h, &p, kind.name(), at, entity)).unwrap_or(true) && self.players.contains_key(&id)
    }

    /// What a player's screen shows, for `plugin_closed` once it is closed. None for what
    /// is no container, and for a plugin's own menu (which has an event of its own).
    pub(super) fn plugin_screen(&self, id: i32) -> Option<(MenuKind, Option<[i32; 3]>, Option<i32>)> {
        if !self.plugins.subscribed(Ev::CloseContainer) || self.plugin_menu(id).is_some() {
            return None;
        }
        let m = &self.players.get(&id)?.menu;
        let entity = m.sources.iter().find_map(|s| if let Store::Entity(e) | Store::Mount(e) = s { Some(*e) } else { None });
        (m.kind != MenuKind::Inventory).then(|| (m.kind, m.block, entity.or_else(|| self.trading_with(id))))
    }

    pub(super) fn plugin_closed(&mut self, id: i32, screen: (MenuKind, Option<[i32; 3]>, Option<i32>)) {
        if let Some(p) = self.api_player(id) {
            let at = screen.1.map(|b| api_pos(b, self.dim()));
            self.plugins.news.push(News::Close(p, screen.0.name(), at, screen.2));
        }
    }

    // ---------- animals and riding ----------

    pub(in crate::game::sim) fn plugin_tame(&mut self, id: i32, animal: i32) {
        if self.plugins.subscribed(Ev::Tame)
            && let (Some(p), Some(animal)) = (self.api_player(id), self.api_entity(animal))
        {
            self.plugins.news.push(News::Tame(p, animal));
        }
    }

    pub(super) fn plugin_breed(&mut self, by: Option<i32>, parent: i32, other: i32, child: Option<i32>) {
        if self.plugins.subscribed(Ev::Breed)
            && let (Some(parent), Some(other)) = (self.api_entity(parent), self.api_entity(other))
        {
            let by = by.and_then(|id| self.api_player(id));
            self.plugins.news.push(News::Breed { by, parent, other, child });
        }
    }

    /// Someone is about to sit down on something: false when a plugin says no, or when it
    /// took one of the two away.
    pub(super) fn plugin_mount(&mut self, rider: i32, vehicle: i32) -> bool {
        if !self.plugins.wants(Ev::Mount) {
            return true;
        }
        let (Some(r), Some(v)) = (self.api_entity(rider), self.api_entity(vehicle)) else { return true };
        if !self.with_plugins(|rt, h| rt.on_mount(h, &r, &v)).unwrap_or(true) {
            return false;
        }
        let here = |id: i32| self.players.contains_key(&id) || self.entities.contains_key(&id) || self.mobs.list.get(&id).is_some_and(|m| !m.removed);
        here(rider) && here(vehicle) && self.vehicle_of(rider) != Some(vehicle)
    }

    pub(super) fn plugin_dismount(&mut self, rider: i32, vehicle: i32) {
        if self.plugins.subscribed(Ev::Dismount)
            && let Some(r) = self.api_entity(rider)
        {
            let v = self.api_entity(vehicle);
            self.plugins.news.push(News::Dismount(r, v));
        }
    }

    /// After this level's mobs had their turn: plugins hear whom each goes after now, and
    /// may call it off.
    pub(super) fn plugin_targets(&mut self) {
        if !self.plugins.wants(Ev::Target) {
            return self.plugins.targets.clear();
        }
        let (dim, now) = (self.dim(), self.tick);
        let known = std::mem::take(&mut self.plugins.targets);
        // Other levels' mobs stay as they are.
        let (mine, mut next): (std::collections::BTreeMap<_, _>, std::collections::BTreeMap<_, _>) = known.into_iter().partition(|((d, _), _)| *d == dim);
        let after: Vec<(i32, i32)> = self.mobs.list.values().filter(|m| !m.removed && !m.dead).filter_map(|m| Some((m.id, m.target?))).collect();
        for (id, target) in after {
            let before = mine.get(&(dim, id)).copied();
            let hunt = match before {
                // It was told to leave them alone and goes after them again.
                Some(pl::Hunt { target: t, until: Some(until) }) if t == target && now < until => pl::Hunt { target, until: Some(until) },
                Some(pl::Hunt { target: t, until: None }) if t == target => pl::Hunt { target, until: None },
                _ => {
                    let (Some(m), Some(t)) = (self.api_entity(id), self.api_entity(target)) else { continue };
                    let go = self.with_plugins(|rt, h| rt.on_target(h, &m, &t)).unwrap_or(true);
                    pl::Hunt { target, until: (!go).then_some(now + LEFT_ALONE) }
                }
            };
            if hunt.until.is_some() {
                self.with_mob(id, |m, cx| crate::game::mob::errand::set_target(m, cx, None));
            }
            next.insert((dim, id), hunt);
        }
        // Whoever is to be left alone stays so while the mob looks elsewhere.
        for (key, hunt) in mine {
            if hunt.until.is_some_and(|u| now < u) && !next.contains_key(&key) && self.mobs.list.contains_key(&key.1) {
                next.insert(key, hunt);
            }
        }
        self.plugins.targets = next;
    }

    // ---------- weather ----------

    /// The weather is another than it `was` a moment ago: when a plugin will not have that,
    /// it is as it was, and turns some other time.
    pub(super) fn plugin_weather(&mut self, was: crate::game::time::Weather) {
        let kind = |w: &crate::game::time::Weather| match (w.raining, w.thundering) {
            (true, true) => Weather::Thunder,
            (true, false) => Weather::Rain,
            _ => Weather::Clear,
        };
        let now = kind(&self.time.weather);
        if now == kind(&was) || !self.plugins.wants(Ev::WeatherChange) {
            return;
        }
        if !self.with_plugins(|rt, h| rt.on_weather_change(h, now)).unwrap_or(true) {
            self.time.keep_weather(was);
        }
    }
}
