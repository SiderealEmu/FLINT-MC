//! The built-in anti-cheat: whether what a client says it did is something the game lets a
//! player do. Vanilla's own checks (player_moves.rs, commands/props.rs) stop at ten blocks a
//! move; these know how fast one runs, falls, swims and digs.
//!
//! An honest player must never notice them. So a client is held to the most that could be,
//! whatever is not known counts for the player, and nothing happens before there is too much
//! of it: a player is put back, a blow or a broken block does not count. Nobody is thrown out
//! unless the server's owner asks for it. docs/anti-cheat.md explains each check.
//!
//! Here: what every tick does, the client's clock and what it has seen, and the reports.
//! guard_moves.rs has movement, guard_blows.rs fights, digging and building.

use super::*;
use crate::game::effect;
use crate::game::guard::{Act, Limits, Moves, Tally, Wrong};
use crate::game::mob::types_gen::attr;

/// A minute.
const LATELY: u64 = 1200;
/// Ticks between two lines in the log, and two messages to operators, about the same.
const LOG_AGAIN: u64 = 200;
const TELL_AGAIN: u64 = 1200;
/// A client that has not answered after this long is taken to have seen it all (it may
/// be one that never does). Java's would have lost its connection by then.
const NO_ANSWER: u64 = 600;
const NO_ANSWER_BEDROCK: u64 = 100;
/// It is asked at least this often what it has seen: walls count once they are known.
const ASKS_EVERY: u64 = 100;
/// Ticks of the client between its answer and what it does by what it has seen.
const SETTLES: u32 = 3;

impl Player {
    /// What decides how this player's client can move it.
    pub(super) fn guard_limits(&self) -> Limits {
        let speed = self.attr(attr::MOVEMENT_SPEED);
        Limits {
            // The client sprints before the server knows.
            speed: if self.sprinting { speed } else { speed * 1.3 },
            jump: self.attr(attr::JUMP_STRENGTH) + 0.1 * self.effect_level(effect::JUMP_BOOST) as f64,
            gravity: if self.effect(effect::SLOW_FALLING).is_some() { self.attr(attr::GRAVITY).min(0.01) } else { self.attr(attr::GRAVITY) },
            step: self.attr(attr::STEP_HEIGHT),
            lift: self.effect(effect::LEVITATION).map_or(-1.0, |l| 0.05 * (l.amplifier as f64 + 1.0)),
            water: self.attr(attr::WATER_MOVEMENT_EFFICIENCY),
            air_drag: self.attr(attr::AIR_DRAG_MODIFIER) as f32,
            friction: self.attr(attr::FRICTION_MODIFIER) as f32,
            glides: self.fall_flying,
            dolphin: self.effect(effect::DOLPHINS_GRACE).is_some(),
            free: self.may_fly() || self.gamemode == 1 || self.held_still || self.in_scene || self.attr(attr::BOUNCINESS) > 0.0,
        }
    }

    fn ping_ticks(&self) -> f32 {
        self.ping.map_or(10.0, |ms| ms as f32 / 50.0)
    }

    /// How many ticks ago what the client sees now may have been so.
    pub(super) fn sees_late(&self) -> usize {
        (self.ping_ticks() + self.guard.pace.behind()) as usize + 8
    }
}

impl Sim {
    /// The end of a tick: where everyone was, what they were told, and what is asked of them.
    pub(super) fn guard_tick(&mut self) {
        let rules = self.s.guard;
        if !rules.any() {
            return;
        }
        let (tick, usual) = (self.tick, self.tick_runs_normally());
        for p in self.players.all_mut() {
            let (now, at, java) = (p.guard_limits(), p.feet(), p.snap.edition == Edition::Java);
            let g = &mut p.guard;
            g.on = true;
            if !usual {
                // (Clients go at the pace of `/tick rate`.)
                g.pace = Default::default();
            }
            if p.dead || p.vehicle.is_some() || p.sleep.bed.is_some() {
                g.moves = Moves { ease: 10, ..Moves::default() };
            }
            g.trail.push_front(at);
            g.trail.truncate(crate::game::guard::Guard::TRAIL);
            if rules.movement == Act::Off {
                continue;
            }
            if let Some(was) = g.limits.replace(now).filter(|was| *was != now) {
                // (Mostly they go back and forth between two. Attributes are told a few ticks late.)
                match g.limits_before.iter_mut().find(|l| l.0 == was) {
                    Some(l) => l.1 = tick + 5,
                    None => g.limits_before.push((was, tick + 5)),
                }
                if g.limits_before.len() > 16 {
                    let first = g.limits_before.remove(0);
                    g.limits_before[0] = (g.limits_before[0].0.or(&first.0), g.limits_before[0].1.max(first.1));
                }
            }
            g.takes_note(tick);
            let patience = if java { NO_ANSWER } else { NO_ANSWER_BEDROCK };
            if let Some((_, since)) = g.fence.filter(|f| tick - f.1 > patience) {
                g.fence = None;
                g.has_seen(since);
            }
            let long_ago = tick.saturating_sub(g.seen) > ASKS_EVERY;
            if (g.wants_fence || long_ago || !g.limits_before.is_empty() || !g.pushes.is_empty()) && g.fence.is_none() && g.seeing.is_none() {
                g.wants_fence = false;
                let stamp = (tick & 0x3fff_ffff) as u32;
                g.fence = Some((stamp, tick));
                p.send(Event::Fence(stamp));
            }
        }
    }

