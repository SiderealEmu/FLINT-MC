//! Device-aware tuning: fit what one player is sent to their device and their connection.
//!
//! Every connection owns a [`Tuner`]. It starts from what the client says about itself
//! (Bedrock sends its platform, model, memory tier and the largest view distance the device
//! supports; Java sends only its settings) and then watches how the client really does:
//! its latency and how fast it takes in chunks. From both it works out
//!
//! - the view distance (never more than the client asked for or its device supports),
//! - how often far-away mobs' movement is sent,
//! - how many particles are sent,
//! - the compression level of the player's packets, and
//! - how many chunks may be on their way at once.
//!
//! A line and a game are two things. A game that draws slowly (shaders, ten thousand lit TNT) answers
//! late as well, over the best of lines, and sparing that line helps nobody: its player would only
//! see the world move less often. So where the transport says that the line itself is quick and
//! takes all it is given ([`Tuner::line`]), late answers cost particles and view, which are work to
//! draw, and no news. And a line that has been good for some seconds gets more than the usual
//! ([`Tuner::plenty`]).
//!
//! Nothing here touches the world: the simulation runs the same whoever is watching. The
//! clocks used are connection clocks (latency, pacing), never game time.

use crate::config::Config;
use crate::game::mob::track::{MobUpdate, Path, Stance};
use crate::game::mob::{MobType, types};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How strong a device is, as far as the client told us.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Low,
    Mid,
    High,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Low => "low",
            Class::Mid => "mid",
            Class::High => "high",
        }
    }
}

/// Bedrock `DeviceOS` (BuildPlatform) values.
pub mod os {
    pub const ANDROID: i32 = 1;
    pub const IOS: i32 = 2;
    pub const MACOS: i32 = 3;
    pub const FIRE_OS: i32 = 4;
    pub const GEAR_VR: i32 = 5;
    pub const HOLOLENS: i32 = 6;
    pub const WINDOWS_UWP: i32 = 7;
    pub const WINDOWS: i32 = 8;
    pub const DEDICATED: i32 = 9;
    pub const TV_OS: i32 = 10;
    pub const PLAYSTATION: i32 = 11;
    pub const SWITCH: i32 = 12;
    pub const XBOX: i32 = 13;
    pub const WINDOWS_PHONE: i32 = 14;
    pub const LINUX: i32 = 15;
}

/// What a client told us about the device it runs on. Bedrock clients send all of this in
/// their login (unsigned by Xbox Live: a modified client can claim anything, which is why
/// the live measurements have the last word). Java clients send none of it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Device {
    pub java: bool,
    /// `DeviceOS`, -1 when unknown.
    pub os: i32,
    /// `DeviceModel`, such as "iPhone18,3" (consoles are often less exact).
    pub model: String,
    /// `MemoryTier`: 0 under ~1.5 GB (or not measured), 1 under ~2 GB, 2 under ~4 GB,
    /// 3 under ~8 GB, 4 more; -1 when the client did not say.
    pub memory_tier: i32,
    /// `MaxViewDistance`: the largest view distance the device supports (0: not said).
    pub max_view: i32,
    /// `UIProfile`: 0 classic, 1 pocket (-1: not said).
    pub ui_profile: i32,
    /// `GraphicsMode` (-1: not said).
    pub graphics_mode: i32,
    /// `PlatformType` (-1: not said).
    pub platform_type: i32,
    /// `CurrentInputMode` (-1: not said).
    pub input_mode: i32,
    pub game_version: String,
    /// `LanguageCode`, the game's language, as `vanilla::languages` names it.
    #[serde(default)]
    pub language: String,
}

impl Device {
    /// A Java client: no hardware details at all.
    pub fn java() -> Self {
        Self { java: true, ..Self::unknown() }
    }

    /// A Bedrock client that told us nothing.
    pub fn unknown() -> Self {
        Self { java: false, os: -1, model: String::new(), memory_tier: -1, max_view: 0, ui_profile: -1, graphics_mode: -1, platform_type: -1, input_mode: -1, game_version: String::new(), language: String::new() }
    }

    pub fn os_name(&self) -> &'static str {
        if self.java {
            return "Java";
        }
        match self.os {
            os::ANDROID => "Android",
            os::IOS => "iOS",
            os::MACOS => "macOS",
            os::FIRE_OS => "Fire OS",
            os::GEAR_VR => "Gear VR",
            os::HOLOLENS => "HoloLens",
            os::WINDOWS_UWP | os::WINDOWS => "Windows",
            os::DEDICATED => "Dedicated",
            os::TV_OS => "tvOS",
            os::PLAYSTATION => "PlayStation",
            os::SWITCH => "Nintendo Switch",
            os::XBOX => "Xbox",
            os::WINDOWS_PHONE => "Windows Phone",
            os::LINUX => "Linux",
            _ => "unknown device",
        }
    }

    /// Consoles and computers.
    fn big_screen(&self) -> bool {
        matches!(self.os, os::MACOS | os::WINDOWS_UWP | os::WINDOWS | os::DEDICATED | os::PLAYSTATION | os::XBOX | os::LINUX)
    }

    /// The device class. The memory tier decides when the client sent one; otherwise the
    /// platform does. Java clients count as strong: their own render distance setting and
    /// the live measurements do the fitting.
    ///
    /// Tier 0 is read as "not measured", not as "under 1.5 GB": scripted clients and some
    /// platforms send 0 for want of a value, and wrongly cutting a good device down is the
    /// worse mistake (a truly tiny device asks for little itself and the live measurements
    /// catch the rest).
    pub fn class(&self) -> Class {
        if self.java {
            return Class::High;
        }
        match self.memory_tier {
            1 => Class::Low,
            2 => Class::Mid,
            3 | 4 => Class::High,
            _ => match self.os {
                os::FIRE_OS | os::GEAR_VR | os::WINDOWS_PHONE => Class::Low,
                _ if self.big_screen() => Class::High,
                _ => Class::Mid,
            },
        }
    }

    /// One line for the log.
    pub fn describe(&self) -> String {
        if self.java {
            return "Java client".into();
        }
        let mut s = self.os_name().to_string();
        if !self.model.is_empty() {
            s.push_str(&format!(" \"{}\"", self.model));
        }
        if !self.game_version.is_empty() {
            s.push_str(&format!(", game {}", self.game_version));
        }
        if self.memory_tier >= 0 {
            s.push_str(&format!(", memory tier {}", self.memory_tier));
        }
        if self.max_view > 0 {
            s.push_str(&format!(", supports view distance {}", self.max_view));
        }
        if self.ui_profile >= 0 {
            s.push_str(if self.ui_profile == 1 { ", pocket UI" } else { ", classic UI" });
        }
        if self.graphics_mode >= 0 {
            s.push_str(&format!(", graphics mode {}", self.graphics_mode));
        }
        if self.platform_type >= 0 {
            s.push_str(&format!(", platform type {}", self.platform_type));
        }
        if self.input_mode >= 0 {
            s.push_str(&format!(", input mode {}", self.input_mode));
        }
        s
    }
}

/// The server's settings for tuning, copied out of the configuration.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub enabled: bool,
    /// Adjust while the player plays, from latency and chunk speed.
    pub adaptive: bool,
    /// The server's view distance: the most anyone gets.
    pub view: i32,
    pub low_view: i32,
    pub mid_view: i32,
    /// Live adjustment never takes a player below this.
    pub min_view: i32,
    /// The three as configured, to work them out for another `view` (low, mid, min).
    pub configured: [u32; 3],
    /// `view` is that of the surface chunks.
    pub far: bool,
    /// It has a number of its own in the settings, which no change of the server's view distance
    /// touches.
    pub far_set: bool,
    /// The configured zlib level.
    pub level: u32,
}

/// A device class's own limit from the configuration (0: none, the server's applies).
fn class_limit(configured: u32, view: i32) -> i32 {
    if configured == 0 { view } else { (configured as i32).clamp(2, view) }
}

