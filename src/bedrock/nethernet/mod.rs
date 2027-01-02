//! NetherNet: the WebRTC transport Bedrock clients use since 1.26.60 (they no longer speak
//! RakNet to servers).
//!
//! A client first asks for the server's details (`GET /v1/join`) and sends its SDP offer
//! (`POST /v1/join/{networkId}`) over HTTP(S) on the server's TCP port ([`signaling`]), or
//! over the LAN discovery channel on UDP 7551 ([`lan`]). The answer names Flint's own Bedrock
//! UDP socket as the only ICE candidate address, so game traffic shares the RakNet port: STUN,
//! DTLS and RakNet datagrams are told apart by their first byte (RFC 7983 ranges vs RakNet's
//! IDs). Flint is an ICE-lite peer: it only answers the client's connectivity checks.
//!
//! Each connection is a sans-IO [`str0m::Rtc`] owned by the connection's task, fed the
//! datagrams the receive loop routes to it, just like a RakNet [`super::raknet::Session`]: no
//! extra sockets, threads or locks per player. Game batches travel without RakNet's 0xFE byte
//! and without Minecraft encryption (DTLS encrypts), each prefixed by a one-byte count of the
//! fragments still to come. Batches are fragmented and reassembled in place.

mod again;
mod dtls;
pub mod identity;
pub mod lan;
mod lines;
pub mod signaling;

use super::Datagram;
use super::link::Piece;
use p384::PublicKey;
use parking_lot::Mutex;
use sctp_proto::{Known, with_known};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;
use str0m::channel::ChannelId;
use str0m::change::SdpOffer;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tokio::sync::mpsc;

/// Largest fragment payload: vanilla's `a=max-message-size` (256 KiB) minus the header byte.
const MAX_SEGMENT: usize = 262_143;
/// A reassembled batch may not grow past this (the game decompresses at most 8 MiB anyway).
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// And before the player is in the game: a login, with a skin.
const MAX_AT_LOGIN: usize = 8 * 1024 * 1024;
/// Nobody is sent more than this ahead of what they take in.
const MAX_WAITING: usize = 64 * 1024 * 1024;
/// Data the SCTP association may hold unacknowledged: room for a burst of chunks.
const MAX_BUFFERED: usize = 2 * 1024 * 1024;
/// Remote addresses one connection may be reached from (its ICE candidates).
const MAX_ADDRS: usize = 8;
const RELIABLE: &str = "ReliableDataChannel";
const UNRELIABLE: &str = "UnreliableDataChannel";

/// State shared by every NetherNet connection.
pub struct NetherNet {
    /// One DTLS certificate for the whole run: the identity assertion over its fingerprint
    /// is then signed once, not per connection.
    cert: str0m::config::DtlsCert,
    pub key: identity::ServerKey,
    /// Connections by our ICE username fragment, so the first STUN request from a new
    /// address finds its connection.
    pending: Mutex<HashMap<String, (mpsc::Sender<Datagram>, usize)>>,
    /// Addresses to advertise besides the ones a client reached us at (bedrock.public_address).
    pub public: Vec<IpAddr>,
    /// What the lines to earlier players carried; None without `quick_join`.
    lines: Option<lines::Lines>,
    /// Our network ID on the LAN discovery channel.
    pub network_id: u64,
}

/// Why an offer was turned down.
pub enum Refused {
    /// The client's identity is missing or does not verify (HTTP 403).
    Identity(String),
    /// The offer is malformed (HTTP 400).
    Offer(String),
}

impl NetherNet {
    pub fn new(key: identity::ServerKey, public: Vec<IpAddr>, quick_join: bool) -> Self {
        let mut provider = str0m::crypto::from_feature_flags();
        if quick_join {
            provider.dtls_provider = &dtls::Provider;
        }
        let cert = provider.dtls_provider.generate_certificate().expect("DTLS certificate");
        provider.install_process_default();
        Self { cert, key, pending: Mutex::new(HashMap::new()), public, lines: quick_join.then(Default::default), network_id: fastrand::u64(1..) }
    }

