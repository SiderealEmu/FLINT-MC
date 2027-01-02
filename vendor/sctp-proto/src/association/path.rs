//! What the way to the peer carries, and how fast to send on it.
//!
//! This replaces the loss-driven congestion control of RFC 9260 (section 7), which halves
//! its window whenever a packet is lost and then wins it back one packet a round trip.
//! That is hopeless on a wireless line, where packets get lost without anything being
//! full. The model here is the one of BBR (draft-ietf-ccwg-bbr): measure how fast data
//! arrives and how long an empty line takes, keep about that much data under way, and send
//! it evenly instead of in bursts. Losses only matter when they are heavy (`HEAVY_LOSS`).
//!
//! Lost packets are found by time (RACK, RFC 8985) in `Association::detect_losses`; this
//! file only keeps the state for that.

use super::known::{Known, Line};
use crate::chunk::chunk_payload_data::ChunkPayloadData;
use crate::util::sna32lt;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::time::Duration;
use std::time::Instant;

/// How fast the sending rate grows while the line's speed is unknown: 4 ln 2.
const STARTUP_GAIN: f64 = 2.77;
/// Empties the queue which the start has built.
const DRAIN_GAIN: f64 = 0.35;
/// One round trip a little faster to see whether there is more to have, one a little slower
/// to take back what that has queued, then six at the measured speed.
const PROBE_GAINS: [f64; 8] = [1.25, 0.75, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
/// Data under way, as a multiple of what fits on the line. The second half covers late
/// and gathered acknowledgements.
const WINDOW_GAIN: f64 = 2.0;
/// The same while the speed is unknown: enough to double it.
const STARTUP_WINDOW_GAIN: f64 = 3.0;
/// The best speed of so many round trips counts.
const SPEED_ROUNDS: u64 = 10;
/// The shortest round trip is forgotten after this long,
const MIN_RTT_FOR: Duration = Duration::from_secs(10);
/// and measured with a nearly empty line when none was near it for this long.
const PROBE_RTT_EVERY: Duration = Duration::from_secs(5);
const PROBE_RTT_FOR: Duration = Duration::from_millis(200);
/// A round trip that loses more than this share is taken for a full queue.
const HEAVY_LOSS: f64 = 0.1;
/// Packets go out in groups worth this much time (timers are not much finer),
const QUANTUM: Duration = Duration::from_millis(4);
/// of at most this many bytes and at least two packets.
const MAX_QUANTUM: f64 = 64.0 * 1024.0;
/// The window before anything is known: what QUIC has in Chrome. (RFC 6928 and dcSCTP: 10. But what goes
/// out here is paced, and who joins waits for 200 KB, of which 10 packets are a twentieth.)
const INITIAL_PACKETS: u32 = 32;
/// The window that a slow line keeps in any case, and the least there is.
const SMALL_PACKETS: u32 = 10;
const MIN_PACKETS: u32 = 4;

/// Who was here before starts with this share of what their line held then,
const RESUME_SHARE: f64 = 0.5;
/// but with at most this many bytes.
const RESUME_MOST: f64 = 1024.0 * 1024.0;

/// How things stood when a chunk was last sent; kept with the chunk.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Snapshot {
    delivered: u64,
    delivered_at: Option<Instant>,
    first_sent: Option<Instant>,
    /// There was no more to send than this: the speed says nothing about the line.
    limited: bool,
}

/// The chunk among the newly acknowledged ones that was sent last.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Newest {
    pub(crate) sent: Instant,
    pub(crate) tsn: u32,
    pub(crate) first_try: bool,
    pub(crate) snapshot: Snapshot,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// The speed doubles every round trip until it no longer rises.
    Startup,
    Drain,
    /// Steady; the step in `PROBE_GAINS` and when it began.
    Steady(usize, Instant),
    /// Nearly empty line; until when, once it is.
    ProbeRtt(Option<Instant>),
}

#[derive(Debug)]
pub(crate) struct Path {
    mtu: u32,
    phase: Phase,

    delivered: u64,
    delivered_at: Option<Instant>,
    /// When the chunks which the next measurement covers began to be sent.
    first_sent: Option<Instant>,
    /// Until `delivered` reaches this there was too little to send.
    limited_until: u64,

    round: u64,
    round_ends: u64,
    round_began: u64,
    lost_in_round: u64,
    /// The window held data back in this round trip or the last one.
    window_full: u64,

    /// Best speeds in bytes a second, by the round they were seen in: falling speeds,
    /// rising rounds.
    speeds: VecDeque<(u64, f64)>,
    /// The speed when it last rose by a quarter, and the round trips since.
    full_speed: f64,
    full_rounds: u32,
    filled: bool,

