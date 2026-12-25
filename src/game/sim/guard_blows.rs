//! Blows, digging and clicks on blocks, held to what a client can do: it hits, digs and uses
//! what it looks at, one thing in each of its ticks, no further away than its arm is long and
//! nothing behind a wall; and digging takes the time it takes.
//!
//! The client sees everybody where they were a moment ago, and says what it did a moment later:
//! what it aimed at is looked for all along the way of its target since then.

use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::guard::{Act, Guard, Wrong};

/// Further than a client's own reach: its picture is between two ticks, and hit boxes are a
/// little larger to some weapons.
const REACH_JAVA: f64 = 0.3;
/// Bedrock's clients also take a hit for one that has just gone.
const REACH_BEDROCK: f64 = 0.9;
/// Eyes of one who stands, sneaks, and swims or glides: which it was a tick ago nobody knows.
const EYES: [f64; 3] = [1.62, 1.27, 0.4];
/// Ticks of digging a client may be ahead before its blocks have to wait.
const SAVED_JAVA: f32 = 10.0;
const SAVED_BEDROCK: f32 = 20.0;

impl Player {
    /// Where the eyes may have been when the client did what it says now.
    fn guard_eyes(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        let (at, by, scale) = (self.feet(), self.guard.moves.vel, self.scale());
        let by = if crate::game::mob::motion::len2(by) > 16.0 { [0.0; 3] } else { by };
        [0.0, 0.5, 1.0].into_iter().flat_map(move |back| EYES.map(|up| [at[0] - by[0] * back, at[1] - by[1] * back + up * scale, at[2] - by[2] * back]))
    }
}

impl Sim {
    /// Whether a blow is one the player's client can have struck.
    pub(super) fn guard_blow(&mut self, id: i32, target: i32) -> bool {
        let Some(p) = self.players.get(&id).filter(|p| p.guard.on && self.s.guard.combat != Act::Off && !p.dead && p.gamemode != 3 && id != target) else { return true };
        let (java, clock) = (p.snap.edition == Edition::Java, p.guard.clock);
        let before = p.guard.blow;
        let counts = p.guard.counts;
        if let Some(p) = self.players.get_mut(&id) {
            p.guard.blow = Some((clock, target));
            // (How late it sees others is worth knowing now.)
            p.guard.wants_fence = true;
        }
        // One look, one target: all clicks of a tick go where the last picture had the crosshair.
        if java && counts && before.is_some_and(|(at, whom)| at == clock && whom != target) && self.guard_wrong(id, Wrong::ManyAtOnce, || format!("{target} in the same tick as {}", before.map_or(0, |b| b.1))) {
            return false;
        }
        let Some(p) = self.players.get(&id) else { return true };
        let late = p.sees_late();
        if late >= Guard::TRAIL {
            return true;
        }
        let Some((boxes, loose)) = self.guard_seen(target, late) else { return true };
        let reach = match p.inv.held().attack_range() {
            Some(r) => {
                let (_, far) = r.of_player(p.gamemode == 1);
                (far + r.margin).max(p.entity_reach())
            }
            None => p.entity_reach(),
        };
        let creative = p.gamemode == 1;
        let slack = if java { REACH_JAVA } else { REACH_BEDROCK } * self.s.guard.tolerance.max(1.0) + loose;
        let far = p.guard_eyes().flat_map(|e| boxes.iter().map(move |b| super::melee::distance_to_box(e, b))).fold(f64::MAX, f64::min);
        // (Creative players of Bedrock reach as far as they build.)
        if far > reach + slack && (java || !creative) && self.guard_wrong(id, Wrong::Reach, || format!("{far:.2} blocks at least, and the reach is {reach:.1}")) {
            return false;
        }
        if self.guard_walled(id, &boxes) && self.guard_wrong(id, Wrong::ThroughWall, || format!("{far:.2} blocks away")) {
            return false;
        }
        true
    }

