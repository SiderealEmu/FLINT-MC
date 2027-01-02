//! Device-aware tuning for one Bedrock connection (`net::tune` has the rules): the view
//! distance follows the device and how the client copes, chunks go out no faster than the
//! connection carries them, and far-away mobs move in fewer packets on weak devices.

use super::*;
use crate::net::tune::{Class, Throttle, Tuner};

/// Chunks stop being queued once the transport holds back what the connection carries in
/// this time. Game packets share the ordered stream with chunks, so this is also the most
/// that a movement or a hit can be stuck behind.
const BACKLOG_FOR: Duration = Duration::from_millis(100);
/// The bounds of that in bytes, and what it is before the speed is known.
const BACKLOG: std::ops::RangeInclusive<usize> = 32 * 1024..=256 * 1024;
const FIRST_BACKLOG: usize = 128 * 1024;
/// While chunks wait for the line, changes of the blocks that plugins show go out once in this many
/// ticks.
const WITH_CHUNKS: u8 = 10;
/// The same on a line that carries the most that is given to one: it has room for both.
const WITH_CHUNKS_FAST: u8 = 2;
/// No more than this may wait on the connection when a player gets more than the usual (`Tuner::plenty`):
/// it takes only what nothing else needs, however slow the line is.
const PLENTY_BACKLOG: usize = 1024;
const TICK: Duration = Duration::from_millis(50);
/// RakNet's window grows by what is confirmed while it is full, so it is kept full.
const RAKNET_BACKLOG: usize = 256 * 1024;
/// As much may still wait on the connection when a picture for the screen is sent.
const PICTURE_BACKLOG: usize = 16 * 1024;
/// How often the client is asked to answer a latency probe, and how long an answer may take.
const PROBE_EVERY: Duration = Duration::from_secs(5);
/// The same while chunks are on their way, whose pace goes by the answers.
const PROBE_FILLING: Duration = Duration::from_secs(1);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// How many cubes of 16 blocks the client was asked to draw at once in the tick that began then. (A whole
/// sea is told of in shares, many of them in a tick.)
#[derive(Default)]
struct Drawn {
    since: Option<Instant>,
    cubes: usize,
}

impl Drawn {
    /// How many more it may be asked for, if it may be `most` in a tick.
    fn left(&mut self, now: Instant, most: usize) -> usize {
        if self.since.is_none_or(|t| now - t >= TICK) {
            (self.since, self.cubes) = (Some(now), 0);
        }
        most.saturating_sub(self.cubes)
    }
}

/// One connection's tuning state.
pub(super) struct Tune {
    pub tuner: Tuner,
    pub throttle: Throttle,
    /// Chunks are ready but the transport is full: they follow as it drains.
    pub blocked: bool,
    /// How much may wait in the transport, and how much did when chunks were last held
    /// back and when: how fast that drains says what the connection carries.
    room: usize,
    /// `room` goes by what the connection carries.
    measured: bool,
    held: Option<(Instant, usize)>,
    /// Since when chunks have been waiting on the transport without a break, and how many
    /// went out since.
    saturated: Option<Instant>,
    sent: usize,
    /// The latency probe on its way (NetworkStackLatency), when the next one goes, and how
    /// many went unanswered.
    probe: Option<Instant>,
    next_probe: Instant,
    unanswered: u8,
    drawn: Drawn,
    /// What the game was last told of `Tuner::plenty`.
    plenty: bool,
    /// The device line was logged.
    pub logged: bool,
    /// Carried over a live update: the view distance the client was last told may differ
    /// from the one the fresh measurements give, which the next look puts right.
    pub resumed: bool,
}

impl Tune {
    /// Whether a latency probe is out that the client has not answered yet.
    pub fn probe_out(&self) -> bool {
        self.probe.is_some()
    }

