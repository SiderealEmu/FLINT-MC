//! Device-aware tuning for one Java connection (`net::tune` has the rules). Java clients
//! say nothing about their hardware, so this goes by what they ask for (render distance,
//! particle setting) and by what is measured: keep-alive round trips and how fast chunk
//! batches are confirmed.

use super::*;
use crate::game::mob::track::MobUpdate;
use crate::net::tune::{Pass, Throttle, Tuner};
use std::collections::VecDeque;
use std::time::Instant;

/// A client that confirms no chunk batch for this long is taken not to confirm any (some
/// bots don't); it then gets chunks as they come. Long enough for a weak device that is
/// still busy loading in.
const ACK_TIMEOUT: Duration = Duration::from_secs(10);
/// The most chunks in one batch, so that whatever else the client is told does not wait for a
/// whole view.
const MAX_BATCH: usize = 128;
/// Batches smaller than this say more about the client's frame rate than its chunk speed.
const MIN_SAMPLE: usize = 8;
/// A keep-alive goes out this often (each one measures latency); one unanswered for
/// `KEEPALIVE_TIMEOUT` ends the connection, as in vanilla.
pub(super) const KEEPALIVE_EVERY: Duration = Duration::from_secs(5);
pub(super) const KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(15);

/// The longest view distance a Java client can ask for (its render distance slider and
/// vanilla's server setting both end here).
pub(super) const MAX_VIEW: i32 = 32;

/// The view distance of a client that never sends its settings. Every real client sends
/// them before it joins; scripted ones often do not, and should not be handed the server's
/// whole limit unasked.
pub(super) const UNSAID_VIEW: i32 = 10;

/// The client's "Particles" setting (`ParticleStatus`).
pub(super) const PARTICLES_MINIMAL: i32 = 2;

pub(super) struct Tune {
    pub tuner: Tuner,
    pub throttle: Throttle,
    /// The client's "Particles" option: all 0, decreased 1, minimal 2.
    pub particles: i32,
    /// Chunk batches the client has not confirmed yet: (chunks, when sent).
    in_flight: VecDeque<(usize, Instant)>,
    flying: usize,
    /// Ready chunks are waiting for the client to confirm earlier ones.
    pub blocked: bool,
    last_ack: Option<Instant>,
    acks_seen: bool,
    /// This client never confirms batches: no window.
    no_acks: bool,
    /// When the keep-alive on its way was sent.
    pub keepalive_sent: Instant,
}

impl Tune {
    /// How many chunks one batch may have.
    pub fn at_once(&self) -> usize {
        if self.no_acks { usize::MAX } else { MAX_BATCH }
    }

    /// Every mob update passes as it is: nothing is thinned out or held back.
    pub fn full_detail(&self) -> bool {
        self.tuner.profile().entity_every <= 1 && self.throttle.is_empty()
    }

    /// Whether an update of a mob this client shows goes out now, after what `first` got: held
    /// back is movement of a far-away mob for a player who gets fewer updates, to be merged
    /// with what comes next.
    pub fn passes(&mut self, u: &MobUpdate, from: crate::game::Pos, now: Instant, first: &mut Vec<MobUpdate>) -> bool {
        let dist2 = match u {
            MobUpdate::Move { to, .. } => Some((to[0] - from.x).powi(2) + (to[1] - from.y).powi(2) + (to[2] - from.z).powi(2)),
            _ => None,
        };
        self.throttle.offer(u, dist2, &self.tuner.profile(), now, first) == Pass::Send
    }

    pub fn new(cfg: &Config, peer: std::net::IpAddr, view: i32, particles: i32) -> Self {
        let mut tuner = Tuner::new(crate::net::tune::Limits::of(cfg), crate::net::tune::Device::java(), crate::net::tune::is_local(peer));
        tuner.request(view.min(MAX_VIEW), 0);
        Self { tuner, throttle: Throttle::default(), particles, in_flight: VecDeque::new(), flying: 0, blocked: false, last_ack: None, acks_seen: false, no_acks: false, keepalive_sent: Instant::now() }
    }
}