    min_rtt: Option<(Duration, Instant)>,
    probe_rtt: Option<(Duration, Instant)>,
    srtt: Duration,

    /// The window before a silence.
    regain: u32,
    /// The most to have under way after heavy losses.
    cap: Option<f64>,
    /// When the next chunk may go.
    release: Option<Instant>,

    /// Where the line's speed is kept for the next visit.
    known: Option<Arc<Known>>,
    /// What was kept of the last visit, until it was made use of.
    before: Option<Line>,
    /// While the start relies on it: that, and what will have arrived when the line has shown
    /// that it still carries it.
    trusting: Option<(Line, u64)>,
    /// The fastest stretch so far, and where the current one began (`stretch`): bytes
    /// arrived, when we heard so, when the newest of them was sent.
    fastest: f64,
    stretch: Option<(u64, Instant, Instant)>,
}

impl Default for Path {
    fn default() -> Self {
        Path::new(1200)
    }
}

impl Path {
    pub(crate) fn new(mtu: u32) -> Self {
        Path {
            mtu,
            phase: Phase::Startup,
            delivered: 0,
            delivered_at: None,
            first_sent: None,
            limited_until: 0,
            round: 0,
            round_ends: 0,
            round_began: 0,
            lost_in_round: 0,
            window_full: 0,
            speeds: VecDeque::new(),
            full_speed: 0.0,
            full_rounds: 0,
            filled: false,
            min_rtt: None,
            probe_rtt: None,
            srtt: Duration::ZERO,
            regain: 0,
            cap: None,
            release: None,
            known: None,
            before: None,
            trusting: None,
            fastest: 0.0,
            stretch: None,
        }
    }

    /// With what is known of the line from before (`with_known`).
    pub(crate) fn knowing(mtu: u32) -> Self {
        let known = Known::current();
        Path {
            before: known.as_ref().and_then(|k| k.get()),
            known,
            ..Path::new(mtu)
        }
    }

    pub(crate) fn initial_window(mtu: u32) -> u32 {
        INITIAL_PACKETS * mtu
    }

    /// The window after a time in which nothing came back at all. It opens again with each
    /// answer, up to what it was.
    pub(crate) fn restart(&mut self, window: u32) -> u32 {
        self.regain = self.regain.max(window);
        MIN_PACKETS * self.mtu
    }

    /// The measured speed in bytes a second, 0 when unknown.
    pub(crate) fn speed(&self) -> f64 {
        self.speeds.front().map_or(0.0, |s| s.1)
    }

    pub(crate) fn min_rtt(&self) -> Option<Duration> {
        self.min_rtt.map(|m| m.0)
    }

    /// What fits on the line.
    fn line(&self) -> Option<f64> {
        let speed = self.speed();
        let rtt = self.min_rtt()?.as_secs_f64();
        (speed > 0.0).then_some(speed * rtt)
    }

    fn quantum(&self, speed: f64) -> f64 {
        (speed * QUANTUM.as_secs_f64()).clamp(f64::from(2 * self.mtu), MAX_QUANTUM)
    }

    // ---- sending ----

    /// The pace in bytes a second; None: as fast as the window allows.
    fn pace(&self, window: u32) -> Option<f64> {
        let speed = self.speed();
        if speed == 0.0 {
            return None;
        }
        let gain = match self.phase {
            Phase::Startup => {
                // Speeds measured while there was little to send are far too low.
                let by_window = f64::from(window) / self.srtt.as_secs_f64().max(1e-4);
                let pace = STARTUP_GAIN * speed.max(by_window);
                // Not faster than the line was, until it has shown that it still is.
                return Some(self.trusting.map_or(pace, |t| pace.min(t.0.speed)));
            }
            Phase::Drain => DRAIN_GAIN,
            Phase::Steady(step, _) => PROBE_GAINS[step],
            Phase::ProbeRtt(_) => 1.0,
        };
        Some(gain * speed)
    }

    /// Whether the pace lets a chunk go now; otherwise when to look again.
    pub(crate) fn wait(&self, now: Instant, window: u32) -> Option<Instant> {
        let release = self.release.filter(|r| *r > now)?;
        let pace = self.pace(window)?;
        Some(release + Duration::from_secs_f64(self.quantum(pace) / pace))
    }

