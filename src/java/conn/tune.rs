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

/// A chunk batch on its way.
struct Batch {
    chunks: usize,
    sent: Instant,
    /// What the chunks confirmed from here on are measured from (`None`: they are not, the
    /// client was not asked to confirm them when they went out), and how many had been confirmed
    /// before.
    from: Option<Instant>,
    before: usize,
    /// There were no more chunks to send than these.
    all: bool,
}

pub(super) struct Tune {
    pub tuner: Tuner,
    pub throttle: Throttle,
    /// The client's "Particles" option: all 0, decreased 1, minimal 2.
    pub particles: i32,
    /// Chunk batches the client has not confirmed yet.
    in_flight: VecDeque<Batch>,
    /// Since when there has been something for it to confirm.
    busy: Instant,
    /// Chunks confirmed so far.
    confirmed: usize,
    /// How the system sends to it.
    line: crate::net::line::Line,
    /// The line goes to the player, and not to a proxy.
    direct: bool,
    /// How many went out before the client could confirm any, and since when the line had them.
    unasked: usize,
    unasked_since: Instant,
    flying: usize,
    /// Ready chunks are waiting for the client to confirm earlier ones.
    pub blocked: bool,
    last_ack: Option<Instant>,
    acks_seen: bool,
    /// This client never confirms batches: no window.
    no_acks: bool,
    /// When the keep-alive on its way was sent.
    pub keepalive_sent: Instant,
    /// Batches sent and confirmed so far, and the last one with land right around the player.
    batches: (usize, usize),
    near: Option<(usize, Instant)>,
}

/// After this long without a word the client is taken to have the land it was sent.
const LAND_TIMEOUT: Duration = Duration::from_secs(10);

impl Tune {
    /// How many chunks one batch may have.
    pub fn at_once(&self) -> usize {
        if self.no_acks { usize::MAX } else { MAX_BATCH }
    }

    /// How many of those are confirmed together. A few batches on the way at a time, so that
    /// the next follows before the client has run out of chunks.
    pub fn batch(&self) -> usize {
        if self.no_acks { usize::MAX } else { self.tuner.chunk_window().div_ceil(4).max(4) }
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
        Self { tuner, throttle: Throttle::default(), particles, in_flight: VecDeque::new(), busy: Instant::now(), confirmed: 0, line: Default::default(), direct: !cfg.proxy.velocity(), unasked: 0, unasked_since: Instant::now(), flying: 0, blocked: false, last_ack: None, acks_seen: false, no_acks: false, keepalive_sent: Instant::now(), batches: (0, 0), near: None }
    }
}

