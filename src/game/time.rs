//! The day/night cycle and the weather, the way vanilla 26.x runs them.
//!
//! - World clocks (`minecraft:overworld`, `minecraft:the_end` and those data packs bring:
//!   `envattr::clocks`), saved in `data/minecraft/world_clocks.dat`. The overworld clock is the
//!   time of day: the day timeline repeats every 24000 ticks. A clock advances by its rate each
//!   tick unless it is paused or the `advance_time` rule is off. What the sky and the light make
//!   of the time is in `envattr`.
//! - Weather timers and flags in `data/minecraft/weather.dat`, plus the rain and thunder
//!   strengths that fade in and out by 0.01 a tick (not saved: a world that was raining starts
//!   at full strength, like vanilla's prepareWeather).
//! - The game time (level.dat `Time`, +1 every tick whatever the rules say) is kept by the
//!   world (`World::game_time`, scheduled ticks run on it); [`Time::save`] writes it back.
//!
//! Older worlds (level.dat `DayTime`, `raining`, `rainTime`...) are read the way vanilla's
//! DayTimeToClockFix and LevelDatToSavedDataPreparationFix convert them.

use std::io;
use std::path::Path;

use super::envattr;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;

/// Vanilla's world clocks, which come first in `envattr::clocks`.
pub const CLOCKS: [&str; 2] = ["minecraft:overworld", "minecraft:the_end"];
pub const OVERWORLD: usize = 0;
#[cfg(test)]
pub const THE_END: usize = 1;
/// Ticks in a day (the day timeline's period).
pub const DAY: i64 = 24000;

/// Vanilla's ServerLevel weather durations (UniformInt, inclusive).
pub const RAIN_DELAY: (i32, i32) = (12000, 180000);
pub const RAIN_DURATION: (i32, i32) = (12000, 24000);
pub const THUNDER_DELAY: (i32, i32) = (12000, 180000);
pub const THUNDER_DURATION: (i32, i32) = (3600, 15600);

pub fn sample((lo, hi): (i32, i32)) -> i32 {
    fastrand::i32(lo..=hi)
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Clock {
    pub total: i64,
    pub partial: f32,
    pub rate: f32,
    pub paused: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { total: 0, partial: 0.0, rate: 1.0, paused: false }
    }
}

/// A clock as the client sees it (ClockNetworkState): rate 0 while it stands still.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ClockNet {
    pub total: i64,
    pub partial: f32,
    pub rate: f32,
}

impl Clock {
    fn tick(&mut self) {
        if !self.paused {
            self.partial += self.rate;
            let full = java_floor(self.partial);
            self.partial -= full as f32;
            self.total += full as i64;
        }
    }

    pub fn net(&self, advance_time: bool) -> ClockNet {
        let still = self.paused || !advance_time;
        ClockNet { total: self.total, partial: self.partial, rate: if still { 0.0 } else { self.rate } }
    }

    pub fn to_nbt(self) -> Compound {
        // Optional fields at their defaults are left out, as vanilla's codec does.
        let mut c = Compound::new();
        c.insert("total_ticks", Tag::Long(self.total));
        if self.partial != 0.0 {
            c.insert("partial_tick", Tag::Float(self.partial));
        }
        if self.rate != 1.0 {
            c.insert("rate", Tag::Float(self.rate));
        }
        if self.paused {
            c.insert("paused", Tag::Byte(1));
        }
        c
    }

    pub fn from_nbt(c: &Compound) -> Option<Self> {
        Some(Clock {
            total: c.long("total_ticks")?,
            partial: c.float("partial_tick").unwrap_or(0.0) as f32,
            rate: c.float("rate").map_or(1.0, |r| r as f32).max(f32::MIN_POSITIVE),
            paused: c.flag("paused"),
        })
    }
}

/// Mth.floor for floats.
fn java_floor(v: f32) -> i32 {
    let i = v as i32;
    if v < i as f32 { i - 1 } else { i }
}

