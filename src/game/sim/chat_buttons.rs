//! What can be clicked in the chat, for players on Bedrock, whose chat cannot be clicked on. (Nor can their
//! books, whose pages count as such lines too.) Data packs have their settings there, and plugins their
//! questions. Who asked for it with a command gets the lines as a form at once (`Dialog::of_chat`). The
//! rest waits in the server's menu.

use super::dialogs::DIALOG;
use super::*;
use crate::game::dialog::{self, Burst, Chat, Dialog, Open};
use crate::plugin::server_menu::Shown;

/// The name of the chat's buttons among the dialogs in the server's menu.
pub(super) const CHAT: &str = "flint:chat";

/// Lines with no more than so many ticks between them are one menu.
const TOGETHER: u64 = 3;
/// So long a menu may go on until it is looked at, however many lines still come.
const LONGEST: u64 = 20;
/// An answer to a command comes within so many ticks: many packs look once a second who asked.
const SOON: u64 = 30;
/// So many menus, and lines of one, are kept for a player.
const BURSTS: usize = 3;
const LINES: usize = 100;

const HINT: &str = "§7What can be clicked on Java is in §f/menu§7 for you.";

impl Sim {
    /// A line comes into the chat of a player, from a data pack or a plugin. `said`: what a click would
    /// do can be read in the one they get.
    pub(super) fn chat_line(&mut self, id: i32, text: &Arc<Text>, said: bool) {
        if self.players.get(&id).is_none_or(|p| p.snap.edition != crate::game::Edition::Bedrock) {
            return;
        }
        let now = self.tick;
        let clicks = dialog::can_be_clicked(text);
        let chat = self.plugins.dialogs.chats.entry(id).or_default();
        let last = chat.bursts.back_mut().filter(|b| b.ended + TOGETHER >= now && b.began + LONGEST >= now);
        let burst = match last {
            Some(_) => chat.bursts.back_mut().unwrap(),
            None => {
                // (What had nothing to click on was only kept for what might have come after it.)
                chat.bursts.retain(|b| b.clicks);
                while chat.bursts.len() >= BURSTS {
                    chat.bursts.pop_front();
                }
                chat.bursts.push_back(Burst { began: now, ..Default::default() });
                chat.bursts.back_mut().unwrap()
            }
        };
        burst.ended = now;
        burst.clicks |= clicks;
        burst.said |= said;
        // (The last ones: a menu may begin with a hundred empty lines that clear the chat.)
        if burst.lines.len() >= LINES {
            burst.lines.pop_front();
        }
        burst.lines.push_back(text.clone());
        if burst.clicks {
            chat.due = Some((now + TOGETHER).min(burst.began + LONGEST).max(now + 1));
        }
    }

    /// A player typed a command, or pressed a button that runs one: what comes now may be the answer.
    pub(super) fn chat_asked(&mut self, id: i32, line: &str) {
        if self.players.get(&id).is_none_or(|p| p.snap.edition != crate::game::Edition::Bedrock) {
            return;
        }
        let name = line.split_whitespace().next().unwrap_or_default();
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        if matches!(name, "trigger" | "function") || self.plugins.command(name).is_some() {
            self.plugins.dialogs.chats.entry(id).or_default().asked = Some(self.tick);
        }
    }

    /// Looks at the menus that are complete now.
    pub(super) fn chat_tick(&mut self) {
        let now = self.tick;
        let due = |c: &Chat| c.due.is_some_and(|at| at <= now);
        if !self.plugins.dialogs.chats.values().any(due) {
            return;
        }
        self.all_whole();
        let ids: Vec<i32> = self.plugins.dialogs.chats.iter().filter(|(_, c)| due(c)).map(|(id, _)| *id).collect();
        if !std::mem::replace(&mut self.plugins.dialogs.chat_clicks, true) {
            self.server_menu_changed();
        }
        for id in ids {
            let Some(chat) = self.plugins.dialogs.chats.get_mut(&id) else { continue };
            chat.due = None;
            let (began, said) = chat.bursts.back().map_or((0, false), |b| (b.began, b.said));
            let asked = chat.asked.is_some_and(|at| at <= began && began - at <= SOON);
            // (Not over what they have open, nor over the screen of who died.)
            let free = self.players.get(&id).is_some_and(|p| p.alive() && p.menu.kind == MenuKind::Inventory)
                && self.plugins.screens.forms.get(&id).is_none_or(|f| f.plugin == DIALOG);
            if asked && free && self.chat_form(id, 1) {
                if let Some(chat) = self.plugins.dialogs.chats.get_mut(&id) {
                    (chat.asked, chat.told) = (None, true);
                }
                continue;
            }
            // Once they are told where the buttons are.
            if said || self.plugins.command("menu").is_some() {
                continue;
            }
            let Some(chat) = self.plugins.dialogs.chats.get_mut(&id) else { continue };
            if !std::mem::replace(&mut chat.told, true)
                && let Some(p) = self.players.get(&id)
            {
                p.send(Event::Message { text: Arc::new(Text::plain(HINT)), overlay: false });
            }
        }
    }

    /// Show a player the buttons of the last menus in their chat. False: there are none.
    fn chat_form(&mut self, id: i32, menus: usize) -> bool {
        let Some(dialog) = self.chat_dialog(id, menus) else { return false };
        self.dialog_page(id, Open::new(dialog));
        true
    }

    /// All of them, from the server's menu.
    pub(super) fn open_chat(&mut self, id: i32) {
        self.chat_form(id, BURSTS);
    }

    fn chat_dialog(&self, id: i32, menus: usize) -> Option<Dialog> {
        let (p, chat) = (self.players.get(&id)?, self.plugins.dialogs.chats.get(&id)?);
        let _read = crate::text::read_by(Some(&Arc::from(p.language.as_str())));
        // (The newest first: a menu that came again is as it is now.)
        let lines: Vec<Arc<Text>> = chat.bursts.iter().rev().filter(|b| b.clicks).take(menus).flat_map(|b| b.lines.iter().cloned()).collect();
        Dialog::of_chat(&lines)
    }

    /// The way to them in the server's menu.
    pub(super) fn chat_entry(&self, id: i32) -> Option<Shown> {
        let dialog = self.chat_dialog(id, BURSTS)?;
        let _read = crate::text::read_by(Some(&Arc::from(self.players.get(&id)?.language.as_str())));
        let title = Text::key("chat_screen.title").to_bedrock();
        Some(Shown { key: format!("{DIALOG}:{CHAT}"), title, about: dialog.in_short(), picture: None })
    }
}
