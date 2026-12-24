//! Minimal, allocation-light RakNet (protocol 11) as spoken by Bedrock clients.
//!
//! Only what Bedrock uses is implemented: unconnected ping/pong, the open-connection
//! handshake, reliable-ordered frames on channel 0, split packets, ACK/NACK and
//! retransmission. Everything is a plain state machine driven by the session task, so
//! no extra threads, locks or timers per connection.
//!
//! Sending is paced by a congestion window (slow start, halved on loss, as in RakNet's
//! own sliding window): a burst such as a dimension change's chunks goes out as fast as
//! the client acknowledges it instead of all at once, which overflowed slow clients'
//! receive buffers and turned into retransmission storms.

use crate::net::buf::{DResult, DecodeError, Put, Reader};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

pub const MAGIC: [u8; 16] = [0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78];
pub const PROTOCOL_VERSION: u8 = 11;

pub const ID_CONNECTED_PING: u8 = 0x00;
pub const ID_UNCONNECTED_PING: u8 = 0x01;
pub const ID_UNCONNECTED_PING_OPEN: u8 = 0x02;
pub const ID_CONNECTED_PONG: u8 = 0x03;
pub const ID_OPEN_CONNECTION_REQUEST_1: u8 = 0x05;
pub const ID_OPEN_CONNECTION_REPLY_1: u8 = 0x06;
pub const ID_OPEN_CONNECTION_REQUEST_2: u8 = 0x07;
pub const ID_OPEN_CONNECTION_REPLY_2: u8 = 0x08;
pub const ID_CONNECTION_REQUEST: u8 = 0x09;
pub const ID_CONNECTION_REQUEST_ACCEPTED: u8 = 0x10;
pub const ID_NEW_INCOMING_CONNECTION: u8 = 0x13;
pub const ID_DISCONNECT: u8 = 0x15;
pub const ID_INCOMPATIBLE_PROTOCOL: u8 = 0x19;
pub const ID_UNCONNECTED_PONG: u8 = 0x1c;
pub const ID_GAME: u8 = 0xfe;

const FLAG_VALID: u8 = 0x80;
const FLAG_ACK: u8 = 0x40;
const FLAG_NACK: u8 = 0x20;

const RELIABLE_ORDERED: u8 = 3;
/// Bytes of IP + UDP header the client counted into its MTU.
const UDP_OVERHEAD: usize = 28;
const DATAGRAM_HEADER: usize = 4;
/// Worst-case frame header (reliable ordered split).
const FRAME_HEADER: usize = 1 + 2 + 3 + 3 + 1 + 4 + 2 + 4;
const MAX_SPLIT_PARTS: u32 = 8192;
const MAX_SPLITS_IN_FLIGHT: usize = 16;
const ORDER_WINDOW: u32 = 4096;
/// Bytes of a client's messages that may wait for their missing parts or for their turn:
/// while it logs in, and once it plays.
const HELD_AT_LOGIN: usize = 4 << 20;
const HELD_IN_GAME: usize = 16 << 20;
/// What each waiting piece takes besides its bytes.
const PIECE: usize = 64;
/// Datagrams reported missing at once.
const MAX_NACKS: usize = 4096;
/// Datagrams named in one ACK or NACK (it has to fit in a datagram itself).
const RANGES: usize = 256;
/// Pings are left unanswered while this much waits to be sent.
const BUSY: usize = 64 << 10;
/// Answers to a client that asks to connect.
const MAX_ACCEPTS: u8 = 8;
/// A client that acknowledges nothing for this long is gone, whatever else it says.
const PATIENCE: Duration = Duration::from_secs(30);
/// Nobody is sent more than this ahead of what they acknowledged.
const MAX_BACKLOG: usize = 64 << 20;
/// Congestion window, in datagrams in flight.
const START_CWND: f64 = 64.0;
const MIN_CWND: f64 = 8.0;
const MAX_CWND: f64 = 8192.0;
const MIN_RTO: Duration = Duration::from_millis(100);
const MAX_RTO: Duration = Duration::from_secs(3);

pub fn write_addr(out: &mut Vec<u8>, a: &SocketAddr) {
    match a.ip() {
        IpAddr::V4(ip) => {
            out.u8(4);
            for b in ip.octets() {
                out.u8(!b);
            }
            out.u16_be(a.port());
        }
        IpAddr::V6(ip) => {
            out.u8(6);
            out.u16_le(23); // AF_INET6
            out.u16_be(a.port());
            out.bytes(&[0; 4]);
            out.bytes(&ip.octets());
            out.bytes(&[0; 4]);
        }
    }
}

fn skip_addr(r: &mut Reader) -> DResult<()> {
    match r.u8()? {
        4 => r.skip(6),
        6 => r.skip(2 + 2 + 4 + 16 + 4),
        _ => Err(DecodeError("bad address")),
    }
}

