//! What a server's staff needs, from the parts of the API that are about one player.
//!
//! - `/fly [speed]` lets you fly in any game mode (again: back on your feet), up to ten
//!   times as fast as creative mode;
//! - `/vanish` takes you out of the sight of everyone who may not use it, and out of the notice
//!   of mobs, pressure plates, commands and the like (`Player::vanish`). You stay hidden
//!   when you come back later, and nobody is told that you left or joined;
//! - `/peek <player> [ender] [look]` opens another player's inventory or ender chest, to
//!   move things in or (with `look`) only to see. They need not be online;
//! - `/seen <player>` says when somebody was last here, and where, and `/bring <player>` takes
//!   them to you, or has them come back where you are;
//! - `/plays <player>` says what somebody plays with (the version, the device, a keyboard or a
//!   touch screen) and for how long they have done nothing, and `/count <selector>` how many a
//!   selector finds from where you stand (`/count @e[type=cow,distance=..20]`);
//! - `/bench <station>` opens a crafting table, an anvil and so on wherever you are, and
//!   `/trash` a chest that forgets what is put into it;
//! - `/sky <ticks|weather|reset>` gives you a time of day or a weather of your own;
//! - `/view <chunks|off>` lets you see farther than the server lets others, or less far;
//! - `/burn <player> <seconds>` and `/chill <player> <seconds>`;
//! - `/far` says how far away you are, `/tag <name>` changes your name in the player list,
//!   and `/scout <chunk x> <chunk z>` has a chunk made that nobody has been to;
//! - `/rank <player> <colour> <prefix>` gives a player a rank to wear above their head, and
//!   the first place in the player list (`/rank <player> off` takes it back, `/rank <player>
//!   hide` shows no name at all);
//! - `/call <words>` calls for help: everyone reads it, with words to click on that take
//!   them there or answer;
//! - staff read what the server's anti-cheat finds wrong with a player, with a word to click on that
//!   takes them there. `/suspects [player]` says what there was so far, and `/trust <player>` has
//!   everything of theirs go through (`/trust <player> off`: no more);
//! - whoever has the permission `staff.slot` comes in even if the server is full;
//! - `/listing <text>` has the server list say something else (`|` starts a second line),
//!   `/listing reset` what it said before;
//! - `/lineup` says how every plugin in the folder is doing, and `/lineup <on|off> <plugin>`
//!   switches one, for whoever may use `/plugins`.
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

/// How often something has to be wrong within a minute before staff hear of it, which is once a
/// minute. (A bad line alone can look odd now and then.)
const OFTEN: u32 = 3;
const MINUTE: u64 = 1200;

struct Staff {
    /// What staff were told of: whose, what, and in which tick.
    told: Vec<(String, Suspicion, u64)>,
    /// Chunks asked for that are not there yet: who asked, and where.
    scouted: Vec<(i32, ChunkPos)>,
}

/// How long ago that was, in words.
fn ago(then: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    match now.saturating_sub(then) {
        s @ 0..60 => format!("{s} seconds"),
        s @ 60..3600 => format!("{} minutes", s / 60),
        s @ 3600..86400 => format!("{} hours", s / 3600),
        s => format!("{} days", s / 86400),
    }
}

/// What was wrong, in a word or two.
fn named(what: Suspicion) -> &'static str {
    match what {
        Suspicion::Speed => "speed",
        Suspicion::Flight => "flying",
        Suspicion::Pace => "a fast clock",
        Suspicion::Landing => "falls without harm",
        Suspicion::Walls => "walking through blocks",
        Suspicion::Reach => "long arms",
        Suspicion::ThroughWall => "blows through walls",
        Suspicion::ManyAtOnce => "several targets at once",
        Suspicion::DigSpeed => "fast digging",
        Suspicion::HiddenBlock => "digging behind blocks",
        Suspicion::FarSide => "clicks on far sides",
    }
}

fn trusted(p: &Player) -> bool {
    storage::get(&format!("trusted:{}", p.uuid)).is_some()
}

fn vanished(p: &Player) -> bool {
    storage::get(&format!("vanished:{}", p.uuid)).is_some()
}

