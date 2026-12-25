//! The picture a plugin fills the screen with (`plugin::pictures`, `FULL_BAR`): the title of a boss
//! bar, which may be a hundred kilobytes. Whoever pans over a map is shown ten a second, and a slow
//! line would fall further behind with each. So the client is asked for a word after each picture,
//! and gets the next, which is always the newest there is, only when there is room for it.

use super::Play;
use crate::game::command_out::BossOp;
use crate::java::packets::cb;
use crate::net::buf::Put;
use crate::plugin::{FullPicture, pictures};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the client is asked with. (The simulation counts its questions up from zero, those of
/// `Event::Fence` down from -1.)
pub(super) const ASKED: i32 = i32::MIN;
/// A client that leaves the question open for this long is one that answers none.
const PATIENCE: Duration = Duration::from_secs(10);
/// Pictures do not change more often than this, however quick the line is.
const APART: Duration = Duration::from_millis(50);
/// This many may be on the way, however far it is.
const MOST: usize = 8;

#[derive(Default)]
pub(super) struct Full {
    /// The newest, when the client was not sent it yet.
    next: Option<Arc<FullPicture>>,
    /// The one it was sent last.
    last: Option<Arc<FullPicture>>,
    /// When those went that it has not answered yet.
    away: VecDeque<Instant>,
    answered: Option<Instant>,
    /// How long the line had to do with the last one that it answered.
    took: Option<Duration>,
}

impl Full {
    /// A plugin shows this now, or nothing any more: then the bar that carries it goes at once, if
    /// the client has one.
    fn show(&mut self, picture: Option<&Arc<FullPicture>>) -> Option<BossOp> {
        self.next = picture.filter(|p| !self.last.as_ref().is_some_and(|l| same(l, p))).cloned();
        if picture.is_some() {
            return None;
        }
        self.last.take().map(|_| BossOp::Remove)
    }

    /// The client has seen everything up to the picture that went first of those on the way.
    /// `trip`: a round trip on an empty line.
    pub fn seen(&mut self, now: Instant, trip: Duration) {
        let Some(sent) = self.away.pop_front() else { return };
        // It waited behind the one before.
        let from = self.answered.map_or(sent + trip, |a| a.max(sent + trip));
        self.took = Some(now.saturating_duration_since(from));
        self.answered = Some(now);
    }

    /// As many are on the way as the way is long, and one.
    fn room(&self, trip: Duration) -> bool {
        let more = self.took.map_or(0, |t| trip.as_millis() / t.max(APART).as_millis());
        self.away.len() <= (more as usize).min(MOST - 1)
    }

    /// The change of the bar to send now, if any.
    fn next(&mut self, now: Instant, trip: Duration) -> Option<BossOp> {
        self.next.as_ref()?;
        while self.away.front().is_some_and(|sent| now.duration_since(*sent) >= PATIENCE) {
            self.away.pop_front();
        }
        if !self.room(trip) {
            return None;
        }
        let picture = self.next.take()?;
        let name = pictures::full_text(&picture);
        self.away.push_back(now);
        Some(match self.last.replace(picture) {
            None => BossOp::Add { name, progress: 0.0, color: pictures::BLANK_BAR, style: 0, flags: 0 },
            Some(_) => BossOp::Name(name),
        })
    }

    /// When to look again if the client says nothing.
    pub fn deadline(&self) -> Option<Instant> {
        self.next.as_ref()?;
        self.away.front().map(|sent| *sent + PATIENCE)
    }
}

fn same(a: &FullPicture, b: &FullPicture) -> bool {
    (a.width, a.height, a.scale) == (b.width, b.height, b.scale) && a.pixels == b.pixels
}

impl Play {
    pub(super) fn full_picture(&mut self, picture: Option<&Arc<FullPicture>>) {
        if let Some(op) = self.full.show(picture) {
            self.change_bar(&pictures::FULL_BAR, &op);
        }
    }

    /// Runs after every turn of the connection's loop.
    pub(super) fn full_picture_turn(&mut self, now: Instant) {
        let trip = self.tune.tuner.trip();
        if let Some(op) = self.full.next(now, trip) {
            self.change_bar(&pictures::FULL_BAR, &op);
            self.c.send(cb::PING, |b| b.i32_be(ASKED));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(n: u32) -> Arc<FullPicture> {
        Arc::new(FullPicture { width: 1, height: 1, scale: 1, pixels: vec![n] })
    }

    /// Someone pans for ten seconds, ten pictures a second, over a line that needs `each` for one
    /// and is `trip` long. How many they see, and how old the last one is when it is there.
    fn pan(each: u64, trip: u64) -> (usize, u64) {
        let (t0, trip) = (Instant::now(), Duration::from_millis(trip));
        let mut full = Full::default();
        let mut answers: VecDeque<u64> = VecDeque::new();
        let (mut free, mut seen, mut last) = (0, 0, 0);
        for ms in 0..60_000 {
            let now = t0 + Duration::from_millis(ms);
            if ms < 10_000 && ms % 100 == 0 {
                assert!(full.show(Some(&picture(ms as u32))).is_none());
            }
            while answers.front().is_some_and(|t| *t <= ms) {
                answers.pop_front();
                full.seen(now, trip);
            }
            if full.next(now, trip).is_some() {
                free = free.max(ms) + each;
                answers.push_back(free + trip.as_millis() as u64);
                (seen, last) = (seen + 1, free);
            }
        }
        assert!(full.next.is_none(), "the newest came in the end");
        (seen, last.saturating_sub(9_900))
    }

    #[test]
    fn a_slow_line_gets_fewer_pictures_and_no_old_ones() {
        // At home: all of them.
        assert_eq!(pan(1, 1), (100, 1));
        // Far away on a good line: nearly all of them.
        let (seen, late) = pan(20, 300);
        assert!(seen >= 90 && late <= 100, "{seen} {late}");
        // 84 kB each on 1.5 Mbit/s: those there is room for, the last one within a second.
        let (seen, late) = pan(450, 60);
        assert!((18..=23).contains(&seen) && late <= 1000, "{seen} {late}");
        // A line that is slow and far.
        let (seen, late) = pan(450, 500);
        assert!((18..=23).contains(&seen) && late <= 1500, "{seen} {late}");
    }

    #[test]
    fn a_picture_goes_at_once_and_the_same_is_not_sent_again() {
        let (now, trip) = (Instant::now(), Duration::ZERO);
        let mut full = Full::default();
        assert!(full.show(None).is_none(), "there was none");
        full.show(Some(&picture(1)));
        assert!(matches!(full.next(now, trip), Some(BossOp::Add { .. })));
        full.seen(now, trip);
        full.show(Some(&picture(1)));
        assert!(full.next(now, trip).is_none());
        full.show(Some(&picture(2)));
        assert!(matches!(full.next(now, trip), Some(BossOp::Name(_))));
        // The third waits for the second, and never comes if the plugin takes all away.
        full.show(Some(&picture(3)));
        assert!(full.next(now, trip).is_none());
        assert_eq!(full.deadline(), Some(now + PATIENCE));
        assert!(matches!(full.show(None), Some(BossOp::Remove)));
        assert!(full.next(now + PATIENCE, trip).is_none() && full.deadline().is_none());
        // Back to what the client has: what waited is not wanted any more.
        full.show(Some(&picture(4)));
        assert!(matches!(full.next(now + PATIENCE, trip), Some(BossOp::Add { .. })), "a client that answers nothing gets one now and then");
        full.show(Some(&picture(5)));
        full.show(Some(&picture(4)));
        assert!(full.deadline().is_none());
    }
}
