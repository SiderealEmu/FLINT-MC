//! The day/night cycle and the weather, the way vanilla 26.x runs them.
//!
//! - World clocks (`minecraft:overworld`, `minecraft:the_end`, in `world_clock` registry order),
//!   saved in `data/minecraft/world_clocks.dat`. The overworld clock is the time of day: the day
//!   timeline repeats every 24000 ticks. A clock advances by its rate each tick unless it is
//!   paused or the `advance_time` rule is off.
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

use crate::nbt::{Compound, Tag};

/// World clocks in `minecraft:world_clock` registry order.
pub const CLOCKS: [&str; 2] = ["minecraft:overworld", "minecraft:the_end"];
pub const OVERWORLD: usize = 0;
#[allow(dead_code)]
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

#[derive(Clone, Copy, Debug, PartialEq)]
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

    fn to_nbt(self) -> Compound {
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

    fn from_nbt(c: &Compound) -> Option<Self> {
        Some(Clock {
            total: c.int("total_ticks")?,
            partial: c.float("partial_tick").unwrap_or(0.0) as f32,
            rate: c.float("rate").map_or(1.0, |r| r as f32).max(f32::MIN_POSITIVE),
            paused: c.int("paused").unwrap_or(0) != 0,
        })
    }
}

/// Mth.floor for floats.
fn java_floor(v: f32) -> i32 {
    let i = v as i32;
    if v < i as f32 { i - 1 } else { i }
}

/// A named point on a clock (timeline time markers); `/time set <marker>` and sleeping use them.
pub struct Marker {
    pub name: &'static str,
    pub clock: usize,
    pub ticks: i32,
    pub period: Option<i32>,
    #[allow(dead_code)] // for /time suggestions
    pub show_in_commands: bool,
}

/// The time markers of the vanilla timelines (all on the overworld clock, from timeline/day.json).
pub static MARKERS: [Marker; 6] = [
    Marker { name: "day", clock: OVERWORLD, ticks: 1000, period: Some(24000), show_in_commands: true },
    Marker { name: "midnight", clock: OVERWORLD, ticks: 18000, period: Some(24000), show_in_commands: true },
    Marker { name: "night", clock: OVERWORLD, ticks: 13000, period: Some(24000), show_in_commands: true },
    Marker { name: "noon", clock: OVERWORLD, ticks: 6000, period: Some(24000), show_in_commands: true },
    Marker { name: "roll_village_siege", clock: OVERWORLD, ticks: 18000, period: Some(24000), show_in_commands: false },
    Marker { name: "wake_up_from_sleep", clock: OVERWORLD, ticks: 0, period: Some(24000), show_in_commands: false },
];

impl Marker {
    /// A marker by name, with or without the `minecraft:` namespace.
    pub fn find(clock: usize, name: &str) -> Option<&'static Marker> {
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        MARKERS.iter().find(|m| m.clock == clock && m.name == n)
    }

    pub fn occurs_at(&self, total: i64) -> bool {
        match self.period {
            None => self.ticks as i64 == total,
            Some(p) => self.ticks as i64 == total % p as i64,
        }
    }

    /// Where a clock at `total` moves to: the next time the marker comes round.
    pub fn resolve(&self, total: i64) -> i64 {
        match self.period {
            None => self.ticks as i64,
            Some(p) => {
                let d = self.ticks as i64 - total % p as i64;
                total + if d > 0 { d } else { p as i64 + d }
            }
        }
    }

    /// How many times the marker has come round by `total`.
    #[allow(dead_code)]
    pub fn repetitions(&self, total: i64) -> i64 {
        match self.period {
            None => (total >= self.ticks as i64) as i64,
            Some(p) => total / p as i64 + (total % p as i64 >= self.ticks as i64) as i64,
        }
    }
}

/// What moving a clock to a marker did (ServerClockManager.MoveResult).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveResult {
    NoMarker,
    NotMoved,
    Moved,
}

/// Saved weather state (WeatherData).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

/// The world's clocks and weather.
#[derive(Clone, Debug, PartialEq)]
pub struct Time {
    pub clocks: [Clock; 2],
    pub weather: Weather,
    rain: f32,
    o_rain: f32,
    thunder: f32,
    o_thunder: f32,
}

impl Default for Time {
    fn default() -> Self {
        Time { clocks: [Clock::default(); 2], weather: Weather::default(), rain: 0.0, o_rain: 0.0, thunder: 0.0, o_thunder: 0.0 }
    }
}