    /// Answer an SDP offer. `addrs` are the addresses to advertise as our ICE candidates
    /// (their port is Flint's Bedrock UDP port); `assert` adds our identity (HTTP signaling
    /// requires it; vanilla LAN answers have none); `require_identity` refuses offers without
    /// a verifiable client identity. Returns the answer and the connection, not yet routed.
    pub fn answer(&self, offer: &str, addrs: &[SocketAddr], assert: bool, require_identity: bool, client: SocketAddr) -> Result<(String, Session), Refused> {
        // The identity line is NetherNet's, not WebRTC's: take it out before parsing.
        let mut identity = None;
        let mut cleaned = String::with_capacity(offer.len());
        let mut max_message = 65_536usize;
        for line in offer.lines() {
            let line = line.trim_end_matches('\r');
            if let Some(v) = line.strip_prefix("a=identity:") {
                identity = Some(v.to_string());
                continue;
            }
            if let Some(v) = line.strip_prefix("a=max-message-size:") {
                max_message = v.trim().parse::<usize>().ok().filter(|&n| n > 1).unwrap_or(usize::MAX);
            }
            // Offered the choice of who begins DTLS, begin it: our first words then travel with the
            // answer to the client's first ping, and there is no cookie to ask for (we heard from the
            // address already). str0m would wait for the client: two trips more. Mojang's games answer
            // each other so, too.
            cleaned.push_str(if line == "a=setup:actpass" { "a=setup:passive" } else { line });
            cleaned.push_str("\r\n");
        }
        let key = match identity {
            Some(id) => match identity::verify_client(&id, &identity::fingerprints_json(offer)) {
                Ok(k) => Some(k),
                Err(e) if require_identity => return Err(Refused::Identity(e)),
                Err(e) => {
                    log::debug!("NetherNet offer from {client}: identity ignored ({e})");
                    None
                }
            },
            None if require_identity => return Err(Refused::Identity("offer without an identity".into())),
            None => None,
        };
        let sdp = SdpOffer::from_sdp_string(&cleaned).map_err(|e| Refused::Offer(e.to_string()))?;
        let now = Instant::now();
        let mut rtc = Rtc::builder()
            .set_ice_lite(true)
            .set_dtls_cert(self.cert.clone())
            .set_sctp_max_buffered_amount(MAX_BUFFERED)
            .set_stats_interval(None)
            .build(now);
        let mut local = Vec::new();
        for a in addrs {
            if local.contains(a) {
                continue;
            }
            match Candidate::host(*a, "udp") {
                Ok(c) => {
                    if rtc.add_local_candidate(c).is_some() {
                        local.push(*a);
                    }
                }
                Err(e) => log::debug!("NetherNet: no candidate for {a}: {e}"),
            }
        }
        if local.is_empty() {
            return Err(Refused::Offer("no address to offer the client".into()));
        }
        // Where we begin DTLS, we begin SCTP as well, and that is made here.
        let line = self.lines.as_ref().map(|l| l.to(client.ip(), now)).unwrap_or_default();
        let answer = with_known(&line, || rtc.sdp_api().accept_offer(sdp)).map_err(|e| Refused::Offer(e.to_string()))?;
        let mut answer = answer.to_sdp_string();
        if assert {
            let line = format!("a=identity:{}\r\n", self.key.assertion(&identity::fingerprints_json(&answer)));
            match answer.find("\r\nm=") {
                Some(i) => answer.insert_str(i + 2, &line),
                None => answer.push_str(&line),
            }
        }
        let ufrag = answer.lines().find_map(|l| l.trim_end().strip_prefix("a=ice-ufrag:")).unwrap_or("").to_string();
        let session = Session {
            rtc,
            local,
            ufrag,
            segment: max_message.saturating_sub(1).clamp(1, MAX_SEGMENT),
            reliable: None,
            unreliable: None,
            partial: Vec::new(),
            left: 0,
            longest: MAX_AT_LOGIN,
            queue: VecDeque::new(),
            out: Vec::new(),
            dirty: true,
            timeout: None,
            connected: false,
            peer: client,
            closed: false,
            last_recv: now,
            key,
            now: line.clone(),
            line: Some(line),
            again: again::Again::new(self.lines.is_some()),
        };
        Ok((answer, session))
    }