fn u24(r: &mut Reader) -> DResult<u32> {
    r.u24_le()
}
fn put_u24(out: &mut Vec<u8>, v: u32) {
    out.bytes(&v.to_le_bytes()[..3]);
}

/// Proof that a client gets what is sent to its address: a number only this server can work
/// out, sent there with the first answer and asked back with the second request.
pub struct Cookies(std::hash::RandomState);

impl Cookies {
    pub fn new() -> Self {
        Self(std::hash::RandomState::new())
    }

    fn of(&self, peer: &SocketAddr) -> u32 {
        use std::hash::BuildHasher;
        self.0.hash_one(peer) as u32
    }
}

/// Handle an offline (unconnected) message. Returns the reply, if any, and for
/// OpenConnectionRequest2 the negotiated MTU (meaning: create a session). `careful`: only
/// clients that show their cookie get a session (asked for when many are under way).
pub fn offline(data: &[u8], peer: &SocketAddr, server_guid: u64, cookies: &Cookies, careful: bool, motd: impl Fn() -> String) -> Option<(Vec<u8>, Option<u16>)> {
    let mut r = Reader::new(data);
    let id = r.u8().ok()?;
    match id {
        ID_UNCONNECTED_PING | ID_UNCONNECTED_PING_OPEN => {
            let time = r.i64_be().ok()?;
            if r.take(16).ok()? != MAGIC {
                return None;
            }
            let s = motd();
            let mut out = Vec::with_capacity(35 + s.len());
            out.u8(ID_UNCONNECTED_PONG);
            out.i64_be(time);
            out.bytes(&server_guid.to_be_bytes());
            out.bytes(&MAGIC);
            out.u16_be(s.len() as u16);
            out.bytes(s.as_bytes());
            Some((out, None))
        }
        ID_OPEN_CONNECTION_REQUEST_1 => {
            if r.take(16).ok()? != MAGIC {
                return None;
            }
            let proto = r.u8().ok()?;
            let mut out = Vec::with_capacity(28);
            if !(10..=PROTOCOL_VERSION).contains(&proto) {
                out.u8(ID_INCOMPATIBLE_PROTOCOL);
                out.u8(PROTOCOL_VERSION);
                out.bytes(&MAGIC);
                out.bytes(&server_guid.to_be_bytes());
                return Some((out, None));
            }
            // The request is padded to the MTU the client wants to try.
            let mtu = (data.len() + UDP_OVERHEAD).clamp(576, 1500) as u16;
            out.u8(ID_OPEN_CONNECTION_REPLY_1);
            out.bytes(&MAGIC);
            out.bytes(&server_guid.to_be_bytes());
            out.u8(careful as u8);
            if careful {
                out.bytes(&cookies.of(peer).to_be_bytes());
            }
            out.u16_be(mtu);
            Some((out, None))
        }
        ID_OPEN_CONNECTION_REQUEST_2 => {
            if r.take(16).ok()? != MAGIC {
                return None;
            }
            // An address (7 bytes, or 29), the MTU and the client's number; before them, when
            // the client was given a cookie, the cookie and whether it can encrypt.
            if matches!(r.remaining(), 22 | 44) {
                if r.take(4).ok()? != cookies.of(peer).to_be_bytes() {
                    return None;
                }
                r.skip(1).ok()?;
            } else if careful {
                return None;
            }
            skip_addr(&mut r).ok()?;
            let mtu = r.u16_be().ok()?.clamp(576, 1500);
            let mut out = Vec::with_capacity(40);
            out.u8(ID_OPEN_CONNECTION_REPLY_2);
            out.bytes(&MAGIC);
            out.bytes(&server_guid.to_be_bytes());
            write_addr(&mut out, peer);
            out.u16_be(mtu);
            out.u8(0); // no encryption
            Some((out, Some(mtu)))
        }
        _ => None,
    }
}

/// A message in parts: only those that came take room.
struct Split {
    parts: BTreeMap<u32, Vec<u8>>,
    count: u32,
}

struct Sent {
    data: Vec<u8>,
    at: Instant,
}

/// Per-connection RakNet state.
pub struct Session {
    pub peer: SocketAddr,
    mtu: usize,
    // receive side
    acks: Vec<u32>,
    highest_seq: Option<u32>,
    nacks: Vec<u32>,
    reliable_window_start: u32,
    reliable_seen: HashMap<u32, ()>,
    order_expected: u32,
    order_queue: BTreeMap<u32, Vec<u8>>,
    splits: HashMap<u16, Split>,
    /// Bytes in `order_queue` and `splits`, and how many may be.
    held: usize,
    may_hold: usize,
    accepts: u8,
    // send side
    send_seq: u32,
    reliable_index: u32,
    order_index: u32,
    split_id: u16,
    /// Frames waiting to be packed into datagrams (and for room in the window).
    queue: VecDeque<Vec<u8>>,
    /// Bytes in `queue`.
    queued: usize,
    unacked: BTreeMap<u32, Sent>,
    pending_out: Vec<Vec<u8>>,
    rto: Duration,
    /// Smoothed round trip and its variation (RFC 6298), once measured.
    srtt: Option<Duration>,
    rttvar: Duration,
    cwnd: f64,
    ssthresh: f64,
    /// Losses of datagrams sent before this sequence number belong to a loss already
    /// answered (the window shrinks once per round trip, not once per lost datagram).
    recovery_seq: u32,
    /// When the client last acknowledged something, or had nothing to acknowledge.
    progress: Instant,
    pub connected: bool,
    pub closed: bool,
    pub last_recv: Instant,
}