/// ClientInformation after the locale: the view distance, "Allow Server Listings", the
/// particle setting (0 when the packet ends early), the chat setting (0 shown, 1 commands
/// only, 2 hidden), which layers of the skin show and whether the player is left-handed, and
/// whether they have text filtering on.
pub(super) fn client_information(r: &mut Reader) -> io::Result<(i32, bool, i32, u8, (u8, bool), bool)> {
    let view = r.u8()? as i8 as i32;
    let chat = r.var()?.clamp(0, 2) as u8;
    r.bool()?; // chat colours
    let parts = r.u8()?;
    let left = r.var()? == 0;
    let filter = r.bool()?;
    let allows = r.bool()?;
    let particles = r.var().unwrap_or(0);
    Ok((view, allows, particles, chat, (parts, left), filter))
}

impl Play {
    /// How many more chunks may go out now.
    pub(super) fn chunk_room(&self) -> usize {
        if self.tune.no_acks {
            return usize::MAX;
        }
        self.tune.tuner.chunk_window().saturating_sub(self.tune.flying)
    }

    /// A chunk batch went out.
    pub(super) fn batch_sent(&mut self, n: usize) {
        if !self.tune.no_acks {
            self.tune.in_flight.push_back((n, Instant::now()));
            self.tune.flying += n;
        }
    }

    /// The client confirmed its oldest chunk batch.
    pub(super) fn batch_received(&mut self) {
        let now = Instant::now();
        // (A client written off as never confirming turns out to be only slow.)
        self.tune.acks_seen = true;
        self.tune.no_acks = false;
        if let Some((n, sent)) = self.tune.in_flight.pop_front() {
            self.tune.flying -= n;
            if n >= MIN_SAMPLE {
                // The time the client spent on this batch: since it arrived (a one-way
                // trip after it was sent) or since the batch before it was done.
                let one_way = Duration::from_millis(self.tune.tuner.latency_ms().unwrap_or(0) as u64 / 2);
                let mut start = sent + one_way;
                if let Some(prev) = self.tune.last_ack {
                    start = start.max(prev);
                }
                // The confirmation travels back too.
                let span = now.saturating_duration_since(start).saturating_sub(one_way);
                self.tune.tuner.chunk_speed(n, span);
            }
        }
        self.tune.last_ack = Some(now);
        self.pump_chunks();
    }

    /// Send chunks that were waiting for room, once there is some for a good part of what the
    /// client takes at once: a look through the whole view costs as much for one chunk as for
    /// a hundred.
    fn pump_chunks(&mut self) {
        if self.tune.blocked && (self.tune.flying == 0 || self.chunk_room() >= self.tune.tuner.chunk_window() / 4) {
            self.tune.blocked = false;
            self.send_missing_chunks();
        }
    }

    /// The client's settings arrived (again).
    pub(super) fn client_settings(&mut self, view: i32, particles: i32) {
        self.tune.particles = particles;
        self.tune.tuner.request(view.min(MAX_VIEW), 0);
        self.apply_view();
    }

    /// The view distance this player gets in the world they are in. Where the world has
    /// surface chunks it can reach past the server's view distance.
    fn world_view(&self) -> u32 {
        let tuned = self.tune.tuner.view() as u32;
        if self.world.far_options().is_some() { tuned } else { tuned.min(self.max_view.max(2)) }
    }

    /// How far around the player chunks are the real ones (the rest of the view is shown
    /// as seen from afar: `world::far`).
    pub(super) fn real_radius(&self) -> i32 {
        self.world.far_options().map_or(self.view as i32, |o| o.real_distance.min(self.view as i32))
    }

    /// Whether the chunk should be sent: the client lacks it, or has it only as seen from
    /// afar and the player is near it now.
    pub(super) fn wants_chunk(&self, p: ChunkPos) -> bool {
        if !self.loaded.contains(&p) {
            return true;
        }
        self.far_sent.contains(&p) && self.real_chunks().has(p, 0)
    }

    /// The chunks this player gets, and those of them that are the real ones.
    pub(super) fn chunks_in_view(&self) -> View {
        View::java(self.center, self.view as i32)
    }

    pub(super) fn real_chunks(&self) -> View {
        View::java(self.center, self.real_radius()).seeing(self.view as i32)
    }

    /// Use the tuned view distance, telling the client and the game when it changed.
    pub(super) fn apply_view(&mut self) {
        let view = self.world_view();
        if view == self.view {
            return;
        }
        self.view = view;
        self.send_view();
        self.update_chunks(true);
    }

