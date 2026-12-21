//! Split screen: up to four players on one console share ONE connection.
//!
//! The console's first player (the primary) connects and logs in as usual. Every further
//! player is a "sub-client": it logs in on the same connection with a SubClientLogin packet
//! and from then on each packet's header says which of the players it belongs to. Here each
//! sub-client is a player of its own, a `Conn` like any other with its own inventory, chunk
//! view and game events, only without a transport: its packets are queued on the primary's
//! connection, in order, and its incoming packets are picked out of the primary's batches.
//!
//! What goes on the wire follows Mojang's Bedrock Dedicated Server 1.26.71, recorded with
//! `tools/nethernet_bot split` (no public library documents it, and the usual field names
//! are the wrong way round):
//!
//! - The packet header is one varuint: the packet id in bits 0-9, the player the packet is
//!   FOR in bits 10-11, the player it is FROM in bits 12-13. The server's packets to
//!   sub-client N carry N in bits 10-11; the client's packets from sub-client N carry N in
//!   bits 12-13 and zero in bits 10-11 (Mojang's server ignores a packet addressed to anyone
//!   but itself).
//! - SubClientLogin holds a connection request like Login's. The answer goes to the
//!   sub-client: PlayStatus (login success), then straight on to StartGame and the rest of a
//!   normal spawn. There is no key exchange, no resource pack exchange and no ItemRegistry
//!   (those are the connection's, done once by the primary).
//! - The AddPlayer of a player who is a sub-client carries that player's number in bits
//!   12-13 on every connection, and its PlayerList entry has the sub-client flag.
//! - A Disconnect packet from a sub-client takes only that player out; the slot can log in
//!   again.
//!
//! Identity: in online mode a sub-client's login must be signed by Minecraft's services and
//! name this connection's primary player (`Identity::bound_to`), since a sub-client proves
//! nothing with a key exchange of its own. A signed-in player keeps their own name and
//! data; one without an Xbox Live account (a guest on the second controller) plays as the
//! primary's guest, "Name(2)", so nobody picks someone else's name.

use super::super::auth::Identity;
use super::super::link::{Link, SubLink};
use super::super::packets::*;
use super::{Conn, MAX_DECOMPRESSED, Stage, new_conn};
use crate::game::{BedrockProfile, Edition, Event, ToGame};
use crate::net::buf::{Put, Reader};
use crate::net::deflate::inflate;
use crate::world::ChunkPos;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Sub-clients a connection can carry (the header has two bits; 0 is the primary).
pub(super) const MAX_SUBS: usize = 3;
/// Disconnect reasons (`DisconnectFailReason`) Mojang's server gives sub-clients.
const REASON_SUB_CLIENT_LOGIN_DISABLED: i32 = 116;
const REASON_SUB_CLIENT_LOGIN_NOT_BOUND: i32 = 150;

/// A player's place on its connection.
#[derive(Default)]
pub(super) struct Split {
    /// 0: the primary player, who owns the transport. 1-3: a sub-client.
    pub sub: u8,
    /// The primary's sub-clients, by number - 1.
    pub subs: [Option<Box<Conn>>; MAX_SUBS],
    /// A sub-client's output, in order, until the primary takes it.
    pub out: Vec<Seg>,
    /// The primary's PlayFab id: the one its sub-clients' logins must name in online mode.
    pub playfab_id: String,
}

/// A piece of a sub-client's output.
pub(super) enum Seg {
    /// Length-prefixed packets, to go into the primary's next batch.
    Packets(Vec<u8>),
    /// A finished batch (0xFE first): chunks, spliced from the compressed chunk cache.
    Batch(Vec<u8>),
}

impl Seg {
    pub(super) fn len(&self) -> usize {
        match self {
            Seg::Packets(p) | Seg::Batch(p) => p.len(),
        }
    }
}

/// Header bits naming the player a packet from the server is for.
pub(super) fn addressee(sub: u8) -> u32 {
    (sub as u32 & 3) << 10
}

/// Header bits naming the player a packet is from. The server sets them on AddPlayer only.
pub(super) fn from_sub(sub: u8) -> u32 {
    (sub as u32 & 3) << 12
}

/// Which of the connection's players sent a packet with this header: 0 for the primary.
/// None: the packet is addressed to a player, which only the server's packets are; it is
/// ignored, as Mojang's server does.
pub(super) fn sender(header: u32) -> Option<u8> {
    if header >> 10 & 3 != 0 {
        return None;
    }
    Some((header >> 12 & 3) as u8)
}

