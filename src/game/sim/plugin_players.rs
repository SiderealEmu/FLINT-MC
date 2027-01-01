//! What plugins do to a single player that the rest of the game has to respect: leave to
//! fly, being out of the others' sight, a time and weather of their own, screens over
//! another player's items or without a block, and the lines announced about them.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::time::{ClockNet, DAY, OVERWORLD, TimeSync, WeatherUpdate};
use crate::nbt::Tag;
use crate::plugin::deeds::Deed;
use crate::plugin::{self as pl, Announce, Ev, Queued};
use crate::text::Text;

/// A time of day only one player sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::game) enum OwnTime {
    /// The sun stands still here: at a time of the world's day, or from a day's length on, of that day.
    Fixed(i64),
    /// This many ticks ahead of the world's clock.
    Ahead(i64),
}

impl OwnTime {
    /// A clock that has no days, such as one of a plugin's.
    fn turn(self, c: &mut ClockNet) {
        match self {
            OwnTime::Fixed(ticks) => (c.total, c.partial, c.rate) = (ticks, 0.0, 0.0),
            OwnTime::Ahead(ticks) => c.total += ticks,
        }
    }

    /// The world's clocks as this player is told them.
    fn apply(self, mut t: TimeSync) -> TimeSync {
        for (_, c) in t.clocks.iter_mut().filter(|(i, _)| *i == OVERWORLD) {
            match self {
                // The day stays the world's unless one is said: the moon goes by it.
                OwnTime::Fixed(ticks) => {
                    c.total = if ticks < DAY { c.total - c.total.rem_euclid(DAY) + ticks } else { ticks };
                    (c.partial, c.rate) = (0.0, 0.0);
                }
                OwnTime::Ahead(ticks) => c.total += ticks,
            }
        }
        t
    }
}

/// Rain and thunder strengths of a weather.
pub(super) fn strengths(w: pl::Weather) -> (f32, f32) {
    match w {
        pl::Weather::Clear => (0.0, 0.0),
        pl::Weather::Rain => (1.0, 0.0),
        pl::Weather::Thunder => (1.0, 1.0),
    }
}

/// The player an event shows to the others (it would put a hidden one back on the
/// screen or on the player list).
pub(super) fn shows(ev: &Event) -> Option<i32> {
    match ev {
        Event::PlayerJoined(p) | Event::PlayerSkin { player: p, .. } => Some(p.id),
        Event::Cmd(c) => match &**c {
            CmdEvent::PlayerGameMode { id, .. } => Some(*id),
            _ => None,
        },
        _ => None,
    }
}

/// What only tells that somebody is at something: a sound, a crack, splinters.
fn gives_away(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Sound { .. }
            | Event::SoundFrom { .. }
            | Event::LevelSound { .. }
            | Event::PlayerSound { .. }
            | Event::PlayerBlockSound { .. }
            | Event::LevelEvent { .. }
            | Event::BedrockLevelEvent { .. }
            | Event::BedrockItemBreak { .. }
            | Event::BlockBroken { .. }
            | Event::BreakProgress { .. }
            | Event::Dug { .. }
    )
}

impl Sim {
    // ---------- flying ----------

