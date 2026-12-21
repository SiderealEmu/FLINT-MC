//! What a server's staff needs, from the parts of the API that are about one player.
//!
//! - `/fly [speed]` lets you fly in any game mode (again: back on your feet), up to ten
//!   times as fast as creative mode;
//! - `/vanish` takes you out of the sight of everyone who may not use it. You stay hidden
//!   when you come back later, and nobody is told that you left or joined;
//! - `/peek <player> [ender] [look]` opens another player's inventory or ender chest, to
//!   move things in or (with `look`) only to see;
//! - `/bench <station>` opens a crafting table, an anvil and so on wherever you are, and
//!   `/trash` a chest that forgets what is put into it;
//! - `/sky <ticks|weather|reset>` gives you a time of day or a weather of your own;
//! - `/burn <player> <seconds>` and `/chill <player> <seconds>`;
//! - `/far` says how far away you are, `/tag <name>` changes your name in Java's player
//!   list, and `/scout <chunk x> <chunk z>` has a chunk made that nobody has been to.
//!
//! The lines about players joining, leaving and dying are the plugin's own too.

use flint_plugin::prelude::*;
use flint_plugin::{color, storage};

const STATIONS: [(&str, Workstation); 7] = [
    ("crafting", Workstation::CraftingTable),
    ("anvil", Workstation::Anvil),
    ("grindstone", Workstation::Grindstone),
    ("cartography", Workstation::CartographyTable),
    ("loom", Workstation::Loom),
    ("smithing", Workstation::SmithingTable),
    ("stonecutter", Workstation::Stonecutter),
];

struct Staff {
    /// Chunks asked for that are not there yet: who asked, and where.
    scouted: Vec<(i32, ChunkPos)>,
}

fn vanished(p: &Player) -> bool {
    storage::get(&format!("vanished:{}", p.uuid)).is_some()
}

impl Staff {
    fn command(&mut self, p: &Player, command: &str, args: &[&str]) -> Result<Option<String>, String> {
        let other = |name: &str| server::find_player(name).ok_or(format!("{name} is not online"));
        let number = |s: &str| s.parse::<u32>().map_err(|_| format!("{s} is not a number"));
        Ok(Some(match (command, args) {
            ("fly", []) => {
                let allowed = !p.flight().allowed;
                p.allow_flight(allowed);
                if allowed { "You can fly: jump twice.".into() } else { "Back on your feet.".into() }
            }
            ("fly", [speed]) => {
                let speed = speed.parse::<f32>().map_err(|_| format!("{speed} is not a speed"))?;
                p.set_flight(Flight { allowed: true, flying: true, speed });
                format!("Flying at speed {}.", p.flight().speed)
            }
            ("vanish", []) => {
                let key = format!("vanished:{}", p.uuid);
                if vanished(p) {
                    storage::delete(&key);
                    p.show();
                    "Everyone sees you again.".into()
                } else {
                    storage::set(&key, true)?;
                    p.hide(Some("staff.vanish"));
                    let seen = server::online_players().iter().filter(|o| o.id != p.id && o.can_see(p)).count();
                    format!("You are gone. {seen} still see you.")
                }
            }
            ("peek", [name, how @ ..]) => {
                let items = if how.contains(&"ender") { PlayerItems::EnderChest } else { PlayerItems::Inventory };
                p.open_inventory(&other(name)?, items, !how.contains(&"look"))?;
                return Ok(None);
            }
            ("bench", [name]) => {
                let (_, station) = STATIONS.iter().find(|(n, _)| n == name).ok_or(format!("there is no {name}"))?;
                p.open_workstation(*station)?;
                return Ok(None);
            }
            ("trash", []) => {
                server::open_disposal(p.id, "Trash", 3)?;
                return Ok(None);
            }
            ("sky", ["reset"]) => {
                server::set_player_time(p.id, None);
                server::set_player_weather(p.id, None);
                "The world's own sky.".into()
            }
            ("sky", [what]) => {
                let weather = match *what {
                    "clear" => Some(Weather::Clear),
                    "rain" => Some(Weather::Rain),
                    "thunder" => Some(Weather::Thunder),
                    _ => None,
                };
                match weather {
                    Some(w) => server::set_player_weather(p.id, Some(w)),
                    None => server::set_player_time(p.id, Some(PlayerTime { ticks: number(what)?, moving: false })),
                }
                format!("Your sky: {what}.")
            }
            ("burn", [name, seconds]) => {
                server::set_fire_ticks(other(name)?.id, number(seconds)?.saturating_mul(20));
                format!("{name} burns.")
            }
            ("chill", [name, seconds]) => {
                // It thaws by two a tick, and shivers from 140 on.
                server::set_frozen_ticks(other(name)?.id, number(seconds)?.saturating_mul(40).saturating_add(140));
                format!("{name} shivers.")
            }
            ("far", []) => match p.ping() {
                Some(ms) => format!("{ms} ms"),
                None => "Not measured yet.".into(),
            },
            ("tag", [name @ ..]) => {
                let name = name.join(" ").replace('&', "§");
                p.set_list_name(Some(name.as_str()).filter(|n| !n.is_empty()));
                "Changed.".into()
            }
            ("scout", [x, z]) => {
                let at = |s: &str| s.parse::<i32>().map_err(|_| format!("{s} is not a number"));
                self.scouted.push((p.id, ChunkPos { dimension: p.dimension(), x: at(x)?, z: at(z)? }));
                server::schedule(1, 0);
                return Ok(None);
            }
            _ => return Err("see /help".into()),
        }))
    }
}

