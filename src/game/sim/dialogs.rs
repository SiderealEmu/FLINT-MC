//! Dialogs of data packs before players (`crate::game::dialog`). Java's game gets one as it is and
//! draws it itself. A player on Bedrock gets a form, and what Java's game does with an answer is
//! done here for them.

use super::*;
use crate::game::command_out::{self, CmdEvent};
use crate::game::dialog::{self, Action, Dialog, Next, Open, Page};
use crate::game::form::{Answer, Value};
use crate::nbt::Tag;
use crate::plugin::server_menu::Shown;

/// Whose form it is, among the plugins' own.
pub(super) const DIALOG: &str = "flint:dialog";

/// So many ticks after an answer a dialog that stays (`after_action`: `none`) is there again:
/// time for what the answer set off to show another one.
const BACK: u64 = 3;
/// Whoever has closed a dialog this often in a row that may not be closed is asked whether they
/// want to leave the server.
const OFTEN: u8 = 3;

/// The game's own dialog of the server's addresses.
const LINKS: &str = "server_links";
/// Where Java's pause screen, and its key for quick actions, have the dialogs of packs.
const OFFERED: [&str; 2] = ["pause_screen_additions", "quick_actions"];

impl Sim {
    /// Show a dialog to a player, or take it away: `ShowDialog` and `ClearDialog`.
    pub(super) fn tell_dialog(&mut self, id: i32, ev: &Arc<CmdEvent>) {
        let Some(p) = self.players.get(&id) else { return };
        if p.snap.edition == crate::game::Edition::Java && !self.plugins.dialogs.as_forms {
            return p.send(Event::Cmd(ev.clone()));
        }
        match &**ev {
            CmdEvent::ShowDialog(command_out::Dialog::Inline(tag)) => self.open_dialog(id, tag),
            CmdEvent::ShowDialog(command_out::Dialog::Registered(n)) => {
                let named = crate::data::java_registry("minecraft:dialog").get(*n as usize).and_then(|name| dialog::known(name));
                if let Some(tag) = named {
                    self.open_dialog(id, &tag);
                }
            }
            _ => self.plugin_form_close(id, Some(DIALOG)),
        }
    }

    /// Show a player the dialog a sign or a button names, or has in it.
    pub(super) fn show_dialog(&mut self, id: i32, dialog: &Tag) {
        let ev = match dialog {
            Tag::String(name) => {
                let short = name.strip_prefix("minecraft:").unwrap_or(name);
                let Some(n) = crate::data::java_registry("minecraft:dialog").iter().position(|&n| n == short) else { return };
                command_out::Dialog::Registered(n as i32)
            }
            whole => {
                let Ok(mut tag) = crate::game::dialog_format::dialog(whole).result() else { return };
                crate::nbt::java_map_order(&mut tag);
                command_out::Dialog::Inline(tag)
            }
        };
        self.tell_dialog(id, &Arc::new(CmdEvent::ShowDialog(ev)));
    }

    fn open_dialog(&mut self, id: i32, tag: &Tag) {
        let Some(dialog) = Dialog::read(tag, &self.server_links()) else { return };
        // (Packs show one again and again while something holds: what is there already stays.)
        let there = |open: &Open| *open.dialog == dialog && open.back.is_none() && matches!(open.page, Page::First);
        if self.plugins.dialogs.open.get(&id).is_some_and(there) && self.plugins.screens.forms.get(&id).is_some_and(|f| f.plugin == DIALOG) {
            return;
        }
        self.dialog_page(id, Open::new(dialog));
    }

    /// Put on the screen where a player is in a dialog.
    pub(super) fn dialog_page(&mut self, id: i32, mut open: Open) {
        let Some(p) = self.players.get(&id) else { return };
        let form = {
            let _read = crate::text::read_by(Some(&Arc::from(p.language.as_str())));
            open.form()
        };
        self.open_form(DIALOG, id, Arc::new(form));
        open.back = None;
        self.plugins.dialogs.open.insert(id, open);
    }