    /// Where the player's client may have seen `target`, up to `late` ticks ago, and how much
    /// further off it may have been.
    fn guard_seen(&self, target: i32, late: usize) -> Option<(Vec<Aabb>, f64)> {
        if let Some(t) = self.players.get(&target) {
            let (w, h) = (t.width().max(0.6 * t.scale()), t.height().max(1.8 * t.scale()));
            let mut last = Aabb::at(t.feet(), w, h);
            let mut boxes = vec![last];
            for at in t.guard.trail.iter().take(late) {
                let b = Aabb::at(*at, w, h);
                // Between two ticks it is seen on the way.
                boxes.push(if last.inflate(3.0, 3.0, 3.0).intersects(&b) { Aabb { min: [0, 1, 2].map(|a| b.min[a].min(last.min[a])), max: [0, 1, 2].map(|a| b.max[a].max(last.max[a])) } } else { b });
                last = b;
            }
            return Some((boxes, 0.0));
        }
        let bb = self.target_of(target).map(|t| t.bb).or_else(|| self.entity_box_now(target))?;
        let speed = match self.mobs.list.get(&target) {
            // (Who rides goes as fast as what it rides.)
            Some(m) if m.vehicle.is_some() => return None,
            Some(m) => crate::game::mob::motion::len2(m.vel).sqrt(),
            None => 0.5,
        };
        Some((vec![bb], 0.5 + (speed + 0.1) * late as f64))
    }