    /// Make a connection reachable: its first STUN request (from any address) finds it.
    pub fn register(&self, s: &Session, tx: mpsc::Sender<Datagram>) {
        self.pending.lock().insert(s.ufrag.clone(), (tx, 0));
    }

    pub fn unregister(&self, ufrag: &str) {
        self.pending.lock().remove(ufrag);
    }

    /// The connection a STUN binding request from an unknown address is for, from its
    /// USERNAME ("ours:theirs"). The connection itself checks the message's integrity.
    pub fn route_stun(&self, data: &[u8]) -> Option<mpsc::Sender<Datagram>> {
        let user = stun_username(data)?;
        let ours = user.split(':').next()?;
        let mut pending = self.pending.lock();
        let (tx, addrs) = pending.get_mut(ours)?;
        if *addrs >= MAX_ADDRS {
            return None;
        }
        *addrs += 1;
        Some(tx.clone())
    }
}

/// True for a STUN message (RFC 5389: first two bits zero and the magic cookie).
pub fn is_stun(d: &[u8]) -> bool {
    d.len() >= 20 && d[0] < 2 && d[4..8] == [0x21, 0x12, 0xa4, 0x42]
}

fn stun_username(d: &[u8]) -> Option<&str> {
    if !is_stun(d) || d[0..2] != [0x00, 0x01] {
        return None; // not a binding request
    }
    let len = u16::from_be_bytes([d[2], d[3]]) as usize;
    let body = d.get(20..20 + len)?;
    let mut i = 0;
    while i + 4 <= body.len() {
        let ty = u16::from_be_bytes([body[i], body[i + 1]]);
        let n = u16::from_be_bytes([body[i + 2], body[i + 3]]) as usize;
        let v = body.get(i + 4..i + 4 + n)?;
        if ty == 0x0006 {
            return std::str::from_utf8(v).ok();
        }
        i += 4 + n.div_ceil(4) * 4;
    }
    None
}

/// A batch on its way into the SCTP send buffer.
struct Waiting {
    /// What has not gone yet. The first byte of a batch (0xFE) never goes: NetherNet has its own.
    pieces: VecDeque<Piece>,
    /// How much of the front piece went.
    at: usize,
    left: usize,
}

impl Waiting {
    fn new(pieces: Vec<Piece>) -> Waiting {
        let left = pieces.iter().map(|p| p.bytes().len()).sum();
        let mut w = Waiting { pieces: pieces.into(), at: 0, left };
        w.went(1.min(left));
        w
    }

    /// The next `len` bytes behind a header that says how many fragments follow this one.
    fn fragment(&mut self, header: u8, len: usize) -> Cow<'_, [u8]> {
        // Most batches are one piece. There the byte before the fragment (0xFE, or the last of
        // the fragment before it) becomes the header, so nothing is copied.
        let at = self.at;
        if at > 0 && matches!(self.pieces.front(), Some(Piece::Own(b)) if b.len() - at >= len) {
            let Some(Piece::Own(b)) = self.pieces.front_mut() else { unreachable!() };
            b[at - 1] = header;
            return Cow::Borrowed(&b[at - 1..at + len]);
        }
        let mut out = Vec::with_capacity(1 + len);
        out.push(header);
        let mut from = at;
        for p in &self.pieces {
            let b = &p.bytes()[from..];
            out.extend_from_slice(&b[..b.len().min(1 + len - out.len())]);
            from = 0;
            if out.len() > len {
                break;
            }
        }
        Cow::Owned(out)
    }

    /// So many bytes went.
    fn went(&mut self, bytes: usize) {
        self.at += bytes;
        self.left -= bytes;
        while let Some(p) = self.pieces.front().filter(|p| p.bytes().len() <= self.at) {
            self.at -= p.bytes().len();
            self.pieces.pop_front();
        }
    }
}