    /// How many cubes of 16 blocks the client may now be asked to draw at once, in one tick altogether.
    /// One that is told of what changes once in some ticks, because it is weak or does not keep up, hears
    /// of more of them in one go (40 of a sea with waves), and would stand still for them.
    /// (`hurry`: where a plugin has chosen speed over that. Waves leave it at least half.)
    fn at_once(&mut self, now: Instant, hurry: bool) -> usize {
        let most = if self.tuner.class() == Class::High { 48 } else { 24 };
        if hurry {
            return self.drawn.left(now, most).max(most / 2);
        }
        let most = (most / self.tuner.profile().entity_every.max(1) as usize).max(8);
        self.drawn.left(now, most)
    }

    /// Whether the line has shown that it takes the most that is ever kept on its way.
    fn fast(&self) -> bool {
        self.measured && self.room >= *BACKLOG.end()
    }

    /// Whether this client gets every movement as it comes.
    pub fn full_detail(&self) -> bool {
        self.tuner.profile().entity_every <= 1 && self.throttle.is_empty()
    }

    pub fn new(cfg: &Config, peer: std::net::IpAddr, raknet: bool) -> Self {
        let room = if raknet { RAKNET_BACKLOG } else { FIRST_BACKLOG };
        let tuner = Tuner::new(crate::net::tune::Limits::of(cfg), crate::net::tune::Device::unknown(), crate::net::tune::is_local(peer));
        Self { tuner, throttle: Throttle::default(), blocked: false, room, measured: !raknet, held: None, saturated: None, sent: 0, probe: None, next_probe: Instant::now() + PROBE_EVERY, unanswered: 0, drawn: Drawn::default(), plenty: false, logged: false, resumed: false }
    }
}

/// How much may wait on a connection that took `bytes` in `span`.
fn backlog_room(bytes: usize, span: Duration) -> usize {
    let room = bytes as f64 * BACKLOG_FOR.as_secs_f64() / span.as_secs_f64().max(0.001);
    (room as usize).clamp(*BACKLOG.start(), *BACKLOG.end())
}

/// What a client's answer (`NETWORK_STACK_LATENCY`) is to.
pub(super) enum Asked {
    /// How far away it is, or whether it has a menu's chest.
    Latency,
    /// `Event::Fence`.
    Fence(u32),
    /// `Event::Stamp`.
    Stamp(u32),
}

impl Conn {
    /// The client asked for a view distance (`max`: the most it can take, 0 when not said).
    pub(super) fn chunk_radius_request(&mut self, want: i32, max: i32) {
        self.tune.tuner.request(want, max);
        let radius = self.tune.tuner.view();
        if !self.tune.logged {
            self.tune.logged = true;
            let t = &self.tune.tuner;
            log::info!("{} plays on {} ({} device): view distance {radius}, asked for {want}{}", self.name, t.device.describe(), t.class().name(), if self.keep.offered { ", keeps land" } else { "" });
        }
        self.set_radius(radius, true);
    }

    /// What it will ask for, as far as is known.
    pub(super) fn expect_radius(&mut self, want: i32, max: i32) {
        self.tune.tuner.request(want, max);
        self.set_radius(self.tune.tuner.view(), true);
    }

    /// Use a view distance and tell the client and the game. `answer`: the client asked,
    /// so it gets an answer even when nothing changed.
    fn set_radius(&mut self, radius: i32, answer: bool) {
        // Past the server's view distance there are only surface chunks, in worlds that
        // have them.
        let radius = if self.world.far_options().is_some() { radius } else { radius.min(self.server_view.max(2)) };
        let changed = radius != self.radius;
        if !changed && !answer {
            return;
        }
        self.radius = radius;
        self.send(CHUNK_RADIUS_UPDATED, |b| b.zz32(radius));
        if self.joined {
            self.game.send(ToGame::ChunkRadius { id: self.id, radius: self.real_radius() });
        }
        self.center = None;
        self.update_chunks();
    }

    /// The server's view distance is another one now, or a plugin has one of this player's own.
    pub(super) fn new_view_distance(&mut self, view: i32, own: Option<i32>, set: Option<i32>) {
        self.server_view = own.unwrap_or(view);
        self.tune.tuner.server_view(view, own, set);
        self.set_radius(self.tune.tuner.view(), false);
    }

    /// How far around the player chunks are the real ones (the rest of the view is shown
    /// as seen from afar: `world::far`).
    pub(super) fn real_radius(&self) -> i32 {
        self.world.far_options().map_or(self.radius, |o| o.real_distance.min(self.radius))
    }

