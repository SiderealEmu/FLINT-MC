//! Device-aware tuning for one Bedrock connection (`net::tune` has the rules): the view
//! distance follows the device and how the client copes, chunks go out no faster than the
//! connection carries them, and far-away mobs move in fewer packets on weak devices.

use super::*;
use crate::game::mob::track::MobUpdate;
use crate::net::tune::{Pass, Throttle, Tuner};

/// Chunks stop being queued once the transport holds this much back. Game packets share
/// the ordered stream with chunks, so this is also the most that a movement or a hit can
/// be stuck behind.
const BACKLOG: usize = 256 * 1024;
/// How often the client is asked to answer a latency probe, and how long an answer may take.
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// One connection's tuning state.
pub(super) struct Tune {
    pub tuner: Tuner,
    pub throttle: Throttle,
    /// Chunks are ready but the transport is full: they follow as it drains.
    pub blocked: bool,
    /// Since when chunks have been waiting on the transport without a break, and how many
    /// went out since.
    saturated: Option<Instant>,
    sent: usize,
    /// The latency probe on its way (NetworkStackLatency), when the next one goes, and how
    /// many went unanswered.
    probe: Option<Instant>,
    next_probe: Instant,
    unanswered: u8,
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

    pub fn new(cfg: &Config, peer: std::net::IpAddr) -> Self {
        let tuner = Tuner::new(crate::net::tune::Limits::of(cfg), crate::net::tune::Device::unknown(), crate::net::tune::is_local(peer));
        Self { tuner, throttle: Throttle::default(), blocked: false, saturated: None, sent: 0, probe: None, next_probe: Instant::now() + PROBE_EVERY, unanswered: 0, logged: false, resumed: false }
    }
}

impl Conn {
    /// The client asked for a view distance (`max`: the most it can take, 0 when not said).
    pub(super) fn chunk_radius_request(&mut self, want: i32, max: i32) {
        self.tune.tuner.request(want, max);
        let radius = self.tune.tuner.view();
        if !self.tune.logged {
            self.tune.logged = true;
            let t = &self.tune.tuner;
            log::info!("{} plays on {} ({} device): view distance {radius}, asked for {want}", self.name, t.device.describe(), t.class().name());
        }
        self.set_radius(radius, true);
    }

    /// Use a view distance and tell the client and the game. `answer`: the client asked,
    /// so it gets an answer even when nothing changed.
    fn set_radius(&mut self, radius: i32, answer: bool) {
        // Past the server's view distance there are only surface chunks, in worlds that
        // have them.
        let radius = if self.world.far_options().is_some() { radius } else { radius.min((self.cfg.view_distance as i32).max(2)) };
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

    /// How far around the player chunks are the real ones (the rest of the view is shown
    /// as seen from afar: `world::far`).
    pub(super) fn real_radius(&self) -> i32 {
        self.world.far_options().map_or(self.radius, |o| o.real_distance.min(self.radius))
    }

    /// Whether the chunk should be sent to a player at chunk `c`: the client lacks it, or
    /// has it only as seen from afar and the player is near it now.
    pub(super) fn wants_chunk(&self, c: ChunkPos, p: ChunkPos) -> bool {
        if !self.loaded.contains(&p) {
            return true;
        }
        let r = self.real_radius();
        self.far_sent.contains(&p) && (p.x - c.x).abs() <= r && (p.z - c.z).abs() <= r
    }

    /// The player is in another world now: its view distance may differ (surface chunks
    /// are the overworld's).
    pub(super) fn radius_for_world(&mut self) {
        let radius = self.tune.tuner.view();
        let radius = if self.world.far_options().is_some() { radius } else { radius.min((self.cfg.view_distance as i32).max(2)) };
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
        self.backlog() < BACKLOG
    }

    /// How far behind the connection is. A split-screen player shares the primary's
    /// transport: what the primary last saw, plus what this player has queued since.
    fn backlog(&mut self) -> usize {
        self.link.backlog() + self.split.out.iter().map(split::Seg::len).sum::<usize>()
    }

    /// Chunks were held back because the transport was full.
    pub(super) fn chunks_held(&mut self) {
        self.tune.blocked = true;
        if self.tune.saturated.is_none() {
            self.tune.saturated = Some(Instant::now());
            self.tune.sent = 0;
        }
    }

    pub(super) fn chunks_sent(&mut self, n: usize) {
        self.tune.sent += n;
    }

    /// Runs after every turn of the connection's loop: sends chunks that were waiting for
    /// room, lets held-back mob movement go, measures, and adjusts.
    pub(super) fn tune_turn(&mut self) {
        let now = Instant::now();
        if self.tune.blocked && self.backlog() < BACKLOG / 2 {
            self.tune.blocked = false;
            if let Some(c) = self.center {
                let mut want = self.missing_chunks(c);
                want.sort_by_key(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2));
                self.send_chunks(&want);
            }
            if !self.tune.blocked {
                self.tune.saturated = None;
            }
        }
        self.flush_throttle(now);
        if self.stage != Stage::Playing {
            return;
        }
        // Latency: the transport's own measure, and a probe the client's game answers.
        if let Some(sent) = self.tune.probe {
            if now.duration_since(sent) > PROBE_TIMEOUT {
                self.tune.probe = None;
                self.tune.unanswered += 1;
            }
        } else if self.split.sub != 0 {
            // A split-screen player: the primary measures the connection they share.
        } else if now >= self.tune.next_probe && self.tune.unanswered < 2 {
            self.tune.probe = Some(now);
            self.tune.next_probe = now + PROBE_EVERY;
            self.send(NETWORK_STACK_LATENCY, |b| {
                b.i64_le(0);
                b.bool(true); // needs a response
            });
        }
        if !self.tune.tuner.epoch_due(now) {
            return;
        }
        self.tune_samples(now);
        let was = self.tune.tuner.view();
        let Some(change) = self.tune.tuner.epoch(now, self.tune.blocked) else {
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
        if self.tune.unanswered >= 2 || self.tune.tuner.latency_ms().is_none() {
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

    /// Plugins may ask how far away a player is.
    pub(super) fn tell_ping(&self, rtt: Duration) {
        self.game.send(ToGame::Ping { id: self.id, ms: rtt.as_millis().min(u32::MAX as u128) as u32 });
    }

    /// When the loop must wake for held-back movement.
    pub(super) fn tune_deadline(&self) -> Option<Instant> {
        let subs = self.split.subs.iter().flatten().filter_map(|s| s.tune.throttle.next_due());
        self.tune.throttle.next_due().into_iter().chain(subs).min()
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

    /// A movement update for a mob this client shows: now, or later merged with the next
    /// ones when the mob is far away and this device gets fewer updates.
    pub(super) fn throttled_mob_update(&mut self, u: &MobUpdate, out: &mut Vec<(u32, Vec<u8>)>, reseat: &mut Vec<i32>) {
        let dist2 = match u {
            MobUpdate::Move { to, .. } => Some((to[0] - self.pos.x).powi(2) + (to[1] - self.pos.y).powi(2) + (to[2] - self.pos.z).powi(2)),
            _ => None,
        };
        let profile = self.tune.tuner.profile();
        let mut first = Vec::new();
        let pass = self.tune.throttle.offer(u, dist2, &profile, Instant::now(), &mut first);
        for f in &first {
            self.apply_mob_update(f, out, reseat);
        }
        if pass == Pass::Send {
            self.apply_mob_update(u, out, reseat);
        }
    }
}
