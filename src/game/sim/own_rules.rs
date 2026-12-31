//! What a dimension has for itself, whatever it is elsewhere: game rules, the difficulty, the time
//! and the weather (the plugin API's calls that take a dimension). An arena without natural healing,
//! a lobby where it is always noon.
//!
//! - Rules and the difficulty: `Rules` and `Settings` say what holds in the level that is active,
//!   and change as another becomes that (`rules_here`). Commands and settings go on being about
//!   the server.
//! - Time: `Time::own`. Weather: `Skies::own`.
//!
//! It is all kept in `data/flint/own_rules.dat` of the world, by the dimensions' ids, and
//! goes with a world that a plugin removes.

use super::plugins::{api_dim, game_dim};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::rules::{self, Own, RULES};
use crate::game::skies;
use crate::game::time::{self as wt, Clock};
use crate::nbt::{Compound, Tag};
use crate::plugin as pl;
use crate::world::dim::Dim;
use crate::world::dimtype;

/// Rules about the server as a whole, which no dimension can have for itself.
const OF_THE_SERVER: [&str; 7] = [
    "advance_weather",
    "command_block_output",
    "log_admin_commands",
    "max_block_modifications",
    "max_command_forks",
    "max_command_sequence_length",
    "send_command_feedback",
];

/// The dimension a plugin means, if it is there (still).
pub(super) fn there(d: pl::Dimension) -> Result<Dim, String> {
    let known = game_dim(d);
    if api_dim(known) == d && known.there() { Ok(known) } else { Err(pl::fails::NO_WORLD.into()) }
}

/// A rule's value as text, and back.
fn shown(rule: usize, v: i32) -> String {
    if RULES[rule].1 { (v != 0).to_string() } else { v.to_string() }
}

fn read(rule: usize, name: &str, value: &str) -> Result<i32, String> {
    match (RULES[rule].1, value) {
        (true, "true") => Ok(1),
        (true, "false") => Ok(0),
        (true, _) => Err(format!("{name} is true or false")),
        (false, _) => value.parse().map_err(|_| format!("{name} is a whole number")),
    }
}

/// A rule by the name it has or had.
fn rule(name: &str) -> Option<usize> {
    rules::find(pl::near::rule_today(name.strip_prefix("minecraft:").unwrap_or(name)))
}

/// The clock a dimension's days go by.
fn clock_of(d: Dim) -> usize {
    dimtype::get(d).clock.unwrap_or(wt::OVERWORLD)
}

impl Sim {
    /// Another level is the active one: the rules and the difficulty are those it has.
    #[inline]
    pub(super) fn rules_here(&mut self) {
        if self.rules.enter(self.players.dim) {
            self.settings_here();
        }
    }

    #[cold]
    fn settings_here(&mut self) {
        self.apply_rules();
        if let Some(d) = self.rules.difficulty_in(self.players.dim) {
            self.s.difficulty = d;
        }
    }

    /// The rules and settings are another simulation's, taken over while whatever level was active
    /// there: from here on they are for this one's.
    pub(super) fn rules_from_elsewhere(&mut self) {
        if let Some(d) = self.rules.difficulty() {
            self.s.difficulty = d;
            self.apply_rules();
            self.rules_here();
        }
    }

    /// How hard the game is wherever a dimension does not have that for itself.
    pub(super) fn difficulty_of_all(&self) -> u8 {
        self.rules.difficulty().unwrap_or(self.s.difficulty)
    }

    pub(super) fn set_difficulty_of_all(&mut self, d: u8) {
        self.rules.set_difficulty(d);
        self.s.difficulty = self.rules.difficulty_in(self.players.dim).unwrap_or(d);
    }

    fn set_own(&mut self, d: Dim, own: Own) {
        let hard = self.difficulty_of_all();
        self.rules.set_own(d, own, hard);
        self.rules.enter(self.players.dim);
        self.settings_here();
        if !self.rules.split() {
            self.s.difficulty = hard;
        }
    }

