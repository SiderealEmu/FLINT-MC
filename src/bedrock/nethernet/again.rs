//! While a player joins, short messages go out more than once.
//!
//! A join is a conversation: each side waits for the other's word, and most words are one small
//! datagram. When such a one is lost, nothing that comes after it shows the loss, so all stands still
//! until a timer runs out, half a second to a second later, and twice that if it is lost again. On
//! a mobile line that happens in every fourth join. Sending the same datagram once more a moment
//! later costs a few hundred bytes and spares nearly all of these waits ("Reducing Web Latency:
//! the Virtue of Gentle Aggression", Google 2013, did it for whole short downloads).
//!
//! What goes out again is the very same datagram. Networks double datagrams now and then, so everybody
//! must cope with that: DTLS throws a record away that it has seen (RFC 6347, 4.1.2.6), and the
//! game never hears of it.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

type Out = Vec<(SocketAddr, Vec<u8>)>;

/// How long after it went each copy goes. (Losses come in groups: the first waits a little. The later
/// ones are for lines where both went.)
const AFTER: [Duration; 3] = [Duration::from_millis(15), Duration::from_millis(90), Duration::from_millis(250)];
/// What comes from the player sooner than this was under way before the word got there: no answer to it.
const CROSSED: Duration = AFTER[0];
/// Longer words are not repeated: those have packets behind them that show what was lost.
const WORD: usize = 3000;
/// No connection is sent more than this again.
const MOST: usize = 24 * 1024;

struct Said {
    at: Instant,
    /// Copies of it that went.
    copies: usize,
    to: SocketAddr,
    datagram: Vec<u8>,
}

impl Said {
    fn due(&self) -> Instant {
        self.at + AFTER[self.copies]
    }
}

/// What was said to one player and may not have got there.
pub struct Again {
    said: Vec<Said>,
    /// Bytes that may still be sent again.
    left: usize,
}

impl Again {
    pub fn new(on: bool) -> Again {
        Again { said: Vec::new(), left: if on { MOST } else { 0 } }
    }

    /// The player is in: from here there is always a next packet.
    pub fn end(&mut self) {
        self.left = 0;
        self.said = Vec::new();
    }

    /// Something came from the player (a ping apart, which is no answer to anything).
    pub fn heard(&mut self, datagram: &[u8], now: Instant) {
        if !super::is_stun(datagram) {
            self.said.retain(|s| now < s.at + CROSSED);
        }
    }

    pub fn due(&self) -> Option<Instant> {
        self.said.iter().map(Said::due).min()
    }

    /// `out` is about to go. Notes it, and adds what is due once more.
    pub fn pass(&mut self, out: &mut Out, now: Instant) {
        if self.left == 0 {
            return;
        }
        let new = out.len();
        for s in self.said.iter_mut().filter(|s| s.due() <= now) {
            if s.datagram.len() > self.left {
                return self.end();
            }
            self.left -= s.datagram.len();
            s.copies += 1;
            out.push((s.to, s.datagram.clone()));
        }
        self.said.retain(|s| s.copies < AFTER.len());
        let said = out[..new].iter().filter(|(_, d)| !super::is_stun(d));
        self.said.extend(said.map(|(to, d)| Said { at: now, copies: 0, to: *to, datagram: d.clone() }));
        if self.said.iter().map(|s| s.datagram.len()).sum::<usize>() > WORD {
            self.said.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DTLS: u8 = 22;

    fn at(ms: u64, from: Instant) -> Instant {
        from + Duration::from_millis(ms)
    }

    fn word(len: usize) -> Out {
        vec![("10.0.0.7:4000".parse().unwrap(), vec![DTLS; len])]
    }

    /// Runs until `to` ms and returns when copies went, and how many bytes.
    fn run(a: &mut Again, start: Instant, from: u64, to: u64) -> Vec<(u64, usize)> {
        (from..to)
            .filter_map(|ms| {
                let mut out = Out::new();
                a.pass(&mut out, at(ms, start));
                (!out.is_empty()).then(|| (ms, out.iter().map(|o| o.1.len()).sum()))
            })
            .collect()
    }

    #[test]
    fn a_word_is_said_again_until_something_is_heard() {
        let start = Instant::now();
        let mut a = Again::new(true);
        assert_eq!(a.due(), None);
        let mut out = word(100);
        a.pass(&mut out, start);
        assert_eq!(out, word(100), "it goes as it is");
        assert_eq!(a.due(), Some(at(15, start)));
        assert_eq!(run(&mut a, start, 0, 2000), [(15, 100), (90, 100), (250, 100)]);
        assert_eq!(a.due(), None);
        // A second one soon after the first: each has its own copies. What came from the player just
        // after it was no answer.
        a.pass(&mut word(100), at(3000, start));
        a.pass(&mut word(50), at(3005, start));
        a.heard(&[DTLS], at(3006, start));
        assert_eq!(run(&mut a, start, 3006, 3080), [(3015, 100), (3020, 50)]);
        let mut ping = vec![0u8, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42];
        ping.resize(20, 0);
        a.heard(&ping, at(3080, start));
        assert!(a.due().is_some(), "a ping is no answer");
        a.heard(&[DTLS], at(3080, start));
        assert_eq!(run(&mut a, start, 3080, 5000), []);
        // The answers to pings are not repeated: the next ping comes anyway.
        a.pass(&mut vec![("10.0.0.7:4000".parse().unwrap(), ping)], at(5000, start));
        assert_eq!(a.due(), None);
    }

    #[test]
    fn a_world_is_not_sent_twice() {
        let start = Instant::now();
        let mut a = Again::new(true);
        let mut sent = 0;
        for ms in 0..1000 {
            let mut out = word(1200);
            a.pass(&mut out, at(ms, start));
            sent += out.len() - 1;
        }
        assert_eq!(sent, 0);
        // Nor much of it, however often a little comes alone.
        let mut sent = 0;
        for i in 1..200 {
            a.pass(&mut word(1000), at(i * 1000, start));
            sent += run(&mut a, start, i * 1000, i * 1000 + 999).iter().map(|c| c.1).sum::<usize>();
        }
        assert!((MOST / 2..=MOST).contains(&sent), "{sent}");
        assert_eq!(a.due(), None);
        // Switched off, or with the player in the game: nothing.
        let mut off = Again::new(false);
        off.pass(&mut word(100), start);
        assert_eq!(off.due(), None);
        let mut a = Again::new(true);
        a.pass(&mut word(100), start);
        a.end();
        assert_eq!(a.due(), None);
    }
}
