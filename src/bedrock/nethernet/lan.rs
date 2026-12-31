//! LAN discovery on UDP 7551, which Bedrock 1.26.60+ uses for the Friends tab's LAN games.
//!
//! Clients broadcast a request; servers answer with their details. Joining then signals over
//! the same channel: the client sends `CONNECTREQUEST <id> <offer>` to the server's network ID
//! and the server replies `CONNECTRESPONSE <id> <answer>`. Packets are AES-256-ECB encrypted
//! with a well-known key and carry an HMAC-SHA256 of the plaintext. Newer peers wrap signals in
//! "reliable" packets that are acknowledged and repeated until they are.
//!
//! Only peers on the local network are answered. Offers that come this way carry no identity
//! (see `Hub::accept_offer`), and a server on the internet has no LAN games list to be in.

use crate::bedrock::Hub;
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

pub const PORT: u16 = 7551;

const REQUEST: u16 = 0;
const RESPONSE: u16 = 1;
const MESSAGE: u16 = 2;
const RELIABLE: u16 = 3;
const ACK: u16 = 4;
/// Discovery protocol version we speak (1 = reliable signals).
const VERSION: u64 = 1;
/// ServerData format version.
const DATA_VERSION: u8 = 7;
/// Signals remembered, and answers waiting to be acknowledged: more come from no LAN party.
const MAX_SEEN: usize = 4096;
const MAX_PENDING: usize = 256;
/// Requests for our details answered in a second.
const MAX_ANSWERS: u32 = 500;
/// Vanilla's repeat delays for an unacknowledged reliable packet.
const RESEND: [u64; 7] = [100, 200, 400, 500, 500, 500, 500];
/// Message packets declare at most this much data in their length fields (vanilla quirk).
const MAX_DECLARED: usize = 1140;
/// Signaling error codes (NetherNet's): failed to create answer, identity not allowed.
const ERR_ANSWER: i32 = 11;
const ERR_IDENTITY: i32 = 37;

fn key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    // SHA-256 of the application ID 0xdeadbeef as a little-endian u64.
    KEY.get_or_init(|| Sha256::digest(0xdead_beef_u64.to_le_bytes()).into())
}

fn hmac(data: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key()).expect("any key size");
    m.update(data);
    m.finalize().into_bytes().into()
}

/// Encrypt and sign a payload (u16 length, header, body).
fn seal(payload: &[u8]) -> Vec<u8> {
    let cipher = aes::Aes256::new(key().into());
    let pad = 16 - payload.len() % 16;
    let mut out = Vec::with_capacity(32 + payload.len() + pad);
    out.extend_from_slice(&hmac(payload));
    out.extend_from_slice(payload);
    out.resize(32 + payload.len() + pad, pad as u8);
    for block in out[32..].chunks_exact_mut(16) {
        cipher.encrypt_block(GenericArray::from_mut_slice(block));
    }
    out
}

/// Decrypt and check a packet; returns the payload.
fn open(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 48 || (data.len() - 32) % 16 != 0 {
        return None;
    }
    let cipher = aes::Aes256::new(key().into());
    let mut p = data[32..].to_vec();
    for block in p.chunks_exact_mut(16) {
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
    }
    let pad = *p.last()? as usize;
    if pad == 0 || pad > 16 || pad > p.len() || p[p.len() - pad..].iter().any(|&b| b as usize != pad) {
        return None;
    }
    p.truncate(p.len() - pad);
    (hmac(&p) == data[..32]).then_some(p)
}

struct Header {
    id: u16,
    sender: u64,
    version: u64,
}

/// Payload: u16 length, packet ID, sender ID, version, then the body.
fn payload(id: u16, sender: u64, body: &[u8], declared: Option<usize>) -> Vec<u8> {
    let mut p = Vec::with_capacity(20 + body.len());
    let len = declared.unwrap_or(20 + body.len());
    p.extend_from_slice(&(len as u16).to_le_bytes());
    p.extend_from_slice(&id.to_le_bytes());
    p.extend_from_slice(&sender.to_le_bytes());
    p.extend_from_slice(&VERSION.to_le_bytes());
    p.extend_from_slice(body);
    p
}