impl Limits {
    pub fn of(cfg: &Config) -> Self {
        let t = &cfg.tuning;
        Self {
            enabled: t.enabled,
            adaptive: t.enabled && t.adaptive,
            view: 0,
            low_view: 0,
            mid_view: 0,
            min_view: 0,
            configured: [t.low_view_distance, t.mid_view_distance, t.min_view_distance],
            far: cfg.far().is_some(),
            far_set: cfg.far_terrain.view_distance.is_some(),
            level: cfg.compression_level,
        }
        .with_view(cfg.max_view() as i32)
    }

    /// The same settings with another view distance of the server.
    fn with_view(self, view: i32) -> Self {
        let view = view.max(2);
        let [low, mid, min] = self.configured;
        Self { view, low_view: class_limit(low, view), mid_view: class_limit(mid, view), min_view: (min as i32).clamp(2, view), ..self }
    }

    /// The most a device of this class gets.
    pub fn class_view(&self, class: Class) -> i32 {
        if !self.enabled {
            return self.view;
        }
        match class {
            Class::Low => self.low_view,
            Class::Mid => self.mid_view,
            Class::High => self.view,
        }
    }
}

/// How one player's packets are thinned out right now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Profile {
    /// Mobs nearer than this many blocks get every movement update.
    pub entity_near: f32,
    /// Farther mobs' movement goes out at most once in this many ticks (1: every tick).
    pub entity_every: u8,
    /// Share of spread-out particles sent, in percent.
    pub particles: u8,
    /// zlib level for this player's packets.
    pub compression: u32,
}

/// Detail levels: (near blocks, far mobs every N ticks, particle percent, view scale %).
/// Most mobs report movement every 3 ticks (vanilla's update interval), so 6, 9 and 12 are
/// half, a third and a quarter of the usual rate.
const LEVELS: [(f32, u8, u8, i32); 4] = [(f32::INFINITY, 1, 100, 100), (32.0, 6, 50, 80), (24.0, 9, 25, 60), (16.0, 12, 10, 45)];

/// How often the live state is looked at.
pub const EPOCH: Duration = Duration::from_secs(2);
/// Trouble for this many epochs in a row takes detail down a step.
const BAD_EPOCHS: u32 = 2;
/// This many quiet epochs bring a step back (doubles each time the step did not hold).
const RECOVER_EPOCHS: u32 = 15;
const MAX_RECOVER_EPOCHS: u32 = 240;
/// A line that was good for this many epochs gets more than the usual. Twice as many each time
/// it turned out not to carry that, up to [`MAX_RECOVER_EPOCHS`].
const GOOD_EPOCHS: u32 = 3;
/// Late answers are the game's doing once the line has been good for this many epochs: two answers, which come
/// every five seconds, and some more.
const SURE_EPOCHS: u32 = 6;
/// Chunks that may be on their way before any speed is known.
pub const START_WINDOW: usize = 64;
const MAX_WINDOW: usize = 4096;
/// The fewest, once it is.
const MIN_WINDOW: usize = 16;
/// Chunks beyond those on the line itself, as a time: what else the client is told waits
/// behind them for as long.
const WINDOW_SECS: f32 = 0.25;
const SPEEDS: usize = 8;
/// So many milliseconds more than twice the best are late.
const LATE: f32 = 150.0;
/// No more bytes than this waiting are as good as none,
const NOTHING: usize = 1024;
/// and a line that always has more waiting for so long does not carry what it is given.
const STUCK: Duration = Duration::from_millis(400);
/// A line that never had less than this waiting from one look to the next is given more than it carries:
/// what the client is told comes later and later, and so do its answers, from which that would be seen.
const CHOKED: usize = 4096;
/// How often the room for chunks on their way may be halved (`Tuner::chunk_bytes`).
const MAX_PACE: u32 = 4;
/// A view longer than this needs no more chunks a second than this one to keep up.
const NEED_VIEW: i32 = 32;

/// What a tuner changed at an epoch.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Change {
    pub from: u8,
    pub to: u8,
}

/// One player's tuning state.
#[derive(Debug)]
pub struct Tuner {
    limits: Limits,
    pub device: Device,
    class: Class,
    /// The peer is on this machine or this network: bandwidth is free.
    local: bool,
    /// The view distance the client asked for (0: not yet).
    requested: i32,
    /// The largest radius the client's last request allowed (0: not said).
    client_max: i32,
    /// The most a plugin lets them see (`set-view-distance`).
    own: Option<i32>,
    /// Detail steps taken away by the live measurements (0..=3).
    pressure: u8,
    /// The client only answers late, and is not slow to take in chunks. Its view stays as it is
    /// for the first step then: one that gets shorter and longer again shows, as land that goes
    /// and comes back.
    only_late: bool,
    /// The line has long been good, and the game answers late all the same: `pressure` is its own doing.
    only_game: bool,
    /// The line's own round trip in milliseconds where the transport measures one, the lowest seen
    /// (drifting up slowly), since when something has been waiting for it without a break, and the
    /// longest that lasted since the last epoch.
    line: Option<f32>,
    line_floor: f32,
    behind: Option<Instant>,
    stuck: Duration,
    /// The fewest bytes that waited since the last epoch.
    least: Option<usize>,
    /// For how many epochs the line has been good without a break, and how many it takes for more.
    fine: u32,
    enough: u32,
    /// Smoothed round trip in milliseconds, and the lowest seen (drifting up slowly).
    rtt: Option<f32>,
    rtt_floor: f32,
    /// The last two as they were measured, the newest first.
    last: [f32; 2],
    trip: Option<Duration>,
    /// Chunks per second the client took in while it had more waiting.
    chunk_rate: Option<f32>,
    /// The last [`SPEEDS`] measurements of it: the best of them is what the line and the
    /// client can do, the others had pauses in them.
    speeds: std::collections::VecDeque<f32>,
    /// Chunks went out since the last epoch (`filling`).
    filling: bool,
    /// How often the room for chunks on their way is halved now.
    pace: u32,
    bad: u32,
    good: u32,
    recover_after: u32,
    /// Epochs since detail last came back up.
    since_recovery: u32,
    next_epoch: Option<Instant>,
}

impl Tuner {
    pub fn new(limits: Limits, device: Device, local: bool) -> Self {
        let class = device.class();
        Self { limits, device, class, local, requested: 0, client_max: 0, own: None, pressure: 0, only_late: false, only_game: false, line: None, line_floor: f32::INFINITY, behind: None, stuck: Duration::ZERO, least: None, fine: 0, enough: GOOD_EPOCHS, rtt: None, rtt_floor: f32::INFINITY, last: [0.0; 2], trip: None, chunk_rate: None, speeds: Default::default(), filling: false, pace: 0, bad: 0, good: 0, recover_after: RECOVER_EPOCHS, since_recovery: u32::MAX, next_epoch: None }
    }

    /// Where the player is turned out to be another place than it seemed.
    pub fn set_local(&mut self, local: bool) {
        self.local = local;
    }

    /// The server's view distance is another one now, or a plugin has one of this player's `own`.
    /// `set`: what somebody has set it to while the server runs.
    pub fn server_view(&mut self, view: i32, own: Option<i32>, set: Option<i32>) {
        if !self.limits.far {
            self.limits = self.limits.with_view(own.unwrap_or(view));
        } else if let Some(set) = set.filter(|_| !self.limits.far_set) {
            self.limits = self.limits.with_view(set);
        }
        self.own = own;
    }

    /// The client's device details arrived (Bedrock login).
    pub fn set_device(&mut self, device: Device) {
        self.class = device.class();
        self.device = device;
    }

    pub fn class(&self) -> Class {
        self.class
    }

    /// Detail steps the live measurements have taken away (0: none).
    #[cfg(test)]
    pub fn pressure(&self) -> u8 {
        self.pressure
    }

    /// Latency as last measured, in milliseconds.
    pub fn latency_ms(&self) -> Option<u32> {
        self.rtt.map(|r| r.round() as u32)
    }