    /// Whether the chunk should be sent to a player at chunk `c`: the client lacks it, or
    /// has it only as seen from afar and the player is near it now.
    pub(super) fn wants_chunk(&self, c: ChunkPos, p: ChunkPos) -> bool {
        if !self.loaded.contains(&p) {
            return !self.keep.is_coming(&p);
        }
        let r = self.real_radius();
        self.unveil.shown.contains_key(&p) && (p.x - c.x).abs() <= r && (p.z - c.z).abs() <= r
    }

    /// The player is in another world now: its view distance may differ (surface chunks
    /// are the overworld's).
    pub(super) fn radius_for_world(&mut self) {
        let radius = self.tune.tuner.view();
        let radius = if self.world.far_options().is_some() { radius } else { radius.min(self.server_view.max(2)) };
        if radius != self.radius {
            self.radius = radius;
            self.send(CHUNK_RADIUS_UPDATED, |b| b.zz32(radius));
        }
        if self.joined {
            self.game.send(ToGame::ChunkRadius { id: self.id, radius: self.real_radius() });
        }
    }

    /// Whether another group of chunks may be queued.
    pub(super) fn chunk_room(&mut self) -> bool {
        self.backlog() < self.tune.tuner.chunk_bytes(self.tune.room)
    }

    /// How far behind the connection is. A split-screen player shares the primary's
    /// transport: what the primary last saw, plus what this player has queued since.
    fn backlog(&mut self) -> usize {
        self.link.backlog() + self.split.out.iter().map(split::Seg::len).sum::<usize>()
    }

    /// Whether a picture for the screen may be queued: most of the one before is on its way then.
    /// While chunks wait for the line, it takes its place among them.
    pub(super) fn room_for_picture(&mut self) -> bool {
        let most = if self.tune.blocked { 2 * self.tune.tuner.chunk_bytes(self.tune.room) } else { PICTURE_BACKLOG };
        self.backlog() < most
    }

    /// Whether the mobs near this player are told of in each tick: the line is good, and next to
    /// nothing waits for it right now. (Whatever the line is like, where the owner wants it so.)
    pub(super) fn mobs_every_tick(&mut self) -> bool {
        self.tune.plenty && (!self.tune.tuner.adaptive() || self.backlog() < if self.tune.fast() { 2 * self.tune.room } else { PLENTY_BACKLOG })
    }

    /// Chunks were held back because the transport was full.
    pub(super) fn chunks_held(&mut self) {
        self.tune.blocked = true;
        self.tune.held = Some((Instant::now(), self.backlog()));
        if self.tune.saturated.is_none() {
            self.tune.saturated = Some(Instant::now());
            self.tune.sent = 0;
        }
    }

    pub(super) fn chunks_sent(&mut self, n: usize) {
        self.tune.sent += n;
        self.tune.tuner.filling();
    }

