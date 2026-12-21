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

/// Handle an offline (unconnected) message. Returns the reply, if any, and for
/// OpenConnectionRequest2 the negotiated MTU (meaning: create a session).
pub fn offline(data: &[u8], peer: &SocketAddr, server_guid: u64, motd: impl Fn() -> String) -> Option<(Vec<u8>, Option<u16>)> {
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
            out.u8(0); // no security
            out.u16_be(mtu);
            Some((out, None))
        }
        ID_OPEN_CONNECTION_REQUEST_2 => {
            if r.take(16).ok()? != MAGIC {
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

struct Split {
    parts: Vec<Option<Vec<u8>>>,
    have: u32,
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
            for seq in read_ranges(&mut r)? {
                if let Some(s) = self.unacked.remove(&seq) {
                    self.rtt_sample(s.at.elapsed());
                    // Slow start, then one more datagram per window's worth of ACKs.
                    let grow = if self.cwnd < self.ssthresh { 1.0 } else { 1.0 / self.cwnd };
                    self.cwnd = (self.cwnd + grow).min(MAX_CWND);
                }
            }
            return Ok(());
        }
        if flags & FLAG_NACK != 0 {
            for seq in read_ranges(&mut r)? {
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
            Some(h) if seq > h + 1 && seq - h < 1024 => {
                self.nacks.extend(h + 1..seq);
                self.highest_seq = Some(seq);
            }
            Some(h) if seq <= h => {
                self.nacks.retain(|&n| n != seq);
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
            if ri < self.reliable_window_start || self.reliable_seen.contains_key(&ri) {
                return Ok(()); // duplicate
            }
            self.reliable_seen.insert(ri, ());
            while self.reliable_seen.remove(&self.reliable_window_start).is_some() {
                self.reliable_window_start += 1;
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
                let s = self.splits.entry(id).or_insert_with(|| Split { parts: vec![None; count as usize], have: 0 });
                if s.parts.len() != count as usize {
                    return Err(DecodeError("split count changed"));
                }
                if s.parts[index as usize].is_none() {
                    s.parts[index as usize] = Some(body.to_vec());
                    s.have += 1;
                }
                if s.have < count {
                    return Ok(());
                }
                let s = self.splits.remove(&id).unwrap();
                let mut whole = Vec::with_capacity(s.parts.iter().map(|p| p.as_ref().map_or(0, |p| p.len())).sum());
                for p in s.parts {
                    whole.extend_from_slice(&p.unwrap());
                }
                whole
            }
        };

        match (ordered && !sequenced, oindex) {
            (true, Some(oi)) => {
                if oi == self.order_expected {
                    self.message(body, out);
                    self.order_expected += 1;
                    while let Some(b) = self.order_queue.remove(&self.order_expected) {
                        self.message(b, out);
                        self.order_expected += 1;
                    }
                } else if oi > self.order_expected && oi - self.order_expected < ORDER_WINDOW {
                    self.order_queue.insert(oi, body);
                }
            }
            _ => self.message(body, out),
        }
        Ok(())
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
            ID_CONNECTED_PING => {
                let mut r = Reader::new(&body[1..]);
                if let Ok(t) = r.i64_be() {
                    let mut m = Vec::with_capacity(17);
                    m.u8(ID_CONNECTED_PONG);
                    m.i64_be(t);
                    m.i64_be(now_ms());
                    self.send_unreliable(m);
                }
            }
            ID_CONNECTION_REQUEST => {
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
            let mut d = vec![0xc0];
            write_ranges(&mut d, &self.acks);
            self.acks.clear();
            dgrams.push(d);
        }
        if !self.nacks.is_empty() {
            self.nacks.sort_unstable();
            self.nacks.dedup();
            let mut d = vec![0xa0];
            write_ranges(&mut d, &self.nacks);
            self.nacks.clear();
            dgrams.push(d);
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

fn read_ranges(r: &mut Reader) -> DResult<Vec<u32>> {
    let n = r.u16_be()?;
    let mut v = Vec::new();
    for _ in 0..n {
        let single = r.u8()? != 0;
        let a = u24(r)?;
        let b = if single { a } else { u24(r)? };
        if b < a || b - a > 8192 {
            return Err(DecodeError("bad ack range"));
        }
        v.extend(a..=b);
    }
    Ok(v)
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

/// `a` comes before `b` in 24-bit datagram sequence order.
fn seq_before(a: u32, b: u32) -> bool {
    a != b && (b.wrapping_sub(a) & 0xff_ffff) < 0x80_0000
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
        reply(&mut s, FLAG_NACK, &first[..10]);
        assert_eq!(s.cwnd, START_CWND / 2.0, "ten losses in one window shrink it once");
        let out = s.flush();
        assert_eq!(seqs(&out).len(), 10, "the lost datagrams again, nothing new: 64 still in flight");
        // A loss of a datagram sent after the first reduction counts again.
        let resent = seqs(&out);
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