    /// `bytes` go out now with `pipe` bytes under way before them.
    pub(crate) fn sent(&mut self, now: Instant, bytes: usize, pipe: usize, window: u32) -> Snapshot {
        if pipe == 0 {
            self.first_sent = Some(now);
            self.delivered_at = Some(now);
        }
        if let Some(pace) = self.pace(window) {
            // What was not used for a while is not saved up, but for a late timer.
            let saved = Duration::from_secs_f64(2.0 * self.quantum(pace) / pace);
            let earliest = now.checked_sub(saved).unwrap_or(now);
            let from = self.release.map_or(earliest, |r| r.max(earliest));
            self.release = Some(from + Duration::from_secs_f64(bytes as f64 / pace));
        }
        Snapshot {
            delivered: self.delivered,
            delivered_at: self.delivered_at,
            first_sent: self.first_sent,
            limited: self.limited(),
        }
    }

    /// Everything there was has been sent and the window has room left.
    pub(crate) fn ran_dry(&mut self, pipe: usize) {
        self.limited_until = (self.delivered + pipe as u64).max(1);
    }

    /// Whether there was too little to send. It still holds when all of that has arrived and
    /// the next message follows: a lone one must not count as all that the line carries.
    fn limited(&self) -> bool {
        self.limited_until > 0 && self.limited_until >= self.delivered
    }

    /// The window (not the pace) holds data back.
    pub(crate) fn window_is_full(&mut self) {
        self.window_full = self.round + 1;
    }

    // ---- hearing back ----

    pub(crate) fn lost(&mut self, bytes: usize, window: u32) {
        self.lost_in_round += bytes as u64;
        // The start doubles the speed every round trip: do not wait for this one to end.
        if !self.filled && self.heavy_loss(u64::from(window)) {
            self.filled = true;
        }
    }

    /// Whether a queue ran over, going by what was lost of about `sent` bytes.
    fn heavy_loss(&self, sent: u64) -> bool {
        self.lost_in_round >= 8 * u64::from(self.mtu) && self.lost_in_round as f64 > HEAVY_LOSS * sent as f64
    }

    /// `bytes` arrived. `pipe`: what is still under way. Returns the new window.
    pub(crate) fn acknowledged(
        &mut self,
        now: Instant,
        bytes: usize,
        newest: Newest,
        srtt_ms: u64,
        pipe: usize,
        window: u32,
    ) -> u32 {
        self.srtt = Duration::from_millis(srtt_ms);
        self.delivered += bytes as u64;
        self.delivered_at = Some(now);
        let rtt = now.saturating_duration_since(newest.sent);
        let probe_due = newest.first_try && self.take_rtt(now, rtt);

        let s = newest.snapshot;
        let round_start = s.delivered >= self.round_ends;
        if round_start {
            self.end_round(window);
        }

        // The speed: what arrived since the newest one was sent, over the longer of the
        // time it took to send that much and the time it took to hear of it.
        let sending = s
            .first_sent
            .map_or(Duration::ZERO, |f| newest.sent.saturating_duration_since(f));
        let hearing = s
            .delivered_at
            .map_or(Duration::ZERO, |d| now.saturating_duration_since(d));
        self.first_sent = Some(newest.sent);
        let span = sending.max(hearing);
        if span > Duration::ZERO && self.min_rtt().is_some_and(|m| span >= m) {
            let speed = (self.delivered - s.delivered) as f64 / span.as_secs_f64();
            if !s.limited || speed >= self.speed() {
                self.take_speed(speed);
            }
        }

        if round_start && !self.filled && !s.limited {
            if self.speed() >= self.full_speed * 1.25 {
                self.full_speed = self.speed();
                self.full_rounds = 0;
            } else {
                self.full_rounds += 1;
                self.filled = self.full_rounds >= 3;
            }
        }
        if !self.filled && self.known.is_some() && newest.first_try {
            self.measure_stretch(now, newest.sent);
        }
        self.next_phase(now, pipe, probe_due && !s.limited);
        let window = self.window(bytes, window);
        let window = self.resume(pipe, window, s.limited);
        if round_start && (self.filled || self.trusting.is_none()) {
            self.keep();
        }
        window
    }