/// Unpack a prebuilt batch (0xFE, deflate, packets addressed to a primary) and append its
/// packets to `out`, addressed to sub-client `sub`.
pub(super) fn readdress(batch: &[u8], sub: u8, out: &mut Vec<u8>) {
    let mut plain = Vec::new();
    if batch.len() < 2 || !inflate(false, &batch[2..], &mut plain, MAX_DECOMPRESSED) {
        return;
    }
    let mut r = Reader::new(&plain);
    while r.remaining() > 0 {
        let Ok(len) = r.uvar() else { return };
        let Ok(packet) = r.take(len as usize) else { return };
        let mut pr = Reader::new(packet);
        let Ok(header) = pr.uvar() else { return };
        let body = &packet[packet.len() - pr.remaining()..];
        let mut head = Vec::with_capacity(4);
        head.uvar(header & 0x3ff | addressee(sub));
        out.uvar((head.len() + body.len()) as u32);
        out.extend_from_slice(&head);
        out.extend_from_slice(body);
    }
}

/// What a sub-client is woken for.
pub(super) enum Wake {
    Event(Option<Arc<Event>>),
    Chunks(Result<ChunkPos, RecvError>),
}

/// Wait until the game has an event for the sub-client in `slot` or chunks of its world
/// are ready (forever, when the slot is empty).
pub(super) async fn wake(slot: &mut Option<Box<Conn>>) -> Wake {
    let Some(c) = slot.as_mut() else { return std::future::pending().await };
    let Conn { events, chunks_rx, .. } = &mut **c;
    tokio::select! {
        ev = async { match events.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => Wake::Event(ev),
        got = async { match chunks_rx.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => Wake::Chunks(got),
    }
}

/// The name a guest plays under: the primary's, with the player's number on the console.
fn guest_name(primary: &str, number: usize) -> String {
    let suffix = format!("({number})");
    let keep: String = primary.chars().take(32 - suffix.len()).collect();
    keep + &suffix
}

/// A stable id for a player who has none of their own that can be trusted (a version 3
/// style UUID over `seed`).
fn derived_uuid(seed: &str) -> Uuid {
    let mut b = crate::java::packets::md5(format!("flint-split-screen:{seed}").as_bytes());
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

/// Who a sub-client plays as. `taken`: the names and ids of the connection's other
/// players. `online`: online mode, where `id` verified and is bound to the primary.
/// Err: the player may not join (a message for the game's disconnect screen).
pub(super) fn sub_identity(id: &Identity, online: bool, primary: (&str, Uuid), number: usize, taken: &[(Arc<str>, Uuid)]) -> Result<(String, Uuid), &'static str> {
    let clash = |name: &str, uuid: Uuid| taken.iter().any(|(n, u)| **n == *name || *u == uuid);
    if online && id.authenticated {
        // A signed-in player is who Xbox Live says, here as anywhere.
        if clash(&id.name, id.uuid) {
            return Err("disconnectionScreen.loggedinOtherLocation");
        }
        return Ok((id.name.clone(), id.uuid));
    }
    if online {
        // No Xbox Live account: the primary's guest. The name the console sent is not
        // signed by anyone, so it is not used.
        let seed = if id.playfab_id.is_empty() { format!("{}:{number}", primary.1) } else { format!("playfab:{}", id.playfab_id) };
        return Ok((guest_name(primary.0, number), derived_uuid(&seed)));
    }
    // Offline mode: names are taken on trust, as for every player, but two players of one
    // console must not be the same player to the game (the later login would throw the
    // earlier one out, connection and all).
    let name = if id.name.is_empty() || clash(&id.name, Uuid::nil()) { guest_name(primary.0, number) } else { id.name.clone() };
    let uuid = if clash("", id.uuid) || id.uuid.is_nil() { derived_uuid(&format!("{}:{number}", primary.1)) } else { id.uuid };
    Ok((name, uuid))
}

impl Conn {
    /// A packet from sub-client `n` (1-3).
    pub(super) fn sub_packet(&mut self, n: u8, id: u32, r: &mut Reader) -> io::Result<()> {
        let i = n as usize - 1;
        if id != SUB_CLIENT_LOGIN {
            return match self.split.subs[i].as_mut() {
                Some(sub) => sub.packet(id, r),
                None => Ok(()),
            };
        }
        // Sub-clients come after the primary is in the game.
        if !self.joined {
            return Ok(());
        }
        let len = r.uvar().map_err(super::derr)? as usize;
        let req = r.take(len).map_err(super::derr)?.to_vec();
        // A login for a slot in use: the console's word on its own players counts, so the
        // player who was there has left.
        self.sub_remove(i, "logged in again");
        let mut sub = Box::new(new_conn(self.sock.clone(), Link::Sub(SubLink::new(self.link.peer())), self.cfg.clone(), self.game.clone(), self.shared.clone()));
        sub.split.sub = n;
        sub.compression = self.compression;
        sub.stage = Stage::Verifying;
        sub.pending_login = Some(req);
        self.split.subs[i] = Some(sub);
        Ok(())
    }

    /// After a batch: check the logins sub-clients sent in it and bring the accepted ones
    /// into the game.
    pub(super) async fn split_step(&mut self) {
        for i in 0..MAX_SUBS {
            let Some(req) = self.split.subs[i].as_mut().and_then(|s| s.pending_login.take()) else { continue };
            if let Err((reason, msg, why)) = self.sub_login(i, req).await {
                log::info!("Bedrock split screen: player {} of {} ({}) was refused: {why}", i + 2, self.name, self.link.peer());
                if let Some(sub) = self.split.subs[i].as_mut() {
                    sub.send(DISCONNECT, |b| {
                        b.zz32(reason);
                        b.bool(false); // the message follows
                        b.str(msg);
                        b.str("");
                    });
                    sub.link.set_closed();
                }
            }
        }
        for i in 0..MAX_SUBS {
            let Some(sub) = self.split.subs[i].as_mut() else { continue };
            if !sub.want_join {
                continue;
            }
            sub.want_join = false;
            let (tx, rx) = mpsc::unbounded_channel();
            let res = sub.game.join(sub.uuid, sub.name.clone(), Edition::Bedrock, Vec::new().into(), sub.profile.clone(), Some(sub.link.peer().ip()), tx).await;
            if let Err(reason) = sub.start_game(res, rx) {
                // start_game told the player why.
                log::info!("Bedrock split screen: {} could not join: {reason}", sub.name);
                sub.link.set_closed();
            }
        }
    }

    /// Verify sub-client `i`'s login and name the player. Err: (disconnect reason, message
    /// for the game, why for the log).
    async fn sub_login(&mut self, i: usize, req: Vec<u8>) -> Result<(), (i32, &'static str, String)> {
        let number = i + 2;
        if !self.cfg.bedrock.split_screen {
            return Err((REASON_SUB_CLIENT_LOGIN_DISABLED, "Split screen is turned off on this server.", "split_screen is off".into()));
        }
        let online = self.shared.oidc.is_some();
        let id = match &self.shared.oidc {
            Some(keys) => {
                let (keys, kid) = (keys.clone(), super::super::auth::token_kid(&req));
                tokio::task::spawn_blocking(move || {
                    if kid.is_some() {
                        keys.ensure(kid.as_deref());
                    }
                    super::super::auth::verify_login(&req, Some(&keys))
                })
                .await
                .map_err(|_| (0, "disconnectionScreen.notAuthenticated", "auth task failed".to_string()))?
            }
            None => super::super::auth::verify_login(&req, None),
        }
        .map_err(|e| (0, if online { "disconnectionScreen.notAuthenticated" } else { "disconnectionScreen.invalidName" }, e))?;
        // Online mode: the login must be signed and made out to this connection's primary.
        if online && !id.bound_to(&self.split.playfab_id) {
            let why = match (&id.primary_playfab_id, id.verified) {
                (_, false) => "its login is not signed by Minecraft's services".to_string(),
                (None, _) => "its login names no primary player".to_string(),
                (Some(_), _) => "its login names another primary player".to_string(),
            };
            return Err((REASON_SUB_CLIENT_LOGIN_NOT_BOUND, "disconnectionScreen.notAuthenticated", why));
        }
        let mut taken: Vec<(Arc<str>, Uuid)> = vec![(self.name.clone(), self.uuid)];
        for (j, s) in self.split.subs.iter().enumerate() {
            if let Some(s) = s.as_ref().filter(|s| j != i && !s.name.is_empty()) {
                taken.push((s.name.clone(), s.uuid));
            }
        }
        let (name, uuid) = sub_identity(&id, online, (&self.name, self.uuid), number, &taken).map_err(|m| (0, m, "that player is already on this console".to_string()))?;
        if id.authenticated {
            log::info!("{name} signed in with Xbox Live (XUID {})", id.xuid);
        }
        log::info!("Bedrock split screen: {name} is player {number} on {}'s console ({})", self.name, self.link.peer());
        let Some(sub) = self.split.subs[i].as_mut() else { return Ok(()) };
        sub.name = name.into();
        sub.uuid = uuid;
        sub.profile = Some(Arc::new(BedrockProfile {
            skin: id.skin.unwrap_or_else(|| super::super::skin::default_skin().into()),
            xuid: if id.authenticated { id.xuid.clone() } else { String::new() },
            platform: id.platform,
            device_id: id.device_id.clone(),
            sub: sub.split.sub,
        }));
        sub.split.playfab_id = id.playfab_id;
        // The same console as the primary, whatever the sub-client's own login says of it.
        sub.tune.tuner.set_device(self.tune.tuner.device.clone());
        sub.level = sub.tune.tuner.profile().compression;
        // No key exchange and no resource packs for a sub-client: login success, then the game.
        sub.send(PLAY_STATUS, |b| b.i32_be(PLAY_STATUS_LOGIN_SUCCESS));
        sub.want_join = true;
        Ok(())
    }

    /// An event or ready chunks for sub-client slot `i`.
    pub(super) fn sub_wake(&mut self, i: usize, w: Wake) {
        let Some(sub) = self.split.subs[i].as_mut() else { return };
        match w {
            // The game let go of the player (the same account logged in elsewhere).
            Wake::Event(None) => sub.link.set_closed(),
            Wake::Event(Some(ev)) => {
                sub.event(&ev);
                while let Some(Ok(ev)) = sub.events.as_mut().map(|r| r.try_recv()) {
                    sub.event(&ev);
                }
            }
            Wake::Chunks(got) => sub.chunks_ready(got),
        }
    }

    /// Move what the sub-clients have to send onto the connection, each player's packets
    /// in their own order, and drop the sub-clients who left or were removed.
    pub(super) fn split_drain(&mut self) {
        for i in 0..MAX_SUBS {
            if self.split.subs[i].is_none() {
                continue;
            }
            // The players share one transport and one measure of how it copes.
            let (backlog, latency) = (self.link.backlog(), self.tune.tuner.latency_ms());
            let Some(sub) = self.split.subs[i].as_mut() else { continue };
            if let Link::Sub(l) = &mut sub.link {
                l.backlog = backlog;
            }
            if let Some(ms) = latency {
                sub.tune.tuner.latency(Duration::from_millis(ms as u64));
            }
            sub.tune_turn();
            sub.flush_batch();
            let gone = sub.link.closed() || sub.view.kicked;
            for seg in std::mem::take(&mut sub.split.out) {
                match seg {
                    Seg::Packets(p) => self.batch.extend_from_slice(&p),
                    Seg::Batch(b) => self.send_raw_batch(b),
                }
            }
            if gone {
                self.sub_remove(i, "left");
            }
        }
    }

    /// Take the sub-client in slot `i` out of the game; the connection goes on.
    fn sub_remove(&mut self, i: usize, why: &str) {
        if let Some(sub) = self.split.subs[i].take() {
            if sub.joined {
                sub.game.send(ToGame::Leave { id: sub.id });
            }
            if !sub.name.is_empty() {
                log::debug!("Bedrock split screen: player {} ({}) on {}'s console {why}", i + 2, sub.name, self.name);
            }
        }
    }

    /// The connection is over: its sub-clients leave with it.
    pub(super) fn split_close(&mut self) {
        for i in 0..MAX_SUBS {
            self.sub_remove(i, "left with the connection");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::deflate::Deflater;

    #[test]
    fn header_ids() {
        // A sub-client's own packets: its number in bits 12-13.
        assert_eq!(sender(PLAYER_AUTH_INPUT), Some(0));
        assert_eq!(sender(PLAYER_AUTH_INPUT | 2 << 12), Some(2));
        assert_eq!(sender(SUB_CLIENT_LOGIN | 3 << 12), Some(3));
        // Addressed to a player: not for a server (Mojang's ignores these too).
        assert_eq!(sender(SUB_CLIENT_LOGIN | 1 << 10), None);
        assert_eq!(sender(SUB_CLIENT_LOGIN | 1 << 10 | 1 << 12), None);
        // What the server sends.
        assert_eq!(START_GAME | addressee(1), 0x40b);
        assert_eq!(ADD_PLAYER | addressee(2) | from_sub(1), 12 | 2 << 10 | 1 << 12);
        assert_eq!(addressee(0) | from_sub(0), 0);
    }

    #[test]
    fn prebuilt_batches_are_readdressed() {
        // Two packets with one- and two-byte headers, as `compress_one` builds batches.
        let mut plain = Vec::new();
        for (id, body) in [(CRAFTING_DATA, &b"recipes"[..]), (ITEM_REGISTRY, &b"items!"[..])] {
            let mut p = Vec::new();
            p.uvar(id);
            p.extend_from_slice(body);
            plain.uvar(p.len() as u32);
            plain.extend_from_slice(&p);
        }
        let mut batch = vec![0xfe, 0x00];
        Deflater::new(6).raw(&plain, &mut batch);
        let mut out = Vec::new();
        readdress(&batch, 2, &mut out);
        let mut r = Reader::new(&out);
        for (id, body) in [(CRAFTING_DATA, &b"recipes"[..]), (ITEM_REGISTRY, &b"items!"[..])] {
            let len = r.uvar().unwrap() as usize;
            let packet = r.take(len).unwrap();
            let mut pr = Reader::new(packet);
            assert_eq!(pr.uvar().unwrap(), id | 2 << 10);
            assert_eq!(&packet[packet.len() - pr.remaining()..], body);
        }
        assert_eq!(r.remaining(), 0);
    }

    fn identity(name: &str, uuid: Uuid, authenticated: bool, playfab: &str) -> Identity {
        Identity {
            name: name.into(),
            uuid,
            xuid: if authenticated { "2535428000000001".into() } else { String::new() },
            key: p384::SecretKey::random(&mut rand_core::OsRng).public_key(),
            authenticated,
            skin: None,
            platform: 13,
            device_id: String::new(),
            verified: true,
            playfab_id: playfab.into(),
            primary_playfab_id: Some("HOST".into()),
            device: crate::net::tune::Device::unknown(),
        }
    }

    #[test]
    fn who_a_sub_client_plays_as() {
        let host = Uuid::from_u128(1);
        let taken = [(Arc::<str>::from("Wilson"), host)];
        // Online, signed in: themselves.
        let kid = identity("Kid", Uuid::from_u128(2), true, "PF2");
        assert_eq!(sub_identity(&kid, true, ("Wilson", host), 2, &taken), Ok(("Kid".to_string(), Uuid::from_u128(2))));
        // Online, the primary's own account a second time: refused.
        let again = identity("Wilson", host, true, "HOST");
        assert!(sub_identity(&again, true, ("Wilson", host), 2, &taken).is_err());
        // Online, no Xbox Live account: the primary's guest, whatever name was sent, with an
        // id that stays the same next time and is nobody else's.
        let guest = identity("Notch", Uuid::new_v4(), false, "PF3");
        let (name, uuid) = sub_identity(&guest, true, ("Wilson", host), 2, &taken).unwrap();
        assert_eq!(name, "Wilson(2)");
        assert_eq!(uuid, sub_identity(&identity("Jeb", Uuid::new_v4(), false, "PF3"), true, ("Wilson", host), 3, &taken).unwrap().1);
        assert_ne!(uuid, host);
        // A guest without even a PlayFab id: by the primary and the controller slot.
        let (_, a) = sub_identity(&identity("", Uuid::new_v4(), false, ""), true, ("Wilson", host), 2, &taken).unwrap();
        let (_, b) = sub_identity(&identity("", Uuid::new_v4(), false, ""), true, ("Wilson", host), 3, &taken).unwrap();
        assert_ne!(a, b);
        // Offline: the name sent, unless it is missing or already playing on this console.
        assert_eq!(sub_identity(&identity("Alex", Uuid::from_u128(5), false, ""), false, ("Wilson", host), 2, &taken).unwrap(), ("Alex".to_string(), Uuid::from_u128(5)));
        assert_eq!(sub_identity(&identity("Wilson", host, false, ""), false, ("Wilson", host), 2, &taken).unwrap().0, "Wilson(2)");
        assert_ne!(sub_identity(&identity("Wilson", host, false, ""), false, ("Wilson", host), 2, &taken).unwrap().1, host);
        assert_eq!(sub_identity(&identity("", Uuid::from_u128(6), false, ""), false, ("Wilson", host), 4, &taken).unwrap().0, "Wilson(4)");
        // Long names keep room for the number.
        assert_eq!(guest_name(&"x".repeat(40), 3).chars().count(), 32);
    }
}
