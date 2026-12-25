//! How a player moves, held to what the game's own physics allow (`LivingEntity.travel` on the
//! client): from how far the last move went follows how far the next can go, whatever keys are
//! held. What is too much is added up; it wears off, and only a good deal of it at a time
//! counts for anything. Each move is taken as it is for the next one, so one that could not be
//! explained does not make those after it wrong.
//!
//! Nearly every move is done after a dozen multiplications; the blocks around are only looked
//! at for one that needs a reason.

use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::guard::{Act, Good, Limits, Moves, Push, Wrong};
use crate::game::mob::blocks::{Special, climbable, special};
use crate::game::mob::motion;
use crate::game::mob::view::{BlockView, Region};

/// How far off a client's own reckoning may be from the one here.
#[derive(Clone, Copy)]
struct Slack {
    flat: f64,
    up: f64,
    /// Blocks gone too far before something happens.
    limit: f64,
}

/// Java's client and this server count alike. (It leaves out speeds below 0.003.)
const JAVA: Slack = Slack { flat: 0.005, up: 0.006, limit: 1.0 };
/// Bedrock's are known from Mojang's server and scripts, not from every kind of device.
const BEDROCK: Slack = Slack { flat: 0.1, up: 0.045, limit: 3.0 };
/// Of what is too much, this wears off in a tick.
const WEARS_OFF: f64 = 0.005;
/// Ticks one lies where it fell before it counts as a landing.
const RESTS: u32 = 8;
/// `getFlyingSpeed` while sprinting.
const IN_AIR: f64 = 0.026;
/// `Entity.push`, by somebody else and by the player's own part of it.
const SHOVE: f64 = 0.11;
/// `Block.getFriction` of nearly everything.
const USUAL: f32 = 0.6;

/// What there is around a player that changes how it moves.
#[derive(Clone, Copy, Debug)]
struct Near {
    fluid: bool,
    /// In a fluid from the feet up.
    deep: bool,
    flows: bool,
    climbs: bool,
    bubbles: bool,
    bounces: bool,
    holds: bool,
    snow: bool,
    /// Pistons and shulker boxes, which move it themselves.
    shoves: bool,
    /// Land that is not there.
    unknown: bool,
    slip: f32,
    /// The least slippery ground it may have stood on before this move.
    grip: f32,
}

/// What may have moved a player besides its client.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Excuse {
    None,
    /// Blocks around it changed, and it may not know yet.
    Changed,
    /// Something shoves it, or its client lacks the land.
    Shoved,
}

/// How far `d` is outside the box from nothing to `b`, flat: walls stop a player along one
/// axis or both.
fn beyond(d: [f64; 3], b: [f64; 3]) -> f64 {
    let off = |a: usize| (d[a] - b[a].max(0.0)).max(b[a].min(0.0) - d[a]).max(0.0);
    off(0).hypot(off(2))
}

fn flat(d: [f64; 3]) -> f64 {
    d[0].hypot(d[2])
}

/// `getFrictionInfluencedSpeed`.
fn on_ground(speed: f64, slip: f32) -> f64 {
    if slip > USUAL { speed * (0.216 / (slip as f64).powi(3)) } else { speed }
}

impl Sim {
    /// Whether how this player moves is its client's word alone, and to be looked at.
    fn guard_looks(&self, p: &Player) -> bool {
        self.guard_looks_aboard(p) && !self.on_structure(p.snap.id)
    }

    /// The same, but for those too that a moving structure takes along.
    fn guard_looks_aboard(&self, p: &Player) -> bool {
        self.s.guard.movement != Act::Off
            && p.guard.on
            && !p.dead
            && p.gamemode != 3
            && p.vehicle.is_none()
            && p.sleep.bed.is_none()
            && self.tick_runs_normally()
            && !self.cmd.admin.settings.allow_flight
            && self.rules.bool("player_movement_check")
    }

    /// Whether what this player's client gets wrong about how it moves is undone.
    fn guard_undoes(&self, p: &Player) -> bool {
        let rules = self.s.guard;
        let act = if p.snap.edition == Edition::Java { rules.movement } else { rules.movement.min(rules.bedrock) };
        act == Act::Correct
    }