    /// The client asked for this view distance; `max` is the most it says it can take
    /// (0 when it did not say).
    pub fn request(&mut self, view: i32, max: i32) {
        self.requested = view.max(2);
        self.client_max = max.max(0);
    }

    /// The detail level in use: weak devices start a step down.
    fn level(&self) -> usize {
        if !self.limits.enabled {
            return 0;
        }
        (self.class_level() + self.pressure as usize).min(LEVELS.len() - 1)
    }

    /// The step a device of this class begins at.
    fn class_level(&self) -> usize {
        (self.limits.enabled && self.class == Class::Low) as usize
    }

    /// What the transport says of the line itself: the time there and back without the game, which
    /// answers when it has drawn its picture. `None`: it doesn't know.
    pub fn line(&mut self, rtt: Option<Duration>) {
        self.line = rtt.map(|r| r.as_secs_f32() * 1000.0);
        if let Some(ms) = self.line {
            self.line_floor = self.line_floor.min(ms);
        }
    }

    /// So many bytes wait for the line now.
    pub fn waiting(&mut self, bytes: usize, now: Instant) {
        self.least = Some(self.least.map_or(bytes, |l| l.min(bytes)));
        if bytes <= NOTHING {
            self.behind = None;
        } else {
            self.stuck = self.stuck.max(now.saturating_duration_since(*self.behind.get_or_insert(now)));
        }
    }

    /// Whether the line itself is known to be as quick as ever, with nothing stuck before it. (A game
    /// that answers soon has a quick line, whether the transport says so or not.)
    fn line_is_good(&self) -> bool {
        let quick = match self.line {
            Some(ms) => ms <= self.line_floor * 2.0 + LATE,
            None => self.rtt.is_some() && !self.lagging(0.0),
        };
        quick && self.stuck < STUCK
    }

    /// Whether what this player is told goes by how their line and their game cope.
    pub fn adaptive(&self) -> bool {
        self.limits.adaptive
    }

    /// Whether this player may be told more than the usual: the line has been good for a while, and
    /// the device is not a weak one. Where the owner has switched that off, everybody is told everything.
    pub fn plenty(&self) -> bool {
        let line = !self.limits.adaptive || self.fine >= self.enough && (self.pressure == 0 || self.only_game);
        line && (self.class != Class::Low || !self.limits.enabled)
    }

    /// What the client asked for: its view distance and the most it can take (0: not said).
    pub fn asked(&self) -> (i32, i32) {
        (self.requested, self.client_max)
    }

    /// The view distance before the live measurements: the smallest of what the server
    /// gives this class of device, what the client asked for and what its device supports.
    pub fn base_view(&self) -> i32 {
        let mut v = self.limits.class_view(self.class);
        if self.requested > 0 {
            v = v.min(self.requested);
        }
        if self.limits.enabled && self.device.max_view > 0 {
            v = v.min(self.device.max_view);
        }
        if self.client_max > 0 {
            v = v.min(self.client_max);
        }
        if let Some(own) = self.own {
            v = v.min(own);
        }
        v.max(2)
    }

    /// The view distance to use now.
    pub fn view(&self) -> i32 {
        let base = self.base_view();
        if self.pressure == 0 || self.pressure == 1 && self.only_late || !self.limits.enabled {
            return base;
        }
        // (Land that goes and comes back is work to draw, too: a slow game loses it a step later.)
        let step = self.pressure as usize - self.only_game as usize;
        let scaled = (base * LEVELS[step].3 + 50) / 100;
        scaled.max(self.limits.min_view).min(base)
    }

    /// How many times less this game is asked to draw at once than one that keeps up. (Whether it is the line or
    /// the game that does not: both would stand still for it.)
    pub fn draws_less(&self) -> usize {
        LEVELS[self.level()].1.max(1) as usize
    }

    pub fn profile(&self) -> Profile {
        let particles = LEVELS[self.level()].2;
        // (How often things move costs the line, not the game.)
        let (entity_near, entity_every, ..) = LEVELS[if self.only_game { self.class_level() } else { self.level() }];
        let compression = if !self.limits.enabled {
            self.limits.level
        } else if self.local {
            // Same machine or network: spend the least CPU, bytes cost nothing.
            1
        } else if self.pressure > 0 && !self.only_game {
            // A connection that can't keep up gets smaller packets.
            (self.limits.level + 2).min(9)
        } else {
            self.limits.level
        };
        Profile { entity_near, entity_every, particles, compression }
    }

    /// How many of `count` spread-out particles to send (at least one).
    pub fn particle_count(&self, count: i32) -> i32 {
        let pct = self.profile().particles as i32;
        if pct >= 100 || count <= 1 {
            return count;
        }
        ((count * pct + 99) / 100).max(1)
    }

    /// A round trip was measured.
    pub fn latency(&mut self, rtt: Duration) {
        let ms = rtt.as_secs_f32() * 1000.0;
        self.rtt = Some(match self.rtt {
            Some(old) => old + (ms - old) / 4.0,
            None => ms,
        });
        self.rtt_floor = self.rtt_floor.min(ms);
        self.last = [ms, self.last[0]];
    }

    /// Goes by the latency another one measured, for a player who shares their connection.
    pub fn share_latency(&mut self, of: &Tuner) {
        (self.rtt, self.rtt_floor, self.last) = (of.rtt, of.rtt_floor, of.last);
        (self.line, self.line_floor, self.behind, self.stuck, self.least) = (of.line, of.line_floor, of.behind, self.stuck.max(of.stuck), self.least.max(of.least));
    }

    /// The client took in `chunks` in `elapsed` while more were waiting for it.
    pub fn chunk_speed(&mut self, chunks: usize, elapsed: Duration) {
        if chunks == 0 {
            return;
        }
        let rate = chunks as f32 / elapsed.as_secs_f32().max(0.002);
        self.chunk_rate = Some(match self.chunk_rate {
            Some(old) => old + (rate - old) / 3.0,
            None => rate,
        });
        if self.speeds.len() == SPEEDS {
            self.speeds.pop_front();
        }
        self.speeds.push_back(rate);
    }

    /// Chunks a second, from the best of the last measurements.
    pub fn best_speed(&self) -> Option<f32> {
        self.speeds.iter().copied().reduce(f32::max)
    }

    /// A round trip was measured while nothing else was on the way.
    pub fn empty_trip(&mut self, rtt: Duration) {
        self.trip = Some(self.trip.map_or(rtt, |t| t.min(rtt)));
    }

    /// The round trip on an empty line, zero before one was measured. (Not the shortest
    /// [`Tuner::latency`]: a player who joins over a slow line may have none that did not
    /// wait behind chunks.)
    pub fn trip(&self) -> Duration {
        self.trip.unwrap_or_default()
    }

    /// Chunks that may be on their way to the client at once: what it takes in during a
    /// round trip on an empty line, another one in which a lost packet is sent again, and
    /// [`WINDOW_SECS`].
    pub fn chunk_window(&self) -> usize {
        if !self.limits.enabled {
            return MAX_WINDOW;
        }
        match self.best_speed() {
            Some(r) => ((r * (WINDOW_SECS + 2.0 * self.trip().as_secs_f32())) as usize).clamp(MIN_WINDOW, MAX_WINDOW),
            None => START_WINDOW,
        }
    }

    /// Chunks went out to the client: latency may come from those alone. For connections that
    /// go by [`Tuner::chunk_bytes`].
    pub fn filling(&mut self) {
        self.filling = true;
    }

    /// How much of `most` bytes of chunks may be on their way at once. Less while chunks make
    /// the client answer late: a long view then takes longer to fill, and is not cut short.
    pub fn chunk_bytes(&self, most: usize) -> usize {
        most >> self.pace
    }

    /// Latency well above this connection's own best (by `expected` ms more than usual) means
    /// something is queueing. (Not once an answer came quickly again: the average still tells
    /// of a late one half a minute later.)
    fn lagging(&self, expected: f32) -> bool {
        self.rtt.is_some_and(|r| r.min(self.last[0]) > self.late(expected))
    }

