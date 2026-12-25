//! What plugins do at times of the day and days of the week (`schedule-at`): `on_timer` comes when the
//! clock on the wall shows them.

use crate::wall::{self, When};

/// How late one may be, in seconds. The machine slept, or its clock was put forward: what was to be in
/// between is over.
const LATE: i64 = 60;

struct Alarm {
    id: u32,
    times: Vec<When>,
    /// When it comes next, in seconds since 1970, and when that was worked out. None: never again.
    due: Option<i64>,
    asked: i64,
}

/// Those of one plugin.
#[derive(Default)]
pub struct Alarms(Vec<Alarm>);

impl Alarms {
    /// The most of them a plugin has at a time.
    pub const MOST: usize = 256;

    pub fn add(&mut self, id: u32, times: Vec<When>, now: i64) -> Result<(), String> {
        if self.0.len() >= Self::MOST {
            return Err(format!("{} tasks for times of the day are running already", Self::MOST));
        }
        let due = wall::next(&times, now);
        // (One that never comes is not kept.)
        self.0.extend(due.map(|_| Alarm { id, times, due, asked: now }));
        Ok(())
    }

    pub fn cancel(&mut self, id: u32) {
        self.0.retain(|a| a.id != id);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether any has to be looked at by now.
    pub fn ring(&self, now: i64) -> bool {
        self.0.iter().any(|a| a.rings(now))
    }

    /// The tasks whose time has come, in the order they were made.
    pub fn due(&mut self, now: i64) -> Vec<u32> {
        let mut due = Vec::new();
        for a in &mut self.0 {
            if a.rings(now) {
                if a.due.is_some_and(|at| (at..=at + LATE).contains(&now)) {
                    due.push(a.id);
                }
                (a.due, a.asked) = (wall::next(&a.times, now), now);
            }
        }
        self.0.retain(|a| a.due.is_some());
        due
    }
}

impl Alarm {
    /// Its time has come, or the clock was put back and it has to be worked out again.
    fn rings(&self, now: i64) -> bool {
        self.due.is_some_and(|at| now >= at) || now < self.asked - LATE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_slept_through_is_left_out() {
        let times = |t: &str| vec![When::read(t).unwrap()];
        let now = 1_800_000_000 / 3600 * 3600 + 60;
        let mut all = Alarms::default();
        all.add(1, times("*:00"), now).unwrap();
        all.add(2, times("*:30"), now).unwrap();
        all.add(3, times("2001-01-01 00:00"), now).unwrap();
        assert_eq!(all.0.len(), 2, "one that is over is none");
        // (Some clocks are half an hour ahead of others.)
        let (first, second) = if wall::ahead(now).rem_euclid(3600) == 0 { (2, 1) } else { (1, 2) };
        assert!(!all.ring(now + 1739) && all.due(now + 1739).is_empty());
        assert!(all.ring(now + 1740));
        assert_eq!(all.due(now + 1740), [first]);
        assert!(!all.ring(now + 1740), "once");
        // The machine sleeps for three hours: nothing is made up for.
        assert!(all.due(now + 3 * 3600 + 600).is_empty());
        assert_eq!(all.due(now + 3 * 3600 + 1745), [first]);
        // The clock is put back by an hour: it comes again.
        assert!(all.ring(now + 2 * 3600 + 1000));
        assert!(all.due(now + 2 * 3600 + 1000).is_empty());
        assert_eq!(all.due(now + 2 * 3600 + 1740), [first]);
        all.cancel(first);
        assert_eq!(all.due(now + 3 * 3600 - 60), [second]);
    }
}
