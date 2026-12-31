//! Small packets that were compressed a moment ago, for the next player who gets the same.
//!
//! What happens in the world is told to everybody who sees it, and each player's connection puts
//! its own packets together. So the same bytes are compressed again and again: of the packets
//! that Java players get while others join (who joined, what each player's attributes are) 96 in
//! 100 had just been compressed for somebody else, of what players on Bedrock get while everybody
//! walks about 60 in 100.
//!
//! Large things that many get are compressed once by whoever makes them (`SplicedTail`,
//! `Pieces`, `Wire`). Doing so for each kind of small packet would take a way of its own from the
//! game to the connection for every one of them. Here nobody has to know who else gets a packet:
//! the last few are kept as they were and as they became, and are found by their bytes. All of the
//! bytes are compared, so what comes out is what the compressor would have said.

use crate::memory::{self, PutAway};
use parking_lot::Mutex;
use std::hash::Hasher;
use std::sync::atomic::{AtomicBool, Ordering};

/// Larger ones are rarely the same for two players, and would take room.
const LARGEST: usize = 2048;
/// More than this finds hardly any more: the same packet goes to all within a tick or two.
const PLACES: usize = 64;

struct Lately {
    /// Each packet has one place it can be in, by its bytes.
    places: [Mutex<Packet>; PLACES],
    /// Whether [`memory::put_away`] knows of this.
    known: AtomicBool,
}

struct Packet {
    /// How it was compressed. Not the same way, not the same packet.
    how: u8,
    /// How many of `bytes` are the packet as it was. The others are what became of it.
    len: usize,
    bytes: Vec<u8>,
    /// The round in which somebody last got it.
    round: u32,
}

static LATELY: Lately =
    Lately { places: [const { Mutex::new(Packet { how: 0, len: 0, bytes: Vec::new(), round: 0 }) }; PLACES], known: AtomicBool::new(false) };

/// Appends to `out` what `press` makes of `packet`, or what it made of the same bytes a moment
/// ago. `how` stands for everything else that `press` goes by.
pub fn pressed(how: u8, packet: &[u8], out: &mut Vec<u8>, press: impl FnOnce(&mut Vec<u8>)) {
    if packet.is_empty() || packet.len() > LARGEST {
        return press(out);
    }
    let mut h = rustc_hash::FxHasher::default();
    h.write(packet);
    let place = &LATELY.places[h.finish() as usize % PLACES];
    {
        let mut p = place.lock();
        if p.how == how && p.len == packet.len() && p.bytes[..p.len] == *packet {
            out.extend_from_slice(&p.bytes[p.len..]);
            p.round = memory::round();
            return;
        }
    }
    // (Others need not wait for it. Two who get it at the same moment both compress it.)
    let from = out.len();
    press(out);
    {
        let mut p = place.lock();
        p.bytes.clear();
        p.bytes.extend_from_slice(packet);
        p.bytes.extend_from_slice(&out[from..]);
        (p.how, p.len, p.round) = (how, packet.len(), memory::round());
    }
    if !LATELY.known.load(Ordering::Relaxed) && !LATELY.known.swap(true, Ordering::Relaxed) {
        memory::know(&LATELY);
    }
}

impl PutAway for Lately {
    fn put_away(&self, now: u32) {
        for place in &self.places {
            let mut p = place.lock();
            if now.wrapping_sub(p.round) >= 2 {
                (p.len, p.bytes) = (0, Vec::new());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::deflate::{Deflater, FINAL_BLOCK, Stream, inflate, press};

    /// Whatever others compress meanwhile and before: what comes out is, byte for byte, what a new
    /// zlib makes of the packet, and where zlib is not asked (level 4 here), it says the packet.
    #[test]
    fn it_is_always_the_packet_asked_for() {
        std::thread::scope(|s| {
            for thread in 0..4 {
                s.spawn(move || {
                    // The threads have the same packets, in an order of their own.
                    let packet = |n: u32| -> Vec<u8> {
                        let mut rng = fastrand::Rng::with_seed(n as u64);
                        let kinds = rng.u8(1..=255);
                        let len = [rng.usize(1..40), rng.usize(200..600), rng.usize(LARGEST - 3..LARGEST + 3)][n as usize % 3];
                        (0..len).map(|_| rng.u8(..kinds)).collect()
                    };
                    let mut rng = fastrand::Rng::with_seed(thread);
                    let mut fresh: Vec<Deflater> = (0..10).map(Deflater::new).collect();
                    for _ in 0..3000 {
                        let packet = packet(rng.u32(..90));
                        let level = [1, 4, 6][rng.usize(..3)];
                        let d = &mut fresh[level as usize];
                        let (mut made, mut alone) = (vec![7; 3], Vec::new());
                        let stream = match rng.u8(..3) {
                            0 => {
                                d.zlib(&packet, &mut alone);
                                Stream::Zlib
                            }
                            1 => {
                                d.raw(&packet, &mut alone);
                                Stream::Raw
                            }
                            _ => {
                                d.part(&packet, &mut alone);
                                Stream::Part
                            }
                        };
                        press(stream, level, &packet, &mut made);
                        assert!(made[..3] == [7; 3] && (level == 4 || made[3..] == alone), "{} bytes at {level}", packet.len());
                        if let Stream::Part = stream {
                            made.extend(FINAL_BLOCK);
                        }
                        let mut read = Vec::new();
                        assert!(inflate(matches!(stream, Stream::Zlib), &made[3..], &mut read, 1 << 16) && read == packet, "{} bytes at {level}", packet.len());
                    }
                });
            }
        });
    }

    /// Once for all who get it, unless it is large, another way is asked for, or a while has gone by.
    #[test]
    fn once_for_everybody() {
        // (Ways that nobody else has. Other tests may take the place meanwhile: hence the tries.)
        let tell = |how: u8, packet: &[u8]| {
            let (mut out, mut pressed_now) = (Vec::new(), false);
            pressed(how, packet, &mut out, |out| {
                pressed_now = true;
                out.extend([how; 5]);
            });
            assert_eq!(out, [how; 5]);
            pressed_now
        };
        let packet = b"Steve joined the game".repeat(12);
        assert!(tell(201, &packet));
        assert!((0..100).any(|_| !tell(201, &packet)), "never used again");
        assert!(tell(202, &packet), "made in another way");
        let large = vec![1; LARGEST + 1];
        assert!((0..3).all(|_| tell(201, &large)));

        let mut other = packet.clone();
        assert!((0..100).any(|_| !tell(203, &packet)));
        *other.last_mut().unwrap() ^= 1;
        assert!(tell(203, &other), "one bit is another packet");

        // Two rounds later nothing is left. (A table of this test's own: rounds pass for all.)
        let own = Lately { places: [const { Mutex::new(Packet { how: 1, len: 3, bytes: Vec::new(), round: 5 }) }; PLACES], known: AtomicBool::new(true) };
        own.places[2].lock().bytes = vec![1, 2, 3, 4];
        own.put_away(6);
        assert_eq!(own.places[2].lock().len, 3);
        own.put_away(7);
        assert!(own.places.iter().all(|p| p.lock().len == 0 && p.lock().bytes.capacity() == 0));
    }
}
