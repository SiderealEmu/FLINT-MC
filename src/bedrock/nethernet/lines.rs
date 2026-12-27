//! What the lines to players carry, for when they come back.
//!
//! The sender ([`sctp_proto`], see vendor/sctp-proto/FLINT.md) learns how fast a line is by sending
//! twice as much each round trip. To somebody a quarter of a second away that takes over a second,
//! at the very moment they wait for the land around them. So what the line carried the last time is
//! kept for a day, by address and in memory only, and the next visit begins with half of it.

use crate::net::door::network;
use sctp_proto::Known;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many addresses are remembered,
const REMEMBERED: usize = 4096;
/// and for how long. A line that has become slower meanwhile costs one overfull queue.
const FOR: Duration = Duration::from_secs(24 * 3600);

struct Visit {
    known: Arc<Known>,
    /// When they came.
    at: Instant,
}

#[derive(Default)]
pub struct Lines(parking_lot::Mutex<HashMap<IpAddr, Visit>>);

impl Lines {
    /// What is known of the line to `from`, where the connection that begins now keeps it up to date.
    pub fn to(&self, from: IpAddr, now: Instant) -> Arc<Known> {
        let mut all = self.0.lock();
        let from = network(from);
        let stale = |v: &Visit| now.saturating_duration_since(v.at) > FOR && Arc::strong_count(&v.known) == 1;
        if all.len() >= REMEMBERED && !all.contains_key(&from) {
            all.retain(|_, v| !stale(v) && (v.known.get().is_some() || Arc::strong_count(&v.known) > 1));
            // Still too many: the oldest half goes.
            if all.len() >= REMEMBERED {
                let mut ages: Vec<Instant> = all.values().map(|v| v.at).collect();
                let (_, middle, _) = ages.select_nth_unstable(REMEMBERED / 2);
                let middle = *middle;
                all.retain(|_, v| v.at > middle);
            }
        }
        if all.get(&from).is_some_and(stale) {
            all.remove(&from);
        }
        let v = all.entry(from).or_insert_with(|| Visit { known: Arc::default(), at: now });
        v.at = now;
        v.known.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sctp_proto::Line;

    #[test]
    fn lines_are_remembered_for_a_day() {
        let lines = Lines::default();
        let (now, hour) = (Instant::now(), Duration::from_secs(3600));
        let line = Line { speed: 1e6, rtt: Duration::from_millis(80) };
        let remember = |ip: IpAddr, at| {
            lines.to(ip, at);
            lines.0.lock().get_mut(&network(ip)).unwrap().known = Arc::new(Known::new(Some(line)));
        };
        let one: IpAddr = [10, 0, 0, 1].into();
        assert_eq!(lines.to(one, now).get(), None);
        remember(one, now);
        assert_eq!(lines.to(one, now + 23 * hour).get(), Some(line));
        assert_eq!(lines.to([10, 0, 0, 2].into(), now).get(), None);
        // Whoever plays on for days still has the same place.
        let playing = lines.to(one, now + 24 * hour);
        assert!(Arc::ptr_eq(&playing, &lines.to(one, now + 72 * hour)));
        drop(playing);
        assert_eq!(lines.to(one, now + 97 * hour).get(), None);
        // A household has many IPv6 addresses.
        remember("2001:db8::1".parse().unwrap(), now);
        assert_eq!(lines.to("2001:db8::2:3".parse().unwrap(), now).get(), Some(line));
        // Many come: the last of them stay.
        for n in 0..10_000u32 {
            remember(IpAddr::V4((0x0b00_0000 + n).into()), now + Duration::from_secs(u64::from(n)));
            assert!(lines.0.lock().len() <= REMEMBERED);
        }
        let last = now + Duration::from_secs(10_000);
        assert_eq!(lines.to(IpAddr::V4((0x0b00_0000 + 9_000).into()), last).get(), Some(line));
    }
}
