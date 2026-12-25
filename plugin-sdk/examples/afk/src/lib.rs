//! Who is away from the keyboard.
//!
//! - Whoever does nothing for a while (`after`, five minutes at first) is away: their name in the
//!   player list turns grey, the others read it, and the night passes without them. The first thing
//!   they do brings them back.
//! - `/afk [why]` says so at once, and so does "Take a break" in the server's menu (`/menu`, Java's
//!   pause screen, Bedrock's settings).
//! - With the setting `kick` they leave the server after that long, but for whoever may stay
//!   (`afk.stay`).
//!
//! `/plugins settings afk` changes the times.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

const SECOND: u32 = 20;

/// Somebody who is away.
struct Away {
    why: String,
    /// The tick in which that began.
    since: u64,
}

#[derive(Default)]
struct Afk {
    away: HashMap<i32, Away>,
}

/// For how many seconds somebody has done nothing.
fn idle(p: &Player) -> u64 {
    p.idle().as_secs()
}

/// A setting that is a time, in seconds. None: 0, which switches it off.
fn seconds(setting: &str) -> Option<u64> {
    Some(settings::time(setting) as u64 / SECOND as u64).filter(|&s| s > 0)
}

impl Afk {
    fn leaves(&mut self, p: &Player, why: &str) {
        let said = if why.is_empty() { String::new() } else { format!(": {why}") };
        server::broadcast(&format!("{}{} is away{said}", color::GRAY, p.name));
        p.set_list_name(Some(&format!("{}{} (away)", color::GRAY, p.name)));
        p.set_unnoticed_by(p.unnoticed_by() | Onlookers::SLEEPERS);
        self.away.insert(p.id, Away { why: why.to_string(), since: server::current_tick() });
    }

    fn returns(&mut self, p: &Player) {
        if self.away.remove(&p.id).is_some() {
            p.set_list_name(None);
            p.set_unnoticed_by(p.unnoticed_by() - Onlookers::SLEEPERS);
            server::broadcast(&format!("{}{} is back", color::GRAY, p.name));
        }
    }

    /// Whether somebody who is away has done something since. (Not in the first two seconds: they
    /// may still let go of the keys.)
    fn stirs(&self, p: &Player) -> bool {
        let gone = |a: &Away| (server::current_tick() - a.since) / SECOND as u64;
        self.away.get(&p.id).is_some_and(|a| idle(p) + 2 < gone(a))
    }
}

impl Plugin for Afk {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::time("after", 5 * 60 * SECOND, "Whoever does nothing for this long is away. 0: only who says so."),
            Setting::time("kick", 0, "Whoever does nothing for this long has to go. 0: nobody."),
        ])
    }

    fn enable() -> Result<Self, String> {
        permission::declare("afk.stay", "Stay on the server however long one is away", 2)?;
        Command::new("afk").description("Say that you are away").form([]).form([part::rest("why")]).register()?;
        server::set_menu_entry(&MenuEntry::new("break", "Take a break").about("Tell the others that you are away").with_item("minecraft:clock"))?;
        server::schedule(SECOND, SECOND);
        Ok(Afk::default())
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        let (after, kick) = (seconds("after"), seconds("kick"));
        for p in server::online_players() {
            let away = self.away.contains_key(&p.id);
            if away && self.stirs(&p) {
                self.returns(&p);
            } else if kick.is_some_and(|most| idle(&p) >= most) && !p.has_permission("afk.stay") {
                p.kick("You were away for too long");
            } else if !away && after.is_some_and(|most| idle(&p) >= most) {
                self.leaves(&p, "");
            }
        }
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            let list: Vec<String> = server::online_players().iter().filter_map(|p| Some(format!("{} {}", p.name, self.away.get(&p.id)?.why))).collect();
            server::reply(&format!("{} away: {}", list.len(), list.join(", ")));
            return Outcome::Allow;
        };
        if self.away.contains_key(&p.id) {
            self.returns(p);
        } else {
            self.leaves(p, Command::given().text("why").unwrap_or_default());
        }
        Outcome::Allow
    }

    fn on_menu_entry(&mut self, player: Player, _entry: String) -> Outcome {
        if !self.away.contains_key(&player.id) {
            self.leaves(&player, "taking a break");
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.away.remove(&player.id);
        Outcome::Allow
    }
}

flint_plugin::export!(Afk);
