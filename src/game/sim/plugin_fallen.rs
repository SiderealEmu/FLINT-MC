//! A plugin that is not called any more, while the others go on: it stopped by a mistake of its
//! own, or was taken out or started anew. What it had on players' screens would stay there, with
//! nobody to take it away: a picture over all of the screen, a camera far off, a menu nobody
//! answers. And a player it hid would be hidden for good. So the server puts all that right.

use super::*;
use crate::game::mob::types::Category;
use crate::plugin::deeds::Deed;
use crate::plugin::{Again, AskedBy, Host, Onlookers, PluginEnd, Queued};
use std::collections::{BTreeMap, BTreeSet};

impl Sim {
    /// Runs when plugins have stopped by themselves; the others go on.
    pub(super) fn plugins_fell(&mut self) {
        for plugin in std::mem::take(&mut self.plugins.fallen) {
            self.plugin_gone(&plugin);
            self.plugin_may_return(&plugin);
            self.plugins.queue.push(Queued::PluginStopped(plugin, PluginEnd::Failed));
        }
    }

    /// It starts again later on, unless it did so too often (`[plugins] restarts`).
    fn plugin_may_return(&mut self, plugin: &str) {
        let most = self.plugin_settings.restarts;
        if most == 0 || !self.plugins.runtime().is_some_and(|rt| rt.has_fallen(plugin)) {
            return;
        }
        let said = match self.plugins.returns.fell(plugin, self.tick, most) {
            Some(secs) => format!("The plugin {plugin} stopped by a mistake of its own (/plugins {plugin} says which). It starts again in {secs} seconds"),
            None => format!(
                "The plugin {plugin} stopped {} times within ten minutes and stays off now: /plugins {plugin} says why, /plugins reload {plugin} starts it",
                most + 1
            ),
        };
        self.plugins.timers |= self.plugins.returns.waits();
        log::warn!("{said}");
        self.tell_plugin_owners(&format!("§e{said}"));
    }

    /// Tell the operators who are here and may do all there is to do with plugins.
    pub(super) fn tell_plugin_owners(&mut self, what: &str) {
        let owners: Vec<i32> = self.players.all_ids().copied().filter(|id| self.level_of(*id) >= 4).collect();
        for id in owners {
            self.tell_who_asked(AskedBy::Player(id), what.to_string());
        }
    }

    /// Those whose time has come are made ready to start again.
    pub(super) fn plugins_return(&mut self) {
        if self.plugins.reloading.is_some() || self.plugins.busy() {
            return;
        }
        let due = self.plugins.returns.take_due(self.tick);
        let Some(rt) = self.plugins.runtime() else { return };
        // (Somebody may have started or taken away one of them meanwhile.)
        let due: BTreeSet<String> = due.into_iter().filter(|id| rt.has_fallen(id)).collect();
        if !due.is_empty() {
            let s = self.plugin_settings.clone();
            self.plugins.start_reload(&s, AskedBy::Folder, false, Again::Only(due));
        }
    }

    /// Take away all that is not to outlast a plugin.
    pub(super) fn plugin_gone(&mut self, plugin: &str) {
        self.whole_for_plugins();
        let place = self.place();
        self.off_all_screens(plugin);
        self.plugins.forget(plugin);
        self.time.skies.forget(plugin);
        for f in &mut self.forced.by_dim {
            f.let_go_of(plugin);
        }
        let (mut blocks, mut entities) = (BTreeMap::<i32, Vec<(Dim, [i32; 3])>>::new(), BTreeSet::new());
        for deed in self.plugins.deeds.take(plugin) {
            match deed {
                Deed::Block(id, dim, pos) => blocks.entry(id).or_default().push((dim, pos)),
                Deed::Entity(id) => _ = entities.insert(id),
                other => self.undo(other),
            }
        }
        for (id, at) in blocks {
            self.plug_show_these_real(id, &at);
        }
        if !entities.is_empty() {
            self.plugin_entities_go(|id| entities.contains(&id));
        }
        self.plug_bonuses_go(plugin);
        self.plug_undress(|its| its == plugin);
        self.go_back(place);
    }