    /// Careful Resume (RFC 9959): once a few words have made it there and back, and that took
    /// about as long as it did the last time, the window opens at once to a part of what
    /// the line held then. Returns the new window. `limited`: there was little to send.
    fn resume(&mut self, pipe: usize, window: u32, limited: bool) -> u32 {
        if let Some((line, until)) = self.trusting {
            if self.filled {
                self.trusting = None;
            } else if self.delivered >= until {
                self.trusting = None;
                if limited || self.fastest > line.speed / 2.0 {
                    // It does. What a short visit sees of it is less than that.
                    if let Some(k) = &self.known {
                        k.set(line, false);
                    }
                } else {
                    // All of it came, but slowly: a long queue took it. The line is full.
                    self.filled = true;
                }
            }
        }
        if self.filled {
            self.before = None;
        }
        let (Some(line), Some(rtt)) = (self.before, self.min_rtt()) else {
            return window;
        };
        self.before = None;
        // Another line than the last time.
        if rtt < line.rtt / 2 || rtt > line.rtt * 10 {
            return window;
        }
        let jump = (line.speed * line.rtt.min(rtt).as_secs_f64() * RESUME_SHARE).min(RESUME_MOST);
        if jump <= f64::from(window) {
            return window;
        }
        // Whoever comes along the same line meanwhile starts as if nothing were known; and when
        // this goes wrong, so do they.
        if self.known.as_ref().and_then(|k| k.take()).is_none() {
            return window;
        }
        self.trusting = Some((line, self.delivered + pipe as u64 + jump as u64));
        jump as u32
    }

    /// How fast a stretch of packets came through. While the start doubles, a whole round trip is
    /// mostly waiting: a short visit ends before `speed` has come near what the line carries, but
    /// the packets of each round trip pass it closely one after the other. This is good enough for
    /// the next visit, which begins with half of it.
    fn measure_stretch(&mut self, now: Instant, sent: Instant) {
        let least = (self.min_rtt().unwrap_or_default() / 16).max(Duration::from_millis(10));
        if let Some((delivered, heard, from)) = self.stretch {
            let span = now
                .saturating_duration_since(heard)
                .max(sent.saturating_duration_since(from));
            let bytes = self.delivered - delivered;
            if span < least || bytes < u64::from(INITIAL_PACKETS * self.mtu) {
                return;
            }
            self.fastest = self.fastest.max(bytes as f64 / span.as_secs_f64());
        }
        self.stretch = Some((self.delivered, now, sent));
    }

    /// Keep what the line carries for the next visit.
    fn keep(&self) {
        let (Some(known), Some(rtt)) = (&self.known, self.min_rtt()) else {
            return;
        };
        let speed = if self.filled { self.speed() } else { self.fastest.max(self.speed()) };
        if speed * rtt.as_secs_f64() * RESUME_SHARE > f64::from(INITIAL_PACKETS * self.mtu) {
            known.set(Line { speed, rtt }, self.filled);
        } else if self.filled {
            // The first window is as much as this line needs.
            known.take();
        }
    }

    fn take_speed(&mut self, speed: f64) {
        while self.speeds.back().is_some_and(|b| b.1 <= speed) {
            self.speeds.pop_back();
        }
        self.speeds.push_back((self.round, speed));
        while self
            .speeds
            .front()
            .is_some_and(|f| f.0 + SPEED_ROUNDS < self.round)
        {
            self.speeds.pop_front();
        }
    }

    /// Returns whether the shortest round trip should be measured afresh.
    fn take_rtt(&mut self, now: Instant, rtt: Duration) -> bool {
        // One tick of a coarse clock is the least there is.
        let rtt = rtt.max(Duration::from_micros(50));
        let due = self
            .probe_rtt
            .is_some_and(|(_, at)| now.saturating_duration_since(at) > PROBE_RTT_EVERY);
        if due || self.probe_rtt.is_none_or(|(least, _)| rtt <= least) {
            self.probe_rtt = Some((rtt, now));
        }
        let probe = self.probe_rtt.unwrap_or((rtt, now));
        if let Some(k) = &self.known {
            k.takes(probe.0);
        }
        if self.min_rtt.is_none_or(|(least, at)| {
            probe.0 <= least || now.saturating_duration_since(at) > MIN_RTT_FOR
        }) {
            self.min_rtt = Some(probe);
        }
        due
    }

    fn end_round(&mut self, window: u32) {
        let arrived = self.delivered - self.round_began;
        if self.heavy_loss(self.lost_in_round + arrived) {
            // A queue ran over. Never less than what fits on the line without one.
            let least = self.line().unwrap_or(0.0);
            self.cap = Some((f64::from(window) * 0.7).max(least));
            self.filled = true;
        } else if let Some(cap) = self.cap {
            let cap = cap * 1.25;
            self.cap = self.line().is_some_and(|l| cap < 2.0 * WINDOW_GAIN * l).then_some(cap);
        }
        self.round += 1;
        self.round_ends = self.delivered;
        self.round_began = self.delivered;
        self.lost_in_round = 0;
    }