impl Session {
    pub fn new(peer: SocketAddr, mtu: u16) -> Self {
        Self {
            peer,
            mtu: mtu as usize,
            acks: Vec::new(),
            highest_seq: None,
            nacks: Vec::new(),
            reliable_window_start: 0,
            reliable_seen: HashMap::new(),
            order_expected: 0,
            order_queue: BTreeMap::new(),
            splits: HashMap::new(),
            held: 0,
            may_hold: HELD_AT_LOGIN,
            accepts: 0,
            send_seq: 0,
            reliable_index: 0,
            order_index: 0,
            split_id: 0,
            queue: VecDeque::new(),
            queued: 0,
            unacked: BTreeMap::new(),
            pending_out: Vec::new(),
            rto: Duration::from_millis(300),
            srtt: None,
            rttvar: Duration::ZERO,
            cwnd: START_CWND,
            ssthresh: MAX_CWND,
            recovery_seq: 0,
            progress: Instant::now(),
            connected: false,
            closed: false,
            last_recv: Instant::now(),
        }
    }

    /// Feed one received datagram. Game payloads are appended to `out` in order.
    pub fn receive(&mut self, data: &[u8], out: &mut Vec<Vec<u8>>) -> DResult<()> {
        self.last_recv = Instant::now();
        let flags = *data.first().ok_or(DecodeError("empty"))?;
        if flags & FLAG_VALID == 0 {
            return Ok(()); // stray offline packet on a live session
        }
        let mut r = Reader::new(&data[1..]);
        if flags & FLAG_ACK != 0 {
            for seq in self.named(&mut r)? {
                if let Some(s) = self.unacked.remove(&seq) {
                    self.progress = Instant::now();
                    self.rtt_sample(s.at.elapsed());
                    // Slow start, then one more datagram per window's worth of ACKs.
                    let grow = if self.cwnd < self.ssthresh { 1.0 } else { 1.0 / self.cwnd };
                    self.cwnd = (self.cwnd + grow).min(MAX_CWND);
                }
            }
            return Ok(());
        }
        if flags & FLAG_NACK != 0 {
            // Nobody can know yet that what was sent a moment ago is missing.
            let young = self.srtt.map_or(Duration::from_millis(5), |t| t / 2);
            for seq in self.named(&mut r)? {
                if self.unacked.get(&seq).is_none_or(|s| s.at.elapsed() < young) {
                    continue;
                }
                if let Some(s) = self.unacked.remove(&seq) {
                    self.lost(seq);
                    self.resend(s.data);
                }
            }
            return Ok(());
        }
        let seq = u24(&mut r)?;
        self.acks.push(seq);
        match self.highest_seq {
            Some(h) if seq == h || seq_before(seq, h) => {
                self.nacks.retain(|&n| n != seq);
            }
            Some(h) if ahead(seq, h) < 1024 => {
                let room = MAX_NACKS.saturating_sub(self.nacks.len());
                self.nacks.extend((1..ahead(seq, h)).map(|i| (h + i) & U24).take(room));
                self.highest_seq = Some(seq);
            }
            _ => self.highest_seq = Some(seq),
        }
        while r.remaining() > 0 {
            self.frame(&mut r, out)?;
        }
        Ok(())
    }