/// Whether an answer that was due at `due` had to wait behind chunks.
fn chunks_late(now: Instant, due: Instant) -> bool {
    now.saturating_duration_since(due) > Duration::from_millis(50)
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
        self.tune.batches.0 += 1;
        if !self.tune.no_acks {
            let sent = Instant::now();
            // The line and the client are at work from when the first of a row of batches
            // gets there (and its answer back); then each answer is a point to count from.
            if self.tune.flying == 0 {
                self.tune.busy = sent + self.tune.tuner.trip();
            }
            let from = self.tune.last_ack.map_or(self.tune.busy, |at| at.max(self.tune.busy));
            let from = self.speaks.then_some(from);
            self.tune.in_flight.push_back(Batch { chunks: n, sent, from, before: self.tune.confirmed.max(self.tune.unasked), all: !self.tune.blocked });
            self.tune.flying += n;
        }
    }

    /// Tells the client that a batch of so many chunks is over, which it confirms.
    pub(super) fn batch_ends(&mut self, chunks: usize) {
        self.c.send(cb::CHUNK_BATCH_FINISHED, |b| b.var(chunks as i32));
    }

    /// The ends of the batches that went out before the client could confirm any.
    pub(super) fn batches_end(&mut self) {
        let now = Instant::now();
        self.tune.in_flight.iter_mut().for_each(|b| b.sent = now);
        let sizes: Vec<usize> = self.tune.in_flight.iter().map(|b| b.chunks).collect();
        if !sizes.is_empty() {
            // Most of these may be with the client already, all confirmed at once when it hears of
            // their ends: they say nothing about the speed of those that follow.
            self.tune.unasked = sizes.iter().sum();
            self.tune.unasked_since = self.tune.busy;
            self.tune.busy = now + self.tune.tuner.trip();
        }
        for n in sizes {
            self.batch_ends(n);
        }
    }

    /// The last batch has land right around the player.
    pub(super) fn near_sent(&mut self) {
        self.tune.near = Some((self.tune.batches.0, Instant::now()));
    }

    /// Whether the client may lack the land its player stands on, or has yet to go where the
    /// game put it: the anti-cheat hears when that changes.
    pub(super) fn tell_blind(&mut self) {
        if self.tune.near.is_some_and(|(n, at)| self.tune.batches.1 >= n || at.elapsed() > LAND_TIMEOUT) {
            self.tune.near = None;
        }
        let (x, z) = (self.pos.x, self.pos.z);
        let lacks = |x: f64, z: f64| !self.loaded.contains(&ChunkPos::of_block(x.floor() as i32, z.floor() as i32));
        let blind = self.awaiting_tp != 0 || self.tune.near.is_some() || lacks(x - 0.5, z - 0.5) || lacks(x + 0.5, z + 0.5);
        if std::mem::replace(&mut self.blind, blind) != blind {
            self.game.send(ToGame::Blind { id: self.id, on: blind });
        }
    }

    /// The game hears where the client's clock is, if it has to.
    pub(super) fn tell_clock(&mut self, tick: Option<u32>) {
        if let Some(tick) = tick {
            self.game.send(ToGame::Clock { id: self.id, tick, there: (self.awaiting_tp == 0).then_some(self.placed) });
        }
    }

    /// What the client does next counts by its own time.
    pub(super) fn acts_now(&mut self) {
        let tick = self.clock.acts();
        if tick.is_some() {
            self.tell_blind();
        }
        self.tell_clock(tick);
    }

    /// The client says where it is.
    pub(super) fn moves_to(&mut self, turns: bool) {
        self.sees_own();
        self.tell_blind();
        let tick = self.clock.moves();
        self.tell_clock(tick);
        self.game.send(ToGame::Move { id: self.id, pos: self.pos, placed: self.placed, turns });
    }

    /// The client confirmed its oldest chunk batch.
    pub(super) fn batch_received(&mut self) {
        let now = Instant::now();
        // (A client written off as never confirming turns out to be only slow.)
        self.tune.acks_seen = true;
        self.tune.no_acks = false;
        self.tune.batches.1 += 1;
        if let Some(b) = self.tune.in_flight.pop_front() {
            self.tune.flying -= b.chunks;
            self.tune.confirmed += b.chunks;
            // What was confirmed since this batch went out, not just this batch: answers
            // that were held up on the way come all at once.
            let chunks = self.tune.confirmed - b.before;
            if let Some(took) = b.from.map(|from| now.saturating_duration_since(from)) {
                let speed = chunks as f32 / took.as_secs_f32().max(0.002);
                if chunks >= MIN_SAMPLE && (!b.all || self.tune.tuner.best_speed().is_none_or(|best| speed > best)) {
                    self.tune.tuner.chunk_speed(chunks, took);
                }
            } else if self.tune.confirmed == self.tune.unasked && chunks_late(now, self.tune.busy) {
                // The line was at work on them all the while.
                self.tune.tuner.chunk_speed(self.tune.unasked, now.saturating_duration_since(self.tune.unasked_since));
            }
        }
        self.tune.last_ack = Some(now);
        self.pump_chunks();
        if self.tune.flying > 0
            && let Sock::Tcp(s) = &self.c.sock
        {
            self.tune.line.busy(s, &self.name);
        }
    }

    /// Called every few seconds.
    pub(super) fn line_quiet(&mut self) {
        if self.tune.flying == 0
            && let Sock::Tcp(s) = &self.c.sock
        {
            self.tune.line.quiet(s);
        }
    }

    /// Send chunks that were waiting for room, once there is some for a good part of what the
    /// client takes at once: a look through the whole view costs as much for one chunk as for
    /// a hundred.
    fn pump_chunks(&mut self) {
        if self.tune.blocked && (self.tune.flying == 0 || self.chunk_room() >= (self.tune.tuner.chunk_window() / 4).max(MIN_SAMPLE)) {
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
        // (With less to see the client drops chunks by where it was last told the player is.)
        self.update_chunks(false);
        self.view = view;
        self.send_view();
        self.update_chunks(true);
    }

    /// The server's view and simulation distances are others now (`PlayerList.setViewDistance`,
    /// `setSimulationDistance`), or a plugin has a view distance of this player's own.
    pub(super) fn new_distances(&mut self, view: i32, sim: i32, own: Option<i32>, set: Option<i32>) {
        (self.max_view, self.sim_distance) = (own.unwrap_or(view).min(MAX_VIEW) as u32, sim);
        self.tune.tuner.server_view(view.min(MAX_VIEW), own, set);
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
        // A client that never confirms batches must not wait for ever. (One that has yet to
        // answer what it was told on the way in cannot.)
        if self.arriving.is_none() && !self.tune.acks_seen && !self.tune.no_acks && self.tune.in_flight.front().is_some_and(|b| now.duration_since(b.sent) >= ACK_TIMEOUT) {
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
        self.mirages_turn(now);
        self.bared_turn();
        self.relight_turn(now);
        self.cracks_over(now);
        self.full_picture_turn(now);
        if self.arriving.is_some() || !self.tune.tuner.epoch_due(now) {
            return;
        }
        // (Through a proxy this is the line to the proxy.)
        let line = match &self.c.sock {
            Sock::Tcp(s) if self.tune.direct => crate::net::line::Line::now(s),
            _ => None,
        };
        self.tune.tuner.line(line.map(|l| l.0));
        self.tune.tuner.waiting(line.map_or(0, |l| l.1), now);
        let was = self.view;
        let Some(change) = self.tune.tuner.epoch(now, self.tune.blocked || self.tune.flying > 0) else { return };
        let (view, profile) = (self.tune.tuner.view(), self.tune.tuner.profile());
        log::info!("{}: detail step {} -> {}{}: view distance {was} -> {view}, far mobs move every {} ticks, particles {}%", self.name, change.from, change.to, self.tune.tuner.latency_ms().map_or(String::new(), |ms| format!(" (latency {ms} ms)")), profile.entity_every, profile.particles);
        self.c.wr.set_level(profile.compression);
        self.apply_view();
    }

    /// Tell of the blocks plugins show the client, as many steps of them as it can take. (While
    /// the line takes nothing more this is not reached, and the steps meanwhile are one.)
    fn mirages_turn(&mut self, now: Instant) {
        if self.mirages.late.is_empty() {
            return;
        }
        let late = self.mirages.late.take(now, self.tune.tuner.profile().entity_every, true, self.center);
        self.tell_late(late);
    }

    /// Tell of these places as they are to look now.
    pub(super) fn tell_late(&mut self, late: std::collections::BTreeMap<[i32; 3], bool>) {
        let list: Vec<_> = self.mirages.told(late, false, &self.world).into_iter().map(|(at, state, _)| (at, state)).collect();
        self.mirages.tells(list.iter().map(|b| b.0));
        self.show_mirages(&list);
        self.apart_changed(list.iter().map(|(pos, _)| *pos));
    }

    /// When the loop must wake up for tuning: held-back movement and blocks, or the check for a
    /// client that confirms no chunk batches.
    pub(super) fn tune_deadline(&self) -> Option<Instant> {
        let ack = if self.arriving.is_none() && !self.tune.acks_seen && !self.tune.no_acks { self.tune.in_flight.front().map(|b| b.sent + ACK_TIMEOUT) } else { None };
        self.tune.throttle.next_due().into_iter().chain(ack).chain(self.mirages.late.next_due()).chain(self.relight.next_due()).chain(self.full.deadline()).min()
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
        if self.tune.flying == 0 {
            self.tune.tuner.empty_trip(rtt);
        }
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