    /// Runs after every turn of the connection's loop: sends chunks that were waiting for
    /// room, lets held-back mob movement go, measures, and adjusts.
    pub(super) fn tune_turn(&mut self) {
        let now = Instant::now();
        let waits = self.backlog();
        let left = if self.tune.blocked { waits } else { 0 };
        // (Chunks are kept waiting before a fast line on purpose.)
        let on_purpose = if self.tune.saturated.is_some() && self.tune.fast() { 2 * self.tune.room } else { 0 };
        self.tune.tuner.waiting(waits.saturating_sub(on_purpose), now);
        if self.tune.blocked && left < self.tune.tuner.chunk_bytes(self.tune.room) / 2 {
            self.tune.blocked = false;
            if let Some((since, had)) = self.tune.held.take().filter(|_| self.tune.measured) {
                self.tune.room = backlog_room(had.saturating_sub(left), now.duration_since(since));
            }
            self.send_missing();
            if !self.tune.blocked {
                self.tune.saturated = None;
            }
        }
        self.flush_throttle(now);
        self.entities_late(now);
        self.mirages_turn(now);
        if self.stage != Stage::Playing {
            return;
        }
        // Latency: the transport's own measure, and a probe the client's game answers.
        let early = if self.tune.blocked || !self.far_asked.is_empty() { PROBE_EVERY - PROBE_FILLING } else { Duration::ZERO };
        if let Some(sent) = self.tune.probe {
            if now.duration_since(sent) > PROBE_TIMEOUT {
                self.tune.probe = None;
                self.tune.unanswered += 1;
            }
        } else if self.split.sub != 0 {
            // A split-screen player: the primary measures the connection they share.
        } else if now + early >= self.tune.next_probe && self.tune.unanswered < 2 {
            self.tune.probe = Some(now);
            self.tune.next_probe = now + PROBE_EVERY;
            self.ask_latency(Asked::Latency);
        }
        if !self.tune.tuner.epoch_due(now) {
            return;
        }
        self.tune_samples(now);
        let was = self.tune.tuner.view();
        let change = self.tune.tuner.epoch(now, self.tune.blocked);
        if self.tune.plenty != self.tune.tuner.plenty() {
            self.tune.plenty = !self.tune.plenty;
            self.game.send(ToGame::Plenty { id: self.id, on: self.tune.plenty });
        }
        let Some(change) = change else {
            if std::mem::take(&mut self.tune.resumed) {
                self.set_radius(was, false);
            }
            return;
        };
        self.tune.resumed = false;
        let (view, profile) = (self.tune.tuner.view(), self.tune.tuner.profile());
        log::info!("{}: detail step {} -> {}{}: view distance {was} -> {view}, far mobs move every {} ticks, particles {}%", self.name, change.from, change.to, self.tune.tuner.latency_ms().map_or(String::new(), |ms| format!(" (latency {ms} ms)")), profile.entity_every, profile.particles);
        self.level = profile.compression;
        self.set_radius(view, false);
    }

    /// Hand the tuner what was measured since the last look.
    fn tune_samples(&mut self, now: Instant) {
        // (Through a proxy the connection is no longer than to the proxy.)
        if self.split.sub == 0 {
            let rtt = if self.through_proxy() { None } else { self.link.rtt() };
            self.tune.tuner.line(rtt);
        }
        if self.tune.unanswered >= 2 || self.tune.tuner.latency_ms().is_none() && !self.through_proxy() {
            if let Some(rtt) = self.link.rtt() {
                self.tune.tuner.latency(rtt);
                self.tell_ping(rtt);
            }
        }
        if let Some(since) = self.tune.saturated {
            let span = now.duration_since(since);
            if span >= Duration::from_secs(1) {
                self.tune.tuner.chunk_speed(self.tune.sent.max(1), span);
                self.tune.saturated = Some(now);
                self.tune.sent = 0;
            }
        }
    }

    /// The client answered a latency probe.
    pub(super) fn latency_answer(&mut self) {
        if let Some(sent) = self.tune.probe.take() {
            self.tune.unanswered = 0;
            self.tune.tuner.latency(sent.elapsed());
            self.tell_ping(sent.elapsed());
        }
    }

    /// Asks the client's game for an answer, which comes after those to all questions before.
    pub(super) fn ask_latency(&mut self, what: Asked) {
        // (One that never answers.)
        if self.pings.len() >= 64 {
            self.pings.clear();
        }
        self.pings.push_back(what);
        self.send(NETWORK_STACK_LATENCY, |b| {
            b.i64_le(0);
            b.bool(true); // needs a response
        });
    }

    /// `Event::Fence` and `Event::Stamp`. (Who shares a screen is not asked: the primary's game answers for the
    /// connection. The anti-cheat gives them longer.)
    pub(super) fn ask_when_seen(&mut self, what: Asked) {
        if self.split.sub == 0 && self.stage == Stage::Playing {
            self.ask_latency(what);
        }
    }

    /// The game hears where the client's clock is, if it has to.
    pub(super) fn tell_clock(&mut self, tick: Option<u32>) {
        if let Some(tick) = tick {
            self.game.send(ToGame::Clock { id: self.id, tick, there: self.tp_wait.is_none().then_some(self.placed) });
        }
    }