impl Plugin for Staff {
    fn enable() -> Result<Self, String> {
        permission::declare("staff.vanish", "Vanish, and see who has vanished", 2)?;
        for (name, usage, what) in [
            ("fly", "/fly [speed]", "Fly in any game mode"),
            ("peek", "/peek <player> [ender] [look]", "Open a player's inventory"),
            ("bench", "/bench <station>", "Open a workstation"),
            ("trash", "/trash", "Throw items away"),
            ("sky", "/sky <ticks|clear|rain|thunder|reset>", "A time or weather of your own"),
            ("burn", "/burn <player> <seconds>", "Set a player on fire"),
            ("chill", "/chill <player> <seconds>", "Freeze a player"),
            ("far", "/far", "How long a message takes to you and back"),
            ("tag", "/tag [name]", "Your name in the player list"),
            ("scout", "/scout <chunk x> <chunk z>", "Have a chunk made"),
        ] {
            Command::new(name).description(what).usage(usage).op_level(2).register()?;
        }
        Command::new("vanish").description("Disappear, or come back").op_level(2).permission("staff.vanish").register()?;
        // After a reload: whoever had vanished still has.
        for p in server::online_players().iter().filter(|p| vanished(p)) {
            p.hide(Some("staff.vanish"));
        }
        Ok(Staff { scouted: Vec::new() })
    }

    fn on_announce(&mut self, player: Player, kind: Announcement, message: String) -> ChatOutcome {
        if vanished(&player) {
            if kind == Announcement::Join {
                player.hide(Some("staff.vanish"));
            }
            return ChatOutcome::Cancel;
        }
        ChatOutcome::Rewrite(match kind {
            Announcement::Join => format!("{}+ {}{}", color::GREEN, color::GRAY, player.name),
            Announcement::Quit => format!("{}- {}{}", color::RED, color::GRAY, player.name),
            Announcement::Death => format!("{}{message}", color::DARK_RED),
        })
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("Only players can do that.");
            return Outcome::Allow;
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match self.command(&p, &command, &args) {
            Ok(Some(line)) => server::reply(&line),
            Ok(None) => {}
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
        Some(match (command.as_str(), args.len()) {
            ("bench", 1) => STATIONS.iter().map(|(n, _)| n.to_string()).collect(),
            ("sky", 1) => ["clear", "rain", "thunder", "reset"].map(String::from).to_vec(),
            ("peek" | "burn" | "chill", 1) => server::online_players().into_iter().map(|p| p.name).collect(),
            ("peek", _) => ["ender", "look"].map(String::from).to_vec(),
            _ => Vec::new(),
        })
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        self.scouted.retain(|&(who, chunk)| {
            let ready = server::load_chunk(chunk);
            if ready {
                let (x, z) = (chunk.x * 16 + 8, chunk.z * 16 + 8);
                let top = server::highest_block(chunk.dimension, x, z).unwrap_or_default();
                server::send_message(who, &format!("Chunk {} {} is there: the ground at {x} {z} is at {top}.", chunk.x, chunk.z));
            }
            !ready
        });
        if !self.scouted.is_empty() {
            server::schedule(5, 0);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Staff);
