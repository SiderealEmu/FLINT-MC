//! The day/night cycle and weather in the game loop: ticking, telling clients, saving, and the
//! calls behind /time and /weather. The logic itself is in `game::time`.

use super::Sim;
use crate::game::envattr::{self, Attr, Now, Val};
use crate::game::time::{Clocks, MoveResult, TimeSync};
use crate::game::Event;
use crate::world::dim::Dim;
use crate::world::ChunkPos;
use std::sync::Arc;

#[allow(dead_code)] // the /time and /weather calls are used by the commands
impl Sim {
    /// The `advance_time` rule (clocks stand still when it is off).
    fn advance_time(&self) -> bool {
        self.rules.bool("advance_time")
    }

    pub(super) fn tick_time(&mut self) {
        let (advance_time, advance_weather) = (self.advance_time(), self.rules.bool("advance_weather"));
        let was = self.time.weather;
        let changes = self.time.tick(self.tick, advance_time, advance_weather);
        self.plugin_weather(was);
        if let Some(clocks) = changes.sync {
            self.send_time(clocks);
        }
        if let Some(w) = changes.weather {
            let ev = Arc::new(Event::Weather(w));
            self.players.overhear_all(&ev);
            for p in self.players.all().filter(|p| p.own_weather.is_none() && !p.at_a_show()) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    fn send_time(&self, clocks: Clocks) {
        let t = TimeSync { game_time: self.world.game_time() as i64, clocks };
        let ev = Arc::new(Event::Time(t.clone()));
        self.players.overhear_all(&ev);
        for p in self.players.all().filter(|p| !p.at_a_show()) {
            if p.own_time.is_some() {
                p.send(Event::Time(Self::time_for(p, t.clone())));
            } else {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// Everything a joining player needs to know about the time.
    pub(super) fn full_time_sync(&self) -> TimeSync {
        TimeSync { game_time: self.world.game_time() as i64, clocks: self.time.all_clocks(self.advance_time()) }
    }

    /// Rain and thunder strengths for a joining player, if it is raining (vanilla sends the
    /// weather on join only then).
    pub(super) fn join_weather(&self) -> Option<(f32, f32)> {
        self.is_raining().then(|| (self.time.rain_level(), self.time.thunder_strength()))
    }

    pub(super) fn save_time(&self) {
        if let Err(e) = self.time.save(&self.world.dir, self.world.game_time() as i64, |d| self.level_settings(d)) {
            log::warn!("could not save the time and weather: {e}");
        }
    }

    /// The game mode and difficulty in force, which a world takes along (to a single player's
    /// game for one), and when it was played last.
    fn level_settings(&self, d: &mut crate::nbt::Compound) {
        use crate::nbt::Tag;
        d.insert("GameType", Tag::Int(self.s.gamemode as i32));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis() as i64);
        d.insert("LastPlayed", Tag::Long(now));
        let mut ds = d.compound("difficulty_settings").cloned().unwrap_or_default();
        let name = ["peaceful", "easy", "normal", "hard"][self.s.difficulty.min(3) as usize];
        ds.insert("difficulty", Tag::String(name.into()));
        d.insert("difficulty_settings", Tag::Compound(ds));
    }

    /// When the `advance_time` rule changes: clients need every clock again (their rates).
    pub(crate) fn advance_time_changed(&self) {
        self.send_time(self.time.all_clocks(self.advance_time()));
    }

    // ---------- /time ----------

    /// A clock's total ticks (`/time query time`; the time of day is this % 24000). The game
    /// time (`/time query gametime`) is `game_time()`.
    pub(crate) fn clock_ticks(&self, clock: usize) -> i64 {
        self.time.clocks[clock].total
    }

    /// `/time set <ticks>`.
    pub(crate) fn set_clock(&mut self, clock: usize, total: i64) {
        let c = self.time.set_clock(clock, total, self.advance_time());
        self.send_time(c);
    }

    /// `/time add <ticks>`. Returns the clock's new total.
    pub(crate) fn add_clock(&mut self, clock: usize, ticks: i32) -> i64 {
        let c = self.time.add_clock(clock, ticks, self.advance_time());
        self.send_time(c);
        self.time.clocks[clock].total
    }

    /// `/time set day|noon|night|midnight` (any time marker by name).
    pub(crate) fn move_clock_to(&mut self, clock: usize, marker: &str) -> MoveResult {
        let (r, c) = self.time.move_to_marker(clock, marker, self.advance_time());
        if let Some(c) = c {
            self.send_time(c);
        }
        r
    }

    /// `/time pause` and `/time resume`.
    pub(crate) fn set_clock_paused(&mut self, clock: usize, paused: bool) {
        let c = self.time.set_paused(clock, paused, self.advance_time());
        self.send_time(c);
    }

    /// `/time rate <rate>`.
    pub(crate) fn set_clock_rate(&mut self, clock: usize, rate: f32) {
        let c = self.time.set_rate(clock, rate, self.advance_time());
        self.send_time(c);
    }

    // ---------- /weather ----------

    /// MinecraftServer.setWeatherParameters: `/weather clear|rain|thunder [duration]` call
    /// this with (duration, 0, false, false), (0, duration, true, false) and
    /// (0, duration, true, true); `time::sample(time::RAIN_DELAY / RAIN_DURATION /
    /// THUNDER_DURATION)` gives vanilla's default durations. Clients see the rain fade in or
    /// out over the next ticks.
    pub(crate) fn set_weather(&mut self, clear_time: i32, rain_time: i32, raining: bool, thundering: bool) {
        let was = self.time.weather;
        self.time.set_weather(clear_time, rain_time, raining, thundering);
        self.plugin_weather(was);
    }

    /// `Level.isRaining`: it does only where there is weather at all.
    pub(crate) fn is_raining(&self) -> bool {
        self.time.is_raining() && self.dim().has_weather()
    }

    pub(crate) fn is_thundering(&self) -> bool {
        self.time.is_thundering() && self.dim().has_weather()
    }

    /// What the environment attributes of the active level go by right now.
    pub(crate) fn now(&self) -> Now {
        Now::of(self.dim(), &self.time)
    }

    /// An environment attribute at a block of the active level.
    pub(crate) fn env(&self, a: Attr, p: [i32; 3]) -> Val {
        self.env_in(self.dim(), a, p)
    }

    /// An environment attribute at a block of any level.
    pub(crate) fn env_in(&self, d: Dim, a: Attr, p: [i32; 3]) -> Val {
        let biome = || self.worlds.get(d).with_loaded_chunk(ChunkPos::of_block(p[0], p[2]), |c| c.biome(p[0], p[1], p[2])).unwrap_or(0);
        match envattr::fixed(d, a) {
            Some(v) => v.clone(),
            None => Now::of(d, &self.time).at(a, biome),
        }
    }

    /// `Level.skyDarken`: how much darker the level's sky is right now (in the overworld 0 at
    /// noon, 11 at night, more in storms).
    pub(crate) fn sky_darken(&self) -> i32 {
        self.sky_darken_in(self.dim())
    }

    pub(crate) fn sky_darken_in(&self, d: Dim) -> i32 {
        (15.0 - Now::of(d, &self.time).everywhere(Attr::SKY_LIGHT_LEVEL).as_f32()) as i32
    }
}