/// What moving a clock to a marker did (ServerClockManager.MoveResult).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveResult {
    NoMarker,
    NotMoved,
    Moved,
}

/// Saved weather state (WeatherData).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Weather {
    pub clear_time: i32,
    pub rain_time: i32,
    pub thunder_time: i32,
    pub raining: bool,
    pub thundering: bool,
}

impl Weather {
    fn to_nbt(self) -> Compound {
        let mut c = Compound::new();
        c.insert("clear_weather_time", Tag::Int(self.clear_time));
        c.insert("rain_time", Tag::Int(self.rain_time));
        c.insert("thunder_time", Tag::Int(self.thunder_time));
        c.insert("raining", Tag::Byte(self.raining as i8));
        c.insert("thundering", Tag::Byte(self.thundering as i8));
        c
    }

    fn from_nbt(c: &Compound, keys: [&str; 5]) -> Self {
        Weather {
            clear_time: c.int(keys[0]).unwrap_or(0) as i32,
            rain_time: c.int(keys[1]).unwrap_or(0) as i32,
            thunder_time: c.int(keys[2]).unwrap_or(0) as i32,
            raining: c.int(keys[3]).unwrap_or(0) != 0,
            thundering: c.int(keys[4]).unwrap_or(0) != 0,
        }
    }
}

/// A time update for clients (ClientboundSetTimePacket): the game time and the clocks that
/// changed (every clock when a player joins, usually none in the once-a-second sync).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct TimeSync {
    pub game_time: i64,
    pub clocks: Vec<(usize, ClockNet)>,
}

impl TimeSync {
    /// The overworld clock, if this update carries it.
    pub fn overworld(&self) -> Option<ClockNet> {
        self.clocks.iter().find(|(c, _)| *c == OVERWORLD).map(|(_, n)| *n)
    }
}

/// A weather update for clients, in vanilla's order: the start/stop event first (true: rain
/// started), then the new rain and thunder strengths where they changed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WeatherUpdate {
    pub started: Option<bool>,
    pub rain: Option<f32>,
    pub thunder: Option<f32>,
}

/// Clocks as clients see them, by clock index.
pub type Clocks = Vec<(usize, ClockNet)>;

/// What a tick changed that clients need to hear about.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    /// Time for the once-a-second sync, with any clocks that must come along.
    pub sync: Option<Clocks>,
    pub weather: Option<WeatherUpdate>,
}

/// The clock of a dimension that has one for itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnClock {
    pub dim: Dim,
    /// The clock it is there in place of.
    pub of: usize,
    pub is: Clock,
    /// What the rule `advance_time` is there, if it has that for itself.
    pub runs: Option<bool>,
    /// Somebody set it. (Else it is there because of the rule alone.)
    pub set: bool,
}

/// The world's clocks and weather.
#[derive(Clone, Debug, PartialEq)]
pub struct Time {
    /// In the order of `envattr::clocks`.
    pub clocks: Vec<Clock>,
    /// The dimensions that go by one of their own, few if any.
    pub own: Vec<OwnClock>,
    pub weather: Weather,
    /// Where plugins say what weather there is, instead of the above. (Not saved.)
    pub skies: super::skies::Skies,
    rain: f32,
    o_rain: f32,
    thunder: f32,
    o_thunder: f32,
}

impl Default for Time {
    fn default() -> Self {
        Time { clocks: vec![Clock::default(); envattr::clocks().len()], own: Vec::new(), weather: Weather::default(), skies: Default::default(), rain: 0.0, o_rain: 0.0, thunder: 0.0, o_thunder: 0.0 }
    }
}

/// What all machines of a world have to agree on, as one of them has it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Agreed {
    pub game_time: u64,
    clocks: Vec<Clock>,
    weather: Weather,
    strengths: [f32; 4],
}

impl Time {
    pub fn agreed(&self, game_time: u64) -> Agreed {
        Agreed { game_time, clocks: self.clocks.clone(), weather: self.weather, strengths: [self.rain, self.o_rain, self.thunder, self.o_thunder] }
    }