    fn frame(&mut self, r: &mut Reader, out: &mut Vec<Vec<u8>>) -> DResult<()> {
        let flags = r.u8()?;
        let rel = flags >> 5;
        let split = flags & 0x10 != 0;
        let bits = r.u16_be()? as usize;
        let len = bits.div_ceil(8);
        let reliable = matches!(rel, 2 | 3 | 4 | 6 | 7);
        let sequenced = matches!(rel, 1 | 4);
        let ordered = matches!(rel, 1 | 3 | 4 | 7);
        let mut rindex = None;
        if reliable {
            rindex = Some(u24(r)?);
        }
        if sequenced {
            u24(r)?;
        }
        let mut oindex = None;
        if ordered {
            oindex = Some(u24(r)?);
            r.u8()?; // channel: Bedrock only uses 0
        }
        let mut split_info = None;
        if split {
            let count = r.i32_be()? as u32;
            let id = r.u16_be()?;
            let index = r.i32_be()? as u32;
            split_info = Some((count, id, index));
        }
        let body = r.take(len)?;

        if let Some(ri) = rindex {
            if seq_before(ri, self.reliable_window_start) || self.reliable_seen.contains_key(&ri) {
                return Ok(()); // duplicate
            }
            self.reliable_seen.insert(ri, ());
            while self.reliable_seen.remove(&self.reliable_window_start).is_some() {
                self.reliable_window_start = (self.reliable_window_start + 1) & U24;
            }
            if self.reliable_seen.len() > 8192 {
                return Err(DecodeError("reliable window overflow"));
            }
        }

        let body = match split_info {
            None => body.to_vec(),
            Some((count, id, index)) => {
                if count == 0 || count > MAX_SPLIT_PARTS || index >= count {
                    return Err(DecodeError("bad split"));
                }
                if !self.splits.contains_key(&id) && self.splits.len() >= MAX_SPLITS_IN_FLIGHT {
                    return Err(DecodeError("too many splits"));
                }
                let s = self.splits.entry(id).or_insert_with(|| Split { parts: BTreeMap::new(), count });
                if s.count != count {
                    return Err(DecodeError("split count changed"));
                }
                if let std::collections::btree_map::Entry::Vacant(v) = s.parts.entry(index) {
                    self.held += body.len() + PIECE;
                    v.insert(body.to_vec());
                }
                if (s.parts.len() as u32) < count {
                    return self.check_held();
                }
                let parts = self.splits.remove(&id).map(|s| s.parts).unwrap_or_default();
                let mut whole = Vec::with_capacity(parts.values().map(|p| p.len()).sum());
                for p in parts.into_values() {
                    self.held -= p.len() + PIECE;
                    whole.extend_from_slice(&p);
                }
                whole
            }
        };

        match (ordered && !sequenced, oindex) {
            (true, Some(oi)) => {
                if oi == self.order_expected {
                    self.message(body, out);
                    self.order_expected = (self.order_expected + 1) & U24;
                    while let Some(b) = self.order_queue.remove(&self.order_expected) {
                        self.held -= b.len() + PIECE;
                        self.message(b, out);
                        self.order_expected = (self.order_expected + 1) & U24;
                    }
                } else if ahead(oi, self.order_expected) < ORDER_WINDOW {
                    self.held += body.len() + PIECE;
                    if let Some(old) = self.order_queue.insert(oi, body) {
                        self.held -= old.len() + PIECE;
                    }
                    return self.check_held();
                }
            }
            _ => self.message(body, out),
        }
        Ok(())
    }

    fn check_held(&self) -> DResult<()> {
        if self.held > self.may_hold {
            return Err(DecodeError("too much waits for missing datagrams"));
        }
        Ok(())
    }

    /// The player is in the game: more may be under way.
    pub fn logged_in(&mut self) {
        self.may_hold = HELD_IN_GAME;
    }

    /// The client takes nothing in any more, though it may still talk.
    pub fn stuck(&self) -> bool {
        !self.unacked.is_empty() && self.progress.elapsed() > PATIENCE || self.queued > MAX_BACKLOG
    }

    /// The datagrams in flight that an ACK or NACK names.
    fn named(&self, r: &mut Reader) -> DResult<Vec<u32>> {
        let mut v = Vec::new();
        for _ in 0..r.u16_be()? {
            let single = r.u8()? != 0;
            let a = u24(r)?;
            let b = if single { a } else { u24(r)? };
            if b < a {
                return Err(DecodeError("bad ack range"));
            }
            v.extend(self.unacked.range(a..=b).map(|(k, _)| *k));
            if v.len() > 2 * MAX_CWND as usize {
                return Err(DecodeError("the same datagrams named again and again"));
            }
        }
        Ok(v)
    }

    /// A complete, ordered message: connection control or game data.
    fn message(&mut self, body: Vec<u8>, out: &mut Vec<Vec<u8>>) {
        let Some(&id) = body.first() else { return };
        match id {
            ID_GAME => {
                if self.connected {
                    out.push(body);
                }
            }
            ID_CONNECTED_PING if self.queued < BUSY => {
                let mut r = Reader::new(&body[1..]);
                if let Ok(t) = r.i64_be() {
                    let mut m = Vec::with_capacity(17);
                    m.u8(ID_CONNECTED_PONG);
                    m.i64_be(t);
                    m.i64_be(now_ms());
                    self.send_unreliable(m);
                }
            }
            ID_CONNECTION_REQUEST if !self.connected && self.accepts < MAX_ACCEPTS => {
                self.accepts += 1;
                let mut r = Reader::new(&body[1..]);
                let _guid = r.i64_be();
                let time = r.i64_be().unwrap_or(0);
                let mut m = Vec::with_capacity(160);
                m.u8(ID_CONNECTION_REQUEST_ACCEPTED);
                write_addr(&mut m, &self.peer);
                m.u16_be(0);
                let dummy: SocketAddr = "0.0.0.0:0".parse().unwrap();
                for _ in 0..20 {
                    write_addr(&mut m, &dummy);
                }
                m.i64_be(time);
                m.i64_be(now_ms());
                self.send(m);
            }
            ID_NEW_INCOMING_CONNECTION => self.connected = true,
            ID_DISCONNECT => self.closed = true,
            _ => {}
        }
    }