impl Time {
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
                for (i, name) in CLOCKS.iter().enumerate() {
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
                        None => t.clocks[OVERWORLD].total = d.int("DayTime").or(d.int("Time")).unwrap_or(0),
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

    /// Save to a world folder (world_clocks.dat, weather.dat, and `game_time` as level.dat `Time`).
    pub fn save(&self, dir: &Path, game_time: i64) -> io::Result<()> {
        let mut clocks = Compound::new();
        for (i, name) in CLOCKS.iter().enumerate() {
            clocks.insert(*name, Tag::Compound(self.clocks[i].to_nbt()));
        }
        crate::world::write_saved_data(dir, "world_clocks", clocks)?;
        crate::world::write_saved_data(dir, "weather", self.weather.to_nbt())?;
        crate::world::update_level_dat(dir, |d| {
            d.insert("Time", Tag::Long(game_time));
            // Converted into world_clocks.dat and weather.dat: drop the old copies.
            for k in ["DayTime", "world_clocks", "weather_data", "clearWeatherTime", "rainTime", "thunderTime", "raining", "thundering"] {
                d.remove(k);
            }
        })
    }

    /// The overworld clock: the time of day is `day_time() % 24000`.
    pub fn day_time(&self) -> i64 {
        self.clocks[OVERWORLD].total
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
    #[allow(dead_code)]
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
        let Some(m) = Marker::find(clock, marker) else { return (MoveResult::NoMarker, None) };
        let c = &mut self.clocks[clock];
        if m.occurs_at(c.total) {
            return (MoveResult::NotMoved, None);
        }
        c.total = m.resolve(c.total);
        c.partial = 0.0;
        (MoveResult::Moved, Some(self.changed(clock, advance_time)))
    }

    /// `/time pause` and `/time resume`.
    #[allow(dead_code)]
    pub fn set_paused(&mut self, clock: usize, paused: bool, advance_time: bool) -> Clocks {
        self.clocks[clock].paused = paused;
        self.changed(clock, advance_time)
    }

    /// `/time rate <rate>` (a positive float).
    #[allow(dead_code)]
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
    #[allow(dead_code)]
    pub fn weather_clear(&mut self, duration: Option<i32>) -> i32 {
        let d = duration.unwrap_or_else(|| sample(RAIN_DELAY));
        self.set_weather(d, 0, false, false);
        d
    }

    /// `/weather rain [duration]`.
    #[allow(dead_code)]
    pub fn weather_rain(&mut self, duration: Option<i32>) -> i32 {
        let d = duration.unwrap_or_else(|| sample(RAIN_DURATION));
        self.set_weather(0, d, true, false);
        d
    }

    /// `/weather thunder [duration]`.
    #[allow(dead_code)]
    pub fn weather_thunder(&mut self, duration: Option<i32>) -> i32 {
        let d = duration.unwrap_or_else(|| sample(THUNDER_DURATION));
        self.set_weather(0, d, true, true);
        d
    }

    /// After everyone slept through a storm (ServerLevel.resetWeatherCycle).
    #[allow(dead_code)]
    pub fn reset_weather_cycle(&mut self) {
        self.weather.rain_time = 0;
        self.weather.raining = false;
        self.weather.thunder_time = 0;
        self.weather.thundering = false;
    }

    /// The overworld's sky darkening (Level.skyDarken, 0 at noon to 11 at night).
    pub fn sky_darken(&self) -> i32 {
        sky_darken(self.day_time(), self.rain_level(), self.thunder_level())
    }
}

// ---------- the day timeline (timeline/day.json) ----------

/// Linear keyframe track sampling with a period (KeyframeTrackSampler).
fn sample_linear(keys: &[(i64, f32)], period: i64, ticks: i64) -> f32 {
    let t = ticks.rem_euclid(period);
    let (first, last) = (keys[0], keys[keys.len() - 1]);
    let mut segs = Vec::with_capacity(keys.len() + 1);
    segs.push((last.0 - period, last.1, first.0, first.1));
    for w in keys.windows(2) {
        segs.push((w[0].0, w[0].1, w[1].0, w[1].1));
    }
    segs.push((last.0, last.1, first.0 + period, first.1));
    let s = segs.iter().find(|s| t < s.2).copied().unwrap_or(segs[segs.len() - 1]);
    if t <= s.0 {
        s.1
    } else if t >= s.2 {
        s.3
    } else {
        let a = (t - s.0) as f32 / (s.2 - s.0) as f32;
        s.1 + a * (s.3 - s.1)
    }
}

/// The overworld's `sky_light_level` (15 at day, 4 at night), with rain and thunder pulling it
/// toward 4 (their alpha 0.3125 and 0.52734375, by rain-only and thunder strength).
pub fn sky_light_level(day_time: i64, rain: f32, thunder: f32) -> f32 {
    const K: [(i64, f32); 4] = [(133, 1.0), (11867, 1.0), (13670, 0.26666668), (22330, 0.26666668)];
    let mut level = 15.0 * sample_linear(&K, DAY, day_time);
    let rain_only = rain - thunder;
    if rain_only > 0.0 {
        let v = level + (4.0 - level) * 0.3125;
        level += (v - level) * rain_only;
    }
    if thunder > 0.0 {
        let v = level + (4.0 - level) * 0.52734375;
        level += (v - level) * thunder;
    }
    level
}

/// Level.skyDarken for the overworld: 15 minus the sky light level.
pub fn sky_darken(day_time: i64, rain: f32, thunder: f32) -> i32 {
    (15.0 - sky_light_level(day_time, rain, thunder).clamp(0.0, 15.0)) as i32
}

/// The `monsters_burn` attribute: true from tick 23460 to 12542 of an overworld day.
#[allow(dead_code)]
pub fn monsters_burn(day_time: i64) -> bool {
    !(12542..23460).contains(&day_time.rem_euclid(DAY))
}

/// The `sun_angle` attribute in degrees (0 at noon, 180 at midnight), eased by the timeline's
/// cubic bezier. Daylight detectors use it.
pub fn sun_angle(day_time: i64) -> f32 {
    let t = day_time.rem_euclid(DAY);
    // Keyframes (6000, 360) then (6000, 0): one segment from 0 at noon to 360 at the next noon.
    let from = if t < 6000 { 6000 - DAY } else { 6000 };
    let a = (t - from) as f32 / DAY as f32;
    360.0 * cubic_bezier(0.362, 0.241, 0.638, 0.759, a)
}

/// EasingType.CubicBezier.apply.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let curve = |v1: f32, v2: f32| (3.0 * v1 - 3.0 * v2 + 1.0, -6.0 * v1 + 3.0 * v2, 3.0 * v1);
    let (xa, xb, xc) = curve(x1, x2);
    let (ya, yb, yc) = curve(y1, y2);
    let xs = |t: f32| ((xa * t + xb) * t + xc) * t;
    let xg = |t: f32| (3.0 * xa * t + 2.0 * xb) * t + xc;
    let mut t = x;
    let mut solved = None;
    for _ in 0..4 {
        let err = xs(t) - x;
        if err.abs() < 1.0e-5 {
            solved = Some(t);
            break;
        }
        let g = xg(t);
        if g < 1.0e-5 {
            break;
        }
        t -= (err / g).clamp(-0.25, 0.25);
    }
    let t = solved.unwrap_or_else(|| {
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        let mut t = t;
        while t0 < t1 {
            let err = xs(t) - x;
            if err.abs() < 1.0e-5 {
                return t;
            }
            if err < 0.0 {
                t0 = t;
            } else {
                t1 = t;
            }
            t = (t1 + t0) / 2.0;
        }
        t
    });
    ((ya * t + yb) * t + yc) * t
}