    /// The client has seen everything up to an `Event::Fence`.
    pub(super) fn guard_fenced(&mut self, id: i32, stamp: u32) {
        let now = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return };
        let java = p.snap.edition == Edition::Java;
        let g = &mut p.guard;
        if let Some((_, tick)) = g.fence.filter(|f| f.0 == stamp) {
            g.fence = None;
            // (Bedrock's may answer before the game itself gets to it.)
            g.pace.answered((now - tick) as f32 + if java { 1.0 } else { 10.0 });
            // (One whose ticks nobody counts goes on by a tick a move.)
            g.seeing = Some((tick, g.clock.wrapping_add(SETTLES)));
        }
    }

    /// The client's clock, where it is not what its moves say.
    pub(super) fn guard_clock(&mut self, id: i32, clock: u32, there: Option<u32>) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.guard.on) else { return };
        p.guard.counts = true;
        p.guard.clock_at(clock, std::time::Instant::now());
        if there == Some(p.placed.load(Ordering::Relaxed)) {
            self.guard_waits(id, clock.wrapping_sub(1));
        } else {
            // On its way to where it was put.
            p.guard.judged = clock.wrapping_sub(1);
        }
    }

    /// A move is a tick of the client's, whatever becomes of it.
    pub(super) fn guard_ticked(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let next = p.guard.clock.wrapping_add(1);
        if p.guard.on {
            p.guard.clock_at(next, std::time::Instant::now());
        } else {
            // (The connection counts those of its first tick here too.)
            (p.guard.clock, p.guard.high, p.guard.judged) = (next, next, next);
        }
    }

    /// Something no client does by itself: it is counted, and told of now and then. Whether it
    /// is kept from happening. (Plugins that hear of it may have put the player somewhere else.)
    pub(super) fn guard_wrong(&mut self, id: i32, what: Wrong, detail: impl FnOnce() -> String) -> bool {
        let (rules, tick) = (self.s.guard, self.tick);
        let act = match what {
            Wrong::Speed | Wrong::Flight | Wrong::Pace | Wrong::Landing | Wrong::Walls => rules.movement,
            Wrong::Reach | Wrong::ThroughWall | Wrong::ManyAtOnce => rules.combat,
            Wrong::DigSpeed | Wrong::HiddenBlock | Wrong::FarSide => rules.blocks,
        };
        let Some(p) = self.players.get_mut(&id) else { return false };
        let act = if p.snap.edition == Edition::Java { act } else { act.min(rules.bedrock) };
        if act == Act::Off {
            return false;
        }
        let t = &mut p.guard.tallies[what as usize];
        if tick >= t.since + LATELY {
            (t.lately, t.since) = (0, tick);
        }
        t.count += 1;
        t.lately += 1;
        let (count, lately) = (t.count, t.lately);
        let (mut act, mut detail, mut text) = (act, Some(detail), None);
        if self.plugins.wants(crate::plugin::Ev::Suspicion) {
            use crate::plugin::SuspicionOutcome as Say;
            let details = text.insert(detail.take().map(|d| d()).unwrap_or_default());
            let say = self.plugin_suspicion(id, what, &format!("{}: {details}", what.text()), lately, act == Act::Correct);
            let Some(p) = self.players.get_mut(&id) else { return false };
            match say {
                Say::Allow | Say::Unhandled => {}
                Say::Cancel => act = Act::Correct,
                Say::LetThrough => {
                    let t = &mut p.guard.tallies[what as usize];
                    (t.count, t.lately) = (t.count.saturating_sub(1), t.lately.saturating_sub(1));
                    return false;
                }
            }
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        let t = &mut p.guard.tallies[what as usize];
        let due = |last: &mut Option<u64>, every: u64| {
            let due = last.is_none_or(|l| tick >= l + every);
            if due {
                *last = Some(tick);
            }
            due
        };
        let log = due(&mut t.logged, LOG_AGAIN);
        // One blow from too far away is no news: lines are bad. Going where nobody can is.
        let enough = if matches!(what, Wrong::Speed | Wrong::Flight | Wrong::Pace | Wrong::Walls) { 2 } else { 5 };
        let tell = rules.tell_operators && act == Act::Correct && lately >= enough && due(&mut t.told, TELL_AGAIN);
        let name = p.snap.name.clone();
        let all: u32 = p.guard.tallies.iter().filter(|t| tick < t.since + LATELY).map(|t| t.lately).sum();
        let times = if count > 1 { format!(" ({count} times)") } else { String::new() };
        if log {
            log::warn!("Anti-cheat: {name} {}{times}: {}{}", what.text(), text.or_else(|| detail.map(|d| d())).unwrap_or_default(), if act == Act::Watch { " (only watched)" } else { "" });
        }
        if tell {
            let line = Arc::new(Text::plain(format!("[Anti-cheat] {name} {}{times}", what.text())).color("gray").italic());
            for p in self.players.all().filter(|p| self.cmd.admin.is_op(p.snap.uuid, &p.snap.name)) {
                p.send(Event::Message { text: line.clone(), overlay: false });
            }
        }
        if act == Act::Correct && rules.kick_after > 0 && all >= rules.kick_after {
            log::warn!("Anti-cheat: {name} is thrown out after {all} corrections within a minute");
            self.kick(id, Text::plain("The server's anti-cheat could not make sense of your game"));
        }
        act == Act::Correct
    }

    /// What this player's tallies say, for tests and `/anticheat`.
    pub(super) fn guard_tally(&self, id: i32, what: Wrong) -> Tally {
        self.players.get(&id).map(|p| p.guard.tallies[what as usize]).unwrap_or_default()
    }
}