/// One NetherNet connection: the WebRTC state plus NetherNet's message framing.
pub struct Session {
    rtc: Rtc,
    /// Our candidate addresses. Datagrams reach Flint's wildcard socket without their
    /// destination address, so each is credited to the first candidate of its family.
    local: Vec<SocketAddr>,
    pub ufrag: String,
    segment: usize,
    reliable: Option<ChannelId>,
    unreliable: Option<ChannelId>,
    /// A batch being reassembled (0xFE first, as RakNet batches are) and the fragments left.
    partial: Vec<u8>,
    left: u8,
    /// How long such a batch may get.
    longest: usize,
    /// Batches waiting for room in the SCTP send buffer.
    queue: VecDeque<Waiting>,
    out: Vec<(SocketAddr, Vec<u8>)>,
    /// Something may be waiting in `rtc` to be polled.
    dirty: bool,
    timeout: Option<Instant>,
    connected: bool,
    /// The client: its signaling address until ICE picks the address it talks from.
    pub peer: SocketAddr,
    pub closed: bool,
    pub last_recv: Instant,
    /// The key the client's identity assertion was signed with; its login must name it.
    pub key: Option<PublicKey>,
    /// What is known of the line to the client, until SCTP has begun with it.
    line: Option<Arc<Known>>,
    /// The same, for how long the line takes now.
    now: Arc<Known>,
    /// What was said last, to say it again.
    again: again::Again,
}

impl Session {
    /// All that may begin the SCTP association goes through here: it is to know the line.
    fn rtc<R>(&mut self, f: impl FnOnce(&mut Rtc) -> R) -> R {
        match &self.line {
            Some(line) => with_known(line, || f(&mut self.rtc)),
            None => f(&mut self.rtc),
        }
    }

    /// Feed one datagram; whole game batches (starting with 0xFE) are appended to `out`.
    pub fn receive(&mut self, d: &Datagram, out: &mut Vec<Vec<u8>>) {
        let now = Instant::now();
        let Some(dest) = self.local.iter().find(|a| a.is_ipv4() == d.from.is_ipv4()).or(self.local.first()).copied() else { return };
        let Ok(recv) = Receive::new(Protocol::Udp, d.from, dest, &d.data) else { return };
        self.last_recv = now;
        self.again.heard(&d.data, now);
        if let Err(e) = self.rtc(|r| r.handle_input(Input::Receive(now, recv))) {
            log::debug!("NetherNet {}: {e}", self.peer);
            self.closed = true;
            return;
        }
        self.dirty = true;
        self.poll(out);
    }

    /// Queue a finished batch (its first byte is RakNet's 0xFE, which becomes the first
    /// fragment header).
    pub fn send(&mut self, batch: Vec<u8>) {
        if batch.len() > 1 {
            self.send_pieces(vec![Piece::Own(batch)]);
        }
    }

    /// Queue a finished batch that is in pieces.
    pub fn send_pieces(&mut self, pieces: Vec<Piece>) {
        self.queue.push_back(Waiting::new(pieces));
        self.pump();
    }

    /// Hand queued batches to SCTP while its buffer has room.
    fn pump(&mut self) {
        let Some(id) = self.reliable else { return };
        while let Some(w) = self.queue.front_mut() {
            let Some(mut ch) = self.rtc.channel(id) else { return };
            while w.left > 0 {
                let len = self.segment.min(w.left);
                let last = (w.left - 1) / self.segment;
                match ch.write(true, &w.fragment(last as u8, len)) {
                    Ok(true) => w.went(len),
                    Ok(false) => {
                        // Full: try again when the buffered amount drops.
                        ch.set_buffered_amount_low_threshold(MAX_BUFFERED / 2);
                        self.dirty = true;
                        return;
                    }
                    Err(e) => {
                        log::debug!("NetherNet {}: write: {e}", self.peer);
                        self.closed = true;
                        return;
                    }
                }
            }
            self.queue.pop_front();
            self.dirty = true;
        }
    }