fn parse_payload(p: &[u8]) -> Option<(Header, &[u8])> {
    if p.len() < 20 || (u16::from_le_bytes([p[0], p[1]]) as usize) > p.len() {
        return None;
    }
    let id = u16::from_le_bytes([p[2], p[3]]);
    let sender = u64::from_le_bytes(p[4..12].try_into().ok()?);
    let version = u64::from_le_bytes(p[12..20].try_into().ok()?);
    Some((Header { id, sender, version }, &p[20..]))
}

/// A MessagePacket payload: recipient, declared length, data.
fn message_payload(sender: u64, recipient: u64, data: &str) -> Vec<u8> {
    let declared = data.len().min(MAX_DECLARED);
    let mut body = Vec::with_capacity(12 + data.len());
    body.extend_from_slice(&recipient.to_le_bytes());
    body.extend_from_slice(&(declared as u32).to_le_bytes());
    body.extend_from_slice(data.as_bytes());
    // Vanilla puts 32 + the declared data length in the payload's length field.
    payload(MESSAGE, sender, &body, Some(32 + declared))
}

/// Recipient and text of a MessagePacket body.
fn parse_message(body: &[u8]) -> Option<(u64, &str)> {
    if body.len() < 12 {
        return None;
    }
    let recipient = u64::from_le_bytes(body[..8].try_into().ok()?);
    Some((recipient, std::str::from_utf8(&body[12..]).ok()?))
}

fn put_varuint(b: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        b.push(v as u8 | 0x80);
        v >>= 7;
    }
    b.push(v as u8);
}

fn put_varint(b: &mut Vec<u8>, v: i32) {
    put_varuint(b, ((v << 1) ^ (v >> 31)) as u32);
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    put_varuint(b, s.len() as u32);
    b.extend_from_slice(s.as_bytes());
}

/// The address this machine uses to reach `peer`: the right candidate for a LAN client.
/// Connecting a UDP socket sends nothing; it only picks the route.
pub fn local_ip_towards(peer: IpAddr) -> IpAddr {
    let bind: SocketAddr = if peer.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (std::net::Ipv6Addr::UNSPECIFIED, 0).into() };
    std::net::UdpSocket::bind(bind)
        .and_then(|s| {
            s.connect((peer, 9))?;
            s.local_addr()
        })
        .map(|a| a.ip())
        .unwrap_or(bind.ip())
}

/// The addresses to offer a peer as our ICE candidates: the one our traffic to it leaves from
/// and, for a game on this machine, the machine's network address too, because WebRTC stacks
/// gather no loopback candidates of their own and will not pair one with ours.
pub fn reply_ips(peer: IpAddr) -> Vec<IpAddr> {
    let mut ips = vec![local_ip_towards(peer)];
    if peer.is_loopback() {
        // Any address off this machine picks the default route; nothing is sent to it.
        let outward: IpAddr = if peer.is_ipv4() { Ipv4Addr::new(192, 0, 2, 1).into() } else { std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).into() };
        let ip = local_ip_towards(outward);
        if !ip.is_unspecified() && !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips
}

struct Pending {
    peer: u64,
    nonce: u64,
    seq: u64,
    packet: Vec<u8>,
    to: SocketAddr,
    tries: usize,
    at: Instant,
}