    fn next_phase(&mut self, now: Instant, pipe: usize, probe_rtt: bool) {
        let line = self.line().unwrap_or(0.0);
        let min_rtt = self.min_rtt().unwrap_or(Duration::ZERO);
        if probe_rtt && self.filled {
            self.phase = Phase::ProbeRtt(None);
        }
        // Begins at the slower step: a queue may be left from before.
        let steady = Phase::Steady(1, now);
        match self.phase {
            Phase::Startup if self.filled => self.phase = Phase::Drain,
            Phase::Drain if pipe as f64 <= line => self.phase = steady,
            Phase::Steady(step, since) => {
                let long = now.saturating_duration_since(since) > min_rtt;
                let done = match step {
                    0 => long && (self.lost_in_round > 0 || pipe as f64 >= 1.25 * line || self.limited()),
                    1 => long || pipe as f64 <= line,
                    _ => long,
                };
                if done {
                    self.phase = Phase::Steady((step + 1) % PROBE_GAINS.len(), now);
                }
            }
            Phase::ProbeRtt(None) if pipe as f64 <= self.probe_window() => {
                self.phase = Phase::ProbeRtt(Some(now + PROBE_RTT_FOR.max(min_rtt)));
            }
            Phase::ProbeRtt(Some(until)) if now >= until => self.phase = steady,
            _ => {}
        }
    }

    /// The window while the shortest round trip is measured.
    fn probe_window(&self) -> f64 {
        (0.5 * self.line().unwrap_or(0.0)).max(f64::from(MIN_PACKETS * self.mtu))
    }

    fn window(&mut self, bytes: usize, window: u32) -> u32 {
        if window >= self.regain {
            self.regain = 0;
        }
        let grown = f64::from(window) + bytes as f64;
        let mut w = match self.line() {
            Some(line) if self.filled => {
                let goal = WINDOW_GAIN * line + 3.0 * self.quantum(self.speed());
                grown.min(goal.max(f64::from(SMALL_PACKETS * self.mtu)))
            }
            // Twice as much every round trip, while there is that much to send. What is
            // more than the speed seen so far needs only fills a queue.
            line if self.window_full >= self.round || self.regain > 0 => {
                // (The first windowful doubles in any case: when its first packets are heard of,
                // the speed is still that of the few words before it.)
                let goal = line.map_or(f64::INFINITY, |l| STARTUP_WINDOW_GAIN * l);
                let goal = goal.max(f64::from(2 * INITIAL_PACKETS * self.mtu));
                grown.min(goal.max(f64::from(window)))
            }
            _ => f64::from(window),
        };
        if let Some(cap) = self.cap {
            w = w.min(cap);
        }
        if let Phase::ProbeRtt(_) = self.phase {
            w = w.min(self.probe_window());
        }
        w.clamp(f64::from(MIN_PACKETS * self.mtu), f64::from(u32::MAX / 4)) as u32
    }
}

/// State of finding lost chunks by time (RACK, RFC 8985).
#[derive(Debug, Default)]
pub(crate) struct Losses {
    /// The newest chunk known to have arrived: when it was sent, its TSN and round trip.
    pub(crate) newest: Option<(Instant, u32, Duration)>,
    /// Highest TSN known to have arrived.
    pub(crate) highest: Option<u32>,
    /// A chunk arrived after one that was sent later.
    pub(crate) reordered: bool,
    /// How often something was sent again for nothing: chunks get more time to turn up.
    pub(crate) patience: u32,
    /// The lowest TSN that arrived with the current acknowledgement and was sent once.
    pub(crate) late: Option<u32>,
    /// While chunks up to this TSN are missing, losses are being repaired.
    pub(crate) repair_until: Option<u32>,
}

impl Losses {
    /// A chunk was acknowledged for the first time.
    pub(crate) fn arrived(&mut self, c: &ChunkPayloadData, newest: &mut Option<Newest>) {
        let Some(sent) = c.since else { return };
        if c.nsent == 1 && self.late.is_none_or(|tsn| sna32lt(c.tsn, tsn)) {
            self.late = Some(c.tsn);
        }
        if self.highest.is_none_or(|tsn| sna32lt(tsn, c.tsn)) {
            self.highest = Some(c.tsn);
        }
        if newest.is_none_or(|n| n.sent < sent || (n.sent == sent && sna32lt(n.tsn, c.tsn))) {
            *newest = Some(Newest {
                sent,
                tsn: c.tsn,
                first_try: c.nsent == 1,
                snapshot: c.snapshot,
            });
        }
    }

    /// How long a chunk may arrive after one that was sent later before it counts as lost.
    pub(crate) fn grace(&self, min_rtt: Duration, srtt: Duration, arrived_after: usize) -> Duration {
        if !self.reordered && (self.repair_until.is_some() || arrived_after >= 3) {
            return Duration::ZERO;
        }
        (min_rtt * (1 + self.patience) / 4).min(srtt.max(min_rtt))
    }
}