    fn poll(&mut self, msgs: &mut Vec<Vec<u8>>) {
        loop {
            match self.rtc(|r| r.poll_output()) {
                Ok(Output::Timeout(t)) => {
                    self.timeout = Some(t);
                    break;
                }
                Ok(Output::Transmit(t)) => {
                    if self.connected {
                        // DTLS and SCTP only go to the address ICE picked.
                        self.peer = t.destination;
                    }
                    self.out.push((t.destination, t.contents.into()))
                }
                Ok(Output::Event(ev)) => self.event(ev, msgs),
                Err(e) => {
                    log::debug!("NetherNet {}: {e}", self.peer);
                    self.closed = true;
                    break;
                }
            }
        }
        self.dirty = false;
        if !self.rtc.is_alive() {
            self.closed = true;
        }
    }

    fn event(&mut self, ev: Event, msgs: &mut Vec<Vec<u8>>) {
        match ev {
            Event::Connected => {
                self.connected = true;
                log::debug!("NetherNet {}: DTLS connected", self.peer);
            }
            Event::IceConnectionStateChange(s) => {
                log::trace!("NetherNet {}: ICE {s:?}", self.peer);
                if s == IceConnectionState::Disconnected {
                    self.closed = true;
                }
            }
            Event::ChannelOpen(id, label) => match label.as_str() {
                RELIABLE => {
                    self.reliable = Some(id);
                    self.line = None;
                    self.pump();
                }
                UNRELIABLE => self.unreliable = Some(id),
                _ => log::debug!("NetherNet {}: unexpected data channel {label:?}", self.peer),
            },
            Event::ChannelData(cd) => {
                let mut data = cd.data;
                let Some(&left) = data.first() else { return };
                if Some(cd.id) == self.reliable {
                    if self.partial.is_empty() {
                        data[0] = 0xfe;
                        if left == 0 {
                            msgs.push(data);
                        } else {
                            self.partial = data;
                            self.left = left;
                        }
                    } else if left + 1 == self.left && self.partial.len() + data.len() <= self.longest {
                        self.partial.extend_from_slice(&data[1..]);
                        self.left = left;
                        if left == 0 {
                            msgs.push(std::mem::take(&mut self.partial));
                        }
                    } else {
                        log::debug!("NetherNet {}: bad fragment sequence", self.peer);
                        self.closed = true;
                    }
                } else if Some(cd.id) == self.unreliable && left == 0 {
                    data[0] = 0xfe;
                    msgs.push(data);
                }
            }
            Event::ChannelBufferedAmountLow(_) => self.pump(),
            Event::ChannelClose(id) => {
                if Some(id) == self.reliable {
                    self.closed = true;
                }
            }
            _ => {}
        }
    }

    /// Datagrams to send now (after running due timers).
    pub fn flush(&mut self) -> Vec<(SocketAddr, Vec<u8>)> {
        let now = Instant::now();
        // Also when there is something new to send: SCTP goes by the time it was last told,
        // and paces and measures with it.
        if self.dirty || self.timeout.is_some_and(|t| t <= now) {
            if let Err(e) = self.rtc(|r| r.handle_input(Input::Timeout(now))) {
                log::debug!("NetherNet {}: {e}", self.peer);
                self.closed = true;
            }
            self.dirty = true;
        }
        if self.dirty {
            let mut msgs = Vec::new();
            self.poll(&mut msgs);
            self.pump();
            if self.dirty {
                self.poll(&mut msgs);
            }
        }
        let mut out = std::mem::take(&mut self.out);
        self.again.pass(&mut out, now);
        out
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.timeout.into_iter().chain(self.again.due()).min()
    }

    /// The shortest round trip of the last seconds, as SCTP's acknowledgements have it.
    pub fn rtt(&self) -> Option<std::time::Duration> {
        self.now.round_trip()
    }