    pub fn agree(&mut self, a: &Agreed) {
        self.clocks.clone_from(&a.clocks);
        self.weather = a.weather;
        [self.rain, self.o_rain, self.thunder, self.o_thunder] = a.strengths;
    }

    /// Load from a world folder: world_clocks.dat, weather.dat and level.dat (or the old
    /// level.dat fields they replaced). Missing files mean a new world: time 0, clear weather.
    pub fn load(dir: &Path) -> Self {
        let level = crate::world::read_gzip_nbt(&dir.join("level.dat")).ok();
        let data = level.as_ref().and_then(|l| l.compound("Data"));
        let mut t = Time::default();
        let saved = |name: &str| crate::world::read_gzip_nbt(&dir.join(format!("data/minecraft/{name}.dat"))).ok();
        match saved("world_clocks") {
            Some(root) => {
                let c = root.compound("data").unwrap_or(&root);
                for (i, name) in envattr::clocks().iter().enumerate() {
                    if let Some(clock) = c.compound(name).and_then(Clock::from_nbt) {
                        t.clocks[i] = clock;
                    }
                }
            }
            None => {
                // DayTimeToClockFix: DayTime (else Time) becomes the overworld clock.
                if let Some(d) = data {
                    let clocks = d.compound("world_clocks");
                    match clocks.and_then(|c| c.compound("minecraft:overworld")).and_then(Clock::from_nbt) {
                        Some(c) => t.clocks[OVERWORLD] = c,
                        None => t.clocks[OVERWORLD].total = d.long("DayTime").or(d.long("Time")).unwrap_or(0),
                    }
                }
            }
        }
        match saved("weather") {
            Some(root) => t.weather = Weather::from_nbt(root.compound("data").unwrap_or(&root), ["clear_weather_time", "rain_time", "thunder_time", "raining", "thundering"]),
            None => {
                if let Some(d) = data {
                    t.weather = match d.compound("weather_data") {
                        Some(w) => Weather::from_nbt(w, ["clear_weather_time", "rain_time", "thunder_time", "raining", "thundering"]),
                        None => Weather::from_nbt(d, ["clearWeatherTime", "rainTime", "thunderTime", "raining", "thundering"]),
                    };
                }
            }
        }
        // prepareWeather: a world that was raining starts at full strength.
        if t.weather.raining {
            t.rain = 1.0;
            t.o_rain = 1.0;
            if t.weather.thundering {
                t.thunder = 1.0;
                t.o_thunder = 1.0;
            }
        }
        t
    }

    /// Save to a world folder (world_clocks.dat, weather.dat, and `game_time` as level.dat
    /// `Time`). `level` puts what else of the running game belongs in level.dat there.
    pub fn save(&self, dir: &Path, game_time: i64, level: impl FnOnce(&mut Compound)) -> io::Result<()> {
        let mut clocks = Compound::new();
        for (name, clock) in envattr::clocks().iter().zip(&self.clocks) {
            clocks.insert(name.as_str(), Tag::Compound(clock.to_nbt()));
        }
        crate::world::write_saved_data(dir, "world_clocks", clocks)?;
        crate::world::write_saved_data(dir, "weather", self.weather.to_nbt())?;
        crate::world::update_level_dat(dir, |d| {
            d.insert("Time", Tag::Long(game_time));
            // Converted into world_clocks.dat and weather.dat: drop the old copies.
            for k in ["DayTime", "world_clocks", "weather_data", "clearWeatherTime", "rainTime", "thunderTime", "raining", "thundering"] {
                d.remove(k);
            }
            level(d);
        })
    }

    /// The overworld clock: the time of day is `day_time() % 24000`.
    pub fn day_time(&self) -> i64 {
        self.clocks[OVERWORLD].total
    }

    /// The clock a dimension has for itself.
    pub fn own_clock(&self, dim: Dim) -> Option<&OwnClock> {
        self.own.iter().find(|o| o.dim == dim)
    }