/// Bedrock's time (SetTime): the overworld clock, kept within 8 days so every moon phase shows.
pub fn bedrock_time(day_time: i64) -> i32 {
    (day_time.unsigned_abs() % (DAY as u64 * 8)) as i32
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
        let night = Marker::find(OVERWORLD, "minecraft:night").unwrap();
        assert_eq!(night.resolve(1000), 13000);
        assert_eq!(night.resolve(14000), 37000);
        assert!(night.occurs_at(37000));
        let mut t = Time::default();
        t.clocks[OVERWORLD].total = 30000;
        assert_eq!(t.move_to_marker(OVERWORLD, "day", true).0, MoveResult::Moved);
        assert_eq!(t.day_time(), 49000);
        assert_eq!(t.move_to_marker(OVERWORLD, "day", true).0, MoveResult::NotMoved);
        assert_eq!(t.move_to_marker(OVERWORLD, "teatime", true).0, MoveResult::NoMarker);
        let wake = Marker::find(OVERWORLD, "wake_up_from_sleep").unwrap();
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
    fn sky() {
        assert_eq!(sky_darken(6000, 0.0, 0.0), 0);
        assert_eq!(sky_darken(18000, 0.0, 0.0), 11);
        assert_eq!(sky_darken(6000, 1.0, 0.0), 3);
        assert_eq!(sky_darken(6000, 1.0, 1.0), 5);
        assert!(monsters_burn(6000) && !monsters_burn(18000) && monsters_burn(23460));
        assert!(sun_angle(6000).abs() < 0.01);
        assert!((sun_angle(18000) - 180.0).abs() < 0.5);
        assert!(sun_angle(0) > 270.0 && sun_angle(0) < 360.0);
        assert_eq!(bedrock_time(24000 * 8 + 5), 5);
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
        t.save(&dir, 600).unwrap();
        let u = Time::load(&dir);
        assert_eq!((u.clocks, u.weather), (t.clocks, t.weather));
        let level = crate::world::read_gzip_nbt(&dir.join("level.dat")).unwrap();
        assert!(level.compound("Data").unwrap().get("DayTime").is_none());
        assert_eq!(level.compound("Data").unwrap().int("Time"), Some(600));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