pub async fn serve(hub: Arc<Hub>, sock: UdpSocket) {
    let Some(nn) = hub.nn.as_ref() else { return };
    let me = nn.network_id;
    let nonce = fastrand::u64(..);
    let mut seq = 0u64;
    let mut pending: Vec<Pending> = Vec::new();
    let mut seen: HashMap<(u64, u64, u64), Instant> = HashMap::new();
    // Answers by (peer, connection ID), so a repeated offer gets the same answer.
    let mut answered: HashMap<(u64, u64), (String, Instant)> = HashMap::new();
    let mut buf = vec![0u8; 2048];
    let mut sweep = Instant::now();
    let (mut second, mut asked) = (Instant::now(), 0u32);
    let mut gate = crate::upgrade::gate();
    loop {
        // During a live update discovery waits in the socket; afterwards it is the next
        // process's.
        if !crate::upgrade::accepting(&mut gate).await {
            return;
        }
        let next = pending.iter().map(|p| p.at).min();
        tokio::select! {
            _ = gate.changed() => continue,
            r = sock.recv_from(&mut buf) => {
                let Ok((n, from)) = r else { continue };
                if !crate::net::tune::is_local(from.ip()) {
                    continue;
                }
                let Some(p) = open(&buf[..n]) else { continue };
                let Some((h, body)) = parse_payload(&p) else { continue };
                if h.sender == me {
                    continue;
                }
                match h.id {
                    REQUEST => {
                        if second.elapsed() >= Duration::from_secs(1) {
                            (second, asked) = (Instant::now(), 0);
                        }
                        asked += 1;
                        if asked > MAX_ANSWERS {
                            continue;
                        }
                        let data = server_data(&hub);
                        let mut hex = String::with_capacity(data.len() * 2);
                        for b in &data {
                            hex.push_str(&format!("{b:02x}"));
                        }
                        let mut body = Vec::with_capacity(4 + hex.len());
                        body.extend_from_slice(&(hex.len() as u32).to_le_bytes());
                        body.extend_from_slice(hex.as_bytes());
                        let _ = sock.send_to(&seal(&payload(RESPONSE, me, &body, None)), from).await;
                    }
                    MESSAGE => {
                        if let Some((to, text)) = parse_message(body) {
                            if to == me {
                                if let Some(reply) = signal(&hub, text, h.sender, from, &mut answered) {
                                    let _ = sock.send_to(&seal(&message_payload(me, h.sender, &reply)), from).await;
                                }
                            }
                        }
                    }
                    RELIABLE => {
                        if body.len() < 24 || h.version == 0 {
                            continue;
                        }
                        let to = u64::from_le_bytes(body[..8].try_into().unwrap_or_default());
                        let (n, s) = (u64::from_le_bytes(body[8..16].try_into().unwrap_or_default()), u64::from_le_bytes(body[16..24].try_into().unwrap_or_default()));
                        if to != me || s == 0 {
                            continue;
                        }
                        let Some((inner, msg)) = parse_payload(&body[24..]) else { continue };
                        if inner.id != MESSAGE || inner.sender != h.sender {
                            continue;
                        }
                        if seen.len() >= MAX_SEEN || pending.len() >= MAX_PENDING {
                            continue; // (it is sent again until it is acknowledged)
                        }
                        let mut ack = Vec::with_capacity(24);
                        ack.extend_from_slice(&h.sender.to_le_bytes());
                        ack.extend_from_slice(&n.to_le_bytes());
                        ack.extend_from_slice(&s.to_le_bytes());
                        let _ = sock.send_to(&seal(&payload(ACK, me, &ack, None)), from).await;
                        if seen.insert((h.sender, n, s), Instant::now()).is_some() {
                            continue;
                        }
                        let Some((_, text)) = parse_message(msg) else { continue };
                        if let Some(reply) = signal(&hub, text, h.sender, from, &mut answered) {
                            seq += 1;
                            let mut body = Vec::with_capacity(24 + 32 + reply.len());
                            body.extend_from_slice(&h.sender.to_le_bytes());
                            body.extend_from_slice(&nonce.to_le_bytes());
                            body.extend_from_slice(&seq.to_le_bytes());
                            body.extend_from_slice(&message_payload(me, h.sender, &reply));
                            let packet = seal(&payload(RELIABLE, me, &body, None));
                            let _ = sock.send_to(&packet, from).await;
                            pending.push(Pending { peer: h.sender, nonce, seq, packet, to: from, tries: 0, at: Instant::now() + Duration::from_millis(RESEND[0]) });
                        }
                    }
                    ACK => {
                        if body.len() >= 24 && u64::from_le_bytes(body[..8].try_into().unwrap_or_default()) == me {
                            let (n, s) = (u64::from_le_bytes(body[8..16].try_into().unwrap_or_default()), u64::from_le_bytes(body[16..24].try_into().unwrap_or_default()));
                            pending.retain(|p| !(p.peer == h.sender && p.nonce == n && p.seq == s));
                        }
                    }
                    _ => {}
                }
            }
            _ = async { match next { Some(t) => tokio::time::sleep_until(t.into()).await, None => std::future::pending().await } } => {
                let now = Instant::now();
                for p in pending.iter_mut().filter(|p| p.at <= now) {
                    let _ = sock.send_to(&p.packet, p.to).await;
                    p.tries += 1;
                    p.at = now + Duration::from_millis(*RESEND.get(p.tries).unwrap_or(&0));
                }
                pending.retain(|p| p.tries < RESEND.len());
            }
        }
        if sweep.elapsed() > Duration::from_secs(5) {
            sweep = Instant::now();
            seen.retain(|_, t| t.elapsed() < Duration::from_secs(15));
            answered.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(30));
        }
    }
}