    /// One of the clocks as it is in a dimension.
    pub fn clock_in(&self, dim: Dim, clock: usize) -> &Clock {
        self.own_clock(dim).filter(|o| o.of == clock).map_or(&self.clocks[clock], |o| &o.is)
    }

    /// The clock by which it is day and night in a dimension: its own, or the overworld's.
    pub fn day_time_in(&self, dim: Dim) -> i64 {
        self.own_clock(dim).map_or_else(|| self.day_time(), |o| o.is.total)
    }

    /// Clocks as they are in a dimension, of those of the world.
    pub fn as_in(&self, dim: Dim, clocks: &mut Clocks, advance_time: bool) {
        if let Some(o) = self.own_clock(dim) {
            for (_, c) in clocks.iter_mut().filter(|(i, _)| *i == o.of) {
                *c = o.is.net(o.runs.unwrap_or(advance_time));
            }
        }
    }

    /// Give a dimension a clock of its own if it has none: it goes on from where the world's is.
    pub fn own_clock_of(&mut self, dim: Dim, of: usize) -> &mut OwnClock {
        let i = self.own.iter().position(|o| o.dim == dim).unwrap_or_else(|| {
            self.own.push(OwnClock { dim, of, is: self.clocks[of], runs: None, set: false });
            self.own.len() - 1
        });
        &mut self.own[i]
    }

    /// Those that nothing speaks for any more go.
    pub fn tidy_clocks(&mut self) {
        self.own.retain(|o| o.set || o.runs.is_some());
    }

    /// One server tick, in vanilla's order: clocks (MinecraftServer.tickChildren), the
    /// once-a-second time sync, then the overworld's weather. The game time goes up after
    /// this, with the level tick. `tick` counts server ticks from 1.
    pub fn tick(&mut self, tick: u64, advance_time: bool, advance_weather: bool) -> Changes {
        let mut out = Changes::default();
        if advance_time {
            for c in &mut self.clocks {
                c.tick();
            }
        }
        for o in self.own.iter_mut().filter(|o| o.runs.unwrap_or(advance_time)) {
            o.is.tick();
        }
        if tick % 20 == 0 {
            // Vanilla sends no clocks here: clients run them on their own. Bedrock clients can
            // only run a clock at rate 1, so a clock running at another rate comes along.
            let mut clocks = Vec::new();
            let n = self.clocks[OVERWORLD].net(advance_time);
            if n.rate != 0.0 && n.rate != 1.0 {
                clocks.push((OVERWORLD, n));
            }
            out.sync = Some(clocks);
        }
        out.weather = self.advance_weather(advance_weather);
        out
    }

    /// ServerLevel.advanceWeatherCycle for the overworld.
    fn advance_weather(&mut self, advance: bool) -> Option<WeatherUpdate> {
        let was_raining = self.is_raining();
        let w = &mut self.weather;
        if advance {
            if w.clear_time > 0 {
                w.clear_time -= 1;
                w.thunder_time = if w.thundering { 0 } else { 1 };
                w.rain_time = if w.raining { 0 } else { 1 };
                w.thundering = false;
                w.raining = false;
            } else {
                if w.thunder_time > 0 {
                    w.thunder_time -= 1;
                    if w.thunder_time == 0 {
                        w.thundering = !w.thundering;
                    }
                } else if w.thundering {
                    w.thunder_time = sample(THUNDER_DURATION);
                } else {
                    w.thunder_time = sample(THUNDER_DELAY);
                }
                if w.rain_time > 0 {
                    w.rain_time -= 1;
                    if w.rain_time == 0 {
                        w.raining = !w.raining;
                    }
                } else if w.raining {
                    w.rain_time = sample(RAIN_DURATION);
                } else {
                    w.rain_time = sample(RAIN_DELAY);
                }
            }
        }
        self.o_thunder = self.thunder;
        self.thunder = (self.thunder + if self.weather.thundering { 0.01 } else { -0.01 }).clamp(0.0, 1.0);
        self.o_rain = self.rain;
        self.rain = (self.rain + if self.weather.raining { 0.01 } else { -0.01 }).clamp(0.0, 1.0);

        let mut u = WeatherUpdate::default();
        if self.o_rain != self.rain {
            u.rain = Some(self.rain);
        }
        if self.o_thunder != self.thunder {
            u.thunder = Some(self.thunder);
        }
        if was_raining != self.is_raining() {
            u.started = Some(!was_raining);
            u.rain = Some(self.rain);
            u.thunder = Some(self.thunder);
        }
        (u != WeatherUpdate::default()).then_some(u)
    }

