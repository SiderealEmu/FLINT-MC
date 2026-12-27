//! How fast data gets through lines that are slow, far, lossy or cut for a while, in a
//! simulation with a clock of its own: the same every time.

use bytes::Bytes;
use sctp_proto::{Association, AssociationHandle, ClientConfig, DatagramEvent};
use sctp_proto::{Endpoint, EndpointConfig, Payload, PayloadProtocolIdentifier};
use sctp_proto::{Known, Line, TransportConfig, generate_snap_token, with_known};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Peer {
    ep: Endpoint,
    assoc: Association,
    handle: AssociationHandle,
}

impl Peer {
    fn receive(&mut self, now: Instant, from: SocketAddr, bytes: Bytes) {
        match self.ep.handle(now, from, None, None, bytes) {
            Some((_, DatagramEvent::AssociationEvent(e))) => self.assoc.handle_event(e),
            _ => panic!("not for this association"),
        }
    }

    fn drain(&mut self, now: Instant) -> Vec<Bytes> {
        while self.assoc.poll().is_some() {}
        while let Some(e) = self.assoc.poll_endpoint_event() {
            if let Some(e) = self.ep.handle_event(self.handle, e) {
                self.assoc.handle_event(e);
            }
        }
        let mut out = vec![];
        while let Some(t) = self.assoc.poll_transmit(now) {
            match t.payload {
                Payload::RawEncode(p) => out.extend(p),
                _ => panic!("nothing parsed goes out"),
            }
        }
        out
    }
}

fn pair() -> (Peer, Peer, SocketAddr, SocketAddr) {
    let tc = Arc::new(TransportConfig::default());
    let (ta, tb) = (generate_snap_token(&tc).unwrap(), generate_snap_token(&tc).unwrap());
    let addr = |port| SocketAddr::from(([127, 0, 0, 1], port));
    let peer = |config, remote| {
        let mut ep = Endpoint::new(Arc::new(EndpointConfig::new()), None);
        let (handle, mut assoc) = ep.connect(config, remote).unwrap();
        assoc.open_stream(0, PayloadProtocolIdentifier::Binary).unwrap();
        Peer { ep, assoc, handle }
    };
    let a = peer(ClientConfig::new().with_snap(ta.clone(), tb.clone()), addr(2));
    let b = peer(ClientConfig::new().with_snap(tb, ta), addr(1));
    (a, b, addr(1), addr(2))
}

/// One direction of a line.
struct Way {
    /// Bytes a second, one-way delay, and how many bytes may wait in front of it.
    speed: f64,
    delay: Duration,
    buffer: f64,
    /// Share of packets that get lost, and how many in a row.
    loss: f64,
    burst: u32,
    /// Nothing gets through from the first to the second time.
    cut: (Duration, Duration),
    seed: u64,
    losing: u32,
    free_at: Duration,
    flying: VecDeque<(Duration, Bytes)>,
    overflowed: usize,
    carried: usize,
}

impl Way {
    fn new(mbit: f64, delay_ms: u64, buffer_ms: f64) -> Self {
        let speed = mbit * 125_000.0;
        Way {
            speed,
            delay: Duration::from_millis(delay_ms),
            buffer: speed * buffer_ms / 1000.0,
            loss: 0.0,
            burst: 1,
            cut: (Duration::ZERO, Duration::ZERO),
            seed: 1,
            losing: 0,
            free_at: Duration::ZERO,
            flying: VecDeque::new(),
            overflowed: 0,
            carried: 0,
        }
    }

