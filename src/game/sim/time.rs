//! The day/night cycle and weather in the game loop: ticking, telling clients, saving, and the
//! calls behind /time and /weather. The logic itself is in `game::time`.

use super::Sim;
use crate::game::envattr::{self, Attr, Now, Val};
use crate::game::skies;
use crate::game::time::{Clocks, MoveResult, TimeSync, WeatherUpdate};
use crate::game::Event;
use crate::world::dim::Dim;
use crate::world::ChunkPos;
use std::sync::Arc;

#[allow(dead_code)] // the /time and /weather calls are used by the commands
impl Sim {
    /// The `advance_time` rule (clocks stand still when it is off), as it is for the server's clocks.
    fn advance_time(&self) -> bool {
        self.rules.server("advance_time") != 0
    }

    pub(super) fn tick_time(&mut self) {
        let (advance_time, advance_weather) = (self.advance_time(), self.rules.server("advance_weather") != 0);
        let was = self.time.weather;
        let changes = self.time.tick(self.tick, advance_time, advance_weather);
        self.plugin_weather(was);
        if let Some(clocks) = changes.sync {
            self.send_time(clocks);
        }
        self.own_weather_ends();
        self.tick_skies();
        if let Some(w) = changes.weather {
            let ev = Arc::new(Event::Weather(w));
            self.players.overhear_all(&ev);
            for p in self.players.all().filter(|p| p.own_weather.is_none() && p.sky.is_none() && !p.at_a_show()) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    fn send_time(&self, clocks: Clocks) {
        let t = TimeSync { game_time: self.world.game_time() as i64, clocks };
        let ev = Arc::new(Event::Time(t.clone()));
        self.players.overhear_all(&ev);
        for p in self.players.all().filter(|p| !p.at_a_show()) {
            if p.own_time.is_some() || !p.own_clocks.is_empty() || self.time.own_clock(p.snap.dim).is_some() {
                let mut t = t.clone();
                self.time.as_in(p.snap.dim, &mut t.clocks, self.advance_time());
                p.send(Event::Time(Self::time_for(p, t)));
            } else {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// Everything a joining player needs to know about the time.
    pub(super) fn full_time_sync(&self) -> TimeSync {
        TimeSync { game_time: self.world.game_time() as i64, clocks: self.time.all_clocks(self.advance_time()) }
    }

    /// The same for one who is in a dimension, which may have a clock of its own.
    pub(super) fn time_told_in(&self, d: Dim) -> TimeSync {
        let mut t = self.full_time_sync();
        self.time.as_in(d, &mut t.clocks, self.advance_time());
        t
    }

    /// Rain and thunder strengths for a joining player, if it is raining (vanilla sends the
    /// weather on join only then).
    pub(super) fn join_weather(&self) -> Option<(f32, f32)> {
        self.is_raining().then(|| (self.time.rain_level(), self.time.thunder_strength()))
    }

    pub(super) fn save_time(&self) {
        self.save_own();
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
        let name = crate::config::DIFFICULTIES[self.difficulty_of_all().min(3) as usize];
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

    /// `Level.isRaining`: it does only where there is weather at all. Where plugins say where it
    /// rains: whether it does anywhere (`rains_over` knows of a place).
    pub(crate) fn is_raining(&self) -> bool {
        match self.time.skies.of(self.dim()) {
            None => self.time.is_raining() && self.dim().has_weather(),
            Some(areas) => areas.iter().any(|a| skies::rains((a.rain, a.thunder))) && self.dim().has_weather(),
        }
    }

    pub(crate) fn is_thundering(&self) -> bool {
        match self.time.skies.of(self.dim()) {
            None => self.time.is_thundering() && self.dim().has_weather(),
            Some(areas) => areas.iter().any(|a| skies::thunders((a.rain, a.thunder))) && self.dim().has_weather(),
        }
    }

    /// The same of a column of blocks.
    pub(crate) fn rains_over(&self, x: i32, z: i32) -> bool {
        match self.time.skies.of(self.dim()) {
            None => self.is_raining(),
            Some(areas) => self.dim().has_weather() && skies::rains(skies::at(areas, x as f64 + 0.5, z as f64 + 0.5)),
        }
    }

    pub(crate) fn thunders_over(&self, x: i32, z: i32) -> bool {
        match self.time.skies.of(self.dim()) {
            None => self.is_thundering(),
            Some(areas) => self.dim().has_weather() && skies::thunders(skies::at(areas, x as f64 + 0.5, z as f64 + 0.5)),
        }
    }

    /// How strong the rain and the thunder are at a place, as clients are told it.
    pub(crate) fn sky_over(&self, dim: Dim, x: f64, z: f64) -> (f32, f32) {
        match self.time.skies.of(dim) {
            _ if !dim.has_weather() => (0.0, 0.0),
            None => (self.time.rain_level(), self.time.thunder_strength()),
            Some(areas) => skies::at(areas, x, z),
        }
    }

    /// The same, but of the world's weather clients hear everywhere, whatever their dimension makes
    /// of it.
    pub(super) fn sky_told(&self, dim: Dim, x: f64, z: f64) -> (f32, f32) {
        match self.time.skies.of(dim) {
            None => (self.time.rain_level(), self.time.thunder_strength()),
            Some(_) => self.sky_over(dim, x, z),
        }
    }

    /// The weather in a dimension is about to be another than the world's: that is what they saw there
    /// until now, and it fades from there.
    pub(super) fn sky_changes_in(&mut self, dim: Dim) {
        if self.time.skies.of(dim).is_none() {
            let world = (self.time.rain_level(), self.time.thunder_strength());
            self.players.all_mut().filter(|p| p.snap.dim == dim && p.sky.is_none()).for_each(|p| p.sky = Some(world));
        }
    }

    /// A player comes to where plugins say what weather there is, or from there: what they are
    /// told now, all at once.
    pub(super) fn under_new_sky(&mut self, id: i32) -> Option<WeatherUpdate> {
        let (dim, pos) = self.players.get(&id).map(|p| (p.snap.dim, p.snap.pos))?;
        let there = self.time.skies.of(dim).is_some();
        let sky = self.sky_told(dim, pos.x, pos.z);
        let p = self.players.get_mut(&id).filter(|p| there || p.sky.is_some())?;
        p.sky = there.then_some(sky);
        let (rain, thunder) = p.own_weather.unwrap_or(sky);
        Some(WeatherUpdate { started: Some(skies::rains((rain, thunder))), rain: Some(rain), thunder: Some(thunder) })
    }

    /// Players see the weather of the place they are at, where plugins say what that is: it comes
    /// and goes as slowly as the world's does.
    pub(super) fn tick_skies(&mut self) {
        let any = self.time.skies != Default::default();
        let mut out = Vec::new();
        for p in self.players.all().filter(|p| p.own_weather.is_none() && (any || p.sky.is_some()) && !p.at_a_show()) {
            let there = self.time.skies.of(p.snap.dim).is_some();
            if !there && p.sky.is_none() {
                continue;
            }
            let to = self.sky_told(p.snap.dim, p.snap.pos.x, p.snap.pos.z);
            // (The world's, which they saw until now.)
            let was = p.sky.unwrap_or((self.time.rain_level(), self.time.thunder_strength()));
            let step = |from: f32, to: f32| from + (to - from).clamp(-0.01, 0.01);
            let now = (step(was.0, to.0), step(was.1, to.1));
            // Back under the world's sky, once they see no other any more.
            let sky = (there || now != to).then_some(now);
            if sky != p.sky || now != was {
                out.push((p.snap.id, sky, was, now));
            }
        }
        for (id, sky, was, now) in out {
            let Some(p) = self.players.get_mut(&id) else { continue };
            p.sky = sky;
            if now != was {
                let started = (skies::rains(was) != skies::rains(now)).then(|| skies::rains(now));
                p.send(Event::Weather(WeatherUpdate { started, rain: Some(now.0), thunder: Some(now.1) }));
            }
        }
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