    /// Rain strength, 0 to 1 (Level.getRainLevel).
    pub fn rain_level(&self) -> f32 {
        self.rain
    }

    /// Thunder strength times rain strength, 0 to 1 (Level.getThunderLevel).
    pub fn thunder_level(&self) -> f32 {
        self.thunder * self.rain
    }

    /// The raw thunder strength clients are sent (THUNDER_LEVEL_CHANGE).
    pub fn thunder_strength(&self) -> f32 {
        self.thunder
    }

    /// Level.isRaining (for a dimension with weather).
    pub fn is_raining(&self) -> bool {
        // Java compares the float with the double 0.2.
        self.rain as f64 > 0.2
    }

    /// Level.isThundering (for a dimension with weather).
    pub fn is_thundering(&self) -> bool {
        self.thunder_level() as f64 > 0.9
    }

    /// Every clock, for a joining player (ServerClockManager.createFullSyncPacket).
    pub fn all_clocks(&self, advance_time: bool) -> Clocks {
        self.clocks.iter().enumerate().map(|(i, c)| (i, c.net(advance_time))).collect()
    }

    fn changed(&self, clock: usize, advance_time: bool) -> Clocks {
        vec![(clock, self.clocks[clock].net(advance_time))]
    }

    // ---------- /time ----------

    /// `/time set <ticks>`: the clock jumps there (partial tick reset).
    pub fn set_clock(&mut self, clock: usize, total: i64, advance_time: bool) -> Clocks {
        self.clocks[clock].total = total;
        self.clocks[clock].partial = 0.0;
        self.changed(clock, advance_time)
    }

    /// `/time add <ticks>` (never below 0).
    pub fn add_clock(&mut self, clock: usize, ticks: i32, advance_time: bool) -> Clocks {
        let c = &mut self.clocks[clock];
        c.total = (c.total + ticks as i64).max(0);
        self.changed(clock, advance_time)
    }

    /// `/time set <marker>` and waking up: move forward to the marker's next occurrence.
    pub fn move_to_marker(&mut self, clock: usize, marker: &str, advance_time: bool) -> (MoveResult, Option<Clocks>) {
        let Some(m) = envattr::marker(clock, marker) else { return (MoveResult::NoMarker, None) };
        let c = &mut self.clocks[clock];
        if m.occurs_at(c.total) {
            return (MoveResult::NotMoved, None);
        }
        c.total = m.resolve(c.total);
        c.partial = 0.0;
        (MoveResult::Moved, Some(self.changed(clock, advance_time)))
    }

    /// The same of the clock a dimension has for itself.
    pub fn move_own_to_marker(&mut self, dim: Dim, marker: &str) -> MoveResult {
        let Some(o) = self.own.iter_mut().find(|o| o.dim == dim) else { return MoveResult::NoMarker };
        let Some(m) = envattr::marker(o.of, marker) else { return MoveResult::NoMarker };
        if m.occurs_at(o.is.total) {
            return MoveResult::NotMoved;
        }
        (o.is.total, o.is.partial) = (m.resolve(o.is.total), 0.0);
        MoveResult::Moved
    }