    /// Queue a message for reliable ordered delivery.
    pub fn send(&mut self, body: Vec<u8>) {
        let max = self.mtu - UDP_OVERHEAD - DATAGRAM_HEADER - FRAME_HEADER;
        let order = self.order_index;
        self.order_index += 1;
        if body.len() <= max {
            let mut f = Vec::with_capacity(body.len() + 11);
            f.u8(RELIABLE_ORDERED << 5);
            f.u16_be((body.len() * 8) as u16);
            put_u24(&mut f, self.reliable_index);
            self.reliable_index += 1;
            put_u24(&mut f, order);
            f.u8(0);
            f.bytes(&body);
            self.push_frame(f);
            return;
        }
        let parts = body.len().div_ceil(max);
        let id = self.split_id;
        self.split_id = self.split_id.wrapping_add(1);
        for (i, chunk) in body.chunks(max).enumerate() {
            let mut f = Vec::with_capacity(chunk.len() + FRAME_HEADER);
            f.u8((RELIABLE_ORDERED << 5) | 0x10);
            f.u16_be((chunk.len() * 8) as u16);
            put_u24(&mut f, self.reliable_index);
            self.reliable_index += 1;
            put_u24(&mut f, order);
            f.u8(0);
            f.i32_be(parts as i32);
            f.u16_be(id);
            f.i32_be(i as i32);
            f.bytes(chunk);
            self.push_frame(f);
        }
    }

    fn send_unreliable(&mut self, body: Vec<u8>) {
        let mut f = Vec::with_capacity(body.len() + 3);
        f.u8(0);
        f.u16_be((body.len() * 8) as u16);
        f.bytes(&body);
        self.push_frame(f);
    }

    fn push_frame(&mut self, f: Vec<u8>) {
        self.queued += f.len();
        self.queue.push_back(f);
    }

    /// Bytes waiting for room in the congestion window (not yet on the wire).
    pub fn backlog(&self) -> usize {
        self.queued
    }

    /// The smoothed round trip, once measured.
    pub fn rtt(&self) -> Option<Duration> {
        self.srtt
    }

    fn rtt_sample(&mut self, rtt: Duration) {
        match self.srtt {
            None => {
                self.srtt = Some(rtt);
                self.rttvar = rtt / 2;
            }
            Some(srtt) => {
                let diff = if srtt > rtt { srtt - rtt } else { rtt - srtt };
                self.rttvar = (self.rttvar * 3 + diff) / 4;
                self.srtt = Some((srtt * 7 + rtt) / 8);
            }
        }
        let srtt = self.srtt.unwrap_or(rtt);
        self.rto = (srtt + (self.rttvar * 4).max(Duration::from_millis(10))).clamp(MIN_RTO, MAX_RTO);
    }

    /// A datagram was lost: halve the window, once per round trip.
    fn lost(&mut self, seq: u32) {
        if seq_before(seq, self.recovery_seq) {
            return;
        }
        self.ssthresh = (self.cwnd / 2.0).max(MIN_CWND);
        self.cwnd = self.ssthresh;
        self.recovery_seq = self.send_seq;
    }

    /// Lets everything queued go out at the next flush, window or not (a kick message
    /// must not wait behind chunks when the connection closes right after).
    pub fn unthrottle(&mut self) {
        self.cwnd = MAX_CWND;
    }

    fn resend(&mut self, mut datagram: Vec<u8>) {
        // Same frames, new datagram sequence number.
        let seq = self.send_seq;
        self.send_seq = (self.send_seq + 1) & 0xff_ffff;
        datagram[1..4].copy_from_slice(&seq.to_le_bytes()[..3]);
        self.pending_out.push(datagram.clone());
        self.unacked.insert(seq, Sent { data: datagram, at: Instant::now() });
    }

