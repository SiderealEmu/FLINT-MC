//! How fast one client may talk. What a client says ends up with the game thread, which
//! serves everybody, so nobody gets to say without end: a client has an allowance that
//! refills all the time and is far more than any player, however fast or laggy, uses up.
//! Whoever does use it up is not sent away. They are listened to more slowly: what they send
//! waits on their side of the line, and everybody else plays on.

use std::time::{Duration, Instant};

/// What a client may say at once, in packets: a minute's worth after a line that hung.
const BURST: f32 = 6000.0;
/// And what it gets back each second. (A busy player sends about 60 packets a second, mods
/// that build by themselves a few hundred.)
const PER_SECOND: f32 = 1500.0;
/// One packet's worth of bytes. Large ones (skins, books, items with much data) count as
/// several: 6 MB at once and 1.5 MB a second.
const PACKET_BYTES: f32 = 1024.0;

pub struct Pace {
    left: f32,
    at: Instant,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace { left: BURST, at: Instant::now() }
    }
}

impl Pace {
    /// A packet of `bytes` came, which is `work` times the work of a step or a turn.
    #[inline]
    pub fn spend(&mut self, work: f32, bytes: usize) {
        self.left -= work + bytes as f32 / PACKET_BYTES;
    }

    /// How long to wait before the client is listened to again; None: go on.
    #[inline]
    pub fn wait(&mut self) -> Option<Duration> {
        if self.left > 0.0 {
            return None;
        }
        self.wait_at(Instant::now())
    }

    #[cold]
    fn wait_at(&mut self, now: Instant) -> Option<Duration> {
        self.refill(now);
        // (A little more than nothing, so that it does not wake for each packet.)
        let missing = PER_SECOND / 40.0 - self.left;
        (self.left <= 0.0).then(|| Duration::from_secs_f32(missing / PER_SECOND))
    }

    /// What came back since the last call.
    fn refill(&mut self, now: Instant) {
        let passed = now.saturating_duration_since(self.at).as_secs_f32();
        self.at = now;
        self.left = (self.left + passed * PER_SECOND).min(BURST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_never_slowed_and_floods_are() {
        let start = Instant::now();
        // A player who sends 300 packets a second for ten minutes, with a pause of 15 s
        // after which everything comes at once.
        let mut p = Pace { left: BURST, at: start };
        for second in 0..600u64 {
            let now = start + Duration::from_secs(second);
            let packets = match second % 60 {
                20..35 => 0,
                35 => 300 * 16,
                _ => 300,
            };
            for _ in 0..packets {
                assert!(p.left > 0.0 || p.wait_at(now).is_none(), "second {second}");
                p.spend(1.0, 30);
            }
        }
        // Someone who never stops gets the burst and then the rate, no more.
        let mut p = Pace { left: BURST, at: start };
        let (mut now, mut heard) = (start, 0);
        while now < start + Duration::from_secs(10) {
            match if p.left > 0.0 { None } else { p.wait_at(now) } {
                None => {
                    p.spend(1.0, 0);
                    heard += 1;
                }
                Some(wait) => {
                    assert!(wait >= Duration::from_millis(5), "it would wake all the time");
                    now += wait;
                }
            }
        }
        assert!((20_000..22_000).contains(&heard), "{heard}");
        // Bytes count too, and so does a debt from one huge packet.
        let mut p = Pace { left: BURST, at: start };
        p.spend(1.0, 9 << 20);
        let wait = p.wait_at(start).expect("too much at once");
        assert!((Duration::from_secs(1)..Duration::from_secs(4)).contains(&wait), "{wait:?}");
        assert!(p.wait_at(start + wait).is_none());
    }
}