    /// Whether whole blocks are between every place the player's eyes may have been at and
    /// every part of the target.
    fn guard_walled(&self, id: i32, boxes: &[Aabb]) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let some = [0, boxes.len() / 2, boxes.len() - 1];
        let mut all: Option<Aabb> = None;
        for eye in p.guard_eyes() {
            for b in some.map(|i| &boxes[i]) {
                let near = [0, 1, 2].map(|a| eye[a].clamp(b.min[a], b.max[a]));
                let points = (0..27).map(|i| [i % 3, i / 3 % 3, i / 9]).map(|c| [0, 1, 2].map(|a| b.min[a] + (b.max[a] - b.min[a]) * (0.02 + 0.48 * c[a] as f64)));
                if std::iter::once(near).chain(points).any(|to| self.guard_sees(eye, to)) {
                    return false;
                }
                let way = Aabb { min: [0, 1, 2].map(|a| eye[a].min(b.min[a])), max: [0, 1, 2].map(|a| eye[a].max(b.max[a])) };
                all = Some(all.map_or(way, |o| Aabb { min: [0, 1, 2].map(|a| o.min[a].min(way.min[a])), max: [0, 1, 2].map(|a| o.max[a].max(way.max[a])) }));
            }
        }
        // (What was built there a moment ago was not there for it, nor may be what plugins show it otherwise.)
        all.is_some_and(|b| {
            let (lo, hi) = (b.min.map(|c| c.floor() as i32), b.max.map(|c| c.floor() as i32));
            !self.eng.recent.any(p.guard.seen.min(self.tick.saturating_sub(p.sees_late() as u64)), lo, hi) && !self.mirage_near(p, lo, hi)
        })
    }

    fn guard_sees(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        let d = [0, 1, 2].map(|a| to[a] - from[a]);
        let steps = (crate::game::mob::motion::len2(d).sqrt() / 0.2).ceil().clamp(1.0, 64.0) as i32;
        let mut last = None;
        (0..=steps).all(|i| {
            let at = [0, 1, 2].map(|a| (from[a] + d[a] * i as f64 / steps as f64).floor() as i32);
            // (Eyes in a block see out of it.)
            std::mem::replace(&mut last, Some(at)) == Some(at) || i == 0 || !self.whole_block(at)
        })
    }

    /// Whether whole blocks are on all sides of `at`, and have been for a while: nobody can
    /// point at it.
    fn guard_hidden(&self, p: &Player, at: [i32; 3]) -> bool {
        const SIDES: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
        if !SIDES.iter().all(|s| self.whole_block([at[0] + s[0], at[1] + s[1], at[2] + s[2]])) {
            return false;
        }
        // (Not for one who is in a block, who sees out of it on all sides.)
        let near = p.guard_eyes().any(|e| (0..3).all(|a| (e[a] - at[a] as f64 - 0.5).abs() < 1.6));
        let digs = [&p.dig, &p.late_dig].into_iter().flatten().any(|d| (d.x - at[0]).abs() + (d.y - at[1]).abs() + (d.z - at[2]).abs() == 1);
        let since = p.guard.seen.min(self.tick.saturating_sub(p.sees_late() as u64));
        let (lo, hi) = (at.map(|c| c - 1), at.map(|c| c + 1));
        !near && !digs && !self.eng.recent.any(since, lo, hi) && !self.mirage_near(p, lo, hi)
    }

    /// Whether a client can have begun, or finished, to dig `at`. What is finished too soon
    /// breaks all the same, when its time has come (`guard_too_soon`).
    pub(super) fn guard_dig(&mut self, id: i32, action: Dig, at: [i32; 3], state: u16) -> bool {
        let Some(p) = self.players.get(&id).filter(|p| action == Dig::Start && p.guard.on && self.s.guard.blocks != Act::Off) else { return true };
        if self.guard_hidden(p, at) {
            return !self.guard_wrong(id, Wrong::HiddenBlock, || format!("begins to dig at {} {} {}", at[0], at[1], at[2]));
        }
        let java = p.snap.edition == Edition::Java;
        let at_once = !registry().info(state).has(flag::AIR) && (p.gamemode == 1 || p.survival_like() && destroy_progress(&self.world, p, state) >= 1.0);
        let tolerance = self.s.guard.tolerance.max(1.0) as f32;
        let Some(p) = self.players.get_mut(&id) else { return true };
        let g = &mut p.guard;
        (g.digs.at, g.digs.began) = (Some(at), g.clock);
        if !at_once || !g.counts {
            return true;
        }
        // One block in a tick at most.
        let gone = g.clock.wrapping_sub(g.digs.burst_at) as i32;
        if gone != 0 {
            g.digs.burst = (g.digs.burst - gone.max(0) as f32).max(0.0);
            g.digs.burst_at = g.clock;
        }
        g.digs.burst += 1.0;
        let most = if java { 3.0 } else { 6.0 } * tolerance;
        if g.digs.burst <= most {
            return true;
        }
        g.digs.burst = most;
        !self.guard_wrong(id, Wrong::DigSpeed, || format!("one block after another at {} {} {}", at[0], at[1], at[2]))
    }

    /// Whether the client took less time to dig `at` than there is to it, time and again.
    pub(super) fn guard_too_soon(&mut self, id: i32, at: [i32; 3], state: u16) -> bool {
        let Some(p) = self.players.get(&id).filter(|p| p.guard.on && p.guard.counts && self.s.guard.blocks != Act::Off && p.guard.digs.at == Some(at)) else { return false };
        // (At its best: whether it stood in water or jumped meanwhile is not known.)
        let best = destroy_progress_at_best(&self.world, p, state);
        if best <= 0.0 {
            return false;
        }
        let java = p.snap.edition == Edition::Java;
        let most = if java { SAVED_JAVA } else { SAVED_BEDROCK } * self.s.guard.tolerance.max(0.1) as f32;
        let Some(p) = self.players.get_mut(&id) else { return false };
        let g = &mut p.guard;
        let took = g.clock.wrapping_sub(g.digs.began).wrapping_add(1) as f32;
        let gone = g.clock.wrapping_sub(g.digs.looked) as i32;
        g.digs.looked = g.clock;
        g.digs.saved = (g.digs.saved - gone.max(0) as f32 * 0.05).max(0.0) + (1.0 / best - took - 1.0).max(0.0);
        if g.digs.saved <= most {
            return false;
        }
        g.digs.saved = most;
        self.guard_wrong(id, Wrong::DigSpeed, || format!("in {took} ticks what takes {:.1}", 1.0 / best))
    }

    /// Whether a client can point at this side of a block.
    pub(super) fn guard_click(&mut self, id: i32, at: [i32; 3], face: u8) -> bool {
        let Some(p) = self.players.get(&id).filter(|p| p.guard.on && self.s.guard.blocks != Act::Off && p.gamemode != 3) else { return true };
        if self.guard_hidden(p, at) {
            return !self.guard_wrong(id, Wrong::HiddenBlock, || format!("clicks at {} {} {}", at[0], at[1], at[2]));
        }
        // (Bedrock's players build in front of the block they stand on without seeing its side.)
        if p.snap.edition != Edition::Java || !self.whole_block(at) || self.mirage_near(p, at, at) {
            return true;
        }
        let (axis, up) = ([1, 1, 2, 2, 0, 0][face as usize % 6], face % 2 == 1);
        let plane = (at[axis] + up as i32) as f64;
        let behind = |e: [f64; 3]| {
            let off = if up { plane - e[axis] } else { e[axis] - plane };
            off > 0.15 && !(0..3).all(|a| (at[a] as f64 - 0.3..=at[a] as f64 + 1.3).contains(&e[a]))
        };
        if !p.guard_eyes().all(behind) {
            return true;
        }
        !self.guard_wrong(id, Wrong::FarSide, || format!("side {face} of {} {} {}", at[0], at[1], at[2]))
    }
}