    /// The server's view and simulation distances are others now (`PlayerList.setViewDistance`,
    /// `setSimulationDistance`).
    pub(super) fn new_distances(&mut self, view: i32, sim: i32) {
        (self.max_view, self.sim_distance) = (view.min(MAX_VIEW) as u32, sim);
        self.tune.tuner.server_view(view.min(MAX_VIEW));
        self.sim_view = self.tune.tuner.asked().0.clamp(2, self.max_view as i32);
        self.game.send(ToGame::ViewDistance { id: self.id, view: self.sim_view });
        let before = self.view;
        self.apply_view();
        if self.view == before {
            self.send_view();
        }
    }

    /// Tell the client and the game how far this player sees and how far the world around
    /// them is real.
    fn send_view(&mut self) {
        let (view, real) = (self.view as i32, self.real_radius());
        // The client keeps chunks only within the distance the server last named.
        self.c.send(cb::SET_CHUNK_CACHE_RADIUS, |b| b.var(view));
        // The client runs its side of the world no farther than the server runs its own.
        let sim = real.min(self.sim_distance);
        self.c.send(cb::SET_SIMULATION_DISTANCE, |b| b.var(sim));
        self.game.send(ToGame::ChunkRadius { id: self.id, radius: real });
    }

    /// The player is in another world now: its view distance may differ (surface chunks
    /// are the overworld's).
    pub(super) fn view_for_world(&mut self) {
        self.view = self.world_view();
        self.send_view();
    }

    /// Runs after every turn of the connection's loop.
    pub(super) fn tune_turn(&mut self) {
        let now = Instant::now();
        // A client that never confirms batches must not wait for ever.
        if !self.tune.acks_seen && !self.tune.no_acks && self.tune.in_flight.front().is_some_and(|(_, sent)| now.duration_since(*sent) >= ACK_TIMEOUT) {
            self.tune.no_acks = true;
            self.tune.in_flight.clear();
            self.tune.flying = 0;
            self.pump_chunks();
        }
        let mut due = Vec::new();
        self.tune.throttle.due(now, &mut due);
        for u in &due {
            self.send_mob_update(u);
        }
        if !self.tune.tuner.epoch_due(now) {
            return;
        }
        let was = self.view;
        let Some(change) = self.tune.tuner.epoch(now, self.tune.blocked) else { return };
        let (view, profile) = (self.tune.tuner.view(), self.tune.tuner.profile());
        log::info!("{}: detail step {} -> {}{}: view distance {was} -> {view}, far mobs move every {} ticks, particles {}%", self.name, change.from, change.to, self.tune.tuner.latency_ms().map_or(String::new(), |ms| format!(" (latency {ms} ms)")), profile.entity_every, profile.particles);
        self.c.wr.set_level(profile.compression);
        self.apply_view();
    }

    /// When the loop must wake up for tuning: held-back movement, or the check for a
    /// client that confirms no chunk batches.
    pub(super) fn tune_deadline(&self) -> Option<Instant> {
        let ack = if !self.tune.acks_seen && !self.tune.no_acks { self.tune.in_flight.front().map(|(_, sent)| *sent + ACK_TIMEOUT) } else { None };
        match (self.tune.throttle.next_due(), ack) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn send_mob_update(&mut self, u: &MobUpdate) {
        if let Some((pid, body)) = crate::java::mobs::update(u) {
            self.c.send(pid, |b| b.extend_from_slice(&body));
        }
    }

    /// A keep-alive came back: one latency sample.
    pub(super) fn keepalive_answered(&mut self) {
        let rtt = self.tune.keepalive_sent.elapsed();
        self.tune.tuner.latency(rtt);
        self.game.send(ToGame::Ping { id: self.id, ms: rtt.as_millis().min(u32::MAX as u128) as u32 });
    }

    /// How many of `count` particles this player gets; None: none at all (a client set to
    /// minimal particles draws no ordinary ones, so they are not worth sending).
    pub(super) fn particle_count(&self, count: i32, force: bool) -> Option<i32> {
        if !force && self.tune.particles == PARTICLES_MINIMAL {
            return None;
        }
        Some(if force { count } else { self.tune.tuner.particle_count(count) })
    }
}