    /// `/time pause` and `/time resume`.
    pub fn set_paused(&mut self, clock: usize, paused: bool, advance_time: bool) -> Clocks {
        self.clocks[clock].paused = paused;
        self.changed(clock, advance_time)
    }

    /// `/time rate <rate>` (a positive float).
    pub fn set_rate(&mut self, clock: usize, rate: f32, advance_time: bool) -> Clocks {
        self.clocks[clock].rate = rate;
        self.changed(clock, advance_time)
    }

    // ---------- /weather ----------

    /// MinecraftServer.setWeatherParameters (the thunder timer gets `rain_time` too, as in
    /// vanilla). The rain and thunder strengths then fade over the next ticks.
    pub fn set_weather(&mut self, clear_time: i32, rain_time: i32, raining: bool, thundering: bool) {
        self.weather = Weather { clear_time, rain_time, thunder_time: rain_time, raining, thundering };
    }

    /// The weather does not turn after all (a plugin said so): it stays as it `was`, and what
    /// was due now comes some other time.
    pub fn keep_weather(&mut self, mut was: Weather) {
        if was.rain_time <= 1 {
            was.rain_time = sample(if was.raining { RAIN_DURATION } else { RAIN_DELAY });
        }
        if was.thunder_time <= 1 {
            was.thunder_time = sample(if was.thundering { THUNDER_DURATION } else { THUNDER_DELAY });
        }
        self.weather = was;
    }

    /// `/weather clear [duration]` (default: a random rain delay).
    pub fn weather_clear(&mut self, duration: Option<i32>) -> i32 {
        let d = duration.unwrap_or_else(|| sample(RAIN_DELAY));
        self.set_weather(d, 0, false, false);
        d
    }

    /// `/weather rain [duration]`.
    pub fn weather_rain(&mut self, duration: Option<i32>) -> i32 {
        let d = duration.unwrap_or_else(|| sample(RAIN_DURATION));
        self.set_weather(0, d, true, false);
        d
    }

    /// `/weather thunder [duration]`.
    pub fn weather_thunder(&mut self, duration: Option<i32>) -> i32 {
        let d = duration.unwrap_or_else(|| sample(THUNDER_DURATION));
        self.set_weather(0, d, true, true);
        d
    }

    /// After everyone slept through a storm (ServerLevel.resetWeatherCycle).
    pub fn reset_weather_cycle(&mut self) {
        self.weather.rain_time = 0;
        self.weather.raining = false;
        self.weather.thunder_time = 0;
        self.weather.thundering = false;
    }
}