impl Staff {
    fn command(&mut self, p: &Player, command: &str, args: &[&str]) -> Result<Option<String>, String> {
        let other = |name: &str| server::find_player(name).ok_or(format!("{name} is not online"));
        let known = |name: &str| KnownPlayer::find(name).ok_or(format!("{name} has never been here"));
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
                    p.appear();
                    "Everyone sees you again.".into()
                } else {
                    storage::set(&key, true)?;
                    p.vanish(Some("staff.vanish"));
                    let seen = server::online_players().iter().filter(|o| o.id != p.id && o.can_see(p)).count();
                    format!("You are gone. {seen} still see you.")
                }
            }
            ("peek", [name, how @ ..]) => {
                let items = if how.contains(&"ender") { PlayerItems::EnderChest } else { PlayerItems::Inventory };
                p.open_items_of(&known(name)?, items, !how.contains(&"look"))?;
                return Ok(None);
            }
            ("seen", [name]) => {
                let who = known(name)?;
                let at = who.location().map_or(String::new(), |l| format!("at {:.0} {:.0} {:.0}", l.x, l.y, l.z));
                match who.away() {
                    Some(a) => format!("{} was here {} ago, {at}, at level {}.", who.name, ago(a.last_seen), a.level),
                    None => format!("{} is online, {at}.", who.name),
                }
            }
            ("bring", [name]) => {
                let who = known(name)?;
                who.move_to(p.location)?;
                match who.online {
                    Some(_) => format!("{} is here.", who.name),
                    None => format!("{} will come back here.", who.name),
                }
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
            ("view", ["off"]) => {
                p.set_view_distance(None);
                "You see as far as everybody.".into()
            }
            ("view", [chunks]) => {
                let chunks = chunks.parse().ok().filter(|c| (2..=32).contains(c)).ok_or("2 to 32 chunks")?;
                p.set_view_distance(Some(chunks));
                format!("You see up to {chunks} chunks far, if your game is set so.")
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
                server::set_on_fire(other(name)?.id, number(seconds)?.saturating_mul(20));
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
            ("rank", [name, "off"]) => {
                let o = other(name)?;
                o.set_name_tag(None)?;
                o.set_list_order(0);
                format!("{} has no rank.", o.name)
            }
            ("rank", [name, "hide"]) => {
                other(name)?.set_name_tag(Some(&NameTag::new().hidden()))?;
                format!("Nobody can read {name}'s name.")
            }
            ("rank", [name, colour, rank @ ..]) if !rank.is_empty() => {
                let o = other(name)?;
                let colour = TextColour::named(colour).ok_or(format!("{colour} is not a colour"))?;
                let rank = rank.join(" ").replace('&', "§");
                o.set_name_tag(Some(&NameTag::new().prefix(&format!("{rank} ")).colour(colour)))?;
                o.set_list_order(1);
                format!("{} is {}{} now.", o.name, o.name_tag().map_or(String::new(), |t| t.prefix), o.name)
            }
            ("call", words) if !words.is_empty() => {
                server::broadcast_parts(&[
                    MessagePart::new(&format!("{}{} needs help: {}{} ", color::YELLOW, p.name, color::WHITE, words.join(" "))),
                    MessagePart::new("§a[Go there]").hover(&format!("Teleport to {}", p.name)).runs(&format!("tp {}", p.name)),
                    MessagePart::new(" "),
                    MessagePart::new("§b[Answer]").hover("Write to them").suggests(&format!("/msg {} ", p.name)),
                ])?;
                return Ok(None);
            }
            ("suspects", names) => {
                let all = match names {
                    [name] => vec![other(name)?],
                    _ => server::online_players(),
                };
                let found = |p: &Player| p.suspicions().iter().map(|(what, times)| format!("{} ({times} times)", named(*what))).collect::<Vec<_>>().join(", ");
                let lines: Vec<String> = all.iter().map(|p| (p, found(p))).filter(|f| !f.1.is_empty()).map(|(p, f)| format!("{}: {f}", p.name)).collect();
                if lines.is_empty() { "Nothing was wrong.".into() } else { lines.join("\n") }
            }
            ("trust", [name]) => {
                let who = other(name)?;
                storage::set(&format!("trusted:{}", who.uuid), true)?;
                format!("Whatever {} does goes through.", who.name)
            }
            ("trust", [name, "off"]) => {
                let who = other(name)?;
                storage::delete(&format!("trusted:{}", who.uuid));
                format!("{} is looked at like everybody else.", who.name)
            }
            ("listing", ["reset"]) => {
                server::set_server_list(None)?;
                "The server list says what it always did.".into()
            }
            ("listing", words) if !words.is_empty() => {
                let online = server::online_players().into_iter().filter(|p| !vanished(p));
                let text = words.join(" ").replace('&', "§").replace('|', "\n");
                let list = online.fold(ServerList::new().motd(&text), |l, p| l.line(&format!("{}{}", color::GOLD, p.name)));
                server::set_server_list(Some(&list))?;
                "The server list says so.".into()
            }
            ("lineup", []) => {
                let one = |s: PluginStanding| match s.state {
                    PluginState::Running => format!("{} runs ({} commands)", s.info.id, s.commands.len()),
                    PluginState::Off => format!("{} is off", s.info.id),
                    PluginState::Stopped(why) => format!("{} does not run: {why}", s.info.id),
                };
                server::plugin_standings().into_iter().map(one).chain(server::plugin_problems()).collect::<Vec<_>>().join("; ")
            }
            ("plays", [name]) => {
                let who = other(name)?;
                let with = who.client().ok_or(format!("{name} is gone"))?;
                // (A Java game does not say what it runs on, but what it calls itself.)
                let on = [with.device, with.brand].into_iter().find(|s| !s.is_empty()).map(|s| format!(" ({s})")).unwrap_or_default();
                let by = match with.controls {
                    Controls::Keyboard => "a keyboard",
                    Controls::Touch => "a touch screen",
                    Controls::Controller => "a controller",
                };
                let game = if who.edition == Edition::Java { "Java" } else { "Bedrock" };
                format!(
                    "{} plays {game} {}{on} with {by}, sees {} chunks far, and has done nothing for {} seconds.",
                    who.name,
                    with.version,
                    with.view_distance,
                    who.idle().as_secs()
                )
            }
            ("count", [selector @ ..]) => {
                let found = p.select(&selector.join(" "))?;
                let first: Vec<&str> = found.iter().take(3).map(|e| e.kind.as_str()).collect();
                format!("{} found: {}", found.len(), first.join(", "))
            }
            ("lineup", [way @ ("on" | "off"), id]) => {
                // Flint asks whether the player may, and tells them how it went.
                server::run_command_as(p.id, &format!("plugins {way} {id}"));
                return Ok(None);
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
        permission::declare("staff.slot", "Join when the server is full", 2)?;
        permission::declare("staff.suspects", "Read what the anti-cheat finds wrong", 2)?;
        permission::declare("staff.vanish", "Vanish, and see who has vanished", 2)?;
        for (name, usage, what) in [
            ("fly", "/fly [speed]", "Fly in any game mode"),
            ("peek", "/peek <player> [ender] [look]", "Open a player's inventory"),
            ("seen", "/seen <player>", "When somebody was last here"),
            ("bring", "/bring <player>", "Take somebody to you"),
            ("bench", "/bench <station>", "Open a workstation"),
            ("trash", "/trash", "Throw items away"),
            ("sky", "/sky <ticks|clear|rain|thunder|reset>", "A time or weather of your own"),
            ("view", "/view <2 to 32|off>", "How far you see"),
            ("burn", "/burn <player> <seconds>", "Set a player on fire"),
            ("chill", "/chill <player> <seconds>", "Freeze a player"),
            ("far", "/far", "How long a message takes to you and back"),
            ("tag", "/tag [name]", "Your name in the player list"),
            ("rank", "/rank <player> <colour|hide|off> [prefix]", "What stands before a player's name"),
            ("suspects", "/suspects [player]", "What the anti-cheat found wrong"),
            ("trust", "/trust <player> [off]", "Let through whatever a player does"),
            ("listing", "/listing <text|reset>", "What the server list says"),
            ("scout", "/scout <chunk x> <chunk z>", "Have a chunk made"),
            ("plays", "/plays <player>", "What somebody plays with"),
            ("count", "/count <selector>", "How many a selector finds"),
            ("lineup", "/lineup [on|off] [plugin]", "How the plugins are doing"),
        ] {
            Command::new(name).description(what).usage(usage).op_level(2).register()?;
        }
        Command::new("call").description("Call for help").usage("/call <words>").register()?;
        Command::new("vanish").description("Disappear, or come back").op_level(2).permission("staff.vanish").register()?;
        // After a reload: whoever had vanished still has.
        for p in server::online_players().iter().filter(|p| vanished(p)) {
            p.vanish(Some("staff.vanish"));
        }
        Ok(Staff { told: Vec::new(), scouted: Vec::new() })
    }

    fn on_login(&mut self, _name: String, uuid: String, _edition: Edition, _address: Option<String>) -> LoginOutcome {
        if permission::of(&uuid, "staff.slot") { LoginOutcome::Admit } else { LoginOutcome::Allow }
    }

    fn on_suspicion(&mut self, player: Player, what: Suspicion, details: String, times: u32, prevents: bool) -> SuspicionOutcome {
        if trusted(&player) {
            return SuspicionOutcome::LetThrough;
        }
        let now = server::current_tick();
        self.told.retain(|t| now < t.2 + MINUTE);
        if times < OFTEN || self.told.iter().any(|t| t.0 == player.uuid && t.1 == what) {
            return SuspicionOutcome::Allow;
        }
        self.told.push((player.uuid.clone(), what, now));
        let so = if prevents { "" } else { " (it goes through)" };
        let line = [
            MessagePart::new(&format!("{}{}{} {details}{so} ", color::RED, player.name, color::GRAY)),
            MessagePart::new("§a[Look]").hover(&format!("Teleport to {}", player.name)).runs(&format!("tp {}", player.name)),
            MessagePart::new(" "),
            MessagePart::new("§b[Trust]").hover("Let through whatever they do").suggests(&format!("/trust {}", player.name)),
        ];
        for p in server::online_players().iter().filter(|p| p.has_permission("staff.suspects")) {
            if let Err(why) = p.send_parts(&line) {
                flint_plugin::warn!("{} was not told: {why}", p.name);
            }
        }
        SuspicionOutcome::Allow
    }

    fn on_announce(&mut self, player: Player, kind: Announcement, message: String) -> ChatOutcome {
        if vanished(&player) {
            if kind == Announcement::Join {
                player.vanish(Some("staff.vanish"));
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
            ("rank", 2) => ["red", "gold", "green", "aqua", "blue", "light_purple", "hide", "off"].map(String::from).to_vec(),
            ("peek" | "seen" | "bring", 1) => server::known_players().into_iter().map(|p| p.name).collect(),
            ("trust", 2) => vec!["off".into()],
            ("plays" | "burn" | "chill" | "rank" | "suspects" | "trust", 1) => server::online_players().into_iter().map(|p| p.name).collect(),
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
