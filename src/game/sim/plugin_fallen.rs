//! A plugin that stopped by a mistake of its own is not called again. What it had on players'
//! screens would stay there, with nobody to take it away: a picture over all of the screen, a
//! camera far off, a menu nobody answers. So the server does.

use super::Sim;
use crate::plugin::Host;

impl Sim {
    /// Runs when plugins have stopped by themselves; the others go on.
    pub(super) fn plugins_fell(&mut self) {
        for plugin in std::mem::take(&mut self.plugins.fallen) {
            self.plugin_fell(&plugin);
        }
    }

    fn plugin_fell(&mut self, plugin: &str) {
        let sc = &self.plugins.screens;
        // Things with names, of which a player may have several.
        fn named<T>(of: &std::collections::BTreeMap<i32, std::collections::BTreeMap<(String, String), T>>, plugin: &str) -> Vec<(i32, String)> {
            of.iter().flat_map(|(id, all)| all.keys().filter(|k| k.0 == plugin).map(|k| (*id, k.1.clone()))).collect()
        }
        let (bars, pictures, marks) = (named(&sc.bars, plugin), named(&sc.pictures, plugin), named(&sc.marks, plugin));
        let held: Vec<i32> = sc.held.iter().filter(|(_, by)| *by == plugin).map(|(id, _)| *id).collect();
        for (id, name) in bars {
            self.remove_boss_bar(plugin, id, &name);
        }
        for (id, name) in pictures {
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
            self.release_camera(plugin, id);
            self.clear_sidebar(plugin, id);
            self.close_form(plugin, id);
            self.close_menu(plugin, id);
        }
    }
}