    /// A client says it is at `pos` now. What the game goes on with: None if the player was
    /// put back.
    pub(super) fn guard_move(&mut self, id: i32, mut pos: Pos) -> Option<Pos> {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id).filter(|p| p.guard.on) else { return Some(pos) };
        // (The question of this tick may be on its way since before that.)
        p.guard.takes_note(tick + 1);
        let (clock, judged) = (p.guard.clock, p.guard.judged);
        // The ticks before it in which the client did not move.
        if clock.wrapping_sub(judged) as i32 > 1 && !self.guard_waits(id, clock.wrapping_sub(1)) {
            return None;
        }
        if !self.guard_step(id, pos, 1, clock) {
            return None;
        }
        let placed = self.placed_times(id);
        self.guard_landing(id, &mut pos, 1);
        (self.placed_times(id) == placed).then_some(pos)
    }

    /// How often the server has put this player somewhere.
    fn placed_times(&self, id: i32) -> Option<u32> {
        self.players.get(&id).map(|p| p.placed.load(Ordering::Relaxed))
    }

    /// The client's ticks up to `clock` went by without a move. False if the player was put
    /// back.
    pub(super) fn guard_waits(&mut self, id: i32, clock: u32) -> bool {
        let Some(p) = self.players.get(&id) else { return true };
        let ticks = clock.wrapping_sub(p.guard.judged) as i32;
        if ticks <= 0 || !p.guard.counts {
            return true;
        }
        let at = p.snap.pos;
        if !self.guard_step(id, at, ticks as u32, clock) {
            return false;
        }
        // One that says nothing where it fell has come down all the same.
        let mut now = at;
        now.on_ground = false;
        let placed = self.placed_times(id);
        self.guard_landing(id, &mut now, ticks as u32);
        if self.placed_times(id) != placed {
            return false;
        }
        if now.on_ground {
            self.player_falls(id, at, now);
        }
        true
    }

    /// `ticks` ticks of the client, the last of them `clock`, that end at `pos` (more than one:
    /// it did not move).
    fn guard_step(&mut self, id: i32, pos: Pos, ticks: u32, clock: u32) -> bool {
        let Some(p) = self.players.get(&id) else { return true };
        let looks = self.guard_looks(p);
        let (from, to) = (p.feet(), [pos.x, pos.y, pos.z]);
        let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let (java, dim) = (p.snap.edition == Edition::Java, self.dim());
        let slack = if java { JAVA } else { BEDROCK };
        let fell = p.fall_distance;
        let placed = p.placed.load(Ordering::Relaxed);
        let anew = p.guard.placed != placed || p.guard.good.is_none_or(|g| g.dim != dim);
        let now = p.guard_limits();
        let may = p.guard.may(now);
        if anew && !p.guard.counts && let Some(p) = self.players.get_mut(&id) {
            // Its answer to the teleport, besides the moves that are its ticks.
            p.guard.took_no_time();
        }
        let Some(p) = self.players.get(&id) else { return true };
        if !looks || may.free || anew && ticks > 1 {
            let Some(p) = self.players.get_mut(&id) else { return true };
            let g = &mut p.guard;
            (g.judged, g.placed, g.over) = (clock, placed, 0.0);
            g.good = Some(Good { at: to, up: 0.0, fell, clock: g.clock, dim });
            let ease = if anew && !java { 40 } else if looks { 5 } else { 10 };
            g.moves = if anew && looks && java { Moves::moved(may.speed, &g.moves) } else { Moves { ease, vel: d, ..Moves::default() } };
            return true;
        }
        if anew && let Some(p) = self.players.get_mut(&id) {
            // Put somewhere. (A Bedrock player may wait for the land there.)
            let g = &mut p.guard;
            g.moves = Moves { ease: if java { 0 } else { 40 }, stuck: true, ..Moves::moved(may.speed, &g.moves) };
            g.placed = placed;
            g.good = Some(Good { at: from, up: 0.0, fell, clock: g.clock, dim });
        }
        if java && let Some(p) = self.players.get_mut(&id) && p.guard.moves.fresh > 0 {
            // (Moved by some way it has gone on from where it was by then.)
            let by = p.guard.moves.fresh == 3 && p.guard.pushes.iter().any(|p| p.0 == Push::Loose);
            p.guard.moves.fresh -= 1;
            if ticks == 1 && motion::len2(d) < if by { 4.0 } else { 1.0e-6 } {
                (p.guard.judged, p.guard.moves.risen, p.guard.moves.sprang) = (clock, !by, false);
                return true;
            }
            p.guard.moves.fresh = 0;
        }
        // Java before 1.21 says where it is once more when it uses an item, besides the move of that
        // tick. One such move is no tick, a second in a row is.
        if java && ticks == 1 && motion::len2(d) < 1.0e-6 && let Some(p) = self.players.get_mut(&id).filter(|p| !p.guard.counts && !p.guard.moves.twice) {
            p.guard.took_no_time();
            (p.guard.judged, p.guard.moves.twice) = (clock, true);
            return true;
        }
        let Some(p) = self.players.get(&id) else { return true };
        let m = p.guard.moves;
        let (mut wide, mut high, mut used, mut leaps) = (0.0, 0.0, None, false);
        if m.ease == 0 {
            (wide, high, used, leaps) = self.guard_excess(p, &may, m.vel, d, pos, slack, ticks, true);
        }
        let inside = !java && self.guard_inside(p, from, to);
        let mut into = inside && !m.stuck;
        // Moving up ends a fall. Who falls goes up by a push, a ladder and the like, but not by the
        // speed of a move that had no reason, and jumps and climbs steps only once they have said
        // that they came down.
        let ends = self.guard_undoes(p) && d[1] > 0.0 && ticks == 1 && m.ease == 0;
        let last = if m.risen { [m.vel[0], m.vel[1].min(0.0), m.vel[2]] } else { m.vel };
        let again = if ends && m.risen { self.guard_excess(p, &may, last, d, pos, slack, ticks, true).1 } else { high };
        let falling = if ends && p.fall_distance > 1.5 && !pos.on_ground { self.guard_excess(p, &may, last, d, pos, slack, ticks, false).1 } else { again };
        let excuse = if wide > 0.0 || high > 0.0 || into || falling > 0.0 { self.guard_excuse(p, from, to) } else { Excuse::None };
        let stuck = inside && (m.stuck || excuse != Excuse::None || m.ease > 0);
        into &= !stuck;
        let rules = self.s.guard;
        // (Even the least move up is most of a tick's gravity too much.)
        let much = |high: f64| ends && excuse == Excuse::None && high > 0.0 && high + slack.up > may.gravity * 0.75;
        let risen = much(again);
        let sprang = !risen && much(falling);
        match excuse {
            Excuse::None => {}
            // (Who builds a bridge under its feet does not fly beside it for ever.)
            Excuse::Changed => (wide, high) = (0.0, high.min(0.1) * 0.1),
            Excuse::Shoved => (wide, high) = (0.0, 0.0),
        }
        // Moves there was no time for go too far altogether.
        let over = p.guard.over.min(1.0) as f64;
        let pace = if over > 0.0 && m.ease == 0 { motion::len2(d).sqrt() * over } else { 0.0 };
        let walls = if into { slack.limit * 0.4 } else { 0.0 };
        let sneaks = p.env.sneaking;
        let limit = slack.limit * rules.tolerance;
        let debt = (m.debt - WEARS_OFF * ticks as f64).max(0.0) + wide + high + pace + walls;
        let up = m.vel[1];
        let detail = move || format!("moved {:.3} {:.3} {:.3} in {ticks} tick(s) to {:.2} {:.2} {:.2}, up {up:.3} before, too much by {wide:.3} and {high:.3}", d[0], d[1], d[2], to[0], to[1], to[2]);
        if wide + high + pace + walls > 0.0 {
            log::debug!("Anti-cheat: {} {}; {debt:.3} of {limit}{}", p.snap.name, detail(), if excuse == Excuse::Changed { ", blocks changed" } else { "" });
        }
        if (risen || sprang) && fell > 0.0 {
            log::debug!("Anti-cheat: {} {}; its fall of {fell:.1} goes on", p.snap.name, detail());
        }
        let Some(p) = self.players.get_mut(&id) else { return true };
        let g = &mut p.guard;
        g.over = 0.0;
        g.judged = clock;
        g.wants_fence |= excuse != Excuse::None;
        // (A riptide trident lifts its owner off the ground first.)
        let lifted = used.is_some_and(|n| g.pushes.drain(..=n).any(|p| matches!(p.0, Push::Burst(_))));
        let n = &mut g.moves;
        // The speed it would have without the walls and edges in its way.
        n.held = if sneaks { (m.held + may.speed).max(flat(m.vel)) * 0.546 } else { m.held * 0.546 };
        n.upright = if sneaks { 0 } else { m.upright.saturating_add(1) };
        n.fell = [((may.gravity - m.vel[1]) * 0.98).max(-d[1]).max(0.0), m.fell[0]];
        if leaps {
            n.leapt = (clock, from[1]);
        }
        (n.vel, n.twice, n.risen, n.sprang) = (d, false, risen, sprang);
        n.ground = if ticks > 1 { [m.ground[0]; 2] } else { [pos.on_ground, m.ground[0] && !lifted] };
        n.ease = m.ease.saturating_sub(ticks.min(255) as u8);
        n.debt = debt;
        n.stuck = stuck;
        if debt <= limit {
            if wide + high + pace + walls == 0.0 && debt < limit * 0.25 {
                g.good = Some(Good { at: to, up: d[1], fell, clock: g.clock, dim });
            }
            return true;
        }
        n.debt = limit * 0.5;
        let what = [(pace, Wrong::Pace), (walls, Wrong::Walls), (high, Wrong::Flight), (wide, Wrong::Speed)].into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).map_or(Wrong::Speed, |w| w.1);
        let placed = self.placed_times(id);
        let wrong = self.guard_wrong(id, what, detail);
        // (A plugin that heard of it may have put them somewhere.)
        let Some(p) = self.players.get_mut(&id).filter(|p| Some(p.placed.load(Ordering::Relaxed)) == placed) else { return false };
        if !wrong {
            p.guard.good = Some(Good { at: to, up: d[1], fell, clock: p.guard.clock, dim });
            (p.guard.moves.risen, p.guard.moves.sprang) = (false, false);
            return true;
        }
        self.guard_back(id, pos);
        false
    }

    /// How much further, flat and up, `d` goes than the player's client could have gone after `last`, and
    /// which push explains it. And whether it is a sprinting jump. One that has not `landed`
    /// has no ground to go up from.
    fn guard_excess(&self, p: &Player, may: &Limits, last: [f64; 3], d: [f64; 3], pos: Pos, slack: Slack, ticks: u32, landed: bool) -> (f64, f64, Option<usize>, bool) {
        let m = &p.guard.moves;
        let drag = motion::modified_friction(0.98, may.air_drag) as f64;
        let air = motion::modified_friction(0.91, may.air_drag) as f64;
        let slows = |slip: f32| motion::modified_friction(slip, may.friction) as f64 * air;
        let falls = |v: f64| (v - may.gravity) * drag;
        let to = [pos.x, pos.y, pos.z];
        let far = to.iter().fold(0.0_f64, |a, c| a.max(c.abs()));
        // (Bedrock's places are single floats.)
        let slack_flat = slack.flat + if slack.limit > 1.0 { far * 2.0e-7 } else { 0.0 };
        // Mostly this is all: the usual ground or the air, and going down.
        let (f, a) = (if m.ground[1] { slows(USUAL) } else { air }, if m.ground[0] { may.speed } else { IN_AIR });
        let wide = beyond(d, [last[0] * f, 0.0, last[2] * f]) - a - slack_flat;
        let high = d[1] - falls(last[1]) - slack.up;
        if wide <= 0.0 && high <= 0.0 && ticks == 1 {
            return (0.0, 0.0, None, false);
        }
        let under = landed && self.guard_footing(p, to);
        if wide <= 0.0 && d[1].abs() < 1.0e-4 && under {
            return (0.0, 0.0, None, false);
        }
        let from = p.feet();
        let near = self.guard_near(p, from, to);
        let stood = landed && m.ground[0] && self.guard_footing(p, from);
        // Every jump of one who sprints adds to the speed; under a low ceiling it is one too. On
        // level ground the next is ten ticks away.
        let roof = || self.guard_ceiling(p, to);
        let again = p.guard.clock.wrapping_sub(m.leapt.0) >= 9 || from[1] > m.leapt.1 + 0.4;
        let leaps = stood && !pos.on_ground && (d[1] >= may.jump * 0.4 && again || d[1] >= 0.0 && roof());
        // What it can do from the speed `v`: (flat, up).
        let from_speed = |v: [f64; 3], as_is: bool| -> (f64, f64) {
            let mut up = if as_is { v[1] } else { falls(v[1]) };
            if may.lift >= 0.0 {
                up = up.max((v[1] + (may.lift - v[1]) * 0.2) * drag);
            }
            if under {
                up = up.max(0.0);
                // (Whose jump ends on a step goes up the next one before it stands.)
                if stood || v[1] <= 0.0 || self.guard_footing(p, from) {
                    up = up.max(may.step);
                }
            }
            if stood {
                up = up.max(may.jump).max(may.step);
            }
            if self.tick < p.guard.geyser {
                up = up.max((up + 0.2).min(0.9));
            }
            if near.climbs {
                up = up.max(0.2);
            }
            if near.fluid {
                up = up.max(0.35);
            }
            if near.bubbles {
                up = up.max((v[1] + 0.1).clamp(0.7, 1.8));
            }
            if near.bounces {
                up = up.max(m.fell[0].max(m.fell[1]) + may.gravity);
            }
            // (Where its client has no land yet it falls slowly, or not at all.)
            if near.holds || p.guard.blind {
                up = up.max(0.0);
            }
            // (`makeStuckInBlock` makes one half as fast again.)
            if near.snow {
                up *= 1.5;
            }
            let high = d[1] - up - slack.up;
            // On the ground, in the air, in water.
            let leap = if leaps { 0.2 } else { 0.0 };
            let mut wide = f64::MAX;
            if !near.deep {
                // (Whose last step was on ice and whose next is off it: that glide, this grip.)
                for (glide, grip) in [(USUAL, USUAL), (near.slip, near.slip), (near.slip, near.grip)] {
                    let f = if as_is { 1.0 } else if m.ground[1] { slows(glide) } else { air };
                    let a = if stood { on_ground(may.speed, grip) } else { IN_AIR } + leap;
                    wide = wide.min(beyond(d, [v[0] * f, 0.0, v[2] * f]) - a);
                    if m.upright < 6 {
                        wide = wide.min(flat(d) - m.held.max(flat(v) * f) - a);
                    }
                }
            }
            if near.fluid {
                let a = 0.02 + (may.speed - 0.02).max(0.0) * may.water + if near.flows { 0.02 } else { 0.0 };
                let f = if as_is { 1.0 } else if may.dolphin { 0.96 } else { 0.9 };
                wide = wide.min(beyond(d, [v[0] * f, 0.0, v[2] * f]) - a);
            }
            (wide - slack_flat, high)
        };
        let sum = |e: (f64, f64)| (e.0.max(0.0), e.1.max(0.0));
        let total = |e: (f64, f64)| e.0 + e.1;
        let mut best = sum(from_speed(last, false));
        if may.glides && total(best) > 0.0 {
            // With the view as it was, and as it is.
            let views = [(pos.pitch, pos.yaw), (p.snap.pos.pitch, p.snap.pos.yaw)];
            for (pitch, yaw) in views {
                let g = motion::glide(last, pitch, yaw, may.gravity);
                let rocket = self.tick < p.guard.rocket;
                let most = motion::len2(g).sqrt().max(if rocket { 2.0 } else { 0.0 });
                let e = if rocket { ((motion::len2(d).sqrt() - most - 0.1).max(0.0), 0.0) } else { sum((beyond(d, g) - slack_flat - 0.02, d[1] - g[1].max(if under { 0.0 } else { f64::MIN }) - slack.up - 0.02)) };
                if total(e) < total(best) {
                    best = e;
                }
            }
        }
        // Others in the way shove it along.
        if best.0 > 0.0 {
            let around = p.bb().offset(d).inflate(0.4, 0.2, 0.4);
            let mut shoved = 0.0;
            self.mobs.list.any_near(&around, |m| {
                shoved += if m.alive() { SHOVE } else { 0.0 };
                false
            });
            shoved += SHOVE * self.players.values().filter(|o| o.snap.id != p.snap.id && !o.dead && o.bb().intersects(&around)).count() as f64;
            best.0 = (best.0 - shoved).max(0.0);
        }
        // Little is too little to use a push up for.
        let mut used = None;
        if total(best) > 0.02 {
            let pushes = &p.guard.pushes;
            for i in 0..pushes.len() {
                let mut v = last;
                let mut as_is = false;
                let mut burst = 0.0;
                for (n, (push, _)) in pushes.iter().enumerate().skip(i) {
                    match push {
                        Push::Set(to) => (v, as_is) = (*to, true),
                        Push::Add(by) => {
                            if !as_is {
                                let f = if m.ground[1] { slows(near.slip) } else { air };
                                (v, as_is) = ([v[0] * f, falls(v[1]), v[2] * f], true);
                            }
                            v = [v[0] + by[0], v[1] + by[1], v[2] + by[2]];
                        }
                        Push::Burst(by) => burst += by,
                        Push::Loose => burst += 1.0,
                    }
                    let mut e = from_speed(v, as_is);
                    if burst > 0.0 {
                        // (`startAutoSpinAttack` lifts who stands by 1.2.)
                        e = (e.0 - burst, e.1 - burst - 1.2);
                    }
                    let e = sum(e);
                    if total(e) + 0.02 < total(best) {
                        (best, used) = (e, Some(n));
                    }
                }
            }
        }
        // Up is once; it hangs there for all of the ticks.
        if ticks > 1 && best.1 > 0.0 {
            best.1 += (ticks - 1) as f64 * (-falls(0.0) - slack.up).max(0.0);
        }
        (best.0, best.1, used, leaps)
    }

    /// Whether there may be something the server does not know, or that moved the player.
    fn guard_excuse(&self, p: &Player, from: [f64; 3], to: [f64; 3]) -> Excuse {
        let g = &p.guard;
        let far = (0..3).map(|a| (to[a] - from[a]).abs()).fold(0.0, f64::max);
        if p.age < 40 {
            return Excuse::Shoved;
        }
        if far > 4.0 {
            return Excuse::None;
        }
        let near = self.guard_near(p, from, to);
        if near.shoves || near.unknown {
            return Excuse::Shoved;
        }
        // Boats, shulkers and the blocks of moving structures are walls that move.
        let around = p.bb().offset([0, 1, 2].map(|a| to[a] - from[a])).inflate(0.7, 0.7, 0.7);
        if self.mobs.list.any_near(&around, |m| m.solid && m.alive()) || self.structure_near(p.snap.id, &around) {
            return Excuse::Shoved;
        }
        let lo = [0, 1, 2].map(|a| (from[a].min(to[a]) - 2.5).floor() as i32);
        let hi = [0, 1, 2].map(|a| (from[a].max(to[a]) + if a == 1 { 3.5 } else { 2.5 }).floor() as i32);
        // What a plugin shows this player alone is there for its client, or gone.
        if self.mirage_near(p, lo, hi) {
            return Excuse::Shoved;
        }
        if self.eng.recent.any(g.seen, lo, hi) { Excuse::Changed } else { Excuse::None }
    }

    /// Whether something the player can stand on is under its feet at `at`.
    fn guard_footing(&self, p: &Player, at: [f64; 3]) -> bool {
        let reg = registry();
        if at[1] == at[1].floor() {
            let info = reg.info(self.bs([at[0].floor() as i32, at[1] as i32 - 1, at[2].floor() as i32]));
            if !info.has(flag::SHAPE_BY_ENTITY) && *reg.shapes[info.shape as usize] == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] {
                return true;
            }
        }
        let (wide, deep) = if p.snap.edition == Edition::Java { (0.001, 0.02) } else { (0.1, 0.1) };
        let half = p.width() / 2.0 + wide;
        let sole = Aabb { min: [at[0] - half, at[1] - deep, at[2] - half], max: [at[0] + half, at[1] + deep, at[2] + half] };
        let (walls, mut boxes) = (self.walls_for(p), Vec::new());
        let bb = Aabb::at([at[0], at[1] + deep, at[2]], p.width(), p.height());
        walls.boxes(&bb, &sole, &mut boxes);
        // (Not the wall beside it.)
        boxes.iter().any(|b| b.max[1] <= at[1] + deep)
    }

    /// Whether the player at `at` hits its head.
    fn guard_ceiling(&self, p: &Player, at: [f64; 3]) -> bool {
        let half = p.width() / 2.0 - 0.01;
        let top = at[1] + p.height().min(1.8);
        !self.walls_for(p).free(&Aabb { min: [at[0] - half, top - 0.01, at[2] - half], max: [at[0] + half, top + 0.35, at[2] + half] })
    }

    fn guard_near(&self, p: &Player, from: [f64; 3], to: [f64; 3]) -> Near {
        let mut n = Near { fluid: false, deep: false, flows: false, climbs: false, bubbles: false, bounces: false, holds: false, snow: false, shoves: false, unknown: false, slip: USUAL, grip: f32::MAX };
        let half = p.width() / 2.0 + 0.3;
        let region = Region::new(&self.world);
        let lo = [0, 1, 2].map(|a| (from[a].min(to[a]) - if a == 1 { 0.9 } else { half }).floor() as i32);
        let hi = [0, 1, 2].map(|a| (from[a].max(to[a]) + if a == 1 { p.height() + 0.1 } else { half }).floor() as i32);
        if (0..3).any(|a| hi[a] - lo[a] > 8) {
            return n;
        }
        // `getBlockPosBelowThatAffectsMyMovement`
        let (sole, half) = ((from[1] - 0.500001).floor() as i32, p.width() as f64 / 2.0);
        let trod = |c: i32, a: usize| (c as f64) < from[a] + half && (c + 1) as f64 > from[a] - half;
        for x in lo[0]..=hi[0] {
            for z in lo[2]..=hi[2] {
                if !region.loaded(x, z) {
                    n.unknown = true;
                    continue;
                }
                for y in lo[1]..=hi[1] {
                    let s = region.block(x, y, z);
                    let info = registry().info(s);
                    if info.has(flag::AIR) {
                        continue;
                    }
                    let f = fluid::felt(s);
                    if f.amount > 0 {
                        n.fluid = true;
                        n.flows |= !f.source;
                    }
                    n.slip = n.slip.max(motion::block_friction(s));
                    if y == sole && trod(x, 0) && trod(z, 2) {
                        n.grip = n.grip.min(motion::block_friction(s));
                    }
                    if climbable(s) {
                        n.climbs = true;
                    }
                    match special(s) {
                        Special::BubbleColumn => (n.fluid, n.bubbles) = (true, true),
                        Special::Slime | Special::Bed => n.bounces = true,
                        Special::PowderSnow => (n.holds, n.climbs, n.snow) = (true, true, true),
                        Special::Cobweb | Special::SweetBerryBush | Special::Honey => n.holds = true,
                        _ => {}
                    }
                    if motion::bounce_restitution(s) > 0.0 {
                        n.bounces = true;
                    }
                    let name = registry().block_of(s).name;
                    n.climbs |= name.ends_with("_trapdoor");
                    n.shoves |= name == "moving_piston" || name.ends_with("shulker_box");
                }
            }
        }
        let wet = |at: [f64; 3], up: f64| fluid::felt(region.block(at[0].floor() as i32, (at[1] + up).floor() as i32, at[2].floor() as i32)).amount > 0;
        n.deep = n.fluid && [from, to].into_iter().all(|at| wet(at, 0.1) && wet(at, 1.0));
        if n.grip == f32::MAX {
            n.grip = n.slip;
        }
        n
    }

    /// Whether the middle of a Bedrock player is in, or went through, whole blocks. (Java's
    /// clients are held to every wall: `Sim::client_went`.)
    fn guard_inside(&self, p: &Player, from: [f64; 3], to: [f64; 3]) -> bool {
        let far = (0..3).map(|a| (to[a] - from[a]).abs()).fold(0.0, f64::max);
        if far < 1.0e-9 && !p.guard.moves.stuck {
            return false;
        }
        let steps = (far / 0.5).ceil().clamp(1.0, 8.0) as i32;
        let tall = p.height();
        (1..=steps).any(|i| {
            let at = [0, 1, 2].map(|a| from[a] + (to[a] - from[a]) * i as f64 / steps as f64);
            [0.4, (tall - 0.4).max(0.4)].into_iter().any(|up| self.whole_block([at[0].floor() as i32, (at[1] + up).floor() as i32, at[2].floor() as i32]))
        })
    }

    /// A block nothing gets into or is seen through.
    pub(super) fn whole_block(&self, at: [i32; 3]) -> bool {
        let state = self.bs(at);
        let info = registry().info(state);
        info.has(flag::SOLID_RENDER) && crate::data::reloaded::suffocates(state) && *registry().shapes[info.shape as usize] == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    }

    /// Who says that it stands on something in the middle of a fall goes on falling, and who
    /// lies where it fell has come down, whatever it says.
    fn guard_landing(&mut self, id: i32, pos: &mut Pos, ticks: u32) {
        if pos.on_ground && let Some(p) = self.players.get_mut(&id) {
            p.guard.unheard = false;
        }
        // (Who says so all the way down has never fallen far.)
        let far = |p: &Player| p.fall_distance > 1.5 || pos.on_ground && pos.y - p.snap.pos.y < -0.25;
        let falls = |p: &Player| far(p) || pos.on_ground && (p.fall_distance > 0.0 || pos.y < p.snap.pos.y) && self.guard_undoes(p);
        // (Who falls towards a moving structure goes along with it, but has not come down yet: a word for
        // it in every other tick would end the fall. Bedrock's players go along only from its floor on.)
        let aboard = |p: &Player| self.on_structure(id) && (!pos.on_ground || p.snap.edition == Edition::Bedrock || self.has_landed(id));
        let looks = |p: &Player| self.guard_looks_aboard(p) && !aboard(p);
        let Some(p) = self.players.get(&id).filter(|p| falls(p) && looks(p) && !p.may_fly()) else {
            if let Some(p) = self.players.get_mut(&id) {
                p.guard.moves.rested = 0;
            }
            return;
        };
        let (at, from, fell) = ([pos.x, pos.y, pos.z], p.feet(), p.fall_distance);
        if pos.on_ground {
            let half = p.width() / 2.0 + 0.35;
            let around = Aabb { min: [at[0] - half, at[1] - 0.6, at[2] - half], max: [at[0] + half, at[1] + 0.2, at[2] + half] };
            if !self.walls_for(p).free(&around) || self.guard_excuse(p, from, at) != Excuse::None || p.guard.moves.ease > 0 {
                return;
            }
            // (A little of a fall is nothing to tell of, but many of them are a long one.)
            if !far(p) || self.guard_wrong(id, Wrong::Landing, || format!("after {fell:.1} blocks at {:.2} {:.2} {:.2}", at[0], at[1], at[2])) {
                pos.on_ground = false;
            }
        } else if p.guard.moves.sprang && !p.guard.unheard {
            pos.on_ground = self.guard_wrong(id, Wrong::Landing, || format!("goes up from the ground after {fell:.1} blocks at {:.2} {:.2} {:.2} and says nothing of it", at[0], at[1], at[2]));
        } else if (at[1] - from[1]).abs() < 1.0e-3 && !p.guard.unheard && self.held_up(id) {
            let Some(p) = self.players.get_mut(&id) else { return };
            p.guard.moves.rested += ticks;
            if p.guard.moves.rested >= RESTS {
                p.guard.moves.rested = 0;
                pos.on_ground = self.guard_wrong(id, Wrong::Landing, || format!("lies still after {fell:.1} blocks at {:.2} {:.2} {:.2} and says nothing of it", at[0], at[1], at[2]));
            }
        } else if let Some(p) = self.players.get_mut(&id) {
            p.guard.moves.rested = 0;
        }
    }

    /// Back to where the player was in order, and as far down from there as it would have
    /// fallen since.
    fn guard_back(&mut self, id: i32, look: Pos) {
        let dim = self.dim();
        let Some(p) = self.players.get(&id) else { return };
        let old = p.snap.pos;
        let good = p.guard.good.filter(|g| g.dim == dim && motion::len2([g.at[0] - old.x, g.at[1] - old.y, g.at[2] - old.z]) < 64.0 * 64.0);
        let good = good.unwrap_or(Good { at: p.feet(), up: 0.0, fell: p.fall_distance, clock: p.guard.clock, dim });
        let may = p.guard.may(p.guard_limits());
        let ticks = (p.guard.clock.wrapping_sub(good.clock) as i32).clamp(1, 100);
        let near = self.guard_near(p, good.at, good.at);
        let mut down = 0.0;
        if !near.fluid && !near.climbs && !near.holds && !near.unknown && may.lift < 0.0 {
            let mut v = good.up.min(0.0);
            for _ in 0..ticks {
                v = (v - may.gravity) * 0.98;
                down += v.min(0.0);
            }
        }
        let bb = Aabb::at(good.at, p.width(), p.height());
        let d = [0.0, down, 0.0];
        let mut boxes = Vec::new();
        self.walls_for(p).boxes(&bb, &motion::expand_towards(&bb, d), &mut boxes);
        let (asked, down) = (down, if down < 0.0 { motion::collide_with(d, &bb, &boxes)[1] } else { 0.0 });
        let to = Pos { x: good.at[0], y: good.at[1] + down, z: good.at[2], on_ground: false, ..old };
        let Some(p) = self.players.get_mut(&id) else { return };
        p.snap.pos = to;
        // (What it fell beyond that is a fall no more; what it did not fall it does now.)
        p.fall_distance = good.fell;
        self.player_falls(id, Pos { y: good.at[1], ..to }, Pos { on_ground: down != asked, ..to });
        if self.players.get(&id).is_none_or(|p| p.dead) {
            return;
        }
        self.put_back(id, look);
        if let Some(p) = self.players.get_mut(&id) {
            let g = &mut p.guard;
            g.placed = p.placed.load(Ordering::Relaxed);
            g.good = Some(Good { at: [to.x, to.y, to.z], up: down.max(-0.1), fell: p.fall_distance, clock: g.clock, dim });
            g.moves = Moves { debt: g.moves.debt, stuck: g.moves.stuck, risen: true, ..Moves::placed(may.speed) };
        }
    }
}