    pub(super) fn undo(&mut self, deed: Deed) {
        match deed {
            Deed::Flight(id) => self.end_own_flight(id),
            Deed::Flat(id) => self.stand_up(id),
            Deed::Hidden(id) => self.plug_hide(id, None),
            Deed::OutOfView(id) => _ = self.plug_keep_out_of_view(id, Vec::new()),
            Deed::Unnoticed(id) => self.plug_unnoticed(id, Onlookers::empty()),
            Deed::BiomeLook(_) => self.undo_look(deed),
            Deed::Time(id) => self.plug_player_time(id, None),
            Deed::Weather(id) => self.plug_player_weather(id, None),
            Deed::Clock(id, clock) => self.plug_player_clock(id, clock, None),
            Deed::Border(id) => _ = self.set_player_border(id, None),
            Deed::ListName(id) => self.plug_list_name(id, None),
            Deed::ListOrder(id) => self.plug_list_order(id, 0),
            Deed::NameTag(id) => _ = self.plug_name_tag(id, None),
            Deed::Disguise(id) => self.change_costume(id, None),
            Deed::Skin(id) => self.undress(id),
            Deed::Moves(id) => self.end_moves_of(id),
            Deed::OwnBody(id) => self.show_own_body(id, false),
            Deed::Fade(id) => self.end_fade(id),
            Deed::Screen(id) => self.end_opened_screen(id),
            Deed::Sea(id) => self.plug_still_sea(id),
            Deed::StormLeaves(id) => self.plug_calm_leaves(id),
            Deed::Compass(id) => self.plug_compass(id, None),
            Deed::View(id) => self.plug_view_distance(id, None),
            Deed::Shaking(id) => self.plug_shake(id, 0.0, 0),
            Deed::Zoom(id) => self.plug_zoom(id, 1.0, 0),
            Deed::Spyglass(id) => self.plug_spyglass(id, None),
            Deed::ServerList => self.plug_server_list(None),
            Deed::Spawning(d, c) => {
                let c = Category::SPAWNING.into_iter().find(|k| k.index() == c as usize);
                c.into_iter().for_each(|c| self.rules.set_spawning(d, c, None));
            }
            // (Many at a time: `plugin_gone`.)
            Deed::Block(..) | Deed::Entity(_) => {}
        }
    }

    /// A plugin did something that ends with it, or took it back (`Host::did`).
    pub(super) fn plugin_did(&mut self, plugin: &str, what: Deed, done: bool) {
        if self.plugins.deeds.note(plugin, what, done) {
            let mut there = BTreeSet::new();
            self.each_level(|s| {
                there.extend(s.mobs.list.values().filter(|m| m.unsaved).map(|m| m.id));
                there.extend(s.entities.iter().filter(|(_, e)| e.unsaved()).map(|(id, _)| *id));
            });
            self.plugins.deeds.keep_entities(|id| there.contains(&id));
        }
    }

    fn off_all_screens(&mut self, plugin: &str) {
        crate::plugin::item_lines::gone(Some(plugin));
        let sc = &self.plugins.screens;
        // Things with names, of which a player may have several.
        fn named<T>(of: &BTreeMap<i32, BTreeMap<(String, String), T>>, plugin: &str) -> Vec<(i32, String)> {
            of.iter().flat_map(|(id, all)| all.keys().filter(|k| k.0 == plugin).map(|k| (*id, k.1.clone()))).collect()
        }
        let (bars, pictures, marks) = (named(&sc.bars, plugin), named(&sc.pictures, plugin), named(&sc.marks, plugin));
        let items = named(&sc.items, plugin);
        let held: Vec<i32> = sc.held.iter().filter(|(_, by)| *by == plugin).map(|(id, _)| *id).collect();
        for (id, name) in bars {
            self.remove_boss_bar(plugin, id, &name);
        }
        for (id, name) in pictures.into_iter().chain(items) {
            self.hide_picture(plugin, id, &name);
        }
        for (id, name) in marks {
            self.remove_mark(plugin, id, &name);
        }
        for id in held {
            self.hold_still(plugin, id, false);
        }
        for id in self.players.all_ids().copied().collect::<Vec<_>>() {
            self.hide_full_picture(plugin, id);
            _ = self.plug_show_lights(plugin, id, Vec::new());
            self.plug_erase(plugin, id, None);
            self.release_camera(plugin, id);
            self.clear_sidebar(plugin, id);
            self.close_form(plugin, id);
            self.close_menu(plugin, id);
            self.set_fogs(plugin, id, Vec::new());
        }
    }
}