    pub(super) fn plug_set_flight(&mut self, id: i32, f: pl::Flight) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.fly_allowed = f.allowed;
        p.fly_speed = f.speed;
        // A spectator has no feet to land on.
        p.flying = p.gamemode == 3 || (f.flying && p.may_fly());
        if p.flying {
            p.end_fall();
        }
        p.send_flight();
    }

    /// Hold a player where they are, or let them go. Their client moves them, so it is told that
    /// they walk, jump, swim and fly at no speed at all (`attribute::modifiers`), and goes on
    /// telling which keys are down.
    pub(super) fn plug_hold_still(&mut self, id: i32, still: bool) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.held_still != still) else { return };
        p.held_still = still;
        p.refresh_attrs();
        p.send_flight();
    }

    pub(super) fn plug_flight(&self, id: i32) -> Option<pl::Flight> {
        self.players.get(&id).map(|p| pl::Flight { allowed: p.fly_allowed, flying: p.is_flying(), speed: p.fly_speed })
    }

    // ---------- hiding ----------

    pub(super) fn plug_hide(&mut self, id: i32, hidden: Option<SeenBy>) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.hidden != hidden {
            p.hidden = hidden;
            self.refresh_sight();
        }
    }

    /// Leave a player's body out of what these others see (`track_players` does it).
    pub(super) fn plug_keep_out_of_view(&mut self, id: i32, of: Vec<String>) -> Result<(), String> {
        let mut uuids = of.iter().map(|u| Uuid::parse_str(u).map_err(|_| format!("{u} is not a UUID"))).collect::<Result<Vec<_>, _>>()?;
        uuids.sort_unstable();
        uuids.dedup();
        self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?.out_of_view_of = uuids;
        Ok(())
    }

    /// Who and what takes no notice of a player from now on.
    pub(super) fn plug_unnoticed(&mut self, id: i32, by: pl::Onlookers) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let was = std::mem::replace(&mut p.unnoticed_by, by);
        if was.contains(pl::Onlookers::SLEEPERS) != by.contains(pl::Onlookers::SLEEPERS) {
            self.in_ent_level(id, |s| s.update_sleeping_list());
        }
    }

    /// Whether the commands of `src` do not find a player: one its player may not see, and whom
    /// a plugin has hidden from commands too.
    pub(super) fn out_of_reach(&self, src: &super::commands::Source, of: i32) -> bool {
        src.entity.and_then(|id| self.players.get(&id)).is_some_and(|p| p.cannot_see.contains(&of))
            && self.players.get(&of).is_some_and(|p| p.unnoticed_by.contains(pl::Onlookers::COMMANDS))
    }

    /// Do what a player brings about: what others hear and see of it is not for those they are
    /// hidden from, if a plugin says so (`Onlookers::PLAYERS`).
    pub(super) fn doing<R>(&mut self, id: i32, f: impl FnOnce(&mut Sim) -> R) -> R {
        let quiet = self.players.get(&id).is_some_and(|p| p.hidden.is_some() && p.unnoticed_by.contains(pl::Onlookers::PLAYERS));
        let was = std::mem::replace(&mut self.doer, quiet.then_some(id));
        let noted = self.noted_as(super::history::By::Player(id), "");
        let r = f(self);
        self.noted_back(noted);
        self.doer = was;
        r
    }

    /// Whether `p` gets to know of what is going on right now (`doing`).
    pub(super) fn notices(&self, p: &Player, ev: &Event) -> bool {
        self.doer.is_none_or(|id| !p.cannot_see.contains(&id) || !gives_away(ev))
    }

    /// The hidden players someone may not see.
    pub(super) fn hidden_from(&self, id: i32, uuid: Uuid, name: &str) -> Vec<i32> {
        let mut out: Vec<i32> = self
            .players
            .all()
            .filter(|p| p.snap.id != id)
            .filter(|p| match &p.hidden {
                None => false,
                Some(SeenBy::Nobody) => true,
                Some(SeenBy::Holders(node)) => !self.plugins.perms.has(uuid, self.cmd.admin.level(uuid, name), node),
                Some(SeenBy::Only(who)) => !who.contains(&uuid),
            })
            .map(|p| p.snap.id)
            .collect();
        out.sort_unstable();
        out
    }

    /// Work out again who may see whom, and change the player lists where that changed (the
    /// bodies follow: `track_players`).
    pub(super) fn refresh_sight(&mut self) {
        let now: Vec<(i32, Vec<i32>)> = self.players.all().map(|p| (p.snap.id, self.hidden_from(p.snap.id, p.snap.uuid, &p.snap.name))).filter(|(id, now)| self.players[id].cannot_see != *now).collect();
        let mut changed = Vec::new();
        for (id, now) in now {
            let was = self.players.get_mut(&id).map(|p| std::mem::replace(&mut p.cannot_see, now.clone())).unwrap_or_default();
            changed.extend(now.iter().filter(|o| !was.contains(o)).chain(was.iter().filter(|o| !now.contains(o))));
            let v = &self.players[&id];
            for o in now.iter().filter(|o| !was.contains(o)).filter_map(|o| self.players.get(o)) {
                v.send(Event::PlayerLeft { id: o.snap.id, uuid: o.snap.uuid });
            }
            for o in was.iter().filter(|o| !now.contains(o)).filter_map(|o| self.players.get(o)) {
                v.send(Event::PlayerJoined(o.snap.clone()));
            }
        }
        for id in changed {
            self.waypoint_sight_changed(id);
        }
    }

    /// Permissions change while people play (a command, an operator made or unmade): once a
    /// second the hidden players are looked at again.
    pub(super) fn tick_sight(&mut self) {
        if self.tick % 20 == 0 && self.players.all().any(|p| p.hidden.is_some()) {
            self.refresh_sight();
        }
    }

    // ---------- a time and weather of one's own ----------

    /// The clocks as player `p` is told them.
    pub(super) fn time_for(p: &Player, mut t: TimeSync) -> TimeSync {
        for (clock, own) in &p.own_clocks {
            for (_, c) in t.clocks.iter_mut().filter(|(i, _)| i == clock) {
                own.turn(c);
            }
        }
        match p.own_time {
            Some(own) => own.apply(t),
            None => t,
        }
    }

    /// Rain and thunder for a player who arrives in a world, if it rains for them.
    pub(super) fn weather_for(&self, p: &Player) -> Option<(f32, f32)> {
        match p.own_weather {
            Some(w) => Some(w).filter(|w| w.0 > 0.0),
            None if p.sky.is_some() => p.sky.filter(|w| w.0 > 0.0),
            None => self.join_weather(),
        }
    }

    pub(super) fn plug_player_time(&mut self, id: i32, time: Option<pl::PlayerTime>) {
        let Some(dim) = self.players.get(&id).map(|p| p.snap.dim) else { return };
        let clock = self.time.clock_in(dim, OVERWORLD).total;
        let all = self.time_told_in(dim);
        let Some(p) = self.players.get_mut(&id) else { return };
        p.own_time = time.map(|t| {
            let ticks = t.ticks as i64;
            match t.moving {
                false => OwnTime::Fixed(ticks),
                true if ticks < DAY => OwnTime::Ahead((ticks - clock).rem_euclid(DAY)),
                true => OwnTime::Ahead(ticks - clock),
            }
        });
        p.send(Event::Time(Self::time_for(p, all)));
    }

    pub(super) fn plug_player_weather(&mut self, id: i32, weather: Option<pl::Weather>) {
        let Some((dim, pos)) = self.players.get(&id).map(|p| (p.snap.dim, p.snap.pos)) else { return };
        let world = self.sky_told(dim, pos.x, pos.z);
        let areas = self.time.skies.of(dim).is_some();
        let Some(p) = self.players.get_mut(&id) else { return };
        p.own_weather = weather.map(strengths);
        p.sky = areas.then_some(world);
        let (rain, thunder) = p.own_weather.unwrap_or(world);
        p.send(Event::Weather(WeatherUpdate { started: Some(rain > 0.0), rain: Some(rain), thunder: Some(thunder) }));
    }

    /// One of the world's clocks as only this player sees it.
    pub(super) fn plug_player_clock(&mut self, id: i32, clock: usize, time: Option<pl::PlayerTime>) {
        let Some(dim) = self.players.get(&id).map(|p| p.snap.dim) else { return };
        let now = self.time.clock_in(dim, clock).total;
        let mut all = self.time_told_in(dim);
        let Some(p) = self.players.get_mut(&id) else { return };
        p.own_clocks.retain(|c| c.0 != clock);
        if let Some(t) = time {
            let ticks = t.ticks as i64;
            p.own_clocks.push((clock, if t.moving { OwnTime::Ahead(ticks - now) } else { OwnTime::Fixed(ticks) }));
        }
        // (Set many times a second to have something fade: only what changed is told.)
        all.clocks.retain(|c| c.0 == clock);
        p.send(Event::Time(Self::time_for(p, all)));
    }

    // ---------- frost ----------

    pub(super) fn plug_freeze(&mut self, id: i32, ticks: u32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.env.frozen = ticks as i32;
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            mob::motion::set_frozen(m, ticks as i32);
        }
    }

    // ---------- the player list ----------

    pub(super) fn plug_list_name(&mut self, id: i32, name: Option<&str>) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let name: Option<Arc<str>> = name.map(Into::into);
        if p.snap.list_name == name {
            return;
        }
        p.snap.list_name = name;
        let snap = p.snap.clone();
        self.broadcast_all(Event::ListName(snap));
    }

    // ---------- screens ----------

    /// Put a screen without a block in front of a player.
    pub(super) fn plug_screen(&mut self, id: i32, title: Option<Tag>, menu: impl FnOnce(u8) -> Menu) -> Result<(), String> {
        match self.players.get(&id) {
            None => return Err(pl::fails::NO_PLAYER.into()),
            Some(p) if p.dead => return Err("that player is dead".into()),
            Some(p) if p.gamemode == 3 => return Err("that player is a spectator".into()),
            Some(_) => {}
        }
        // Screens reach into the level their player is in.
        self.enter_player(id);
        self.close_screen(id, true);
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let window = p.next_window();
        p.menu = menu(window);
        p.using = None;
        let kind = p.menu.kind;
        p.send(Event::OpenScreen { window, kind, block: None, title, entity: None });
        self.resync(id);
        Ok(())
    }

    pub(super) fn plug_workstation(&mut self, id: i32, station: pl::Workstation) -> Result<(), String> {
        use pl::Workstation as W;
        let kind = match station {
            W::CraftingTable => MenuKind::Crafting,
            W::Anvil => MenuKind::Anvil,
            W::Grindstone => MenuKind::Grindstone,
            W::CartographyTable => MenuKind::Cartography,
            W::Loom => MenuKind::Loom,
            W::SmithingTable => MenuKind::Smithing,
            W::Stonecutter => MenuKind::Stonecutter,
        };
        self.plug_screen(id, None, |window| match kind {
            MenuKind::Crafting => Menu::crafting(window, [0; 3]).without_block(),
            _ => Menu::work_screen(kind, window, [0; 3]).without_block(),
        })
    }

    pub(super) fn plug_disposal(&mut self, id: i32, title: &str, rows: u8) -> Result<(), String> {
        if !(1..=6).contains(&rows) {
            return Err(format!("a chest screen has 1 to 6 rows, not {rows}"));
        }
        if title.chars().count() > 256 {
            return Err("a screen's title is at most 256 characters".into());
        }
        self.plug_screen(id, Some(Text::plain(title).0), |window| Menu::disposal(rows, window))
    }

    pub(super) fn plug_open_inventory(&mut self, viewer: i32, owner: i32, items: pl::PlayerItems, change: bool) -> Result<(), String> {
        let ender = items == pl::PlayerItems::EnderChest;
        let Some(name) = self.players.get(&owner).map(|p| p.snap.name.to_string()) else { return Err(pl::fails::NO_PLAYER.into()) };
        if viewer == owner && !ender {
            return Err("a player's own inventory is on their own screen".into());
        }
        let source = if viewer == owner { Store::Ender } else { Store::Player { id: owner, ender } };
        // Their own ender chest has the game's own title.
        let title = (viewer != owner).then_some(Tag::String(name));
        self.plug_screen(viewer, title, |window| Menu::guest(window, source, change))
    }

    /// What a player's open screen shows of another player or of a plugin's stash (nothing for
    /// other screens).
    pub(super) fn guest_items(&self, viewer: i32) -> Vec<ItemStack> {
        let (id, ender) = match self.players.get(&viewer).and_then(|p| p.menu.sources.first()) {
            Some(Store::Player { id, ender }) => (id, ender),
            Some(Store::Stash(s)) => return self.plugins.stashes.items(*s).to_vec(),
            _ => return Vec::new(),
        };
        let Some(o) = self.players.get(id).or_else(|| self.away_body(*id)) else { return Vec::new() };
        if *ender { o.ender.clone() } else { (0..menu::GUEST_SLOTS).map(|i| o.inv.slots[menu::guest_slot(i)].clone()).collect() }
    }

    /// Put back what a viewer moved in another player's items: the places that changed.
    pub(super) fn guest_changed(&mut self, owner: i32, ender: bool, was: &[ItemStack], now: &[ItemStack]) {
        let o = match self.players.contains_key(&owner) {
            true => self.players.get_mut(&owner),
            false => self.away_body_mut(owner),
        };
        let Some(o) = o else { return };
        for (i, (_, b)) in was.iter().zip(now).enumerate().filter(|(_, (a, b))| a != b) {
            if ender {
                o.ender[i] = b.clone();
                o.ender_version = o.ender_version.wrapping_add(1);
            } else {
                o.inv.set(menu::guest_slot(i), b.clone());
            }
        }
    }

    /// A player goes: whoever looks at their items has that screen closed first.
    pub(super) fn guests_leave(&mut self, owner: i32) {
        let watching: Vec<i32> = self.players.all().filter(|p| matches!(p.menu.sources.first(), Some(Store::Player { id, .. }) if *id == owner)).map(|p| p.snap.id).collect();
        for v in watching {
            self.in_ent_level(v, |s| s.close_screen(v, true));
        }
    }

    // ---------- announcements ----------

    /// The line to announce about a player, after plugins had their say (None: nothing).
    pub(super) fn plugin_announce(&mut self, id: i32, kind: pl::Announcement, line: Text) -> Option<Text> {
        if !self.plugins.wants(Ev::Announce) {
            return Some(line);
        }
        let Some(p) = self.api_player(id) else { return Some(line) };
        match self.with_plugins(|rt, h| rt.on_announce(h, &p, kind, &line.to_plain())) {
            Some(Announce::Silent) => None,
            Some(Announce::Say(new)) => Some(Text::plain(new)),
            Some(Announce::Keep) | None => Some(line),
        }
    }

    /// Announce a death, unless a plugin has it otherwise. A death a plugin caused waits
    /// until that plugin is done.
    pub(super) fn plugin_announce_death(&mut self, id: i32, line: Text) {
        if self.plugins.busy() && self.plugins.subscribed(Ev::Announce) {
            return self.plugins.queue.push(Queued::AnnounceDeath(id, line));
        }
        if let Some(line) = self.plugin_announce(id, pl::Announcement::Death, line) {
            self.announce_death(id, &line);
        }
    }

    // ---------- the end ----------

    /// The plugins stop: everyone is themselves again.
    pub(super) fn plugin_players_clear(&mut self) {
        self.plugin_names_clear();
        self.plugin_skins_clear();
        self.plugin_disguises_clear();
        self.plugin_chunks_clear();
        self.plugin_entities_clear();
        self.time.skies.clear();
        self.rules.plain_spawning();
        let ids: Vec<i32> = self.players.all_ids().copied().collect();
        for id in ids {
            self.end_own_flight(id);
            self.plug_hold_still(id, false);
            self.stand_up(id);
            self.plug_show_real(id);
            self.plug_calm_leaves(id);
            self.end_opened_screen(id);
            self.plug_lights_out(id);
            self.plug_drawings_gone(id);
            let Some(p) = self.players.get(&id) else { continue };
            let (time, weather) = (p.own_time.is_some(), p.own_weather.is_some());
            if time {
                self.plug_player_time(id, None);
            }
            if weather {
                self.plug_player_weather(id, None);
            }
            self.end_own_clocks(id);
            self.plug_hide(id, None);
            let _ = self.plug_keep_out_of_view(id, Vec::new());
            self.plug_unnoticed(id, pl::Onlookers::empty());
            self.plug_list_name(id, None);
        }
        self.plug_undress(|_| true);
        for deed in self.plugins.deeds.take_all() {
            match deed {
                Deed::OwnBody(id) => pl::Host::show_own_body(self, id, false),
                Deed::BiomeLook(_) => self.undo_look(deed),
                Deed::Zoom(id) => self.plug_zoom(id, 1.0, 0),
                Deed::Spyglass(id) => self.plug_spyglass(id, None),
                _ => {}
            }
        }
    }

    fn end_own_clocks(&mut self, id: i32) {
        let clocks: Vec<usize> = self.players.get(&id).iter().flat_map(|p| &p.own_clocks).map(|c| c.0).collect();
        clocks.into_iter().for_each(|c| self.plug_player_clock(id, c, None));
    }

    /// A player flies again as their game mode has it.
    pub(super) fn end_own_flight(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let own = p.saved_speeds().0;
        if p.fly_allowed || p.fly_speed != own {
            self.plug_set_flight(id, pl::Flight { allowed: false, flying: p.is_flying(), speed: own });
        }
    }

    /// Close a screen of the game's own that a plugin opened for a player.
    pub(super) fn end_opened_screen(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let of_an_entity = matches!(p.menu.sources.first(), Some(Store::Entity(_))) || p.menu.kind == MenuKind::Merchant;
        let opened = p.menu.kind != MenuKind::Inventory && p.menu.block.is_none() && !of_an_entity;
        if opened && self.plugin_menu(id).is_none() {
            self.in_ent_level(id, |s| s.close_screen(id, true));
        }
    }
}