    /// What the client does next counts by its own time.
    pub(super) fn acts_now(&mut self) {
        let tick = self.clock.acts();
        self.tell_clock(tick);
    }

    /// Plugins may ask how far away a player is.
    pub(super) fn tell_ping(&self, rtt: Duration) {
        self.game.send(ToGame::Ping { id: self.id, ms: rtt.as_millis().min(u32::MAX as u128) as u32 });
    }

    /// When the loop must wake for held-back movement.
    pub(super) fn tune_deadline(&self) -> Option<Instant> {
        let due = |c: &Conn| c.tune.throttle.next_due().into_iter().chain(c.mirages.late.next_due()).chain(c.late_due).min();
        due(self).into_iter().chain(self.split.subs.iter().flatten().filter_map(|s| due(s))).min()
    }

    /// Tell of the blocks plugins show the client, as many steps of them as it can take (a sea
    /// with waves is some thousand blocks a tick).
    fn mirages_turn(&mut self, now: Instant) {
        if self.mirages.late.is_empty() {
            return;
        }
        // While chunks wait for the line, most of it is theirs.
        let (share, rest) = if !self.tune.blocked {
            (1, 1)
        } else if self.tune.fast() || !self.tune.tuner.adaptive() {
            (2, WITH_CHUNKS_FAST)
        } else {
            (2, WITH_CHUNKS)
        };
        let room = self.backlog() < share * self.tune.tuner.chunk_bytes(self.tune.room);
        let every = self.tune.tuner.profile().entity_every.max(rest);
        let hurry = self.mirages.late.hurries();
        let late = self.mirages.late.take(now, every, room, self.center.unwrap_or(ChunkPos { x: 0, z: 0 }));
        self.tell_places(late, hurry);
    }

    /// Tell of these places as they are to look now.
    pub(super) fn tell_late(&mut self, late: std::collections::BTreeMap<[i32; 3], bool>) {
        self.tell_places(late, false);
    }

    /// `hurry`: with the nearest of them to be drawn at once (`Late::add_hurried`).
    fn tell_places(&mut self, late: std::collections::BTreeMap<[i32; 3], bool>, hurry: bool) {
        let most = self.tune.at_once(Instant::now(), hurry);
        let prompt = self.center.map(|c| self.mirages.prompt(&late, most, c, hurry)).unwrap_or_default();
        self.tune.drawn.cubes += prompt.len();
        let mut list = self.mirages.told(late, true, &self.world);
        self.mirages.tells(list.iter().map(|b| b.0));
        self.show_mirages(&mut list, &prompt);
    }

    fn flush_throttle(&mut self, now: Instant) {
        let mut due = Vec::new();
        self.tune.throttle.due(now, &mut due);
        if due.is_empty() {
            return;
        }
        let (mut out, mut reseat) = (Vec::new(), Vec::new());
        for u in &due {
            self.apply_mob_update(u, &mut out, &mut reseat);
        }
        for (pid, body) in out {
            self.send(pid, |b| b.extend_from_slice(&body));
        }
        for v in reseat {
            self.sync_links(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shares of a whole sea that go out in one tick have together as many cubes drawn at once as one
    /// wave near the player.
    #[test]
    fn a_tick_has_so_many_cubes_drawn_at_once() {
        let (mut drawn, now) = (Drawn::default(), Instant::now());
        assert_eq!(drawn.left(now, 48), 48);
        drawn.cubes += 40;
        assert_eq!(drawn.left(now + TICK / 5, 48), 8);
        drawn.cubes += 8;
        assert_eq!((drawn.left(now + TICK / 2, 48), drawn.left(now + TICK / 2, 24)), (0, 0));
        assert_eq!(drawn.left(now + TICK, 24), 24);
    }

    #[test]
    fn what_waits_is_a_tenth_of_a_second_of_the_connection() {
        // 20 Mbit/s: 250 kB in a tenth of a second.
        assert_eq!(backlog_room(125_000, Duration::from_millis(50)), 250_000);
        assert_eq!(backlog_room(10_000, Duration::from_secs(1)), 32 * 1024);
        assert_eq!(backlog_room(1 << 20, Duration::ZERO), 256 * 1024);
    }
}