    fn late(&self, expected: f32) -> f32 {
        self.rtt_floor * 2.0 + LATE + expected
    }

    fn slow_chunks(&self, waiting: bool) -> bool {
        // Chunks: while some are waiting for it, the client should take in a new row of
        // its view in under a second (it needs one every 3 seconds running, every half
        // second flying). (Not when they are held back here.)
        let need = (2 * self.view().min(NEED_VIEW) + 1) as f32;
        waiting && self.pace == 0 && self.chunk_rate.is_some_and(|r| r < need)
    }

    fn in_trouble(&self, waiting: bool) -> bool {
        // The chunks on their way alone take some time while there are more to come.
        let expected = if waiting { WINDOW_SECS * 2000.0 } else { 0.0 };
        // One late answer alone is a game that stood still for a moment, as each does while it
        // builds the world after joining: for many seconds on a phone.
        self.slow_chunks(waiting) || self.lagging(expected) && self.last[1] > self.late(expected)
    }

    /// Whether an [`EPOCH`] has passed since the last look: time to hand over fresh
    /// measurements and call [`Tuner::epoch`].
    pub fn epoch_due(&self, now: Instant) -> bool {
        self.next_epoch.is_none_or(|t| now >= t)
    }

    /// Call when [`Tuner::epoch_due`]: looks at the measurements and may move detail a step
    /// down (trouble that lasts) or back up (a long quiet spell). `waiting`: chunks are
    /// on their way to this client, or held back until it has taken in the ones before.
    pub fn epoch(&mut self, now: Instant, waiting: bool) -> Option<Change> {
        if !self.epoch_due(now) {
            return None;
        }
        self.next_epoch = Some(now + EPOCH);
        if !self.limits.adaptive {
            return None;
        }
        // Chunks on their way are the first suspect, and slowing them costs no detail.
        let filling = std::mem::take(&mut self.filling);
        let slower = filling && self.pace < MAX_PACE && self.lagging(0.0);
        // (Chunks wait for the line on purpose.)
        let choked = !filling && !waiting && self.stuck >= EPOCH && self.least.take().is_some_and(|l| l >= CHOKED);
        self.least = None;
        let trouble = !slower && (choked || self.in_trouble(waiting));
        if slower {
            self.pace += 1;
        } else if !self.lagging(0.0) {
            self.pace = self.pace.saturating_sub(1);
        }
        let good_line = self.line_is_good();
        self.stuck = Duration::ZERO;
        if good_line {
            self.fine = self.fine.saturating_add(1);
        } else {
            // (Land on its way fills any line.)
            if self.plenty() && !filling {
                self.enough = (self.enough * 2).min(MAX_RECOVER_EPOCHS);
            }
            (self.fine, self.only_game) = (0, false);
        }
        // The best latency seen drifts up slowly, so a route change is not held against
        // the player for ever.
        if self.rtt_floor.is_finite() {
            self.rtt_floor = self.rtt_floor * 1.01 + 0.1;
        }
        if self.line_floor.is_finite() {
            self.line_floor = self.line_floor * 1.01 + 0.1;
        }
        self.since_recovery = self.since_recovery.saturating_add(1);
        let from = self.pressure;
        if trouble {
            self.only_late = !self.slow_chunks(waiting) && (self.pressure == 0 || self.only_late);
            // (What was late while the line had too much to carry is heard of a while after.)
            self.only_game = self.fine >= SURE_EPOCHS;
            self.good = 0;
            self.bad += 1;
            if self.bad >= BAD_EPOCHS && (self.pressure as usize) < LEVELS.len() - 1 {
                self.bad = 0;
                self.pressure += 1;
                // The step we gave back did not hold: wait twice as long next time.
                if self.since_recovery <= self.recover_after {
                    self.recover_after = (self.recover_after * 2).min(MAX_RECOVER_EPOCHS);
                }
            }
        } else {
            self.bad = 0;
            self.good += 1;
            if self.pressure > 0 && self.good >= self.recover_after {
                self.good = 0;
                self.pressure -= 1;
                self.since_recovery = 0;
            }
        }
        (from != self.pressure).then_some(Change { from, to: self.pressure })
    }
}

/// True for peers on this machine or a private network.
pub fn is_local(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(a) => a.is_loopback() || a.is_private() || a.is_link_local(),
        std::net::IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return is_local(std::net::IpAddr::V4(v4));
            }
            a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

// ---------------------------------------------------------------- movement throttle

/// One tick, less some slack for jitter between ticks.
const TICK: Duration = Duration::from_millis(50);
const SLACK: Duration = Duration::from_millis(20);
/// A Java relative move reaches just under 8 blocks.
const MAX_DELTA: f64 = 7.9;

#[derive(Debug, Default)]
struct Pending {
    /// Where the held moves started and where they got to.
    mv: Option<([f64; 3], [f64; 3])>,
    rot: bool,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
    ty: u16,
    head: Option<(f32, Stance)>,
}

#[derive(Debug)]
struct Held {
    /// Movement may go out again from this moment.
    next: Instant,
    every: u8,
    pending: Option<Pending>,
}

/// What to do with a movement update.
#[derive(Debug, PartialEq, Eq)]
pub enum Pass {
    /// Send it now.
    Send,
    /// Kept back: it comes out of [`Throttle::due`] later, merged with what follows.
    Hold,
}

/// Thins out far-away mobs' movement for one player. Moves that are held back are merged,
/// so the client always ends up with the mob's true position: nothing is lost, it only
/// arrives in fewer packets.
#[derive(Debug, Default)]
pub struct Throttle {
    held: BTreeMap<i32, Held>,
}

impl Throttle {
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Whether something of the mob is held back.
    pub fn holds(&self, id: i32) -> bool {
        self.held.get(&id).is_some_and(|h| h.pending.is_some())
    }

    /// Decide about a `Move` or `Head` update for a mob `dist2` (blocks, squared) from the
    /// player. Other updates always pass. When this returns `Send` for a mob that had
    /// moves held back, those come first in `flush`.
    pub fn offer(&mut self, u: &MobUpdate, dist2: Option<f64>, p: &Profile, now: Instant, flush: &mut Vec<MobUpdate>) -> Pass {
        let (id, is_sync) = match u {
            // (One that goes to Java as a relative move needs what was held before it.)
            MobUpdate::Move { id, sync, near, .. } => (*id, *sync && !near),
            MobUpdate::Exact { id, .. } => (*id, true),
            MobUpdate::Head { id, .. } => (*id, false),
            _ => return Pass::Send,
        };
        // Full detail and nothing held back: the usual case costs one comparison.
        if p.entity_every <= 1 && self.held.is_empty() {
            return Pass::Send;
        }
        let near = dist2.is_some_and(|d| d < (p.entity_near as f64) * (p.entity_near as f64));
        if p.entity_every <= 1 || near || is_sync || matches!(u, MobUpdate::Move { near: true, .. }) {
            // Full rate (or an absolute position): let what was held go first.
            if let Some(h) = self.held.remove(&id) {
                if let Some(pend) = h.pending {
                    if !is_sync {
                        emit(id, pend, 0, flush);
                    } else if let Some((head_yaw, at)) = pend.head {
                        flush.push(MobUpdate::Head { id, head_yaw, at });
                    }
                }
            }
            return Pass::Send;
        }
        // A head turn alone only waits when the mob is already being held back.
        if dist2.is_none() && !self.held.contains_key(&id) {
            return Pass::Send;
        }
        let h = self.held.entry(id).or_insert(Held { next: now, every: p.entity_every, pending: None });
        h.every = p.entity_every;
        if h.pending.is_none() && now >= h.next {
            h.next = now + TICK * h.every as u32 - SLACK;
            return Pass::Send;
        }
        let pend = h.pending.get_or_insert_with(Pending::default);
        match u {
            MobUpdate::Move { ty, from, to, pos, rot, yaw, pitch, on_ground, .. } => {
                if *pos {
                    pend.mv = Some((pend.mv.map_or(*from, |m| m.0), *to));
                }
                pend.rot |= *rot;
                pend.yaw = *yaw;
                pend.pitch = *pitch;
                pend.on_ground = *on_ground;
                pend.ty = *ty;
                if pend.mv.is_none() && !pend.rot {
                    // Only the on-ground flag changed: carry it as a turn.
                    pend.rot = true;
                }
            }
            MobUpdate::Head { head_yaw, at, .. } => pend.head = Some((*head_yaw, *at)),
            _ => {}
        }
        Pass::Hold
    }

