//! Things that happen and that plugins hear of or may stop (plugin API 0.44): beds, teleports,
//! hotbar slots, levels, hunger, crafting, enchanting, trading, advancements, containers,
//! taming, breeding, riding, pressure plates, mobs' targets and the weather.
//!
//! What a plugin may stop is asked at once. What it only hears of is kept (`News`) and told
//! in order when the plugins have their turn in the tick, so no plugin runs in the middle
//! of, say, a crafting click or a fight; it finds the world as it is by then.

use super::plugins::{api_dim, api_pos, api_stack, state_string};
use super::projectile::{Target, clip_aabb, contains};
use super::redstone::By;
use super::*;
use crate::game::menu::{MenuKind, Store};
use crate::game::mob::errand::{self, Hunt};
use crate::game::mob::motion::view_vector;
use crate::plugin::player_moves::Playing;
use crate::plugin::{self as pl, Ev, News, Picked, Weather, mods};
use crate::world::dim::Dim;

/// How long a mob that was told to leave someone alone does not ask about them again.
const LEFT_ALONE: u64 = 100;

/// How long a pressure plate that was kept up does not ask about the same one again.
const KEPT_UP: u64 = 20;

impl Sim {
    /// Plugins hear what happened since their last turn.
    pub(super) fn plugin_news(&mut self) {
        self.ask_late_results();
        for news in std::mem::take(&mut self.plugins.news) {
            if news.player().is_some_and(|p| !self.players.all_ids().any(|&id| id == p)) {
                continue;
            }
            if let News::Redstone { dim, pos, was } = news {
                self.plugin_redstone_told(dim, pos, was);
                continue;
            }
            let young = match &news {
                News::Breed { child: Some(id), .. } if self.plug_find(*id) => self.api_entity(*id),
                _ => None,
            };
            self.with_plugins(|rt, h| match &news {
                News::Wake(p, bed) => rt.on_wake(h, p, *bed),
                News::HoldSlot(p, slot, was) => rt.on_hold_slot(h, p, *slot, *was),
                News::Blow(p, swing) => rt.on_blow(h, p, swing),
                News::Level(p, level, was) => rt.on_level_change(h, p, *level, *was),
                News::Craft(p, item, recipe) => rt.on_craft(h, p, item, recipe),
                News::Enchant(p, item, levels) => rt.on_enchant(h, p, item, *levels),
                News::Make(pos, block, used, made) => rt.on_make(h, *pos, block, used, made),
                News::Trade(p, trader, item) => rt.on_trade(h, p, trader, item),
                News::Advancement(p, id, title) => rt.on_advancement(h, p, id, title.as_deref()),
                News::Close(p, screen, block, entity) => rt.on_close_container(h, p, screen, *block, *entity),
                News::Tame(p, entity) => rt.on_tame(h, p, entity),
                News::Breed { by, parent, other, .. } => rt.on_breed(h, by.as_ref(), parent, other, young.as_ref()),
                News::Dismount(rider, vehicle) => rt.on_dismount(h, rider, vehicle.as_ref()),
                News::Jump(p) => rt.on_jump(h, p),
                News::Sprint(p, on) => rt.on_toggle_sprint(h, p, *on),
                News::GetUp(p, pose) => rt.on_get_up(h, p, *pose),
                News::Landed(p) => _ = rt.on_toggle_glide(h, p, false),
                News::Wear(p, slot, item, was) => rt.on_wear(h, p, *slot, item.as_ref(), was.as_ref()),
                News::ItemBreak(p, item) => rt.on_item_break(h, p, item),
                News::EffectEnd(p, effect) => rt.on_effect_end(h, p, effect),
                News::Ban(ban, lifted) => rt.on_ban(h, ban, *lifted),
                News::Allow(who, allowed) => rt.on_allow(h, who, *allowed),
                News::Operator(who, was) => rt.on_operator(h, who, *was),
                News::Raid(raid, step) => _ = rt.on_raid(h, raid, *step, None),
                News::Offer(p, plugin, number, offer) => rt.on_offer_taken(h, plugin, p, *number, *offer),
                News::Skin(p, plugin, skin, problem) => rt.on_skin(h, plugin, p, skin, problem.as_deref()),
                News::Menu(p, plugin, number, slots) => rt.on_menu_change(h, plugin, p, *number, slots),
                News::Redstone { .. } => {}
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

    /// The bed or the anchor at `at` is about to be where a player comes back: false when a plugin
    /// will not have that.
    pub(super) fn plugin_set_spawn(&mut self, id: i32, at: [i32; 3]) -> bool {
        if !self.plugins.wants(Ev::SetSpawn) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let at = api_pos(at, self.dim());
        self.with_plugins(|rt, h| rt.on_set_spawn(h, &p, at)).unwrap_or(true) && self.players.contains_key(&id)
    }

    /// This level's morning is about to come because enough of its players slept: false when a
    /// plugin has the night go on, or did a moment ago.
    pub(super) fn plugin_night_skip(&mut self) -> bool {
        if !self.plugins.wants(Ev::NightSkip) {
            return true;
        }
        let (now, d) = (self.worlds.overworld.game_time(), self.dim());
        if self.plugins.long_nights.get(&d).is_some_and(|&until| now < until) {
            return false;
        }
        let mut sleepers: Vec<i32> = self.players.values().filter(|p| p.sleep.bed.is_some()).map(|p| p.snap.id).collect();
        sleepers.sort_unstable();
        let sleepers: Vec<_> = sleepers.into_iter().filter_map(|id| self.api_player(id)).collect();
        let over = self.with_plugins(|rt, h| rt.on_night_skip(h, api_dim(d), &sleepers)).unwrap_or(true);
        match over {
            true => drop(self.plugins.long_nights.remove(&d)),
            false => drop(self.plugins.long_nights.insert(d, now + LEFT_ALONE)),
        }
        over
    }

    // ---------- the item of what one points at ----------

    /// A player wants the item of something: false when a plugin says no, or when they are gone.
    pub(super) fn plugin_pick(&mut self, id: i32, data: bool, what: impl FnOnce(&Sim) -> Option<Picked>) -> bool {
        if !self.plugins.wants(Ev::PickItem) {
            return true;
        }
        let (Some(p), Some(what)) = (self.api_player(id), what(self)) else { return true };
        self.with_plugins(|rt, h| rt.on_pick_item(h, &p, &what, data)).unwrap_or(true) && self.players.contains_key(&id)
    }

    // ---------- swings at nothing ----------

    /// A player hits something (a block, an entity, a structure): the swing its client tells of
    /// next goes with that.
    pub(super) fn plugin_struck(&mut self, id: i32) {
        let now = self.tick;
        if let Some(p) = self.players.get_mut(&id) {
            p.struck = Some(now);
        }
    }

    /// A player swings, with this much of the recharge done. Plugins hear of it when it is at
    /// nothing.
    pub(super) fn plugin_swing(&mut self, id: i32, charge: f32) {
        if !self.plugins.wants(Ev::Swing) && !self.plugins.subscribed(Ev::Blow) {
            return;
        }
        let now = self.tick;
        let Some(p) = self.players.get(&id).filter(|p| !p.dead && p.gamemode != 3) else { return };
        let just = |t: Option<u64>, ago: u64| t.is_some_and(|t| now - t <= ago);
        // The swing may come in the tick after the hit it belongs to. (A client does not say that it
        // stops digging at what breaks at once.)
        let at_mirage = p.at_mirage.is_some_and(|(since, takes_time)| takes_time || now - since <= 1);
        if just(p.struck, 1) || just(p.missed, 0) || p.dig.is_some() || at_mirage || !self.swings_at_nothing(p) {
            return;
        }
        let item = api_stack(p.inv.held());
        let Some(player) = self.api_player(id) else { return };
        if let Some(p) = self.players.get_mut(&id) {
            p.missed = Some(now);
        }
        self.plugin_blow(id, None, charge);
        if self.plugins.wants(Ev::Swing) {
            self.with_plugins(|rt, h| rt.on_swing(h, &player, item.as_ref()));
        }
    }

    /// Whether nothing a player could hit is on the line they look along. A Bedrock client has
    /// looked for itself; a Java client swings on while it digs, also in the moment between
    /// two blocks, and at blocks it may not break in adventure mode.
    fn swings_at_nothing(&self, p: &Player) -> bool {
        let from = p.eye();
        let look = view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let to = |far: f64| -> [f64; 3] { std::array::from_fn(|a| from[a] + look[a] * far) };
        let end = to(p.block_reach());
        if self.structure_on_line(from, end, |_| true).is_some() {
            return false;
        }
        if p.snap.edition == Edition::Bedrock {
            return true;
        }
        let (id, reach) = (p.snap.id, to(p.entity_reach()));
        let area = Aabb { min: std::array::from_fn(|a| from[a].min(reach[a])), max: std::array::from_fn(|a| from[a].max(reach[a])) };
        let hit = |t: &Target| t.id != id && p.vehicle != Some(t.id) && (contains(&t.bb, from) || clip_aabb(&t.bb, from, reach).is_some());
        self.first_on_line(from, end, true, false, false, None).is_none() && !self.targets_in(&area).iter().any(hit)
    }

    // ---------- machines ----------

    /// A machine used up some items and made others of them.
    pub(super) fn plugin_made(&mut self, pos: [i32; 3], what: impl FnOnce() -> (Vec<ItemStack>, Vec<ItemStack>)) {
        if !self.plugins.subscribed(Ev::Make) {
            return;
        }
        let (used, made) = what();
        let list = |items: Vec<ItemStack>| items.iter().filter_map(api_stack).collect();
        let (at, block) = (api_pos(pos, self.dim()), state_string(self.bs(pos)));
        self.plugins.news.push(News::Make(at, block, list(used), list(made)));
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

    /// A plugin pushes a player who glides, with a rocket that nobody has to have.
    pub(super) fn plug_boost_glide(&mut self, id: i32, rocket: Option<&pl::ItemStack>) -> Result<i32, String> {
        let p = self.players.get(&id).ok_or(pl::fails::NO_PLAYER)?;
        if !p.fall_flying {
            return Err("that player does not glide".into());
        }
        let is_rocket = |s: &ItemStack| !s.is_empty() && s.info().name == "firework_rocket";
        let stack = match rocket {
            Some(_) => Some(super::plugins::slot_stack(rocket)?).filter(is_rocket).ok_or("that is no firework rocket")?,
            None => ItemStack::new(crate::data::items::item_id("firework_rocket").unwrap_or(0), 1),
        };
        self.rocket_behind(id, &stack).ok_or_else(|| "that player is not in the world now".into())
    }

    /// A plugin turns a player to another slot of their hotbar.
    pub(super) fn plug_hold_slot(&mut self, id: i32, slot: u32) -> Result<(), String> {
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        if slot > 8 {
            return Err(format!("the hotbar has slots 0 to 8, not {slot}"));
        }
        let was = std::mem::replace(&mut p.inv.selected, slot as usize);
        if was == slot as usize {
            return Ok(());
        }
        p.send(Event::SelectSlot(slot as u8));
        if p.using.as_ref().is_some_and(|u| u.hand == 0) {
            p.using = None;
            self.broadcast(Event::Using { id, hand: None });
        }
        self.plugin_hold_slot(id, was);
        Ok(())
    }

    /// A mod in a player's game says something: which channels it listens to, or something for
    /// the plugins that opened this one.
    pub(super) fn from_mod(&mut self, id: i32, channel: String, data: Vec<u8>) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if let Some(now) = mods::listens(&p.mod_channels, &channel, &data) {
            p.mod_channels = now;
            return;
        }
        let Some(player) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_mod_message(h, &player, &channel, &data));
    }

    /// How far a player's weapon has recharged.
    pub(super) fn charge_of(&self, id: i32) -> f32 {
        self.players.get(&id).map_or(0.0, |p| crate::game::combat::charge(&self.s.combat, p.attack_ticker, p.attr(crate::game::attribute::ATTACK_SPEED)))
    }

    /// Have a player's body play one of the plugins' animations, or stop it.
    pub(super) fn play_move(&mut self, id: i32, name: Option<&str>) -> Result<(), String> {
        let play = match name {
            None => None,
            Some(name) => {
                let there = crate::plugin::content::get().and_then(|c| Some((c.move_named(name)?, c)));
                let (at, c) = there.ok_or_else(|| format!("there is no animation for players called {name}"))?;
                Some(Playing { play: at, until: c.moves()[at].ticks().map(|t| self.tick + t as u64), told: 0 })
            }
        };
        match play {
            Some(play) => _ = self.plugins.playing.insert(id, play),
            None if self.plugins.playing.remove(&id).is_none() => return Ok(()),
            None => {}
        }
        self.broadcast(Event::PlayerMove { id, play: play.map(|p| p.play) });
        Ok(())
    }

    /// Animations of players that are over.
    pub(super) fn plugin_moves_tick(&mut self) {
        let now = self.tick;
        self.end_moves(|until| until.is_some_and(|t| t <= now));
        self.moves_give_off();
    }

    /// End the animations of players which are `over` by the tick they go on until, and of those
    /// who left.
    pub(super) fn end_moves(&mut self, over: impl Fn(Option<u64>) -> bool) {
        let place = self.place();
        let ended: Vec<i32> =
            self.plugins.playing.iter().filter(|(id, p)| over(p.until) || self.players.get_near(id).is_none()).map(|(&id, _)| id).collect();
        ended.into_iter().for_each(|id| self.end_moves_of(id));
        if self.place() != place {
            self.go_back(place);
        }
    }

    /// A player's body does what the player does again. (Their level is the active one then.)
    pub(super) fn end_moves_of(&mut self, id: i32) {
        if self.plugins.playing.remove(&id).is_some() && self.players.get_near(&id).is_some() {
            self.enter_player(id);
            self.broadcast(Event::PlayerMove { id, play: None });
        }
    }

    /// Whom a player's blow is about to strike, and how far their weapon has recharged. None when
    /// nobody is to hear of it: a client may say that it hit what it cannot reach.
    pub(super) fn blow_at(&self, id: i32, target: i32) -> Option<(pl::Entity, f32)> {
        if !self.plugins.subscribed(Ev::Blow) {
            return None;
        }
        let (p, whom) = (self.players.get(&id)?, self.dragon_part(target).map_or(target, |d| d.0));
        // (Who lies dying is still there to click on.)
        let bb = self.target_of(target).map(|t| t.bb).or_else(|| self.entity_box_now(target))?;
        super::melee::in_entity_reach(p, &bb, &self.s.combat).then_some(())?;
        Some((self.api_entity(whom)?, self.charge_of(id)))
    }

    /// A player's blow, at `target` or at nothing, with this much of the recharge done.
    pub(super) fn plugin_blow(&mut self, id: i32, target: Option<pl::Entity>, charge: f32) {
        if !self.plugins.subscribed(Ev::Blow) || self.players.get(&id).is_none_or(|p| !p.alive() || p.gamemode == 3) {
            return;
        }
        if let Some(p) = self.api_player(id) {
            self.plugins.news.push(News::Blow(p, pl::Blow { target, charge }));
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

    /// Someone is about to press a pressure plate: false when a plugin keeps it up, or did a
    /// moment ago.
    pub(super) fn plugin_plate_press(&mut self, p: [i32; 3], state: u16, by: By) -> bool {
        if !self.plugins.wants(Ev::PlatePress) {
            return true;
        }
        let (id, living) = match by {
            By::Entity(id) => (id, self.players.contains_key(&id) || self.mobs.list.get(&id).is_some_and(|m| m.t.has(mob::MobType::LIVING))),
            By::Shot(m) => (m.id, false),
        };
        if !living && Self::only_beings_press(state) {
            // An item is on it together with whoever does press it, and they have their own turn.
            return false;
        }
        let now = self.worlds.overworld.game_time();
        let key = (self.dim(), p, id);
        if self.plugins.kept_up.get(&key).is_some_and(|&until| now < until) {
            return false;
        }
        let entity = match by {
            By::Entity(id) => self.api_entity(id),
            By::Shot(m) => Some(self.api_mob(m)),
        };
        let Some(entity) = entity else { return true };
        let (at, block) = (api_pos(p, self.dim()), registry().block_of(state).id());
        let goes = self.with_plugins(|rt, h| rt.on_plate_press(h, at, &block, &entity)).unwrap_or(true);
        if !goes {
            self.plugins.kept_up.retain(|_, until| now < *until);
            self.plugins.kept_up.insert(key, now + KEPT_UP);
        }
        // (It may be another block by now, or pressed already.)
        goes && self.bs(p) == state
    }

    /// After this level's mobs had their turn: plugins hear whom each goes after now, and
    /// may call it off (`errand::waits` keeps a mob from hitting anybody before that).
    pub(super) fn plugin_targets(&mut self) {
        if !self.plugins.wants(Ev::Target) {
            return;
        }
        let now = self.world.game_time();
        let (mut found, mut over) = (Vec::new(), Vec::new());
        // Only looked at: whoever is lent out to be changed is told of anew (`moblist.rs`).
        for (_, m) in self.mobs.list.busy().filter(|(_, m)| !m.removed && !m.dead) {
            match (errand::goes_after(m), m.hunt) {
                // Whoever is to be left alone stays so while the mob looks elsewhere.
                (None, Some(h)) if h.until.is_none_or(|u| now >= u) => over.push(m.id),
                (Some(t), Some(h)) if h.on(t) => {}
                (Some(t), h) => found.push((m.id, t, h.is_some_and(|h| h.off(t, now)))),
                _ => {}
            }
        }
        for id in over {
            if let Some(m) = self.mobs.list.secretly_one(id) {
                m.hunt = None;
            }
        }
        for (id, target, off) in found {
            let mut stays = !off;
            if !off {
                let (Some(m), Some(t)) = (self.api_entity(id), self.api_entity(target)) else { continue };
                stays = self.with_plugins(|rt, h| rt.on_target(h, &m, &t)).unwrap_or(true);
                if let Some(m) = self.mobs.list.get_mut(&id) {
                    m.hunt = Some(Hunt { target, until: (!stays).then_some(now + LEFT_ALONE) });
                }
            }
            if !stays {
                self.with_mob(id, |m, cx| errand::set_target(m, cx, None));
            }
        }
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