    /// Bytes not on the wire yet: batches waiting for room in the SCTP send buffer, and
    /// what that buffer holds.
    pub fn backlog(&mut self) -> usize {
        let waiting = self.queue.iter().map(|w| w.left).sum::<usize>();
        let buffered = self.reliable.and_then(|id| self.rtc.channel(id)).map_or(0, |mut ch| ch.buffered_amount());
        waiting + buffered
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    pub fn logged_in(&mut self) {
        self.longest = MAX_MESSAGE;
        self.again.end();
    }

    /// Too much waits for the client. (So it is before long when it acknowledges nothing.)
    pub fn stuck(&self) -> bool {
        self.queue.iter().map(|w| w.left).sum::<usize>() > MAX_WAITING
    }

    pub fn has_output(&self) -> bool {
        self.dirty || !self.out.is_empty()
    }

    /// Close politely: SCTP shutdown and DTLS close_notify go out with the next flush.
    pub fn disconnect(&mut self) {
        let _ = self.rtc.close();
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bedrock::skin::SkinData;

    /// Whoever begins the SCTP association, it knows what the line to the player's address carried.
    #[test]
    fn connections_know_the_line_from_before() {
        let dir = std::env::temp_dir().join(format!("flint-nethernet-line-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = identity::ServerKey::load_or_create(&dir.join("key.pem")).unwrap();
        let nn = NetherNet::new(key, Vec::new(), true);
        let client: SocketAddr = "10.0.0.7:4000".parse().unwrap();
        let mut rtc = Rtc::builder().build(Instant::now());
        rtc.add_local_candidate(Candidate::host(client, "udp").unwrap());
        let mut api = rtc.sdp_api();
        api.add_channel(RELIABLE.into());
        let offer = api.apply().unwrap().0.to_sdp_string();
        assert!(offer.contains("a=setup:actpass"));
        let (_, mut session) = nn.answer(&offer, &["10.0.0.1:19132".parse().unwrap()], true, false, client).ok().unwrap();
        session.line = None;
        let known = nn.lines.as_ref().unwrap().to(client.ip(), Instant::now());
        assert_eq!(Arc::strong_count(&known), 4, "the map, this one, the session and the association");
        drop(session);
        assert_eq!(Arc::strong_count(&known), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// However a batch is cut into pieces, the same fragments go out.
    #[test]
    fn pieces_go_out_as_one_batch() {
        let skin = SkinData::new(&(0..5000u32).map(|i| (i * i % 251) as u8).collect::<Vec<u8>>());
        let own = |n: usize| Piece::Own((0..n).map(|i| (i % 253) as u8).collect());
        let mut rng = fastrand::Rng::with_seed(7);
        for round in 0..300 {
            let mut pieces = vec![own(rng.usize(1..40))];
            for _ in 0..rng.usize(..6) {
                pieces.push(if rng.bool() { Piece::Skin(skin.clone()) } else { own(rng.usize(..3000)) });
            }
            let whole = super::super::link::joined(&pieces);
            let segment = [1000, 7, 262_143, 100][round % 4];
            if whole.len() == 1 || whole.len() / segment > 255 {
                continue;
            }
            let (mut w, mut got, mut headers) = (Waiting::new(pieces), Vec::new(), Vec::new());
            while w.left > 0 {
                let len = segment.min(w.left);
                let last = ((w.left - 1) / segment) as u8;
                // (One that found no room is asked for again.)
                let first = w.fragment(last, len).into_owned();
                let f = w.fragment(last, len);
                assert_eq!((f.len(), &f[..]), (len + 1, &first[..]));
                headers.push(f[0]);
                got.extend_from_slice(&f[1..]);
                w.went(len);
            }
            assert!(got == whole[1..]);
            assert!(w.pieces.is_empty());
            assert_eq!(headers, (0..(whole.len() - 1).div_ceil(segment) as u8).rev().collect::<Vec<u8>>());
        }
    }
}
