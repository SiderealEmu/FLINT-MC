//! Java's screens of advancements and of statistics for players on Bedrock, whose game has none: forms
//! (`crate::game::dialog::Screen`) behind `/advancements`, `/statistics` and the server's menu. What they
//! achieve pops up for them as on Java.

use super::dialogs::DIALOG;
use super::*;
use crate::command::tree::{Extra, Tree};
use crate::game::Edition;
use crate::game::advancement::{self, Frame};
use crate::game::dialog::{Dialog, Open, Progress, Screen};
use crate::plugin::Queued;
use crate::plugin::pictured::Picture;
use crate::plugin::server_menu::Shown;

/// Their names among the dialogs in the server's menu.
pub(super) const ADVANCEMENTS: &str = "flint:advancements";
pub(super) const STATISTICS: &str = "flint:statistics";

/// The commands that only these players have. (Java's know its keys, and would be told of a mistake.)
const COMMANDS: [(&str, &str); 3] = [
    ("advancements", "See what you have achieved, and what comes next"),
    ("statistics", "See in numbers what you have done"),
    ("menu", "What there is to do on this server"),
];

/// So many advancements at once pop up.
const TOASTS: usize = 5;

const HINT: &str = "§7What there is to achieve is in §f/advancements§7.";

/// These commands, but for those that are in the tree already.
pub(super) fn told(there: &Tree) -> impl Iterator<Item = Extra> {
    let new = COMMANDS.iter().filter(|(name, _)| there.command(name).is_none());
    new.map(|(name, description)| Extra { name: (*name).into(), level: 0, description: (*description).into(), shown: true, forms: Default::default() })
}

impl Sim {
    /// Whether a line somebody typed is one of these commands, which is done then.
    pub(super) fn try_progress_screen(&mut self, id: i32, line: &str) -> bool {
        let name = line.split_whitespace().next().unwrap_or_default();
        let bedrock = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock);
        // (A plugin's own goes first.)
        if !bedrock || !COMMANDS.iter().any(|c| c.0 == name) || self.plugins.command(name).is_some() {
            return false;
        }
        if self.plugins.busy() {
            if self.plugins.queue.takes_command() {
                self.plugins.queue.push(Queued::Command(Some(id), line.to_string()));
            }
            return true;
        }
        match name {
            "advancements" => self.progress_screen(id, &Screen::Tabs),
            "statistics" => self.progress_screen(id, &Screen::Statistics),
            _ => self.cmd_server_menu(Some(id), commands::Origin::Player(id)),
        }
        true
    }

    /// Show a player one of the screens, as it is now.
    pub(super) fn progress_screen(&mut self, id: i32, screen: &Screen) {
        let Some(p) = self.players.get(&id) else { return };
        let dialog = {
            let _read = crate::text::read_by(Some(&Arc::from(p.language.as_str())));
            match screen {
                Screen::Tabs | Screen::Tab(..) | Screen::Advancement(..) => {
                    let adv = &self.cmd.adv;
                    let progress = Progress { tree: &adv.tree, seen: &|i| adv.is_seen(id, i), done: &|i| adv.is_done(id, i), met: &|i| adv.met(id, i) };
                    Dialog::of_advancements(screen, &progress)
                }
                _ => Dialog::of_statistics(screen, &p.stats),
            }
        };
        self.dialog_page(id, Open::new(dialog));
    }

    /// The ways to them in the server's menu.
    pub(super) fn progress_entries(&self, id: i32) -> Vec<Shown> {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock) else { return Vec::new() };
        let _read = crate::text::read_by(Some(&Arc::from(p.language.as_str())));
        let entry = |(name, words, item): (&str, &str, &str)| Shown {
            key: format!("{DIALOG}:{name}"),
            title: Text::key(words).to_bedrock(),
            about: String::new(),
            picture: Some(Picture::Item(format!("minecraft:{item}"))),
        };
        [(ADVANCEMENTS, "gui.advancements", "knowledge_book"), (STATISTICS, "gui.stats", "paper")].map(entry).into()
    }

    /// A player on Bedrock has these advancements now: they pop up (`AdvancementToast`).
    pub(in crate::game::sim) fn adv_toasts(&mut self, id: i32, tree: &advancement::Tree, done: &[usize]) {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock) else { return };
        let popping = |i: &usize| tree.list[*i].display.as_deref().filter(|d| d.show_toast);
        if !done.iter().any(|i| popping(i).is_some()) {
            return;
        }
        let _read = crate::text::read_by(Some(&Arc::from(p.language.as_str())));
        for d in done.iter().filter_map(popping).take(TOASTS) {
            let above = Text::key(&format!("advancements.toast.{}", d.frame.name())).color(if d.frame == Frame::Challenge { "light_purple" } else { "yellow" });
            let [title, message] = [&above, &d.title].map(|t| t.to_bedrock().replace('\n', " "));
            p.send(Event::Toast { title, message, icon: d.icon.clone() });
        }
        // Who has their first one is told where they are.
        if (0..tree.list.len()).filter(|i| popping(i).is_some() && self.cmd.adv.is_done(id, *i)).count() == 1 {
            p.send(Event::Message { text: Arc::new(Text::plain(HINT)), overlay: false });
        }
    }
}
