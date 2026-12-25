//! An agenda: what happens on the server at which time of the day and day of the week.
//!
//! The owner writes it into the plugin's settings (`/plugins settings agenda`, or the file), a line for each
//! thing: what it is, when it is, and the command that does it.
//!
//! ```toml
//! [agenda]
//! tasks = [
//!     "The party > fri 20:00 > say The party begins: come to the spawn",
//!     "Good morning > 7:00 > time set day",
//!     "New Year > 2027-01-01 00:00 > summon firework_rocket 0 80 0",
//! ]
//! [stop]
//! times = ["mon-fri 5:00"]
//! ```
//!
//! - `/agenda` shows everybody what comes next, by the clocks where the server stands; who comes in
//!   within the last hour before something reads it on their screen, once their game shows one.
//! - The server can stop at set times, for whatever starts it again to do so: players are told ten
//!   minutes ahead, five, one, and then every second from ten.
//!
//! The clock is `server::schedule_at`: `on_timer` comes when it shows one of the times.

use flint_plugin::color;
use flint_plugin::prelude::*;

/// One line of the owner's list.
struct Task {
    name: String,
    time: String,
    command: String,
    /// The number of its timer.
    timer: u32,
}

/// How many seconds before the server stops players hear of it.
const WARNINGS: [u64; 14] = [600, 300, 60, 30, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1];

#[derive(Default)]
struct Agenda {
    tasks: Vec<Task>,
    /// What is wrong with the owner's list.
    mistakes: Vec<String>,
    /// When the server stops next, and how many seconds there were until then at the last look.
    stops: Option<(u64, u64)>,
    /// The timer that looks every second.
    second: Option<u32>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `3 d 4 h`, `4 h 10 min`, `25 minutes`, `40 seconds`.
fn long(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    let of = |n: u64, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    match seconds {
        86_400.. => format!("{days} d {hours} h"),
        3600.. => format!("{hours} h {minutes} min"),
        60.. => of(minutes, "minute"),
        _ => of(seconds, "second"),
    }
}

impl Agenda {
    /// Read the owner's list, and have the timers set for it.
    fn read(&mut self) {
        self.tasks.drain(..).for_each(|t| server::cancel_task(t.timer));
        self.second.take().into_iter().for_each(server::cancel_task);
        self.mistakes.clear();
        for line in settings::texts("agenda.tasks") {
            let mut parts = line.splitn(3, '>').map(|p| p.trim().to_string());
            let (Some(name), Some(time), Some(command)) = (parts.next(), parts.next(), parts.next()) else {
                self.mistakes.push(format!("\"{line}\" is not like \"The party > fri 20:00 > say Come to the spawn\""));
                continue;
            };
            match server::schedule_at(&[&time]) {
                Ok(timer) => self.tasks.push(Task { name, time, command, timer }),
                Err(e) => self.mistakes.push(e),
            }
        }
        self.plan_stop();
        for m in &self.mistakes {
            flint_plugin::warn!("{m}");
        }
    }

    /// When the server stops next.
    fn plan_stop(&mut self) {
        let times = settings::texts("stop.times");
        if times.is_empty() {
            self.stops = None;
            return;
        }
        match server::next_time(&times) {
            Ok(at) => self.stops = at.map(|at| (at, at.saturating_sub(now()))),
            Err(e) => self.mistakes.push(e),
        }
        if self.stops.is_some() && self.second.is_none() {
            self.second = Some(server::schedule(20, 20));
        }
    }

    /// A second went by: players may have to hear that the server stops soon.
    fn count_down(&mut self) {
        let Some((at, was)) = self.stops else { return };
        let left = at.saturating_sub(now());
        if left == 0 {
            server::run_command(&settings::text("stop.command"));
            return self.plan_stop();
        }
        self.stops = Some((at, left));
        // (Of those that went by since the last look, the last.)
        let Some(warning) = WARNINGS.iter().rev().find(|w| (left..was).contains(*w)) else { return };
        let says = format!("The server starts again in {}", long(*warning));
        for p in server::online_players() {
            if *warning > 10 {
                p.send_message(&format!("{}{says}", color::GOLD));
            } else {
                p.send_title(&warning.to_string(), "until the server starts again");
            }
        }
    }

    /// What is to come, the next first: its name and when.
    fn coming(&self) -> Vec<(&str, u64)> {
        let next = |t: &Task| server::next_time(&[&t.time]).ok().flatten();
        let mut all: Vec<(&str, u64)> = self.tasks.iter().filter_map(|t| Some((t.name.as_str(), next(t)?))).collect();
        all.extend(self.stops.map(|(at, _)| ("The server starts again", at)));
        all.sort_by_key(|(_, at)| *at);
        all
    }

    /// The answer to `/agenda`.
    fn show(&self, to: &CommandSender) {
        let coming = self.coming();
        if coming.is_empty() {
            server::reply("Nothing is planned.");
        }
        let now = now();
        for (name, at) in coming.iter().take(10) {
            let when = ClockTime::at(*at);
            server::reply(&format!(
                "{}{} {}{}: {name} {}(in {})",
                color::AQUA,
                &when.day_name()[..3],
                when,
                color::WHITE,
                color::GRAY,
                long(at.saturating_sub(now))
            ));
        }
        if to.is_op(2) {
            self.mistakes.iter().for_each(|m| server::reply(&format!("{}{m}", color::RED)));
        }
    }
}

impl Plugin for Agenda {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::texts("agenda.tasks", &[], "What happens when, a line for each: its name > the time > the command. A time is 20:00, sat 20:00, mon-fri 17:00, *:30 (every hour) or 2027-01-01 00:00."),
            Setting::texts("stop.times", &[], "When the server stops, for what runs it to start it again: 5:00, or mon-fri 5:00."),
            Setting::text("stop.command", "stop", "The command that it does so with."),
        ])
    }

    fn enable() -> Result<Self, String> {
        Command::new("agenda").description("What happens on the server, and when").register()?;
        let mut agenda = Agenda::default();
        agenda.read();
        Ok(agenda)
    }

    fn on_settings_change(&mut self, _settings: Vec<String>) -> Outcome {
        self.read();
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        self.show(&sender);
        Outcome::Allow
    }

    fn on_timer(&mut self, timer: u32) -> Outcome {
        if self.second == Some(timer) {
            self.count_down();
        } else if let Some(t) = self.tasks.iter().find(|t| t.timer == timer) {
            flint_plugin::info!("{}: /{}", t.name, t.command);
            server::run_command(&t.command);
        }
        Outcome::Allow
    }

    /// (`on_join` would be too early for it: they still look at a loading screen then.)
    fn on_ready(&mut self, player: Player) -> Outcome {
        if let Some((name, at)) = self.coming().first() {
            let left = at.saturating_sub(now());
            if left < 3600 {
                player.send_title(name, &format!("in {}, at {}", long(left), ClockTime::at(*at).time()));
            }
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Agenda);
