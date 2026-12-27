//! A plugin that stopped by a mistake of its own (it panicked, took too long or too much memory)
//! starts again by itself a little later: whoever wrote it cannot be asked, and what it looks after
//! would be without it until somebody notices. One that stops again and again stays off.

use std::collections::{BTreeMap, BTreeSet};

/// For so many ticks it counts that a plugin stopped (ten minutes).
const COUNTED: u64 = 12_000;
/// So many ticks later it starts again: the first time, the second, and from then on.
const WAITS: [u64; 3] = [100, 600, 1200];

/// Who stopped lately, and who is to start again.
#[derive(Default)]
pub struct Returns {
    fell: BTreeMap<String, Vec<u64>>,
    due: BTreeMap<String, u64>,
}

impl Returns {
    /// This plugin stopped by itself in tick `now`. In how many seconds it starts again, if it does: it
    /// may `most` times in ten minutes.
    pub fn fell(&mut self, id: &str, now: u64, most: u32) -> Option<u64> {
        self.fell.retain(|_, times| {
            times.retain(|&t| now.saturating_sub(t) < COUNTED);
            !times.is_empty()
        });
        let times = self.fell.entry(id.to_string()).or_default();
        times.push(now);
        if times.len() > most as usize {
            self.due.remove(id);
            return None;
        }
        let wait = WAITS[(times.len() - 1).min(WAITS.len() - 1)];
        self.due.insert(id.to_string(), now + wait);
        Some(wait / 20)
    }

    /// Whether some plugin is to start again.
    pub fn waits(&self) -> bool {
        !self.due.is_empty()
    }

    /// Those whose time has come. They are not asked about any more.
    pub fn take_due(&mut self, now: u64) -> BTreeSet<String> {
        let (due, later) = std::mem::take(&mut self.due).into_iter().partition(|&(_, at)| at <= now);
        self.due = later;
        let due: BTreeMap<_, _> = due;
        due.into_keys().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It waits longer each time, and stays off when that does not help.
    #[test]
    fn who_stops_again_and_again_stays_off() {
        let mut r = Returns::default();
        assert_eq!((r.fell("bank", 1000, 3), r.waits()), (Some(5), true));
        assert!(r.take_due(1099).is_empty());
        assert_eq!(r.take_due(1100), BTreeSet::from(["bank".to_string()]));
        assert!(!r.waits());
        assert_eq!(r.fell("bank", 2000, 3), Some(30));
        assert_eq!(r.fell("shop", 2000, 3), Some(5), "each has its own count");
        assert_eq!(r.fell("bank", 4000, 3), Some(60));
        assert_eq!(r.fell("bank", 6000, 3), None);
        assert_eq!(r.take_due(u64::MAX), BTreeSet::from(["shop".to_string()]));
        // Ten minutes after the first times it is as if they had not been.
        assert_eq!(r.fell("bank", 14_500, 3), Some(60));
        assert_eq!(r.fell("bank", 40_000, 3), Some(5));
        assert_eq!(r.fell("bank", 80_000, 0), None);
    }
}
