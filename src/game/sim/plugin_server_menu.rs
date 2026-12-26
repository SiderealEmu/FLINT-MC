//! The server's menu in the game: who finds what in it, `/menu`, and what comes of a click
//! (what is in it: `crate::plugin::server_menu`).

use super::*;
use crate::game::dialog::Screen;
use crate::game::form::Answer;
use crate::plugin as pl;
use crate::plugin::server_menu::{self, Menu};

/// Whose form it is, among the plugins' own.
pub(super) const MENU: &str = "flint:menu";

impl Sim {
    /// What somebody finds in it, who may not be here yet.
    pub(super) fn server_menu_of(&self, uuid: Uuid, name: &str, language: &str) -> Menu {
        let menu = &self.plugins.server_menu;
        if !menu.any() {
            return Menu::default();
        }
        let level = self.cmd.admin.level(uuid, name);
        menu.shown(language, |node| self.plugins.perms.has(uuid, level, node))
    }

    /// The same for somebody who is here, with the dialogs of data packs, and the screens that Bedrock's
    /// game lacks. (Java's shows them on the pause screen by itself.)
    fn server_menu(&self, id: i32) -> Menu {
        let Some(p) = self.players.get(&id) else { return Menu::default() };
        let of_plugins = self.server_menu_of(p.snap.uuid, &p.snap.name, &p.language);
        let others = [self.dialog_entries(id), self.progress_entries(id)].concat();
        if others.is_empty() { of_plugins } else { of_plugins.iter().cloned().chain(others).collect() }
    }

    /// Something is in the menu, or not, that was not, or was.
    pub(super) fn server_menu_changed(&mut self) {
        self.cmd.control.menu.store(self.plugins.server_menu.any(), Ordering::Relaxed);
        if self.plugins.menu_command() {
            // (Players hear of the menu with their commands.)
            return self.plugin_commands_changed();
        }
        for id in self.players.all_ids().copied().collect::<Vec<_>>() {
            self.tell_server_menu(id);
        }
    }

    /// Tell a Java player's connection what is in the menu for them: it is on their pause screen.
    pub(super) fn tell_server_menu(&mut self, id: i32) {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == crate::game::Edition::Java) else { return };
        let menu = self.server_menu_of(p.snap.uuid, &p.snap.name, &p.language);
        if menu.is_empty() && !p.has_menu {
            return;
        }
        let has = !menu.is_empty();
        p.send(Event::ServerMenu(menu));
        if let Some(p) = self.players.get_mut(&id) {
            p.has_menu = has;
        }
    }

    /// Open the menu for a player. False: there is nothing in it for them.
    pub(super) fn open_server_menu(&mut self, id: i32) -> bool {
        let menu = self.server_menu(id);
        let Some(p) = self.players.get(&id).filter(|_| !menu.is_empty()) else { return false };
        let close = Text::tr("gui.done", Vec::new()).to_legacy_in(&p.language);
        self.open_form(MENU, id, Arc::new(server_menu::form(&menu, close)));
        self.plugins.screens.server_menu.insert(id, menu.iter().map(|s| s.key.clone()).collect());
        true
    }

    /// `/menu`, for a player or the console.
    pub(super) fn cmd_server_menu(&mut self, who: Option<i32>, origin: commands::Origin) {
        let why = match who {
            Some(id) if self.open_server_menu(id) => return,
            Some(_) => "§7There is nothing in the server's menu for you.",
            None => "The server's menu is for players: it shows on their screens.",
        };
        self.send_to(origin, Text::plain(why));
    }

    /// The menu as `/menu` showed it was answered.
    pub(super) fn server_menu_answered(&mut self, id: i32, answer: &pl::FormResponse) {
        let Some(keys) = self.plugins.screens.server_menu.remove(&id) else { return };
        if let pl::FormResponse::Button(b) = answer
            && let Some(key) = keys.get(*b as usize)
        {
            self.server_menu_pick(id, Some(key));
        }
    }

    /// A player picked something. None: they want to see what there is. So do those who saw
    /// something that is not there any more.
    pub(super) fn server_menu_pick(&mut self, id: i32, key: Option<&str>) {
        let there = key.filter(|k| self.server_menu(id).iter().any(|s| s.key == *k));
        let Some((plugin, entry)) = there.and_then(|k| k.split_once(':')) else {
            return self.cmd_server_menu(Some(id), commands::Origin::Player(id));
        };
        if let Some(dialog) = key.and_then(|k| k.strip_prefix(dialogs::DIALOG)?.strip_prefix(':')) {
            return match dialog {
                chat_buttons::CHAT => self.open_chat(id),
                progress_screens::ADVANCEMENTS => self.progress_screen(id, &Screen::Tabs),
                progress_screens::STATISTICS => self.progress_screen(id, &Screen::Statistics),
                _ => self.show_dialog(id, &crate::nbt::Tag::String(dialog.into())),
            };
        }
        if let Some(p) = self.api_player(id) {
            self.with_plugins(|rt, h| rt.on_menu_entry(h, plugin, &p, entry));
        }
    }

    /// A Bedrock player opened the game's settings, where a page of the server's can be.
    pub(super) fn server_menu_page(&mut self, id: i32) {
        let menu = self.server_menu(id);
        let Some(p) = self.players.get(&id).filter(|_| !menu.is_empty()) else { return };
        self.plugins.screens.next += 1;
        let number = self.plugins.screens.next;
        let form = Arc::new(server_menu::page(&menu));
        p.send(Event::SettingsPage { id: number, form: form.clone() });
        self.plugins.screens.pages.insert(id, (number, form, menu.iter().map(|s| s.key.clone()).collect()));
    }

    /// Whether an answer is to that page; if so what was picked there is done.
    pub(super) fn server_menu_paged(&mut self, id: i32, number: u32, raw: &form::Raw) -> bool {
        let Some((_, form, keys)) = self.plugins.screens.pages.get(&id).filter(|p| p.0 == number) else { return false };
        // (The first choice is none.)
        let picked = match form.answer(number, raw) {
            Some(Answer::Values(v)) => match v.get(1) {
                Some(form::Value::Choice(n)) => (*n as usize).checked_sub(1).and_then(|n| keys.get(n)).cloned(),
                _ => None,
            },
            _ => None,
        };
        if let Some(key) = picked {
            self.server_menu_pick(id, Some(&key));
        }
        true
    }
}
