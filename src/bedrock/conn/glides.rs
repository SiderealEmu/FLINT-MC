//! Displays that take their time to get somewhere (`teleport_duration`).
//!
//! A Java client takes a display evenly to where it is told to be, in as many ticks as the display says.
//! Bedrock takes every actor there in about three, and then lets it stand until it hears more. What goes
//! on all the time and is told of it every four ticks (the helm of an airship) jumps along, beside a hull whose
//! blocks are told of their places every two. So a client hears of such a display every two ticks too, each
//! time of the place where Java has it by then.

use super::super::mobs::Shown;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{id as ty, meta as m};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(50);
/// A client is told where it is this often.
const EVERY: Duration = TICK.saturating_mul(2);
/// What has so little of its time left is there.
const NEARLY: Duration = Duration::from_millis(25);
/// Java does not glide farther than this.
const FAR: f64 = 64.0;

/// A place and the two angles of a display.
#[derive(Clone, Copy, Debug, PartialEq)]
struct At([f64; 3], [f32; 2]);

impl At {
    fn to(self, end: At, share: f64) -> At {
        let turn = |i: usize| self.1[i] + ((end.1[i] - self.1[i] + 180.0).rem_euclid(360.0) - 180.0) * share as f32;
        if share >= 1.0 { end } else { At([0, 1, 2].map(|i| self.0[i] + (end.0[i] - self.0[i]) * share), [turn(0), turn(1)]) }
    }

    /// Whether anybody could see the difference.
    fn is_about(self, other: At) -> bool {
        (0..3).all(|i| (self.0[i] - other.0[i]).abs() < 1e-3) && (0..2).all(|i| (self.1[i] - other.1[i]).abs() < 0.05)
    }
}

struct Glide {
    from: At,
    to: At,
    start: Instant,
    takes: Duration,
    next: Instant,
}

impl Glide {
    fn at(&self, now: Instant) -> At {
        let gone = now.saturating_duration_since(self.start) + NEARLY;
        self.from.to(self.to, if gone >= self.takes { 1.0 } else { (gone - NEARLY).as_secs_f64() / self.takes.as_secs_f64() })
    }
}

#[derive(Default)]
pub(super) struct Glides(BTreeMap<i32, Glide>);

impl Glides {
    /// A display that the client has at `has` is to be at `to` in so long. Where it is now, if the client has
    /// to hear of that.
    fn go(&mut self, id: i32, has: At, to: At, takes: Duration, now: Instant) -> Option<At> {
        let from = self.0.get(&id).map_or(has, |g| g.at(now));
        self.0.insert(id, Glide { from, to, start: now, takes, next: now + EVERY.min(takes) });
        (!from.is_about(has)).then_some(from)
    }

    /// Where the displays are that the client is to hear of now.
    fn due(&mut self, now: Instant) -> Vec<(i32, At)> {
        let mut out = Vec::new();
        self.0.retain(|id, g| {
            if g.next > now {
                return true;
            }
            let at = g.at(now);
            out.push((*id, at));
            g.next = (g.next + EVERY).max(now + TICK).min((g.start + g.takes).max(now));
            at != g.to
        });
        out
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.0.values().map(|g| g.next).min()
    }