    /// Pack queued frames into datagrams and collect everything that must go out now
    /// (ACKs, NACKs, new datagrams, retransmissions). Returns the datagrams.
    pub fn flush(&mut self) -> Vec<Vec<u8>> {
        let mut dgrams = std::mem::take(&mut self.pending_out);
        if !self.acks.is_empty() {
            self.acks.sort_unstable();
            self.acks.dedup();
            for some in self.acks.chunks(RANGES) {
                let mut d = vec![0xc0];
                write_ranges(&mut d, some);
                dgrams.push(d);
            }
            self.acks.clear();
        }
        if !self.nacks.is_empty() {
            self.nacks.sort_unstable();
            self.nacks.dedup();
            for some in self.nacks.chunks(RANGES) {
                let mut d = vec![0xa0];
                write_ranges(&mut d, some);
                dgrams.push(d);
            }
            self.nacks.clear();
        }
        // Retransmit anything not acknowledged in time, first. A timeout also backs the
        // timer off, so a client that is only slow is not flooded with copies.
        let now = Instant::now();
        let late: Vec<u32> = self.unacked.iter().filter(|(_, s)| now.duration_since(s.at) >= self.rto).map(|(k, _)| *k).collect();
        if !late.is_empty() {
            self.rto = (self.rto * 2).min(MAX_RTO);
            for k in late {
                if let Some(s) = self.unacked.remove(&k) {
                    self.lost(k);
                    self.resend(s.data);
                }
            }
        }
        dgrams.append(&mut self.pending_out);
        // New datagrams, while the window has room.
        let mut room = (self.cwnd as usize).saturating_sub(self.unacked.len());
        let limit = self.mtu - UDP_OVERHEAD;
        let mut cur: Vec<u8> = Vec::new();
        while let Some(f) = self.queue.front() {
            if !cur.is_empty() && cur.len() + f.len() > limit {
                let d = std::mem::take(&mut cur);
                self.seal(d, now, &mut dgrams);
            }
            if cur.is_empty() {
                if room == 0 {
                    break;
                }
                room -= 1;
                cur.reserve(limit);
                cur.extend_from_slice(&[FLAG_VALID | 0x04, 0, 0, 0]);
            }
            let Some(f) = self.queue.pop_front() else { break };
            self.queued -= f.len();
            cur.extend_from_slice(&f);
        }
        if !cur.is_empty() {
            self.seal(cur, now, &mut dgrams);
        }
        dgrams
    }

    fn seal(&mut self, mut d: Vec<u8>, now: Instant, out: &mut Vec<Vec<u8>>) {
        let seq = self.send_seq;
        self.send_seq = (self.send_seq + 1) & 0xff_ffff;
        d[1..4].copy_from_slice(&seq.to_le_bytes()[..3]);
        out.push(d.clone());
        if self.unacked.is_empty() {
            self.progress = now;
        }
        self.unacked.insert(seq, Sent { data: d, at: now });
    }

    /// When the next retransmission check is due, if anything is in flight.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.unacked.values().map(|s| s.at + self.rto).min()
    }

    pub fn has_output(&self) -> bool {
        !self.queue.is_empty() || !self.acks.is_empty() || !self.nacks.is_empty() || !self.pending_out.is_empty()
    }

    /// RakNet-level disconnect notification.
    pub fn disconnect(&mut self) {
        self.send(vec![ID_DISCONNECT]);
    }
}

fn write_ranges(out: &mut Vec<u8>, sorted: &[u32]) {
    let pos = out.len();
    out.u16_be(0);
    let mut n = 0u16;
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        if start == end {
            out.u8(1);
            put_u24(out, start);
        } else {
            out.u8(0);
            put_u24(out, start);
            put_u24(out, end);
        }
        n += 1;
        i += 1;
    }
    out[pos..pos + 2].copy_from_slice(&n.to_be_bytes());
}

/// RakNet's numbers have 24 bits and start again after the last.
const U24: u32 = 0xff_ffff;

/// How far `a` is ahead of `b` in that order.
fn ahead(a: u32, b: u32) -> u32 {
    a.wrapping_sub(b) & U24
}

