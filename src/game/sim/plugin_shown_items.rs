//! Items that plugins put on a player's screen (`show-item`). Each is one of their pictures there, which Flint draws
//! (`plugin::item_pictures`); what it is drawn from may take a moment to come.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::plugin::item_pictures::{MOST, OnScreen};
use crate::plugin::{Host, fails};
use std::collections::BTreeMap;

impl Sim {
    pub(super) fn plug_show_item(&mut self, plugin: &str, id: i32, name: &str, item: OnScreen) -> Result<(), String> {
        if !self.can_show_pictures(id) {
            return Err("this player cannot see pictures (those who took the server's resource pack can)".into());
        }
        if !self.players.contains_key(&id) {
            return Err(fails::NO_PLAYER.into());
        }
        let sc = &mut self.plugins.screens;
        let key = (plugin.to_string(), name.to_string());
        let items = sc.items.entry(id).or_default();
        match items.get(&key) {
            Some(old) if old.same(&item) => return Ok(()),
            None if items.len() >= MOST => return Err(format!("a player has at most {MOST} items on the screen")),
            // (A picture of that name is the item from now on, and no longer one of the four.)
            _ => items.insert(key, item),
        };
        self.draw_shown_items(id);
        Ok(())
    }

    /// Nothing is shown under this name any more: an item whose picture comes only now stays away.
    pub(super) fn item_gone(&mut self, plugin: &str, id: i32, name: &str) {
        let all = &mut self.plugins.screens.items;
        let Some(items) = all.get_mut(&id) else { return };
        items.remove(&(plugin.to_string(), name.to_string()));
        if items.is_empty() {
            all.remove(&id);
        }
    }

    /// Those whose pictures have come since are shown.
    pub(super) fn tick_shown_items(&mut self) {
        let wait = |i: &BTreeMap<(String, String), OnScreen>| i.values().any(|i| !i.drawn);
        let waiting: Vec<i32> = self.plugins.screens.items.iter().filter(|(_, i)| wait(i)).map(|(id, _)| *id).collect();
        waiting.into_iter().for_each(|id| self.draw_shown_items(id));
    }

    fn draw_shown_items(&mut self, id: i32) {
        let sc = &mut self.plugins.screens;
        let (Some(items), Some(p)) = (sc.items.get_mut(&id), self.players.get(&id)) else { return };
        let mut news = false;
        for (key, item) in items.iter_mut().filter(|(_, i)| !i.drawn) {
            if let Some(picture) = item.draw() {
                item.drawn = true;
                sc.pictures.entry(id).or_default().insert(key.clone(), picture);
                news = true;
            }
        }
        if news {
            let all = sc.pictures.get(&id).into_iter().flat_map(|shown| shown.values().cloned()).collect();
            p.send(Event::Cmd(Arc::new(CmdEvent::Pictures(all))));
        }
    }
}