    fn random(&mut self) -> f64 {
        // xorshift64*
        self.seed ^= self.seed >> 12;
        self.seed ^= self.seed << 25;
        self.seed ^= self.seed >> 27;
        (self.seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn send(&mut self, now: Duration, packet: Bytes) {
        let starts = self.free_at.max(now);
        if (starts - now).as_secs_f64() * self.speed > self.buffer {
            self.overflowed += 1;
            return;
        }
        // UDP, IP and DTLS add about 70 bytes.
        let size = packet.len() + 70;
        self.free_at = starts + Duration::from_secs_f64(size as f64 / self.speed);
        self.carried += size;
        if self.losing == 0 && self.random() < self.loss / f64::from(self.burst) {
            self.losing = self.burst;
        }
        if self.losing > 0 {
            self.losing -= 1;
            return;
        }
        if (self.cut.0..self.cut.1).contains(&now) {
            return;
        }
        self.flying.push_back((self.free_at + self.delay, packet));
    }
}

const MESSAGE: usize = 10_000;

/// Sends `bytes` down the line and returns how long that took.
fn transfer(name: &str, down: Way, bytes: usize) -> Duration {
    transfer_to(name, down, bytes, &Arc::new(Known::default()))
}

/// The same to somebody of whose line this is known.
fn transfer_to(name: &str, mut down: Way, bytes: usize, known: &Arc<Known>) -> Duration {
    let (mut a, mut b, addr_a, addr_b) = with_known(known, pair);
    let mut up = Way::new(10.0, 0, 1000.0);
    (up.delay, up.loss, up.seed) = (down.delay, down.loss, 99);
    let start = Instant::now();
    let mut now = Duration::ZERO;
    let (mut written, mut read) = (0, 0);
    let count = bytes / MESSAGE;
    while read < count {
        assert!(now < Duration::from_secs(120), "{name}: stuck with {read} of {count} read");
        let at = start + now;
        while written < count && a.assoc.stream(0).unwrap().buffered_amount().unwrap() < 256 * 1024 {
            let mut message = vec![written as u8; MESSAGE];
            message[..4].copy_from_slice(&(written as u32).to_be_bytes());
            a.assoc.stream(0).unwrap().write(&message).unwrap();
            written += 1;
        }
        a.assoc.handle_timeout(at);
        b.assoc.handle_timeout(at);
        while down.flying.front().is_some_and(|p| p.0 <= now) {
            let packet = down.flying.pop_front().unwrap().1;
            b.receive(at, addr_a, packet);
            for packet in b.drain(at) {
                up.send(now, packet);
            }
        }
        while up.flying.front().is_some_and(|p| p.0 <= now) {
            let packet = up.flying.pop_front().unwrap().1;
            a.receive(at, addr_b, packet);
        }
        while let Some(chunks) = b.assoc.stream(0).unwrap().read().unwrap() {
            let mut data = vec![0; chunks.len()];
            chunks.read(&mut data).unwrap();
            assert_eq!(data.len(), MESSAGE);
            assert_eq!(data[..4], (read as u32).to_be_bytes(), "{name}: in order");
            assert!(data[4..].iter().all(|x| *x == read as u8), "{name}: whole");
            read += 1;
        }
        for packet in b.drain(at) {
            up.send(now, packet);
        }
        for packet in a.drain(at) {
            down.send(now, packet);
        }
        // Timers in the server are good to about a millisecond.
        now += Duration::from_micros(500);
    }
    let took = now.as_secs_f64();
    let best = bytes as f64 / down.speed;
    println!(
        "{name:28} {took:6.2} s, {:4.0}% of the line, {:4.1}% sent twice, {} packets too many for its buffer",
        100.0 * best / took,
        100.0 * (down.carried as f64 / (bytes as f64 * 1.08) - 1.0),
        down.overflowed
    );
    now
}

/// Seconds, at most.
fn within(name: &str, down: Way, bytes: usize, most: f64) {
    let took = transfer(name, down, bytes).as_secs_f64();
    assert!(took <= most, "{name}: took {took:.2} s, more than {most}");
}

const WORLD: usize = 6_000_000;

#[test]
fn a_clean_line_is_filled() {
    within("home, 50 Mbit, 30 ms", Way::new(50.0, 15, 100.0), WORLD, 1.5);
    within("slow, 4 Mbit, 50 ms", Way::new(4.0, 25, 300.0), WORLD, 15.0);
    within("far, 50 Mbit, 250 ms", Way::new(50.0, 125, 200.0), WORLD, 5.0);
}

#[test]
fn a_few_lost_packets_do_not_slow_it_down() {
    let mut wifi = Way::new(50.0, 20, 100.0);
    wifi.loss = 0.01;
    within("wifi, 1% lost", wifi, WORLD, 2.0);
    let mut mobile = Way::new(20.0, 40, 300.0);
    (mobile.loss, mobile.burst) = (0.02, 2);
    within("mobile, 2% lost in pairs", mobile, WORLD, 5.0);
    let mut bad = Way::new(20.0, 40, 300.0);
    bad.loss = 0.08;
    within("very bad, 8% lost", bad, WORLD, 8.0);
}

#[test]
fn a_small_buffer_is_not_flooded() {
    within("20 ms of buffer", Way::new(50.0, 20, 20.0), WORLD, 2.0);
}

#[test]
fn it_goes_on_after_a_silence() {
    let mut cut = Way::new(50.0, 15, 100.0);
    cut.cut = (Duration::from_millis(400), Duration::from_millis(1900));
    within("nothing for 1.5 s", cut, WORLD, 5.0);
}

/// After a world has come, a game says a little every tick and now and then a little more.
/// All of it goes out at once: the few bytes on a quiet line say nothing about how fast it is.
#[test]
fn small_messages_on_a_quiet_line_do_not_wait() {
    const TICK: Duration = Duration::from_millis(50);
    for (delay_ms, world) in [(0, 0), (0, 1_000_000), (1, 1_000_000), (15, 1_000_000), (60, 1_000_000)] {
        let (mut a, mut b, addr_a, addr_b) = pair();
        let (mut down, mut up) = (Way::new(50.0, delay_ms, 200.0), Way::new(10.0, delay_ms, 1000.0));
        let start = Instant::now();
        let mut now = Duration::ZERO;
        let mut left = world;
        let mut said: VecDeque<Duration> = VecDeque::new();
        let mut next = Duration::from_secs(2);
        let mut latest = Duration::ZERO;
        while now < Duration::from_secs(40) {
            let at = start + now;
            while left > 0 && a.assoc.stream(0).unwrap().buffered_amount().unwrap() < 256 * 1024 {
                a.assoc.stream(0).unwrap().write(&[1; MESSAGE]).unwrap();
                left -= MESSAGE;
            }
            if now >= next {
                assert_eq!(left, 0, "the world is there");
                // Every second tick on average; 6 KB about once in two seconds.
                let size = match (down.random() * 40.0) as u32 {
                    0 => 6000,
                    1..20 => 40,
                    _ => 0,
                };
                if size > 0 {
                    a.assoc.stream(0).unwrap().write(&vec![2; size]).unwrap();
                    said.push_back(now);
                }
                next += TICK;
            }
            a.assoc.handle_timeout(at);
            b.assoc.handle_timeout(at);
            while down.flying.front().is_some_and(|p| p.0 <= now) {
                let packet = down.flying.pop_front().unwrap().1;
                b.receive(at, addr_a, packet);
            }
            while up.flying.front().is_some_and(|p| p.0 <= now) {
                let packet = up.flying.pop_front().unwrap().1;
                a.receive(at, addr_b, packet);
            }
            while let Some(chunks) = b.assoc.stream(0).unwrap().read().unwrap() {
                if chunks.len() != MESSAGE {
                    latest = latest.max(now - said.pop_front().unwrap());
                }
            }
            for packet in b.drain(at) {
                up.send(now, packet);
            }
            for packet in a.drain(at) {
                down.send(now, packet);
            }
            now += Duration::from_micros(500);
        }
        println!("{delay_ms} ms, {world} bytes before: at most {latest:?} late");
        assert!(latest <= Duration::from_millis(delay_ms + 10), "{delay_ms} ms away, a message came {latest:?} late");
    }
}

/// A login: each waits for the other's word, so no later packet ever shows that one is lost. On a bad
/// line it must not stand still for seconds because the same word was lost a few times.
#[test]
fn lost_words_are_soon_said_again() {
    const WORDS: usize = 12;
    let mut took = Vec::new();
    for seed in 1..=400u64 {
        let (mut a, mut b, addr_a, addr_b) = pair();
        let (mut down, mut up) = (Way::new(20.0, 40, 200.0), Way::new(5.0, 40, 200.0));
        for (way, n) in [(&mut down, 0), (&mut up, 1)] {
            (way.loss, way.burst, way.seed) = (0.1, 2, (seed * 2 + n).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        }
        let start = Instant::now();
        let mut now = Duration::ZERO;
        let mut said = 0;
        a.assoc.stream(0).unwrap().write(&[1; 200]).unwrap();
        while said < WORDS {
            let at = start + now;
            a.assoc.handle_timeout(at);
            b.assoc.handle_timeout(at);
            while down.flying.front().is_some_and(|p| p.0 <= now) {
                b.receive(at, addr_a, down.flying.pop_front().unwrap().1);
            }
            while up.flying.front().is_some_and(|p| p.0 <= now) {
                a.receive(at, addr_b, up.flying.pop_front().unwrap().1);
            }
            while b.assoc.stream(0).unwrap().read().unwrap().is_some() {
                b.assoc.stream(0).unwrap().write(&[2; 200]).unwrap();
            }
            while a.assoc.stream(0).unwrap().read().unwrap().is_some() {
                said += 1;
                a.assoc.stream(0).unwrap().write(&[1; 200]).unwrap();
            }
            for packet in b.drain(at) {
                up.send(now, packet);
            }
            for packet in a.drain(at) {
                down.send(now, packet);
            }
            now += Duration::from_millis(1);
            assert!(now < Duration::from_secs(120), "{said} of {WORDS}");
        }
        took.push(now);
    }
    took.sort();
    let mean = took.iter().sum::<Duration>() / took.len() as u32;
    let at = |percent: usize| took[took.len() * percent / 100];
    println!("mean {mean:?}, half {:?}, 90% {:?}, 99% {:?}, slowest {:?}", at(50), at(90), at(99), took[took.len() - 1]);
    assert!(at(99) < Duration::from_secs(9), "{:?}", at(99));
}

/// Two who both say a little every tick: what arrived is told along with what is said, not in
/// packets of its own. Where only one side talks, the other answers now and then.
#[test]
fn acknowledgements_travel_with_what_is_said() {
    for (b_talks, delay_ms) in [(true, 0), (true, 30), (false, 0), (false, 30)] {
        let (mut a, mut b, addr_a, addr_b) = pair();
        let (mut down, mut up) = (Way::new(50.0, delay_ms, 200.0), Way::new(10.0, delay_ms, 1000.0));
        let start = Instant::now();
        let (mut now, mut next) = (Duration::ZERO, Duration::from_millis(100));
        let (mut packets, mut heard, mut said) = (0, 0, 0);
        while now < Duration::from_secs(20) {
            let at = start + now;
            if now >= next {
                a.assoc.stream(0).unwrap().write(&[1; 100]).unwrap();
                if b_talks {
                    b.assoc.stream(0).unwrap().write(&[2; 60]).unwrap();
                }
                said += 1;
                next += Duration::from_millis(50);
            }
            a.assoc.handle_timeout(at);
            b.assoc.handle_timeout(at);
            while down.flying.front().is_some_and(|p| p.0 <= now) {
                b.receive(at, addr_a, down.flying.pop_front().unwrap().1);
            }
            while up.flying.front().is_some_and(|p| p.0 <= now) {
                a.receive(at, addr_b, up.flying.pop_front().unwrap().1);
            }
            while b.assoc.stream(0).unwrap().read().unwrap().is_some() {
                heard += 1;
            }
            while a.assoc.stream(0).unwrap().read().unwrap().is_some() {}
            for packet in b.drain(at) {
                packets += 1;
                up.send(now, packet);
            }
            for packet in a.drain(at) {
                down.send(now, packet);
            }
            now += Duration::from_micros(500);
        }
        println!("b talks: {b_talks}, {delay_ms} ms away: {packets} packets back for {said}");
        assert!(heard + 2 >= said, "{heard} of {said}");
        assert!(packets <= if b_talks { said + 2 } else { said / 4 + 2 }, "{packets} packets for {said}");
    }
}

/// Whoever comes back finds their line as fast as they left it, however short the visit. If it is
/// not the same line any more, that costs next to nothing.
#[test]
fn a_known_line_is_filled_sooner() {
    const JOIN: usize = 2_000_000;
    let seconds = |name: &str, down: Way, known: &Arc<Known>| transfer_to(name, down, JOIN, known).as_secs_f64();
    let far = || Way::new(50.0, 125, 200.0);
    let known = Arc::new(Known::default());
    let first = seconds("far, for the first time", far(), &known);
    let line = known.get().expect("the line is remembered");
    assert!(line.rtt >= Duration::from_millis(250) && line.rtt < Duration::from_millis(260), "{line:?}");
    for visit in 2..5 {
        let again = seconds(&format!("far, visit {visit}"), far(), &known);
       
        assert!(again < first - 0.3, "{again:.2} s after {first:.2} s");
        assert!(known.get().is_some(), "still remembered");
    }
    let lossy = || Way { loss: 0.02, ..far() };
    let new = transfer("far, 2% lost", lossy(), JOIN).as_secs_f64();
    let again = seconds("far, 2% lost now", lossy(), &known);
    assert!(again < new - 0.2, "{again:.2} s instead of {new:.2} s");

    let fast = Line { speed: 50.0 * 125_000.0, rtt: Duration::from_millis(100) };
    for (name, mbit, delay_ms, buffer_ms) in [
        ("a tenth as fast", 5.0, 50, 200.0),
        ("a tenth, small buffer", 5.0, 50, 40.0),
        ("a tenth, long queue", 5.0, 50, 2000.0),
        ("a hundredth as fast", 0.5, 50, 500.0),
        ("nearer", 50.0, 10, 100.0),
        ("much farther", 20.0, 600, 200.0),
    ] {
        let bytes = if mbit < 1.0 { JOIN / 10 } else { JOIN };
        let way = || Way::new(mbit, delay_ms, buffer_ms);
        let new = transfer(name, way(), bytes).as_secs_f64();
        let known = Arc::new(Known::new(Some(fast)));
        let took = transfer_to(&format!("{name}, wrongly known"), way(), bytes, &known).as_secs_f64();
        assert!(took < new * 1.1 + 0.2, "{name}: {took:.2} s instead of {new:.2} s");
        assert!(known.get().is_none_or(|l| l.speed < 1.3 * mbit * 125_000.0), "{name}: {:?}", known.get());
    }
}
