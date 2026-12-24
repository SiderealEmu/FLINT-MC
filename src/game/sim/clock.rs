//! When the game's ticks are due (vanilla `MinecraftServer.runServer`): ticks that something held
//! up are run right after each other until the game is on time again. Only a game that has fallen
//! far behind lets them go.

use std::time::Duration;
use tokio::time::Instant;

/// How far behind the game may be, on top of 20 ticks (vanilla `OVERLOADED_THRESHOLD_NANOS`).
const FAR_BEHIND: Duration = Duration::from_secs(1);
/// How long nothing is let go afterwards, on top of 100 ticks (`OVERLOADED_WARNING_INTERVAL_NANOS`).
const PATIENCE: Duration = Duration::from_secs(10);

pub(super) struct Clock {
    /// When the next tick is due.
    pub next: Instant,
    /// When ticks were let go the last time.
    let_go: Option<Instant>,
}

impl Clock {
    pub fn new(now: Instant) -> Clock {
        Clock { next: now, let_go: None }
    }

    /// The game stood still on purpose: nothing is owed.
    pub fn restart(&mut self, now: Instant) {
        *self = Clock { next: now, let_go: Some(now) };
    }

    /// A tick starts, so the one after it is due a period later. How far the game was behind, and
    /// how many ticks that is, if they are let go.
    pub fn tick(&mut self, now: Instant, period: Duration) -> Option<(Duration, u32)> {
        let behind = now.saturating_duration_since(self.next);
        let mut lost = None;
        if behind > FAR_BEHIND + 20 * period && self.let_go.is_none_or(|then| self.next.saturating_duration_since(then) >= PATIENCE + 100 * period) {
            let ticks = (behind.as_nanos() / period.as_nanos().max(1)).min(u32::MAX as u128) as u32;
            self.next += ticks * period;
            self.let_go = Some(self.next);
            lost = Some((behind, ticks));
        }
        self.next += period;
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(50);

    /// Runs the clock for a while: `held_up` says how long the work before tick `n` takes. The
    /// milliseconds at which the ticks started, and how many were let go.
    fn run(ticks: u32, held_up: impl Fn(u32) -> u64) -> (Vec<u64>, u32) {
        let start = Instant::now();
        let (mut now, mut clock, mut at, mut lost) = (start, Clock::new(start), Vec::new(), 0);
        for n in 0..ticks {
            now = now.max(clock.next) + Duration::from_millis(held_up(n));
            at.push((now - start).as_millis() as u64);
            lost += clock.tick(now, TICK).map_or(0, |l| l.1);
        }
        (at, lost)
    }

    #[test]
    fn late_ticks_are_made_up_for() {
        // A command of 230 ms before the third tick: that one and the next four start as soon as
        // they can, and the one after them is on time.
        assert_eq!(run(10, |n| if n == 2 { 230 } else { 0 }), (vec![0, 50, 330, 330, 330, 330, 330, 350, 400, 450], 0));
        // Half a tick late is made up for within the next.
        assert_eq!(run(4, |n| if n == 1 { 25 } else { 0 }), (vec![0, 75, 100, 150], 0));
    }

    #[test]
    fn who_is_far_behind_lets_ticks_go() {
        // Two seconds are made up for, and a little more is not.
        let (at, lost) = run(60, |n| if n == 1 { 2000 } else { 0 });
        assert_eq!((at[59], lost), (59 * 50, 0));
        let (at, lost) = run(60, |n| if n == 1 { 2030 } else { 0 });
        assert_eq!((at[1], at[2], at[3], lost), (2080, 2100, 2150, 40));
        // Always too slow: only every 15 seconds.
        let (_, lost) = run(400, |_| 100);
        assert_eq!(lost, 41 + 301);
    }

    #[test]
    fn a_rest_owes_nothing() {
        let start = Instant::now();
        let mut clock = Clock::new(start);
        clock.tick(start, TICK);
        let later = start + Duration::from_secs(3600);
        clock.restart(later);
        assert_eq!(clock.tick(later, TICK), None);
        assert_eq!(clock.next, later + TICK);
    }
}
