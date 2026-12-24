//! What players see around the game, as the owner writes it in `plugins/board/board.txt`: a sidebar,
//! what stands above and below the player list, names there and above heads, and lines of chat.
//!
//! The texts hold words in braces, which the game or any other plugin fills in: `{player.health}`,
//! `{server.online}`, `{bank.balance}`. So this plugin shows what a bank, a claims plugin or one
//! that is yet to be written knows, and has heard of none of them. `/plugins words` lists them.
//!
//! - `/board`: a player's own sidebar, away and back;
//! - `/board reload`: read the file again (`board.reload`, operators of level 3).

use flint_plugin::prelude::*;
use flint_plugin::{color, data_dir, storage};
use std::collections::HashMap;

const FILE: &str = "board.txt";
const DEFAULT: &str = "\
# What players see around the game. Delete a part, with its name in brackets, and it is as the
# game has it. /board reload reads this file again.
#
# Words in braces stand for something: /plugins words lists them all, and after a | is what
# to say if there is nothing. & with a digit or letter is a colour (&6 gold, &7 grey) or a
# style (&l bold, &o slanted, &r neither). Prefixes are given with
#   /perm group vip set prefix \"&6[VIP] \"

# At the right edge of the screen: a title, then up to 15 lines.
[sidebar]
&6&lWelcome
&7Name: &f{player}
&7Coins: &f{bank.balance|none}
&7Online: &a{server.online}&7 of {server.max}
&7Place: &f{player.x} {player.y} {player.z}

# Above and below the player list (Java).
[top]
&6&lWelcome, {player}

[bottom]
&7{server.time}, day {server.day}

# A name in the player list.
[list]
{player.prefix}{player}{player.suffix}

# A name above somebody's head.
[name]
{player.prefix}{player}{player.suffix}

# A line of chat.
[chat]
{player.prefix}&f{player}{player.suffix}&7: &f{message}
";

/// The parts of the file, by their names: their lines, with their colours.
type Texts = HashMap<String, Vec<String>>;

fn read(text: &str) -> Result<Texts, String> {
    let mut texts = Texts::new();
    let mut part = None;
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with('#')) {
        if let Some(name) = line.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if !["sidebar", "top", "bottom", "list", "name", "chat"].contains(&name) {
                return Err(format!("line {} of {FILE}: there is no part [{name}]", n + 1));
            }
            part = Some(texts.entry(name.to_string()).or_default());
        } else if let Some(lines) = &mut part {
            lines.push(color::codes(line));
        } else if !line.trim().is_empty() {
            return Err(format!("line {} of {FILE} stands before the first part, such as [sidebar]", n + 1));
        }
    }
    // (Empty lines before the next part are only there to be read more easily.)
    for lines in texts.values_mut() {
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
    }
    texts.retain(|_, lines| !lines.is_empty());
    Ok(texts)
}

fn load() -> Result<Texts, String> {
    let path = data_dir().join(FILE);
    if !path.exists() {
        std::fs::write(&path, DEFAULT).map_err(|e| format!("cannot write {FILE}: {e}"))?;
    }
    read(&std::fs::read_to_string(&path).map_err(|e| format!("cannot read {FILE}: {e}"))?)
}

/// What a player was shown last. (What stays the same is not sent again.)
#[derive(Default, PartialEq)]
struct Shown {
    sidebar: Vec<String>,
    around: [String; 2],
    list: String,
    name: String,
}

struct Board {
    texts: Texts,
    shown: HashMap<i32, Shown>,
}

/// Whether a player wants no sidebar.
fn without(player: &Player) -> bool {
    storage::get(&format!("without/{}", player.uuid)).is_some()
}

impl Board {
    /// A part of the file as it is for a player. Empty: it is not there.
    fn part(&mut self, name: &str, player: &Player) -> String {
        let text = self.texts.get(name).map(|lines| lines.join("\n")).unwrap_or_default();
        words::fill_in(self, &text, Some(player))
    }

    fn show(&mut self, player: &Player) {
        let sidebar = if without(player) { String::new() } else { self.part("sidebar", player) };
        let now = Shown {
            sidebar: sidebar.lines().map(String::from).collect(),
            around: [self.part("top", player), self.part("bottom", player)],
            list: self.part("list", player),
            name: self.part("name", player),
        };
        let was = self.shown.remove(&player.id).unwrap_or_default();
        if now.sidebar != was.sidebar {
            match now.sidebar.split_first() {
                Some((title, lines)) => player.set_sidebar(title, &lines.iter().take(15).map(String::as_str).collect::<Vec<_>>()),
                None => player.clear_sidebar(),
            }
        }
        if now.around != was.around {
            player.set_tab_list(&now.around[0], &now.around[1]);
        }
        if now.list != was.list {
            player.set_list_name(Some(now.list.as_str()).filter(|l| !l.is_empty()));
        }
        if now.name != was.name {
            // (What is before the name and what is behind it.)
            let tag = now.name.split_once(&player.name).map(|(before, after)| NameTag::new().prefix(before).suffix(after));
            if let Err(e) = player.set_name_tag(tag.as_ref()) {
                flint_plugin::warn!("[name] in {FILE}: {e}");
            }
        }
        self.shown.insert(player.id, now);
    }

    fn show_all(&mut self) {
        for player in server::online_players() {
            self.show(&player);
        }
    }
}

impl Plugin for Board {
    fn info(info: PluginInfo) -> PluginInfo {
        // (What other plugins make of a message is in the line.)
        info.asked_last()
    }

    fn enable() -> Result<Self, String> {
        permission::declare("board.reload", "Read the board's texts again", 3)?;
        Command::new("board").description("Your sidebar, away and back").form([]).form([part::word("reload")]).register()?;
        server::schedule(20, 20);
        Ok(Board { texts: load()?, shown: HashMap::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        match (args.first().map(String::as_str), sender.player()) {
            (Some("reload"), player) => {
                if player.is_some_and(|p| !p.has_permission("board.reload")) {
                    server::refuse("Only the server's team may do that");
                    return Outcome::Allow;
                }
                match load() {
                    Ok(texts) => {
                        self.texts = texts;
                        self.show_all();
                        server::reply(&format!("§aRead {FILE} again"));
                    }
                    Err(e) => server::refuse(&e),
                }
            }
            (_, Some(player)) => {
                let key = format!("without/{}", player.uuid);
                let away = !without(player);
                if away && let Err(e) = storage::set(&key, "") {
                    server::refuse(&e);
                    return Outcome::Allow;
                } else if !away {
                    storage::delete(&key);
                }
                self.show(player);
                server::reply(if away { "§7Your sidebar is away. §f/board§7 has it back" } else { "§7Here it is" });
            }
            _ => server::refuse("Only players have a sidebar"),
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        self.show_all();
        Outcome::Allow
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        self.show(&player);
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.shown.remove(&player.id);
        Outcome::Allow
    }

    fn on_chat(&mut self, player: Player, _message: String) -> ChatOutcome {
        match self.part("chat", &player) {
            line if line.is_empty() => ChatOutcome::Allow,
            line => ChatOutcome::Format(line),
        }
    }
}

flint_plugin::export!(Board);
