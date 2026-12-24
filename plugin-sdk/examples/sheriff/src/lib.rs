//! Keeps order: `/warn <who> <reason>` (whoever has three warnings is out for a day), `/timeout <who>
//! <time> <reason>`, `/sheriff bans` for the list of who is banned, where a press on a name lifts the
//! ban, `/sheriff record <who>`, and `/sheriff guests false` to let nobody in who is not on the allow
//! list.
//!
//! The bans are the server's own, so `/banlist` and `/pardon` know them, too. Whoever has the
//! permission `sheriff.notice` hears of every ban and of every new operator, whoever made them.

use flint_plugin::prelude::*;
use flint_plugin::{storage, warn};
use std::collections::HashMap;

/// So many warnings are too many, and what they are worth, in seconds.
const TOO_MANY: usize = 3;
const DAY: u64 = 86_400;

#[derive(Default)]
struct Sheriff {
    /// The lists of bans that are open: whom each button stands for.
    open: HashMap<u32, Vec<String>>,
}

/// The reasons somebody was warned for.
fn warnings(who: &KnownPlayer) -> Vec<String> {
    storage::get(&who.uuid).map(|kept| kept.lines().map(str::to_string).collect()).unwrap_or_default()
}

/// The names that commands complete.
fn know_names() {
    let names: Vec<String> = server::known_players().into_iter().map(|k| k.name).collect();
    if let Err(why) = server::set_command_names("people", &names) {
        warn!("the names of players cannot be completed: {why}");
    }
}

/// Everybody who is told of such things, and the log.
fn notice(what: &str) {
    flint_plugin::info!("{what}");
    for p in server::online_players().iter().filter(|p| p.has_permission("sheriff.notice")) {
        p.send_message(&format!("§6[Sheriff] §f{what}"));
    }
}

/// How long a ban goes on: `3 h`, `for good`.
fn how_long(ban: &Ban) -> String {
    match ban.left() {
        None => "for good".into(),
        Some(s) if s > DAY - 60 => format!("{} d", s.div_ceil(DAY)),
        Some(s) if s > 3600 - 60 => format!("{} h", s.div_ceil(3600)),
        Some(s) => format!("{} min", s.div_ceil(60)),
    }
}

fn warn(who: &KnownPlayer, why: &str, by: &str) -> Result<(), String> {
    let mut all = warnings(who);
    all.push(why.replace('\n', " "));
    if all.len() < TOO_MANY {
        storage::set(&who.uuid, all.join("\n"))?;
        if let Some(p) = who.player() {
            p.send_title("§cWarning", why);
        }
        server::reply(&format!("{} has {} of {TOO_MANY} warnings", who.name, all.len()));
        return Ok(());
    }
    // The slate is clean again when they come back.
    storage::delete(&who.uuid);
    who.ban(&format!("Too many warnings: {}", all.join(", ")), Some(DAY), by)?;
    server::reply(&format!("That was one warning too many: {} is out for a day", who.name));
    Ok(())
}

impl Plugin for Sheriff {
    fn enable() -> Result<Self, String> {
        permission::declare("sheriff.notice", "Hears of bans and of new operators", 3)?;
        let who = || part::name("who", "people");
        Command::new("warn").description("Warn a player").op_level(3).form([who(), part::rest("reason")]).register()?;
        Command::new("timeout").description("Send a player away for a while").op_level(3).form([who(), part::time("for"), part::rest("reason")]).register()?;
        Command::new("sheriff")
            .description("Bans, records and guests")
            .op_level(3)
            .form([part::word("bans")])
            .form([part::word("record"), who()])
            .form([part::word("guests"), part::yes_no("open")])
            .register()?;
        know_names();
        Ok(Sheriff::default())
    }

    fn on_join(&mut self, _: Player) -> Outcome {
        know_names();
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, command: String, _: Vec<String>) -> Outcome {
        let given = Command::given();
        let by = sender.player().map_or("Server".to_string(), |p| p.name.clone());
        let why = given.text("reason").unwrap_or_default();
        let who = given.text("who").map(|name| KnownPlayer::find(name).ok_or_else(|| format!("{name} has never been here")));
        let done = match (command.as_str(), who) {
            (_, Some(Err(e))) => Err(e),
            ("warn", Some(Ok(who))) => warn(&who, why, &by),
            ("timeout", Some(Ok(who))) => {
                let seconds = given.whole("for").unwrap_or(0).max(20) as u64 / 20;
                who.ban(why, Some(seconds), &by).map(|ban| server::reply(&format!("{} is out for {}", who.name, how_long(&ban))))
            }
            ("sheriff", Some(Ok(who))) => {
                let banned = who.banned().map_or("may come in".to_string(), |b| format!("is banned {}: {}", how_long(&b), b.reason.unwrap_or_default()));
                server::reply(&format!("{} {banned}. Warnings: {}", who.name, warnings(&who).join(", ")));
                Ok(())
            }
            _ if given.has("guests") => {
                let guests = given.yes_no("open").unwrap_or(true);
                server::set_server_setting("use_allowlist", if guests { "false" } else { "true" })
                    .map(|()| server::reply(if guests { "Everybody may come in" } else { "Only who is on the allow list may come in" }))
            }
            _ => self.show_bans(sender.player().cloned()),
        };
        if let Err(e) = done {
            server::refuse(&e);
        }
        Outcome::Allow
    }

    fn on_form_response(&mut self, p: Player, form: u32, response: FormResponse) -> Outcome {
        if let (Some(bans), FormResponse::Button(n)) = (self.open.remove(&form), response)
            && let Some(who) = bans.get(n as usize)
            && server::lift_ban(who)
        {
            p.send_message("The ban is lifted");
        }
        Outcome::Allow
    }

    fn on_ban(&mut self, ban: Ban, lifted: bool) -> Outcome {
        notice(&match (lifted, &ban.reason) {
            (true, _) => format!("{} may come in again", ban.name),
            (false, Some(why)) => format!("{} banned {} {}: {why}", ban.source, ban.name, how_long(&ban)),
            (false, None) => format!("{} banned {} {}", ban.source, ban.name, how_long(&ban)),
        });
        Outcome::Allow
    }

    fn on_operator(&mut self, who: Operator, was: u8) -> Outcome {
        notice(&match who.level {
            0 => format!("{} is no operator any more", who.name),
            level => format!("{} is an operator of level {level} now (was {was})", who.name),
        });
        Outcome::Allow
    }
}

impl Sheriff {
    fn show_bans(&mut self, to: Option<Player>) -> Result<(), String> {
        let bans = server::bans();
        let line = |b: &Ban| format!("{} ({}): {}", b.name, how_long(b), b.reason.as_deref().unwrap_or("no reason"));
        let Some(p) = to else {
            server::reply(&format!("{} banned\n{}", bans.len(), bans.iter().map(line).collect::<Vec<_>>().join("\n")));
            return Ok(());
        };
        let form = bans.iter().fold(Form::menu("Bans", "Press a name to lift the ban"), |form, b| form.button(&line(b)));
        self.open.insert(p.show_form(&form)?, bans.into_iter().map(|b| b.who).collect());
        Ok(())
    }
}

flint_plugin::export!(Sheriff);