/// `a` comes before `b` in that order.
fn seq_before(a: u32, b: u32) -> bool {
    a != b && ahead(b, a) < 0x80_0000
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new("127.0.0.1:19132".parse().unwrap(), 1400)
    }

    /// Sequence numbers of the game datagrams in a flush (not ACKs or NACKs).
    fn seqs(dgrams: &[Vec<u8>]) -> Vec<u32> {
        dgrams.iter().filter(|d| d[0] & (FLAG_ACK | FLAG_NACK) == 0).map(|d| u32::from_le_bytes([d[1], d[2], d[3], 0])).collect()
    }

    fn reply(s: &mut Session, flag: u8, seqs: &[u32]) {
        let mut d = vec![FLAG_VALID | flag];
        write_ranges(&mut d, seqs);
        s.receive(&d, &mut Vec::new()).unwrap();
    }

    /// What is in flight was sent a while ago.
    fn aged(s: &mut Session) {
        for v in s.unacked.values_mut() {
            v.at -= Duration::from_millis(50);
        }
    }

    /// A datagram with one reliable ordered frame, a part of a message if `split`.
    fn datagram(seq: u32, reliable: u32, order: u32, split: Option<(i32, u16, i32)>, body: &[u8]) -> Vec<u8> {
        let mut d = vec![FLAG_VALID];
        put_u24(&mut d, seq);
        d.u8((RELIABLE_ORDERED << 5) | if split.is_some() { 0x10 } else { 0 });
        d.u16_be((body.len() * 8) as u16);
        put_u24(&mut d, reliable);
        put_u24(&mut d, order);
        d.u8(0);
        if let Some((count, id, index)) = split {
            d.i32_be(count);
            d.u16_be(id);
            d.i32_be(index);
        }
        d.bytes(body);
        d
    }

    #[test]
    fn messages_arrive_whole_and_in_order() {
        let mut s = session();
        s.connected = true;
        let mut out = Vec::new();
        s.receive(&datagram(0, 0, 1, None, &[0xfe, 3]), &mut out).unwrap();
        s.receive(&datagram(1, 1, 0, Some((2, 7, 1)), &[2]), &mut out).unwrap();
        assert!(out.is_empty() && s.held > 0);
        s.receive(&datagram(2, 2, 0, Some((2, 7, 0)), &[0xfe, 1]), &mut out).unwrap();
        assert_eq!(out, [vec![0xfe, 1, 2], vec![0xfe, 3]]);
        assert_eq!(s.held, 0);
    }

    #[test]
    fn numbers_start_again_after_the_last() {
        let mut s = session();
        s.connected = true;
        (s.highest_seq, s.reliable_window_start, s.order_expected) = (Some(U24 - 1), U24, U24);
        let mut out = Vec::new();
        s.receive(&datagram(U24, U24, U24, None, &[0xfe, 1]), &mut out).unwrap();
        s.receive(&datagram(2, 1, 1, None, &[0xfe, 3]), &mut out).unwrap();
        assert_eq!(s.nacks, [0, 1]);
        s.receive(&datagram(0, 0, 0, None, &[0xfe, 2]), &mut out).unwrap();
        s.receive(&datagram(3, U24, U24, None, &[0xfe, 1]), &mut out).unwrap();
        assert_eq!(out, [[0xfe, 1], [0xfe, 2], [0xfe, 3]], "each once, in order");
        assert_eq!(s.nacks, [1]);
    }

    #[test]
    fn messages_that_never_become_whole_take_little_room() {
        let mut s = session();
        // Parts of many are named, one of each comes: only that one takes room.
        s.receive(&datagram(0, 0, 0, Some((8192, 0, 8191)), &[1; 100]), &mut Vec::new()).unwrap();
        assert_eq!(s.held, 100 + PIECE);
        let mut n = 1;
        while s.receive(&datagram(n, n, n, None, &[0xfe; 1300]), &mut Vec::new()).is_ok() {
            n += 1;
            assert!(n < 4096, "never told to stop");
        }
        assert!(s.held <= HELD_AT_LOGIN + 2000, "{} bytes held", s.held);
    }

    #[test]
    fn a_client_that_acknowledges_nothing_is_given_up() {
        let mut s = session();
        assert!(!s.stuck());
        s.send(vec![0xfe; 100]);
        s.flush();
        assert!(!s.stuck());
        s.progress -= PATIENCE * 2;
        assert!(s.stuck());
        let all: Vec<u32> = s.unacked.keys().copied().collect();
        reply(&mut s, FLAG_ACK, &all);
        assert!(!s.stuck());
        while s.queued <= MAX_BACKLOG {
            s.send(vec![0xfe; 1 << 20]);
        }
        assert!(s.stuck(), "nor may all that waits for it fill the memory");
    }

    #[test]
    fn answers_and_repeats_are_limited() {
        let mut s = session();
        let mut hello = vec![ID_CONNECTION_REQUEST];
        hello.extend([0; 17]);
        for i in 0..100 {
            s.receive(&datagram(i, i, i, None, &hello), &mut Vec::new()).unwrap();
        }
        assert_eq!(s.queue.len(), MAX_ACCEPTS as usize);
        for i in 100..4000 {
            s.receive(&datagram(i * 1000, i, i, None, &[ID_CONNECTED_PING, 0, 0, 0, 0, 0, 0, 0, 0]), &mut Vec::new()).unwrap();
        }
        assert!(s.queued < BUSY + 1000);
        assert!(s.nacks.len() <= MAX_NACKS);
        assert!(s.flush().iter().all(|d| d.len() <= 1400), "all fit in a datagram");
        // The same datagrams named over and over in one ACK or NACK.
        aged(&mut s);
        let mut again = vec![FLAG_VALID | FLAG_NACK];
        again.u16_be(300);
        for _ in 0..300 {
            again.u8(0);
            put_u24(&mut again, 0);
            put_u24(&mut again, U24);
        }
        let before = s.unacked.len();
        let _ = s.receive(&again, &mut Vec::new());
        assert!(s.pending_out.len() <= before, "each is sent once more at most");
    }

    #[test]
    fn cookies_are_asked_for_when_many_connect() {
        let (a, b): (SocketAddr, SocketAddr) = ("10.0.0.1:5000".parse().unwrap(), "10.0.0.2:5000".parse().unwrap());
        let cookies = Cookies::new();
        let ask = |d: &[u8], peer: &SocketAddr, careful: bool| offline(d, peer, 1, &cookies, careful, String::new);
        let mut one = vec![ID_OPEN_CONNECTION_REQUEST_1];
        one.bytes(&MAGIC);
        one.u8(11);
        one.resize(1400, 0);
        let two = |cookie: Option<&[u8]>, addr: &SocketAddr| {
            let mut d = vec![ID_OPEN_CONNECTION_REQUEST_2];
            d.bytes(&MAGIC);
            if let Some(c) = cookie {
                d.bytes(c);
                d.u8(0);
            }
            write_addr(&mut d, addr);
            d.u16_be(1400);
            d.i64_be(77);
            d
        };
        let v6: SocketAddr = "[::1]:19132".parse().unwrap();
        let (calm, _) = ask(&one, &a, false).unwrap();
        assert_eq!((calm[25], calm.len()), (0, 28));
        for to in [&a, &v6] {
            assert_eq!(ask(&two(None, to), &a, false).unwrap().1, Some(1400));
            assert!(ask(&two(None, to), &a, true).is_none());
        }
        let (busy, _) = ask(&one, &a, true).unwrap();
        assert_eq!((busy[25], busy.len()), (1, 32));
        let cookie = &busy[26..30];
        for to in [&a, &v6] {
            assert_eq!(ask(&two(Some(cookie), to), &a, true).unwrap().1, Some(1400));
            assert_eq!(ask(&two(Some(cookie), to), &a, false).unwrap().1, Some(1400), "also when it is calm again");
            assert!(ask(&two(Some(cookie), to), &b, true).is_none(), "somebody else's cookie");
        }
    }

    #[test]
    fn a_burst_goes_out_as_fast_as_it_is_acknowledged() {
        let mut s = session();
        for _ in 0..2000 {
            s.send(vec![0xfe; 600]);
        }
        let first = seqs(&s.flush());
        assert_eq!(first.len(), START_CWND as usize, "only a window's worth at once");
        assert!(s.has_output(), "the rest waits");
        assert!(seqs(&s.flush()).is_empty(), "nothing more until ACKs come");
        reply(&mut s, FLAG_ACK, &first);
        let second = seqs(&s.flush());
        assert_eq!(second.len(), 2 * START_CWND as usize, "slow start doubles per round trip");
        let mut sent = first.len() + second.len();
        let mut last = second;
        while s.has_output() {
            reply(&mut s, FLAG_ACK, &last);
            last = seqs(&s.flush());
            sent += last.len();
        }
        assert_eq!(sent, 1000, "two 600-byte frames per datagram");
    }

    #[test]
    fn losses_halve_the_window_once_per_round_trip() {
        let mut s = session();
        for _ in 0..400 {
            s.send(vec![0xfe; 600]);
        }
        let first = seqs(&s.flush());
        aged(&mut s);
        reply(&mut s, FLAG_NACK, &first[..10]);
        assert_eq!(s.cwnd, START_CWND / 2.0, "ten losses in one window shrink it once");
        let out = s.flush();
        assert_eq!(seqs(&out).len(), 10, "the lost datagrams again, nothing new: 64 still in flight");
        // A loss of a datagram sent after the first reduction counts again.
        let resent = seqs(&out);
        reply(&mut s, FLAG_NACK, &resent[..1]);
        assert_eq!(s.cwnd, START_CWND / 2.0, "but nobody can miss it before it had time to arrive");
        assert!(s.pending_out.is_empty());
        aged(&mut s);
        reply(&mut s, FLAG_NACK, &resent[..1]);
        assert_eq!(s.cwnd, START_CWND / 4.0);
    }

    #[test]
    fn timeouts_back_off() {
        let mut s = session();
        s.send(vec![0xfe; 100]);
        let first = seqs(&s.flush());
        assert_eq!(first.len(), 1);
        let rto = s.rto;
        for v in s.unacked.values_mut() {
            v.at -= rto;
        }
        let again = seqs(&s.flush());
        assert_eq!(again.len(), 1, "retransmitted");
        assert_ne!(again, first, "under a new sequence number");
        assert_eq!(s.rto, rto * 2);
        reply(&mut s, FLAG_ACK, &again);
        assert!(s.unacked.is_empty());
        assert!(s.rto >= MIN_RTO && s.rto <= MAX_RTO);
    }

    #[test]
    fn kicks_skip_the_window() {
        let mut s = session();
        for _ in 0..400 {
            s.send(vec![0xfe; 600]);
        }
        s.flush();
        s.unthrottle();
        s.flush();
        assert!(!s.has_output(), "everything queued went out");
    }
}