    /// Tell everyone of a rule (`value` is the server's), but for those in a dimension that has it for
    /// itself.
    pub(super) fn tell_rule(&self, rule: &str, value: i32) {
        let ev = Event::Cmd(Arc::new(CmdEvent::GameRule { rule: rule.into(), value }));
        self.tell_where(ev, |d| self.rules.has_own(d, rule));
    }

    /// The same of the difficulty.
    pub(super) fn tell_difficulty_of_all(&self) {
        let (difficulty, locked) = (self.difficulty_of_all(), self.cmd.admin.settings.difficulty_locked);
        let ev = Event::Cmd(Arc::new(CmdEvent::Difficulty { difficulty, locked }));
        self.tell_where(ev, |d| self.rules.own(d).is_some_and(|o| o.difficulty.is_some()));
    }

    fn tell_where(&self, ev: Event, not: impl Fn(Dim) -> bool) {
        if !self.rules.split() {
            return self.broadcast_all(ev);
        }
        let ev = Arc::new(ev);
        self.players.overhear_all(&ev);
        for p in self.players.all().filter(|p| !not(p.snap.dim)) {
            let _ = p.tx.send(ev.clone());
        }
    }

    /// A player goes from one dimension to another: whatever a client goes by and is otherwise there.
    pub(super) fn tell_rules_there(&mut self, id: i32, from: Dim, to: Dim) {
        if !self.rules.split() {
            return;
        }
        let (r, locked) = (&self.rules, self.cmd.admin.settings.difficulty_locked);
        let Some(p) = self.players.get_mut(&id) else { return };
        for &(rule, ..) in RULES.iter().filter(|(n, ..)| r.has_own(from, n) || r.has_own(to, n)) {
            let value = r.within(to, rule);
            if value != r.within(from, rule) {
                p.send(Event::Cmd(Arc::new(CmdEvent::GameRule { rule: rule.into(), value })));
            }
        }
        p.limited_crafting = r.within(to, "limited_crafting") != 0;
        if let Some(difficulty) = r.difficulty_in(to).filter(|&d| r.difficulty_in(from) != Some(d)) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Difficulty { difficulty, locked })));
        }
    }

    /// Everybody in a dimension hears what its clock says.
    pub(super) fn tell_time_in(&self, d: Dim) {
        let t = self.time_told_in(d);
        for p in self.players.all().filter(|p| p.snap.dim == d && !p.at_a_show()) {
            p.send(Event::Time(Self::time_for(p, t.clone())));
        }
    }

    /// The weather a dimension had for itself is over.
    pub(super) fn own_weather_ends(&mut self) {
        let now = self.worlds.overworld.game_time();
        for d in self.time.skies.over(now) {
            self.time.skies.set_own(d, None);
        }
    }

    // ---------- what plugins ask for ----------

    fn total_in(&self, d: Option<pl::Dimension>) -> i64 {
        d.map_or_else(|| self.time.day_time(), |d| self.time.day_time_in(game_dim(d)))
    }

    pub(super) fn plug_time_of_day(&self, d: Option<pl::Dimension>) -> u32 {
        self.total_in(d).rem_euclid(wt::DAY) as u32
    }

    pub(super) fn plug_day(&self, d: Option<pl::Dimension>) -> u64 {
        self.total_in(d).div_euclid(wt::DAY).max(0) as u64
    }

    pub(super) fn plug_set_time_of_day(&mut self, ticks: Option<u32>, d: Option<pl::Dimension>) -> Result<(), String> {
        // Forward to the next time a clock shows this, so days never run backwards.
        let on = |total: i64, ticks: u32| total + (ticks as i64 - total).rem_euclid(wt::DAY);
        let Some(d) = d else {
            let ticks = ticks.ok_or("say what time it is to be, or which dimension is to go by the server's clock again")?;
            let total = on(self.time.day_time(), ticks);
            Sim::set_clock(self, wt::OVERWORLD, total);
            return Ok(());
        };
        let d = there(d)?;
        if ticks.is_some() || self.time.own_clock(d).is_some() {
            let own = self.time.own_clock_of(d, clock_of(d));
            own.set = ticks.is_some();
            if let Some(t) = ticks {
                own.is = Clock { total: on(own.is.total, t), ..Clock::default() };
            }
            self.time.tidy_clocks();
            self.tell_time_in(d);
        }
        Ok(())
    }

    pub(super) fn plug_weather(&self, d: Option<pl::Dimension>) -> pl::Weather {
        let of = |rains: bool, thunders: bool| match (rains, thunders) {
            (true, true) => pl::Weather::Thunder,
            (true, false) => pl::Weather::Rain,
            _ => pl::Weather::Clear,
        };
        match d.and_then(|d| self.time.skies.own(game_dim(d))) {
            Some(o) => of(o.rain > 0.0, o.thunder > 0.0),
            None => of(self.time.weather.raining, self.time.weather.thundering),
        }
    }

    pub(super) fn plug_set_weather(&mut self, weather: Option<pl::Weather>, duration: Option<u32>, d: Option<pl::Dimension>) -> Result<(), String> {
        let Some(d) = d else {
            let pick = |range: (i32, i32)| duration.map_or_else(|| wt::sample(range), |d| d as i32);
            match weather.ok_or("say what the weather is to be, or which dimension is to have the server's again")? {
                pl::Weather::Clear => Sim::set_weather(self, pick(wt::RAIN_DELAY), 0, false, false),
                pl::Weather::Rain => Sim::set_weather(self, 0, pick(wt::RAIN_DURATION), true, false),
                pl::Weather::Thunder => Sim::set_weather(self, 0, pick(wt::THUNDER_DURATION), true, true),
            }
            return Ok(());
        };
        let d = there(d)?;
        if !d.has_weather() {
            return Err(format!("there is no weather in {}", d.key()));
        }
        let until = duration.map(|t| self.worlds.overworld.game_time() + t as u64);
        let own = weather.map(|w| {
            let (rain, thunder) = plugin_players::strengths(w);
            skies::Own { rain, thunder, until }
        });
        if own.is_some() {
            self.sky_changes_in(d);
        }
        self.time.skies.set_own(d, own);
        Ok(())
    }

    pub(super) fn plug_game_rule(&self, name: &str, d: Option<pl::Dimension>) -> Option<String> {
        let i = rule(name)?;
        let v = d.map_or_else(|| self.rules.server(RULES[i].0), |d| self.rules.within(game_dim(d), RULES[i].0));
        Some(shown(i, v))
    }

    pub(super) fn plug_set_game_rule(&mut self, name: &str, value: Option<&str>, d: Option<pl::Dimension>) -> Result<(), String> {
        let i = rule(name).ok_or_else(|| pl::near::game_rule(name))?;
        let short = RULES[i].0;
        let v = value.map(|v| read(i, name, v)).transpose()?;
        let Some(d) = d else {
            let v = v.unwrap_or(RULES[i].2);
            if v != self.rules.server(short) {
                // Through the command, which also tells clients about the rules they act on.
                self.plug_quiet_command(&format!("gamerule {short} {}", shown(i, v)))?;
            }
            return Ok(());
        };
        let d = there(d)?;
        if OF_THE_SERVER.contains(&short) {
            return Err(format!("{short} is about the server as a whole: no dimension can have it for itself"));
        }
        if let Some(v) = v.filter(|_| !RULES[i].1) {
            let (low, high) = commands::management::rule_bounds(short);
            if v < low || high.is_some_and(|h| v > h) {
                return Err(format!("{short} is a whole number from {low}{}", high.map_or(" on".into(), |h| format!(" to {h}"))));
            }
        }
        let mut own = self.rules.own(d).cloned().unwrap_or_default();
        let was = self.rules.within(d, short);
        match v {
            Some(v) => _ = own.rules.insert(i, v),
            None => _ = own.rules.remove(&i),
        }
        self.set_own(d, own);
        let now = self.rules.within(d, short);
        if short == "advance_time" && (v.is_some() || self.time.own_clock(d).is_some()) {
            self.time.own_clock_of(d, clock_of(d)).runs = v.map(|v| v != 0);
            self.time.tidy_clocks();
            self.tell_time_in(d);
        }
        if now != was {
            let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::GameRule { rule: short.into(), value: now })));
            for p in self.players.all_mut().filter(|p| p.snap.dim == d) {
                if short == "limited_crafting" {
                    p.limited_crafting = now != 0;
                }
                let _ = p.tx.send(ev.clone());
            }
        }
        Ok(())
    }

    pub(super) fn plug_difficulty(&self, d: Option<pl::Dimension>) -> pl::Difficulty {
        let n = d.and_then(|d| self.rules.difficulty_in(game_dim(d))).unwrap_or_else(|| self.difficulty_of_all());
        [pl::Difficulty::Peaceful, pl::Difficulty::Easy, pl::Difficulty::Normal, pl::Difficulty::Hard][n.min(3) as usize]
    }

    pub(super) fn plug_set_difficulty(&mut self, difficulty: Option<pl::Difficulty>, d: Option<pl::Dimension>) -> Result<(), String> {
        let to = difficulty.map(|d| match d {
            pl::Difficulty::Peaceful => 0,
            pl::Difficulty::Easy => 1,
            pl::Difficulty::Normal => 2,
            pl::Difficulty::Hard => 3,
        });
        if self.cmd.admin.settings.hardcore && to.is_some_and(|d| d != 3) {
            return Err("this is a hardcore world: it stays on hard".into());
        }
        let Some(d) = d else {
            let to = to.ok_or("say how hard it is to be, or which dimension is to be as hard as the server's others again")?;
            if to != self.difficulty_of_all() {
                self.set_difficulty_of_all(to);
                self.tell_difficulty();
                crate::config::save_setting("difficulty", &crate::config::toml_string(crate::config::DIFFICULTIES[to as usize]));
            }
            return Ok(());
        };
        let d = there(d)?;
        let was = self.rules.difficulty_in(d).unwrap_or_else(|| self.difficulty_of_all());
        let own = Own { difficulty: to, ..self.rules.own(d).cloned().unwrap_or_default() };
        self.set_own(d, own);
        let difficulty = self.rules.difficulty_in(d).unwrap_or_else(|| self.difficulty_of_all());
        if difficulty != was {
            let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::Difficulty { difficulty, locked: self.cmd.admin.settings.difficulty_locked })));
            for p in self.players.all().filter(|p| p.snap.dim == d) {
                let _ = p.tx.send(ev.clone());
            }
        }
        Ok(())
    }

    // ---------- keeping it ----------

    /// A world is gone, with what it had.
    pub(super) fn own_goes(&mut self, d: Dim) {
        if self.rules.own(d).is_some() {
            self.set_own(d, Own::default());
        }
        self.time.own.retain(|o| o.dim != d);
        self.time.skies.set_own(d, None);
    }

    /// Everything a dimension has for itself, as it is saved.
    fn own_of(&self, d: Dim) -> Option<Compound> {
        let mut c = Compound::new();
        if let Some(own) = self.rules.own(d) {
            let mut all = Compound::new();
            for (&i, &v) in &own.rules {
                all.insert(format!("minecraft:{}", RULES[i].0), if RULES[i].1 { Tag::Byte((v != 0) as i8) } else { Tag::Int(v) });
            }
            c.insert("rules", Tag::Compound(all));
            if let Some(d) = own.difficulty {
                c.insert("difficulty", Tag::Byte(d as i8));
            }
        }
        if let Some(o) = self.time.own_clock(d) {
            let mut clock = o.is.to_nbt();
            clock.insert("set", Tag::Byte(o.set as i8));
            c.insert("clock", Tag::Compound(clock));
        }
        if let Some(o) = self.time.skies.own(d) {
            let mut sky = Compound::new();
            sky.insert("rain", Tag::Float(o.rain));
            sky.insert("thunder", Tag::Float(o.thunder));
            if let Some(until) = o.until {
                sky.insert("until", Tag::Long(until as i64));
            }
            c.insert("weather", Tag::Compound(sky));
        }
        if c.0.is_empty() {
            return None;
        }
        // (Another world that gets the id has none of it.)
        c.insert("world", Tag::Long(d.made() as i64));
        Some(c)
    }

    pub(super) fn save_own(&self) {
        let path = self.worlds.overworld.dir.join("data/flint/own_rules.dat");
        let mut all = self.own_left.clone();
        for d in Dim::all() {
            if let Some(c) = self.own_of(d) {
                all.insert(d.key(), Tag::Compound(c));
            }
        }
        let done = if !all.0.is_empty() {
            let mut root = Compound::new();
            root.insert("dimensions", Tag::Compound(all));
            std::fs::create_dir_all(path.parent().expect("it is in a folder")).and_then(|_| crate::world::write_gzip_nbt(&path, &root))
        } else if path.exists() {
            std::fs::remove_file(&path)
        } else {
            Ok(())
        };
        if let Err(e) = done {
            log::warn!("could not save {}: {e}", path.display());
        }
    }

    /// The server starts: every dimension has again what it had.
    pub(super) fn load_own(&mut self) {
        let Ok(root) = crate::world::read_gzip_nbt(&self.worlds.overworld.dir.join("data/flint/own_rules.dat")) else { return };
        for (key, c) in root.compound("dimensions").into_iter().flat_map(|c| c.0.iter()) {
            let Some(c) = c.as_compound() else { continue };
            let Some(d) = Dim::from_key(key) else {
                // (Of a plugin or a data pack that is not here for now.)
                self.own_left.insert(key, Tag::Compound(c.clone()));
                continue;
            };
            if d.made() as i64 == c.long("world").unwrap_or(0) {
                self.load_own_of(d, c);
            }
        }
    }

    fn load_own_of(&mut self, d: Dim, c: &Compound) {
        let of = |(name, v): (_, &Tag)| Some((rules::find(name)?, v.as_i64()? as i32));
        let rules = c.compound("rules").into_iter().flat_map(|r| r.0.iter()).filter_map(|(n, v)| of((n.as_ref(), v))).collect();
        let own = Own { rules, difficulty: c.int("difficulty").map(|d| d.clamp(0, 3) as u8) };
        let runs = self.runs_of(&own);
        self.set_own(d, own);
        if let Some((clock, is)) = c.compound("clock").and_then(|k| Some((k, Clock::from_nbt(k)?))) {
            *self.time.own_clock_of(d, clock_of(d)) = wt::OwnClock { dim: d, of: clock_of(d), is, runs, set: clock.flag("set") };
            self.time.tidy_clocks();
        }
        if let Some(w) = c.compound("weather") {
            let strength = |k: &str| w.float(k).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
            self.time.skies.set_own(d, Some(skies::Own { rain: strength("rain"), thunder: strength("thunder"), until: w.long("until").map(|t| t as u64) }));
        }
    }

    /// A new world, which nobody is in yet, is a copy of another: it has what that one has for itself.
    pub(super) fn own_copies(&mut self, from: Dim, d: Dim) {
        if let Some(c) = self.own_of(from) {
            self.load_own_of(d, &c);
        }
    }

    fn runs_of(&self, own: &Own) -> Option<bool> {
        own.rules.get(&rules::find("advance_time")?).map(|&v| v != 0)
    }
}