/// Bedrock's time (SetTime): the overworld clock, kept within 8 days so every moon phase shows. It is
/// below 0 for a player who is some days behind (`OwnTime::Ahead`) once the world's clock is set back.
pub fn bedrock_time(day_time: i64) -> i32 {
    day_time.rem_euclid(DAY * 8) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_rates() {
        let mut c = Clock { rate: 0.5, ..Default::default() };
        for _ in 0..5 {
            c.tick();
        }
        assert_eq!((c.total, c.partial), (2, 0.5));
        c.paused = true;
        c.tick();
        assert_eq!(c.total, 2);
        assert_eq!(c.net(true).rate, 0.0);
        let mut c = Clock { rate: 3.0, ..Default::default() };
        c.tick();
        assert_eq!(c.total, 3);
    }

    #[test]
    fn markers() {
        let night = envattr::marker(OVERWORLD, "minecraft:night").unwrap();
        assert_eq!(night.resolve(1000), 13000);
        assert_eq!(night.resolve(14000), 37000);
        assert!(night.occurs_at(37000));
        let mut t = Time::default();
        t.clocks[OVERWORLD].total = 30000;
        assert_eq!(t.move_to_marker(OVERWORLD, "day", true).0, MoveResult::Moved);
        assert_eq!(t.day_time(), 49000);
        assert_eq!(t.move_to_marker(OVERWORLD, "day", true).0, MoveResult::NotMoved);
        assert_eq!(t.move_to_marker(OVERWORLD, "teatime", true).0, MoveResult::NoMarker);
        let wake = envattr::marker(OVERWORLD, "wake_up_from_sleep").unwrap();
        assert_eq!(wake.resolve(13500), 24000);
    }

    #[test]
    fn weather_fades_and_reports() {
        let mut t = Time::default();
        t.set_weather(0, 50, true, false);
        let mut started = None;
        let mut updates = 0;
        for i in 1..=30 {
            if let Some(u) = t.tick(i, true, false).weather {
                updates += 1;
                if u.started.is_some() {
                    started = Some((i, u));
                }
            }
        }
        // 0.01 a tick in floats: 0.20000002 after the 20th tick.
        let (at, u) = started.unwrap();
        assert_eq!(at, 20);
        assert_eq!(u.started, Some(true));
        assert!(t.is_raining());
        assert_eq!(updates, 30);
        assert!(t.weather.raining);
    }

    #[test]
    fn weather_cycle_flips() {
        let mut t = Time::default();
        t.set_weather(0, 3, false, false);
        t.weather.thunder_time = 100;
        for i in 1..=3 {
            t.tick(i, true, true);
        }
        assert!(t.weather.raining);
        t.tick(4, true, true);
        // Rain timer ran out: a new rain duration was drawn.
        assert!((RAIN_DURATION.0..=RAIN_DURATION.1).contains(&t.weather.rain_time));
        t.set_weather(10, 0, true, true);
        t.tick(5, true, true);
        assert!(!t.weather.raining && !t.weather.thundering);
        assert_eq!((t.weather.clear_time, t.weather.rain_time, t.weather.thunder_time), (9, 0, 0));
    }

    #[test]
    fn game_time_and_sync() {
        let mut t = Time::default();
        let mut syncs = 0;
        for i in 1..=40 {
            if let Some(s) = t.tick(i, false, true).sync {
                syncs += 1;
                assert!(s.is_empty());
            }
        }
        assert_eq!((t.day_time(), syncs), (0, 2));
        t.set_rate(OVERWORLD, 2.0, true);
        let s = TimeSync { game_time: 0, clocks: t.tick(60, true, true).sync.unwrap() };
        assert_eq!(s.overworld().unwrap().rate, 2.0);
    }

    #[test]
    fn bedrocks_time() {
        assert_eq!(bedrock_time(24000 * 8 + 5), 5);
        assert_eq!(bedrock_time(1000 - 24000 * 6), 24000 * 2 + 1000, "a morning stays one");
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("flint_time_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data/minecraft")).unwrap();
        // An old-style level.dat: DayTime and weather fields in Data.
        let mut data = Compound::new();
        data.insert("Time", Tag::Long(500));
        data.insert("DayTime", Tag::Long(13000));
        data.insert("raining", Tag::Byte(1));
        data.insert("rainTime", Tag::Int(77));
        let mut root = Compound::new();
        root.insert("Data", Tag::Compound(data));
        {
            let mut raw = Vec::new();
            crate::nbt::write_root(&root, &mut raw);
            use std::io::Write;
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            gz.write_all(&raw).unwrap();
            std::fs::write(dir.join("level.dat"), gz.finish().unwrap()).unwrap();
        }
        let mut t = Time::load(&dir);
        assert_eq!((t.day_time(), t.weather.rain_time), (13000, 77));
        assert!(t.weather.raining && t.is_raining());
        t.set_rate(THE_END, 0.25, true);
        t.save(&dir, 600, |d| _ = d.insert("GameType", Tag::Int(2))).unwrap();
        let u = Time::load(&dir);
        assert_eq!((&u.clocks, u.weather), (&t.clocks, t.weather));
        let level = crate::world::read_gzip_nbt(&dir.join("level.dat")).unwrap();
        assert!(level.compound("Data").unwrap().get("DayTime").is_none());
        assert_eq!(level.compound("Data").unwrap().long("Time"), Some(600));
        assert_eq!(level.compound("Data").unwrap().int("GameType"), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