/// Handle one signal; returns the reply to send, if any.
fn signal(hub: &Arc<Hub>, text: &str, peer: u64, from: SocketAddr, answered: &mut HashMap<(u64, u64), (String, Instant)>) -> Option<String> {
    let mut parts = text.splitn(3, ' ');
    let (ty, id, data) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
    let id: u64 = id.parse().ok()?;
    match ty {
        "CONNECTREQUEST" => {
            if let Some((answer, _)) = answered.get(&(peer, id)) {
                return Some(answer.clone());
            }
            let addrs: Vec<SocketAddr> = if hub.addr.ip().is_unspecified() {
                reply_ips(from.ip()).into_iter().filter(|ip| !ip.is_unspecified()).map(|ip| SocketAddr::new(ip, hub.addr.port())).collect()
            } else {
                vec![hub.addr]
            };
            let reply = match hub.accept_offer(data, &addrs, false, from) {
                Ok(answer) => {
                    log::debug!("NetherNet LAN offer from {from} answered with {addrs:?}");
                    format!("CONNECTRESPONSE {id} {answer}")
                }
                Err(super::Refused::Identity(e)) => {
                    log::info!("NetherNet LAN connection from {from} refused: {e}");
                    format!("CONNECTERROR {id} {ERR_IDENTITY}")
                }
                Err(super::Refused::Offer(e)) => {
                    log::debug!("NetherNet LAN offer from {from} not usable: {e}");
                    format!("CONNECTERROR {id} {ERR_ANSWER}")
                }
            };
            if answered.len() < MAX_SEEN {
                answered.insert((peer, id), (reply.clone(), Instant::now()));
            }
            Some(reply)
        }
        // Flint is ICE-lite: the client's candidates are learned from its checks.
        "CANDIDATEADD" => None,
        "CONNECTERROR" => {
            log::debug!("NetherNet LAN peer {from} reported error {data}");
            None
        }
        _ => None,
    }
}

/// The world card the LAN list shows.
fn server_data(hub: &Hub) -> Vec<u8> {
    let cfg = &hub.cfg;
    let entry = hub.game.list_entry();
    let (name, level) = entry.lines();
    let mut b = Vec::with_capacity(96);
    b.push(DATA_VERSION);
    put_str(&mut b, &name);
    put_varint(&mut b, crate::bedrock::PROTOCOL);
    put_str(&mut b, crate::bedrock::VERSION_NAME);
    put_str(&mut b, level.as_deref().unwrap_or(crate::bedrock::LEVEL_NAME));
    put_varint(&mut b, entry.online as i32);
    put_varint(&mut b, entry.max_players as i32);
    put_varint(&mut b, hub.game_type());
    b.push(0); // editor world
    b.push(0); // hardcore
    b.push(cfg.online_mode as u8); // accepts Xbox Live sign-in
    b.push(!cfg.online_mode as u8); // accepts self-signed (offline) logins
    put_str(&mut b, &hub.lan_nonce);
    put_varint(&mut b, 4); // signaling over LAN
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_round_trip() {
        let p = message_payload(7, 9, "CONNECTREQUEST 1 v=0");
        let sealed = seal(&p);
        assert_eq!(open(&sealed).as_deref(), Some(&p[..]));
        let mut bad = sealed.clone();
        bad[40] ^= 1;
        assert!(open(&bad).is_none());
        let (h, body) = parse_payload(&p).unwrap();
        assert_eq!((h.id, h.sender, h.version), (MESSAGE, 7, VERSION));
        assert_eq!(parse_message(body), Some((9, "CONNECTREQUEST 1 v=0")));
    }

    #[test]
    fn varints_match_bedrock() {
        let mut b = Vec::new();
        put_varint(&mut b, 2259);
        put_varint(&mut b, -1);
        assert_eq!(b, [0xa6, 0x23, 0x01]);
    }
}