    /// Held-back updates whose time has come, in mob id order.
    pub fn due(&mut self, now: Instant, out: &mut Vec<MobUpdate>) {
        if self.held.is_empty() {
            return;
        }
        self.held.retain(|id, h| {
            if now < h.next {
                return true;
            }
            match h.pending.take() {
                Some(p) => {
                    emit(*id, p, h.every, out);
                    h.next = now + TICK * h.every as u32 - SLACK;
                    true
                }
                // Nothing came for a whole interval: forget the mob.
                None => false,
            }
        });
    }

    /// When `due` next has something to give (None: nothing is held back).
    pub fn next_due(&self) -> Option<Instant> {
        self.held.values().filter(|h| h.pending.is_some()).map(|h| h.next).min()
    }

    /// The mob is gone from this client.
    pub fn forget(&mut self, id: i32) {
        self.held.remove(&id);
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }
}

/// `ticks`: until the next one comes, if that is known. The client takes as long to get it there, where it
/// would stand still most of the time otherwise.
fn emit(id: i32, p: Pending, ticks: u8, out: &mut Vec<MobUpdate>) {
    if p.mv.is_some() || p.rot {
        let (from, to) = p.mv.unwrap_or(([0.0; 3], [0.0; 3]));
        // Too far for one relative move: send the absolute position.
        let sync = p.mv.is_some() && (0..3).any(|k| (to[k] - from[k]).abs() > MAX_DELTA);
        let head_yaw = p.head.map_or(p.yaw, |h| h.0);
        let glides = p.mv.is_some() && !sync && types::get(p.ty).has(MobType::LIVING);
        let path = Path { ticks: if glides { ticks as u16 } else { 0 }, ..Path::default() };
        let Pending { ty, rot, yaw, pitch, on_ground, .. } = p;
        out.push(MobUpdate::Move { id, ty, from, to, pos: p.mv.is_some(), rot, sync, near: false, yaw, pitch, head_yaw, on_ground, path });
    }
    if let Some((head_yaw, at)) = p.head {
        out.push(MobUpdate::Head { id, head_yaw, at });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANCE: Stance = Stance { ty: 0, pos: [0.0, 64.0, 0.0], yaw: 0.0, pitch: 0.0, on_ground: true };

    fn limits() -> Limits {
        Limits { enabled: true, adaptive: true, view: 16, low_view: 6, mid_view: 10, min_view: 4, configured: [6, 10, 4], far: false, far_set: false, level: 4 }
    }

    fn bedrock(os: i32, tier: i32, max_view: i32) -> Device {
        Device { os, memory_tier: tier, max_view, ..Device::unknown() }
    }

    #[test]
    fn by_default_a_device_gets_what_its_game_asks_for() {
        // The shipped settings: a high server limit and no limits per device class.
        let l = Limits::of(&Config::default());
        assert_eq!((l.view, l.low_view, l.mid_view), (36, 36, 36));
        let phone = Device { os: os::ANDROID, memory_tier: 1, ..Device::unknown() };
        let xbox = Device { os: os::XBOX, memory_tier: 4, ..Device::unknown() };
        for (device, asks, gets) in [(xbox.clone(), 26, 26), (xbox.clone(), 36, 36), (xbox, 96, 36), (phone.clone(), 12, 12), (Device::unknown(), 26, 26), (Device::java(), 32, 32)] {
            let mut t = Tuner::new(l, device, false);
            t.request(asks, 0);
            assert_eq!(t.view(), gets, "asked for {asks}");
        }
        // An operator's limit for weak devices still holds, and never raises anything.
        let mut cfg = Config::default();
        cfg.tuning.low_view_distance = 8;
        let l = Limits::of(&cfg);
        let mut t = Tuner::new(l, phone.clone(), false);
        t.request(12, 0);
        assert_eq!(t.view(), 8);
        t.request(5, 0);
        assert_eq!(t.view(), 5);
    }

    #[test]
    fn device_classes() {
        assert_eq!(Device::java().class(), Class::High);
        assert_eq!(bedrock(os::XBOX, 4, 0).class(), Class::High);
        assert_eq!(bedrock(os::XBOX, -1, 0).class(), Class::High);
        // Tier 0 means "not measured": the platform decides.
        assert_eq!(bedrock(os::XBOX, 0, 0).class(), Class::High);
        assert_eq!(bedrock(os::ANDROID, 0, 0).class(), Class::Mid);
        assert_eq!(bedrock(os::SWITCH, 0, 0).class(), Class::Mid);
        assert_eq!(bedrock(os::IOS, 3, 0).class(), Class::High);
        assert_eq!(bedrock(os::IOS, 2, 0).class(), Class::Mid);
        assert_eq!(bedrock(os::ANDROID, 1, 0).class(), Class::Low);
        assert_eq!(bedrock(os::ANDROID, -1, 0).class(), Class::Mid);
        assert_eq!(bedrock(os::SWITCH, -1, 0).class(), Class::Mid);
        assert_eq!(bedrock(os::SWITCH, 1, 0).class(), Class::Low);
        assert_eq!(bedrock(os::SWITCH, 3, 0).class(), Class::High);
        assert_eq!(bedrock(os::FIRE_OS, -1, 0).class(), Class::Low);
        assert_eq!(bedrock(-1, -1, 0).class(), Class::Mid);
    }

    #[test]
    fn view_is_the_smallest_of_server_class_request_and_device() {
        // A strong console gets the server's full distance, if it asks for it.
        let mut t = Tuner::new(limits(), bedrock(os::XBOX, 4, 0), false);
        t.request(32, 0);
        assert_eq!(t.view(), 16);
        t.request(12, 0);
        assert_eq!(t.view(), 12, "never more than the client asked for");
        // A phone with little memory stays small whatever it asks for.
        let mut t = Tuner::new(limits(), bedrock(os::ANDROID, 1, 0), false);
        t.request(32, 0);
        assert_eq!(t.view(), 6);
        // A mid phone.
        let mut t = Tuner::new(limits(), bedrock(os::IOS, 2, 0), false);
        t.request(32, 0);
        assert_eq!(t.view(), 10);
        // What the device says it supports is a hard cap.
        let mut t = Tuner::new(limits(), bedrock(os::WINDOWS, 4, 8), false);
        t.request(32, 0);
        assert_eq!(t.view(), 8);
        // So is the maximum sent with the request.
        let mut t = Tuner::new(limits(), bedrock(os::WINDOWS, 4, 0), false);
        t.request(32, 9);
        assert_eq!(t.view(), 9);
        // Before the client asks, the class decides.
        assert_eq!(Tuner::new(limits(), Device::java(), false).view(), 16);
    }

    #[test]
    fn switched_off_gives_everyone_the_server_view() {
        let l = Limits { enabled: false, adaptive: false, ..limits() };
        let mut t = Tuner::new(l, bedrock(os::ANDROID, 1, 5), false);
        t.request(32, 0);
        assert_eq!(t.view(), 16);
        assert_eq!(t.profile(), Profile { entity_near: f32::INFINITY, entity_every: 1, particles: 100, compression: 4 });
        assert_eq!(t.particle_count(40), 40);
        assert_eq!(t.chunk_window(), MAX_WINDOW);
    }

    #[test]
    fn weak_devices_start_a_step_down() {
        let weak = Tuner::new(limits(), bedrock(os::ANDROID, 1, 0), false);
        assert_eq!(weak.profile().entity_every, 6);
        assert_eq!(weak.particle_count(64), 32);
        assert_eq!(weak.particle_count(1), 1);
        assert_eq!(weak.particle_count(0), 0, "a single moving particle is never dropped");
        let strong = Tuner::new(limits(), bedrock(os::XBOX, 4, 0), false);
        assert_eq!(strong.profile().entity_every, 1);
        assert_eq!(strong.particle_count(64), 64);
    }

    #[test]
    fn compression_fits_the_connection() {
        let far = Tuner::new(limits(), Device::java(), false);
        assert_eq!(far.profile().compression, 4);
        let near = Tuner::new(limits(), Device::java(), true);
        assert_eq!(near.profile().compression, 1);
        assert!(is_local("127.0.0.1".parse().unwrap()));
        assert!(is_local("192.168.1.20".parse().unwrap()));
        assert!(is_local("::1".parse().unwrap()));
        assert!(is_local("::ffff:10.0.0.3".parse().unwrap()));
        assert!(!is_local("8.8.8.8".parse().unwrap()));
        assert!(!is_local("2606:4700::1".parse().unwrap()));
    }

    /// Run `n` epochs with chunks waiting, feeding `feed` before each.
    fn run(t: &mut Tuner, now: &mut Instant, n: u32, feed: impl FnMut(&mut Tuner)) -> Vec<Change> {
        run_with(t, now, n, true, feed)
    }

    /// Run `n` epochs with nothing waiting.
    fn idle(t: &mut Tuner, now: &mut Instant, n: u32) -> Vec<Change> {
        run_with(t, now, n, false, |_| {})
    }

    fn run_with(t: &mut Tuner, now: &mut Instant, n: u32, waiting: bool, mut feed: impl FnMut(&mut Tuner)) -> Vec<Change> {
        let mut out = Vec::new();
        for _ in 0..n {
            feed(t);
            *now += EPOCH;
            out.extend(t.epoch(*now, waiting));
        }
        out
    }

    #[test]
    fn slow_chunks_shrink_the_view_until_it_fits() {
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.request(16, 0);
        let mut now = Instant::now();
        // 12 chunks a second: a row of 33 takes far longer than a second.
        let changes = run(&mut t, &mut now, 2, |t| t.chunk_speed(12, Duration::from_secs(1)));
        assert_eq!(changes, [Change { from: 0, to: 1 }]);
        assert_eq!(t.view(), 13);
        assert_eq!(t.profile().compression, 6, "a struggling connection gets smaller packets");
        run(&mut t, &mut now, 4, |t| t.chunk_speed(12, Duration::from_secs(1)));
        assert_eq!(t.pressure(), 3);
        assert_eq!(t.view(), 7);
        // Nothing waiting any more: no further trouble, however slow the client was.
        let changes = idle(&mut t, &mut now, 5);
        assert!(changes.is_empty());
        // A sample every other epoch is enough while chunks wait: the speed stands.
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.request(16, 0);
        t.chunk_speed(12, Duration::from_secs(1));
        let changes = run(&mut t, &mut now, 2, |_| {});
        assert_eq!(changes, [Change { from: 0, to: 1 }]);
        // A fast client is left alone.
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.request(16, 0);
        let changes = run(&mut t, &mut now, 10, |t| t.chunk_speed(400, Duration::from_secs(1)));
        assert!(changes.is_empty());
        assert_eq!(t.view(), 16);
        assert_eq!(t.chunk_window(), 100);
        // A far one needs more on the way.
        t.empty_trip(Duration::from_millis(250));
        t.empty_trip(Duration::from_millis(300));
        t.latency(Duration::from_secs(5));
        assert_eq!(t.chunk_window(), 300);
        // A slow one never has many chunks before everything else.
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.chunk_speed(12, Duration::from_secs(1));
        assert_eq!(t.chunk_window(), MIN_WINDOW);
    }

    #[test]
    fn view_never_drops_below_the_floor_or_rises_above_the_request() {
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.request(5, 0);
        let mut now = Instant::now();
        run(&mut t, &mut now, 8, |t| t.chunk_speed(1, Duration::from_secs(1)));
        assert_eq!(t.pressure(), 3);
        assert_eq!(t.view(), 4);
        t.request(3, 0);
        assert_eq!(t.view(), 3, "a request below the floor stands");
    }

    /// Far terrain shows as far as whoever sets the server's view distance says, unless it has a
    /// number of its own.
    #[test]
    fn far_terrain_follows_a_view_distance_that_is_set() {
        let view = |text: &str, set| {
            let mut t = Tuner::new(Limits::of(&Config::parse(text).unwrap()), bedrock(7, 4, 96), false);
            t.request(96, 96);
            t.server_view(12, None, set);
            t.view()
        };
        assert_eq!([view("", None), view("", Some(12))], [96, 12]);
        assert_eq!(view("[far_terrain]\nview_distance = 64", Some(12)), 64);
        assert_eq!(view("[far_terrain]\nenabled = false", None), 12);
    }

    /// Late answers while chunks go out slow the chunks down before they cost any view; a
    /// client that still answers late then loses detail as ever.
    #[test]
    fn chunks_slow_down_before_the_view_shrinks() {
        let mut cfg = Config::default();
        cfg.far_terrain.view_distance = Some(96);
        let mut t = Tuner::new(Limits::of(&cfg), bedrock(7, 4, 96), false);
        t.request(96, 96);
        assert_eq!((t.view(), t.chunk_bytes(1 << 18)), (96, 1 << 18));
        t.latency(Duration::from_millis(20));
        let mut now = Instant::now();
        let mut epoch = |t: &mut Tuner, ms: u64, filling: bool| {
            (0..12).for_each(|_| t.latency(Duration::from_millis(ms)));
            if filling {
                t.filling();
            }
            now += EPOCH;
            t.epoch(now, false)
        };
        for halved in 1..=MAX_PACE {
            assert_eq!(epoch(&mut t, 400, true), None);
            assert_eq!(t.chunk_bytes(1 << 18), 1 << 18 >> halved);
        }
        assert_eq!(t.view(), 96);
        // It helped: the room comes back.
        for _ in 0..MAX_PACE {
            assert_eq!(epoch(&mut t, 20, true), None);
        }
        assert_eq!((t.view(), t.chunk_bytes(1 << 18)), (96, 1 << 18));
        // Late without any chunks: something else is wrong.
        assert_eq!(epoch(&mut t, 400, false), None);
        assert_eq!(epoch(&mut t, 400, false), Some(Change { from: 0, to: 1 }));
        assert_eq!(t.view(), 96, "the first step costs no view");
        assert_eq!(epoch(&mut t, 400, false), None);
        assert_eq!(epoch(&mut t, 400, false), Some(Change { from: 1, to: 2 }));
        assert_eq!(t.view(), 58);
    }

    #[test]
    fn latency_far_above_its_own_best_counts_as_trouble() {
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.request(16, 0);
        let mut now = Instant::now();
        // A steady 250 ms is fine: far away, not struggling.
        let changes = run_with(&mut t, &mut now, 10, false, |t| t.latency(Duration::from_millis(250)));
        assert!(changes.is_empty());
        assert_eq!(t.latency_ms(), Some(250));
        // Two seconds of round trip on the same connection is not.
        let changes = run_with(&mut t, &mut now, 4, false, |t| {
            for _ in 0..8 {
                t.latency(Duration::from_millis(2000));
            }
        });
        assert_eq!(changes.first(), Some(&Change { from: 0, to: 1 }));
    }

    /// A phone that stood still for 11 seconds while it built the world, as one in a log did
    /// (it was told 12, 7 and 5 chunks within 26 seconds of joining, with every later answer
    /// there in no time): one late answer is no trouble, however late. Two in a row are.
    #[test]
    fn one_late_answer_costs_nothing() {
        let mut t = Tuner::new(Limits::of(&Config::default()), bedrock(os::IOS, 3, 0), false);
        t.request(12, 0);
        t.latency(Duration::from_millis(5));
        t.latency(Duration::from_millis(11_481));
        assert_eq!(t.latency_ms(), Some(2874), "as in the log");
        let mut now = Instant::now();
        // (An answer comes every 5 seconds, and it is looked at every 2.)
        let mut answers = |t: &mut Tuner, ms: &[u64]| {
            let mut out = Vec::new();
            for ms in ms {
                out.extend(run_with(t, &mut now, 2, false, |_| {}));
                t.latency(Duration::from_millis(*ms));
            }
            out
        };
        assert_eq!(answers(&mut t, &[26, 40, 40, 40, 40]), []);
        assert_eq!(t.view(), 12);
        // Late now and then, as at every chunk it draws.
        assert_eq!(answers(&mut t, &[3000, 40, 3000, 40, 3000, 40]), []);
        // Late for good.
        assert_eq!(answers(&mut t, &[3000, 3000, 3000]).first(), Some(&Change { from: 0, to: 1 }));
        // And over: what the average still says does not hold the way back up.
        answers(&mut t, &[40]);
        let steps = t.pressure() as u32;
        run_with(&mut t, &mut now, RECOVER_EPOCHS * steps, false, |t| t.latency(Duration::from_millis(40)));
        assert_eq!((t.pressure(), t.view()), (0, 12));
    }

    /// A game that draws slowly answers late over a line that is as quick as ever: it gets less to draw,
    /// and hears of everything as often as before. The same answers over a line that is slow itself, or has
    /// more to carry than it can, cost news as well.
    #[test]
    fn a_slow_game_is_no_slow_line() {
        let ms = Duration::from_millis;
        let mut now = Instant::now();
        // What the transport says, how much waits for the line, and how often what moves far away is told then.
        for (line, waits, every) in [(Some(12), 0, 1), (Some(900), 0, 9), (None, 0, 9), (Some(12), 90_000, 9)] {
            let mut t = Tuner::new(limits(), bedrock(os::WINDOWS, 4, 0), false);
            t.request(16, 0);
            let mut epochs = |t: &mut Tuner, n: u32, answer: u64, line: Option<u64>, waits: usize| {
                run_with(t, &mut now.clone(), n, false, |t| {
                    now += EPOCH;
                    t.latency(ms(answer));
                    t.line(line.map(ms));
                    (0..40).for_each(|k| t.waiting(waits, now - EPOCH + k * ms(50)));
                })
            };
            assert_eq!(epochs(&mut t, 10, 20, line.and(Some(10)), 0), []);
            assert!(t.plenty(), "{line:?}");
            let steps = epochs(&mut t, 6, 900, line, waits);
            assert_eq!(steps.last().map(|s| s.to), Some(2), "{line:?} {waits}");
            let p = t.profile();
            assert_eq!((p.entity_every, p.particles, p.compression > 4), (every, 25, every > 1), "{line:?} {waits}");
            assert_eq!((t.plenty(), t.view()), if every == 1 { (true, 13) } else { (false, 10) });
            // One that gets slow as well is spared at once.
            epochs(&mut t, 1, 900, line, 90_000);
            assert!(t.profile().entity_every > 1);
            // The line has got over it, and the game has not.
            epochs(&mut t, SURE_EPOCHS, 900, Some(12), 0);
            assert_eq!(t.profile().entity_every, 1);
        }
    }

    /// A line too thin for what it is given is told less, also when no answer comes back over it any more.
    #[test]
    fn a_choked_line_is_told_less() {
        for (waits, to) in [(CHOKED, 3), (CHOKED - 1, 0)] {
            let mut t = Tuner::new(limits(), bedrock(os::XBOX, 4, 0), false);
            t.request(16, 0);
            let mut now = Instant::now();
            let mut epochs = |t: &mut Tuner, n: u32, waits: &[usize], waiting: bool| {
                for _ in 0..n {
                    (0..40).for_each(|k| t.waiting(waits[k % waits.len()], now + k as u32 * Duration::from_millis(50)));
                    now += EPOCH;
                    t.epoch(now, waiting);
                }
            };
            // Chunks are made to wait, and what gets through from time to time is no trouble.
            epochs(&mut t, 20, &[90_000], true);
            epochs(&mut t, 20, &[90_000, 90_000, 100], false);
            assert_eq!(t.pressure(), 0);
            epochs(&mut t, 10, &[waits, 90_000], false);
            assert_eq!(t.pressure(), to);
        }
    }

    /// More than the usual goes to lines that have been good for a while, and after each time that was too
    /// much for one it has to be good for longer.
    #[test]
    fn good_lines_get_more() {
        let mut t = Tuner::new(limits(), bedrock(os::XBOX, 4, 0), false);
        let mut now = Instant::now();
        let mut until = |t: &mut Tuner, more: bool, waits: usize| {
            let mut n = 0;
            while t.plenty() != more {
                t.latency(Duration::from_millis(40));
                (0..40).for_each(|k| t.waiting(waits, now + k * Duration::from_millis(50)));
                now += EPOCH;
                t.epoch(now, false);
                n += 1;
                assert!(n < 1000);
            }
            n
        };
        for good in [3, 6, 12, 24, 48, 96, 192, 240, 240] {
            assert_eq!(until(&mut t, true, 0), good);
            assert_eq!(until(&mut t, false, 50_000), 1);
        }
        // Weak devices have enough to do.
        let mut t = Tuner::new(limits(), bedrock(os::ANDROID, 1, 0), false);
        run_with(&mut t, &mut now.clone(), 50, false, |t| t.latency(Duration::from_millis(40)));
        assert!(!t.plenty());
    }

    /// Switched off, the worst of lines is told everything; with `adaptive` alone off, only weak devices
    /// are told less.
    #[test]
    fn switched_off_sends_everything_to_everyone() {
        for (enabled, tier, all) in [(false, 1, true), (false, 4, true), (true, 1, false), (true, 4, true)] {
            let mut t = Tuner::new(Limits { enabled, adaptive: false, ..limits() }, bedrock(os::ANDROID, tier, 0), false);
            t.request(16, 0);
            assert_eq!(t.plenty(), all, "from the start");
            let mut now = Instant::now();
            run_with(&mut t, &mut now, 20, true, |t| {
                t.latency(Duration::from_secs(4));
                t.line(Some(Duration::from_secs(3)));
                t.chunk_speed(1, Duration::from_secs(1));
            });
            assert_eq!((t.plenty(), t.profile().entity_every == 1, t.profile().particles == 100, t.view()), (all, all, all, if all { 16 } else { 6 }));
        }
    }

    #[test]
    fn detail_comes_back_slowly_and_backs_off_when_it_does_not_hold() {
        let mut t = Tuner::new(limits(), Device::java(), false);
        t.request(16, 0);
        let mut now = Instant::now();
        let slow = |t: &mut Tuner| t.chunk_speed(12, Duration::from_secs(1));
        run(&mut t, &mut now, 2, slow);
        assert_eq!(t.pressure(), 1);
        // Quiet for 30 seconds: one step back.
        let changes = idle(&mut t, &mut now, RECOVER_EPOCHS - 1);
        assert!(changes.is_empty());
        let changes = idle(&mut t, &mut now, 1);
        assert_eq!(changes, [Change { from: 1, to: 0 }]);
        // Trouble again right away: the next recovery takes twice as long.
        run(&mut t, &mut now, 2, slow);
        assert_eq!(t.pressure(), 1);
        let changes = idle(&mut t, &mut now, RECOVER_EPOCHS);
        assert!(changes.is_empty(), "still waiting");
        let changes = idle(&mut t, &mut now, RECOVER_EPOCHS);
        assert_eq!(changes, [Change { from: 1, to: 0 }]);
    }

    #[test]
    fn not_adaptive_means_no_live_changes() {
        let l = Limits { adaptive: false, ..limits() };
        let mut t = Tuner::new(l, Device::java(), false);
        t.request(16, 0);
        let mut now = Instant::now();
        let changes = run(&mut t, &mut now, 10, |t| t.chunk_speed(1, Duration::from_secs(1)));
        assert!(changes.is_empty());
        assert_eq!(t.view(), 16);
    }

    fn mv(id: i32, from: f64, to: f64) -> MobUpdate {
        MobUpdate::Move { id, ty: 0, from: [from, 64.0, 0.0], to: [to, 64.0, 0.0], pos: true, rot: false, sync: false, near: false, yaw: 10.0, pitch: 0.0, head_yaw: 10.0, on_ground: true, path: Default::default() }
    }

    fn low() -> Profile {
        Profile { entity_near: 32.0, entity_every: 2, particles: 50, compression: 4 }
    }

    #[test]
    fn far_mobs_move_in_fewer_packets_and_end_in_the_right_place() {
        let mut th = Throttle::default();
        let p = low();
        let t0 = Instant::now();
        let far = Some(100.0 * 100.0);
        let mut flush = Vec::new();
        // Tick 1 goes out, ticks 2 is held, tick 3 goes out merged with tick 2.
        assert_eq!(th.offer(&mv(7, 0.0, 0.1), far, &p, t0, &mut flush), Pass::Send);
        assert_eq!(th.offer(&mv(7, 0.1, 0.2), far, &p, t0 + TICK, &mut flush), Pass::Hold);
        assert!(flush.is_empty());
        let mut out = Vec::new();
        th.due(t0 + TICK, &mut out);
        assert!(out.is_empty(), "not yet");
        assert_eq!(th.next_due(), Some(t0 + TICK * 2 - SLACK));
        assert_eq!(th.offer(&mv(7, 0.2, 0.3), far, &p, t0 + TICK * 2, &mut flush), Pass::Hold);
        th.due(t0 + TICK * 2, &mut out);
        match &out[..] {
            [MobUpdate::Move { id: 7, from, to, pos: true, sync: false, .. }] => {
                assert_eq!(from[0], 0.1, "relative to the last move the client got");
                assert_eq!(to[0], 0.3);
            }
            other => panic!("{other:?}"),
        }
        // One that is alive takes until the next word to get there, and does not stand still in between.
        let cow = |from: f64, to: f64| match mv(8, from, to) {
            MobUpdate::Move { id, from, to, pos, rot, sync, near, yaw, pitch, head_yaw, on_ground, path, .. } => {
                MobUpdate::Move { id, ty: crate::game::mob::types_gen::id::COW, from, to, pos, rot, sync, near, yaw, pitch, head_yaw, on_ground, path }
            }
            other => other,
        };
        let mut all = Throttle::default();
        assert_eq!(all.offer(&cow(0.0, 0.1), far, &p, t0, &mut flush), Pass::Send);
        assert_eq!(all.offer(&cow(0.1, 0.2), far, &p, t0 + TICK, &mut flush), Pass::Hold);
        let mut told = Vec::new();
        all.due(t0 + TICK * 2, &mut told);
        assert!(matches!(&told[..], [MobUpdate::Move { path, .. }] if path.ticks == p.entity_every as u16), "{told:?}");
        // The mob stops: nothing is left behind.
        out.clear();
        th.due(t0 + TICK * 4, &mut out);
        assert!(out.is_empty());
        assert_eq!(th.next_due(), None);
    }

    #[test]
    fn near_mobs_and_full_detail_are_untouched() {
        let mut th = Throttle::default();
        let t0 = Instant::now();
        let mut flush = Vec::new();
        for i in 0..5 {
            assert_eq!(th.offer(&mv(1, i as f64, i as f64 + 1.0), Some(10.0 * 10.0), &low(), t0, &mut flush), Pass::Send);
        }
        let full = Profile { entity_near: f32::INFINITY, entity_every: 1, particles: 100, compression: 4 };
        for i in 0..5 {
            assert_eq!(th.offer(&mv(2, i as f64, i as f64 + 1.0), Some(1.0e6), &full, t0, &mut flush), Pass::Send);
        }
        assert!(flush.is_empty());
        assert_eq!(th.next_due(), None);
    }

    #[test]
    fn held_moves_go_first_when_the_mob_comes_near_or_jumps() {
        let mut th = Throttle::default();
        let p = low();
        let t0 = Instant::now();
        let far = Some(100.0 * 100.0);
        let mut flush = Vec::new();
        th.offer(&mv(3, 0.0, 1.0), far, &p, t0, &mut flush);
        assert_eq!(th.offer(&mv(3, 1.0, 2.0), far, &p, t0, &mut flush), Pass::Hold);
        assert_eq!(th.offer(&MobUpdate::Head { id: 3, head_yaw: 45.0, at: STANCE }, None, &p, t0, &mut flush), Pass::Hold);
        // Now within the near range: the held move, then this one.
        assert_eq!(th.offer(&mv(3, 2.0, 3.0), Some(4.0), &p, t0, &mut flush), Pass::Send);
        assert!(matches!(&flush[..], [MobUpdate::Move { id: 3, from, to, .. }, MobUpdate::Head { id: 3, head_yaw, .. }] if from[0] == 1.0 && to[0] == 2.0 && *head_yaw == 45.0));
        // A far jump while held becomes an absolute position.
        flush.clear();
        th.offer(&mv(4, 0.0, 1.0), far, &p, t0, &mut flush);
        th.offer(&mv(4, 1.0, 20.0), far, &p, t0, &mut flush);
        let mut out = Vec::new();
        th.due(t0 + TICK * 2, &mut out);
        assert!(matches!(&out[..], [MobUpdate::Move { id: 4, sync: true, to, .. }] if to[0] == 20.0));
        // An absolute update drops what was held.
        th.offer(&mv(5, 0.0, 1.0), far, &p, t0, &mut flush);
        th.offer(&mv(5, 1.0, 2.0), far, &p, t0, &mut flush);
        flush.clear();
        let sync = MobUpdate::Move { id: 5, ty: 0, from: [2.0, 64.0, 0.0], to: [50.0, 64.0, 0.0], pos: true, rot: true, sync: true, near: false, yaw: 0.0, pitch: 0.0, head_yaw: 0.0, on_ground: true, path: Default::default() };
        assert_eq!(th.offer(&sync, far, &p, t0, &mut flush), Pass::Send);
        assert!(flush.is_empty());
        // One that goes to Java as a relative move counts from what was held.
        th.offer(&mv(6, 0.0, 1.0), far, &p, t0, &mut flush);
        th.offer(&mv(6, 1.0, 2.0), far, &p, t0, &mut flush);
        let near = MobUpdate::Move { id: 6, ty: 0, from: [2.0, 64.0, 0.0], to: [3.0, 64.0, 0.0], pos: true, rot: false, sync: true, near: true, yaw: 0.0, pitch: 0.0, head_yaw: 0.0, on_ground: false, path: Default::default() };
        assert_eq!(th.offer(&near, far, &p, t0, &mut flush), Pass::Send);
        assert!(matches!(&flush[..], [MobUpdate::Move { id: 6, sync: false, from, to, .. }] if from[0] == 1.0 && to[0] == 2.0), "{flush:?}");
        // The last bits of its place are an absolute position again.
        flush.clear();
        th.offer(&mv(6, 3.0, 4.0), far, &p, t0, &mut flush);
        th.offer(&mv(6, 4.0, 5.0), far, &p, t0, &mut flush);
        assert_eq!(th.offer(&MobUpdate::Exact { id: 6, head_yaw: 0.0, at: STANCE }, None, &p, t0, &mut flush), Pass::Send);
        assert!(flush.is_empty() && th.next_due().is_none());
        // A head turn of a mob that is not held back passes.
        assert_eq!(th.offer(&MobUpdate::Head { id: 99, head_yaw: 1.0, at: STANCE }, None, &p, t0, &mut flush), Pass::Send);
    }
}