    /// A dialog's form was answered (None: closed).
    pub(super) fn dialog_answered(&mut self, id: i32, answer: Option<Answer>) {
        let Some(mut open) = self.plugins.dialogs.open.remove(&id) else { return };
        let page = std::mem::replace(&mut open.page, Page::First);
        let yes = answer == Some(Answer::Confirmed(true));
        match page {
            Page::First | Page::Buttons => {}
            Page::Copy(_) if !open.dialog.stays() => return,
            Page::Copy(_) => return self.dialog_page(id, open),
            Page::Type(_) => {
                let Some(Answer::Values(typed)) = answer else { return };
                let Some(Value::Text(line)) = typed.into_iter().next().filter(|v| *v != Value::Text(String::new())) else { return };
                return match line.strip_prefix('/') {
                    Some(line) => self.dialog_command(id, line.to_string()),
                    None => self.handle(ToGame::Chat { id, msg: line, signed: None }),
                };
            }
            Page::WayOut if yes => return self.kick(id, Text::key("menu.custom_screen_info.disconnect")),
            Page::WayOut => return self.dialog_page(id, open),
            Page::Sure(line) => {
                if yes {
                    self.dialog_command(id, line);
                }
                if open.dialog.stays() {
                    self.dialog_waits(id, open);
                }
                return;
            }
        }
        let second = matches!(page, Page::Buttons);
        if let Some(a @ Answer::Values(_)) = &answer {
            open.held = open.dialog.held(a);
        }
        let dialog = open.dialog.clone();
        match dialog.next(answer.as_ref(), second) {
            Next::Buttons => {
                open.page = Page::Buttons;
                self.dialog_page(id, open)
            }
            Next::Again => {
                open.closed += !second as u8;
                if open.closed >= OFTEN {
                    (open.page, open.closed) = (Page::WayOut, 0);
                }
                self.dialog_page(id, open)
            }
            Next::Do(action, stays) => {
                open.closed = 0;
                let line = match action {
                    Some(Action::Show(other)) => return self.show_dialog(id, other),
                    Some(Action::Screen(screen)) => return self.progress_screen(id, screen),
                    Some(Action::Type(line)) => {
                        open.page = Page::Type(line.clone());
                        return self.dialog_page(id, open);
                    }
                    Some(a @ (Action::Link(_) | Action::Copy(_))) => {
                        open.page = Page::Copy(a.clone());
                        return self.dialog_page(id, open);
                    }
                    Some(Action::Run(line)) => Some(line.clone()),
                    Some(Action::Fill(template)) => Some(dialog.filled(template, &open.held)),
                    None => None,
                };
                let line = line.map(|l| l.strip_prefix('/').unwrap_or(&l).to_string()).filter(|l| !l.trim().is_empty());
                if let Some(line) = &line
                    && self.needs_rights(line)
                {
                    open.page = Page::Sure(line.clone());
                    return self.dialog_page(id, open);
                }
                if stays {
                    self.dialog_waits(id, open);
                }
                if let Some(line) = line {
                    self.dialog_command(id, line);
                }
            }
        }
    }

    /// A dialog that stays is there again soon, unless something else comes in its place.
    fn dialog_waits(&mut self, id: i32, mut open: Open) {
        open.back = Some(self.tick + BACK);
        self.plugins.dialogs.open.insert(id, open);
    }

    /// Dialogs that come back to the screen now.
    pub(super) fn dialogs_tick(&mut self) {
        self.chat_tick();
        let now = self.tick;
        let due = |o: &Open| o.back.is_some_and(|at| at <= now);
        if !self.plugins.dialogs.open.values().any(due) {
            return;
        }
        let ids: Vec<i32> = self.plugins.dialogs.open.iter().filter(|(_, o)| due(o)).map(|(id, _)| *id).collect();
        self.all_whole();
        for id in ids {
            let Some(open) = self.plugins.dialogs.open.remove(&id) else { continue };
            // (A chest or a menu that the answer opened has taken its place.)
            if self.players.get(&id).is_some_and(|p| p.menu.kind == MenuKind::Inventory) {
                self.dialog_page(id, open);
            }
        }
    }

    /// Whether only operators may run this command. Java's game asks before it runs one of those for
    /// a button: whoever may do it should know what they do.
    fn needs_rights(&self, line: &str) -> bool {
        let tree = crate::command::tree::tree();
        line.split_whitespace().next().and_then(|name| tree.command(name)).is_some_and(|n| tree.node(n).level > 0)
    }

    /// A command from a dialog: as if the player had typed it.
    fn dialog_command(&mut self, id: i32, line: String) {
        if line.chars().all(crate::game::chat::allowed_char) {
            self.handle(ToGame::Command { id, line, signed: None });
        }
    }

    /// The addresses the server has for its players: what they are called, and where they lead.
    fn server_links(&self) -> Vec<(Text, String)> {
        let bugs = &self.cmd.admin.settings.bug_report_link;
        if bugs.is_empty() { Vec::new() } else { vec![(Text::key("known_server_link.report_bug"), bugs.clone())] }
    }

    /// The dialogs Java's players find on their pause screen and under a key. The others find them
    /// in the server's menu.
    fn offered_dialogs(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for tag in OFFERED {
            for id in crate::data::start_files::tag_ids("dialog", tag).unwrap_or_default() {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        if !ids.iter().any(|id| id == LINKS) && !self.cmd.admin.settings.bug_report_link.is_empty() {
            ids.push(LINKS.into());
        }
        // (The game's own lists of what is in these tags.)
        ids.retain(|id| !matches!(id.as_str(), "custom_options" | "quick_actions"));
        ids
    }

    /// See what packs have for the server's menu, at the start and after `/reload`.
    pub(super) fn dialogs_offered(&mut self) {
        let offered = self.offered_dialogs();
        if offered != self.plugins.dialogs.offered {
            self.plugins.dialogs.offered = offered;
            self.server_menu_changed();
        }
    }

    /// Those dialogs as entries of the server's menu, for one player.
    pub(super) fn dialog_entries(&self, id: i32) -> Vec<Shown> {
        let Some(p) = self.players.get(&id).filter(|_| self.plugins.dialogs.any()) else { return Vec::new() };
        let java = p.snap.edition == crate::game::Edition::Java;
        let _read = crate::text::read_by(Some(&Arc::from(p.language.as_str())));
        let offered = self.plugins.dialogs.offered.iter();
        let entry = |name: &String| {
            let title = Dialog::called(&Tag::String(name.clone()))?;
            let title = if java { title.to_legacy_in(&p.language) } else { title.to_bedrock() };
            Some(Shown { key: format!("{DIALOG}:{name}"), title: title.replace('\n', " "), about: String::new(), picture: None })
        };
        offered.filter_map(entry).chain(self.chat_entry(id)).collect()
    }
}