    pub fn forget(&mut self, id: i32) {
        self.0.remove(&id);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// How long a display takes to get to a new place, if a client has to be led there.
fn takes(shown: &Shown) -> Option<Duration> {
    let d = shown.display.as_ref().filter(|d| d.piece.is_none())?;
    if !matches!(d.ty, ty::BLOCK_DISPLAY | ty::ITEM_DISPLAY | ty::TEXT_DISPLAY) {
        return None;
    }
    let ticks = d.get(m::DISPLAY_POS_ROT_INTERPOLATION_DURATION).as_int();
    (ticks >= 2).then(|| TICK * ticks.min(59) as u32)
}

fn told(id: i32, ty: u16, has: [f64; 3], at: At) -> MobUpdate {
    MobUpdate::Move { id, ty, from: has, to: at.0, pos: true, rot: true, sync: false, near: false, yaw: at.1[0], pitch: at.1[1], head_yaw: at.1[0], on_ground: false, path: Default::default() }
}

impl super::Conn {
    /// A display is to go somewhere and to take its time: what the client hears of that now, if anything.
    /// None: it goes there as anything else does.
    pub(super) fn glide(&mut self, u: &MobUpdate) -> Option<Option<MobUpdate>> {
        let MobUpdate::Move { id, ty, to, pos, rot, sync, yaw, pitch, .. } = u else {
            return None;
        };
        let shown = self.mobs.get_mut(id)?;
        let far = (0..3).any(|i| (shown.pos[i] - to[i]).abs() > FAR);
        let Some(takes) = takes(shown).filter(|_| !far) else {
            shown.led = false;
            self.glides.forget(*id);
            return None;
        };
        shown.led = true;
        let has = At(shown.pos, [shown.yaw, shown.pitch]);
        // (What does not change goes on to where it was to be.)
        let end = self.glides.0.get(id).map_or(has, |g| g.to);
        let end = At(if *pos || *sync { *to } else { end.0 }, if *rot || *sync { [*yaw, *pitch] } else { end.1 });
        if end.is_about(has) && !self.glides.0.contains_key(id) {
            return Some(None);
        }
        let now = self.glides.go(*id, has, end, takes, Instant::now());
        Some(now.map(|at| told(*id, *ty, has.0, at)))
    }

    /// The displays under way go on.
    pub(super) fn glides_turn(&mut self) {
        let now = Instant::now();
        if self.glides.deadline().is_none_or(|d| d > now) {
            return;
        }
        let (mut out, mut reseat) = (Vec::new(), Vec::new());
        for (id, at) in self.glides.due(now) {
            let Some(shown) = self.mobs.get(&id) else {
                continue;
            };
            let u = told(id, shown.ty, shown.pos, at);
            self.tell_mob_update(&u, &mut out, &mut reseat);
        }
        self.send_all(out);
        for v in reseat {
            self.sync_links(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A helm that is told of a new place every four ticks goes as far in any two of them, on a straight course and
    /// in a bend, and is where it was sent when it is not told any more.
    #[test]
    fn what_is_told_now_and_then_goes_on_evenly() {
        let (t0, mut g) = (Instant::now(), Glides::default());
        let place = |tick: u32| At([0.2 * tick as f64, 64.0, 0.0], [350.0 + tick as f32, 0.0]);
        let mut has = place(0);
        let mut ways: Vec<(u32, At)> = Vec::new();
        for tick in 0..=48 {
            let now = t0 + TICK * tick + Duration::from_millis(tick as u64 % 3);
            // (Its plugin says every four ticks where it is, and clients are to have it there when it says so again.)
            let news = (tick % 4 == 0 && tick < 40).then(|| g.go(7, has, place(tick), TICK * 4, now)).flatten().map(|at| (7, at));
            for (_, at) in news.into_iter().chain(g.due(now)) {
                has = at;
                ways.push((tick, at));
            }
        }
        assert!(has.is_about(place(36)) && g.deadline().is_none(), "{has:?}");
        let steady: Vec<_> = ways.iter().filter(|w| (8..36).contains(&w.0)).collect();
        assert!(steady.len() >= 13, "{}", steady.len());
        for (tick, at) in steady {
            // Four ticks behind, as on Java.
            let want = place(tick - 4);
            assert!((at.0[0] - want.0[0]).abs() < 0.05 && (at.1[0] - want.1[0]).abs() < 0.3, "tick {tick}: {at:?}, not {want:?}");
        }
    }

    /// One that is told of every tick is never behind by more than its time.
    #[test]
    fn and_so_does_what_is_told_all_the_time() {
        let (t0, mut g) = (Instant::now(), Glides::default());
        let place = |tick: u32| At([0.5 * tick as f64, 0.0, 0.0], [0.0; 2]);
        let mut has = place(0);
        for tick in 0..60 {
            let now = t0 + TICK * tick;
            let news = g.go(1, has, place(tick), TICK * 3, now).map(|at| (1, at));
            news.into_iter().chain(g.due(now)).for_each(|(_, at)| has = at);
            assert!(place(tick).0[0] - has.0[0] < 2.1, "tick {tick}: {has:?}");
        }
    }
}
