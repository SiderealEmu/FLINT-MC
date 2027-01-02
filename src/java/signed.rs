//! Signed chat (vanilla's `net.minecraft.network.chat`): since 1.19 a Java player's client
//! signs what they say with a key Mojang certified for their account, so that everyone
//! can check who said it. The server checks each message and passes the signature on.
//!
//! - [`ChatKey`]: a player's chat session: its public key, when it runs out and Mojang's
//!   signature over both (`RemoteChatSession.Data`).
//! - [`Decoder`]: checks a player's messages in order (`SignedMessageChain.Decoder`). A
//!   message is signed together with its number in the session, so none can be dropped,
//!   repeated or moved; once one is wrong the chain is broken until a new key comes.
//! - [`LastSeen`]: a message also signs the last (up to 20) messages its sender had seen.
//!   The client only says which of the messages it was sent these are
//!   (`LastSeenMessagesValidator`).
//! - [`Cache`]: signatures are 256 bytes, so a message names the ones it saw by where they
//!   are in a list client and server keep in step (`MessageSignatureCache`).
//!
//! [`State`] is what one connection keeps of all that.

use crate::game::chat::Signed;
use crate::java::packets::JavaPut;
use crate::net::buf::{Put, Reader};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::signature::{RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY as SERVICES_SIGNATURE, RSA_PKCS1_2048_8192_SHA256 as CHAT_SIGNATURE, UnparsedPublicKey};
use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use uuid::Uuid;

/// A message's signature (RSA-2048).
pub type Signature = Arc<[u8; SIGNATURE_BYTES]>;
pub const SIGNATURE_BYTES: usize = 256;
/// How many messages a client keeps as last seen (`LAST_SEEN_MESSAGES_MAX_LENGTH`).
const LAST_SEEN: usize = 20;
/// More messages than this that a client never acknowledged disconnect it.
const MAX_PENDING: usize = 4096;
const CACHE_SIZE: usize = 128;
/// A signed message older than this counts as not secure in the log
/// (`PlayerChatMessage.MESSAGE_EXPIRES_AFTER_SERVER`).
pub const EXPIRES_AFTER_MS: i64 = 5 * 60 * 1000;

/// Milliseconds since the epoch, as Java's `Instant.now()`.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A player's chat session as their client announced it.
#[derive(Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ChatKey {
    pub session: Uuid,
    /// Milliseconds since the epoch.
    pub expires: i64,
    /// X.509 (`SubjectPublicKeyInfo`) encoding of the RSA key.
    pub key: Box<[u8]>,
    /// Mojang's signature over the player's UUID, `expires` and `key`.
    pub certificate: Box<[u8]>,
}

impl ChatKey {
    pub fn read(r: &mut Reader) -> io::Result<ChatKey> {
        let session = Uuid::from_slice(r.take(16)?).map_err(io::Error::other)?;
        let expires = r.i64_be()?;
        let mut bytes = |max: i32| -> io::Result<Box<[u8]>> {
            let n = r.var()?;
            if !(0..=max).contains(&n) {
                return Err(io::Error::other("chat key too long"));
            }
            Ok(r.take(n as usize)?.into())
        };
        Ok(ChatKey { session, expires, key: bytes(512)?, certificate: bytes(4096)? })
    }

    pub fn write(&self, b: &mut Vec<u8>) {
        b.uuid(&self.session);
        b.i64_be(self.expires);
        for part in [&self.key, &self.certificate] {
            b.var(part.len() as i32);
            b.bytes(part);
        }
    }

    pub fn expired(&self, now: i64) -> bool {
        self.expires < now
    }

    /// The same key again (`ProfilePublicKey.Data.equals`): the client says nothing new.
    fn same_key(&self, other: &ChatKey) -> bool {
        (self.expires, &self.key, &self.certificate) == (other.expires, &other.key, &other.certificate)
    }

    /// Whether one of Mojang's keys (PKCS#1) signed this key for `player`.
    pub fn certified(&self, player: Uuid, services: &[Box<[u8]>]) -> bool {
        let mut said = Vec::with_capacity(24 + self.key.len());
        said.extend_from_slice(player.as_bytes());
        said.extend_from_slice(&self.expires.to_be_bytes());
        said.extend_from_slice(&self.key);
        services.iter().any(|k| UnparsedPublicKey::new(&SERVICES_SIGNATURE, k).verify(&said, &self.certificate).is_ok())
    }
}

/// The PKCS#1 key inside an X.509-encoded RSA public key (what `ring` takes), or None for
/// any other kind of key.
pub fn rsa_from_spki(der: &[u8]) -> Option<&[u8]> {
    /// One DER element with this tag: its contents and what follows it.
    fn element(der: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
        let (&t, rest) = der.split_first()?;
        let (&len, rest) = rest.split_first()?;
        let (len, rest) = match len {
            0..=0x7f => (len as usize, rest),
            0x81..=0x83 => {
                let (n, rest) = rest.split_at_checked(len as usize - 0x80)?;
                (n.iter().fold(0, |a, b| a << 8 | *b as usize), rest)
            }
            _ => return None,
        };
        (t == tag).then(|| rest.split_at_checked(len)).flatten()
    }
    const RSA: [u8; 13] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00];
    let (spki, _) = element(der, 0x30)?;
    let (algorithm, rest) = element(spki, 0x30)?;
    let (bits, _) = element(rest, 0x03)?;
    let (&unused, key) = bits.split_first()?;
    (algorithm == RSA && unused == 0).then_some(key)
}

/// The parts of a message its sender wrote (`SignedMessageBody`).
#[derive(Clone, Debug)]
pub struct Body {
    pub content: String,
    pub timestamp: i64,
    pub salt: i64,
    pub last_seen: Arc<[Signature]>,
}

/// What a message's signature covers (`PlayerChatMessage.updateSignature`).
fn signed_bytes(sender: Uuid, session: Uuid, index: i32, body: &Body) -> Vec<u8> {
    let mut b = Vec::with_capacity(72 + body.content.len() + body.last_seen.len() * SIGNATURE_BYTES);
    b.extend_from_slice(&1i32.to_be_bytes());
    b.extend_from_slice(sender.as_bytes());
    b.extend_from_slice(session.as_bytes());
    b.extend_from_slice(&index.to_be_bytes());
    b.extend_from_slice(&body.salt.to_be_bytes());
    b.extend_from_slice(&body.timestamp.div_euclid(1000).to_be_bytes());
    b.extend_from_slice(&(body.content.len() as i32).to_be_bytes());
    b.extend_from_slice(body.content.as_bytes());
    b.extend_from_slice(&(body.last_seen.len() as i32).to_be_bytes());
    for s in body.last_seen.iter() {
        b.extend_from_slice(&s[..]);
    }
    b
}

/// Why a message was not taken: the translation key the player is told, in red.
pub type Refused = &'static str;
pub const MISSING_KEY: Refused = "chat.disabled.missingProfileKey";
pub const EXPIRED_KEY: Refused = "chat.disabled.expiredProfileKey";
pub const CHAIN_BROKEN: Refused = "chat.disabled.chain_broken";
pub const INVALID_SIGNATURE: Refused = "chat.disabled.invalid_signature";
pub const OUT_OF_ORDER: Refused = "chat.disabled.out_of_order_chat";
pub const INVALID_COMMAND: Refused = "chat.disabled.invalid_command_signature";

/// Checks one player's messages in the order they come.
#[derive(Default)]
pub struct Decoder {
    /// The player's key, once they announced one.
    key: Option<Arc<ChatKey>>,
    /// The number the next message is signed with; None once the chain is broken.
    next: Option<i32>,
    last_timestamp: i64,
}

impl Decoder {
    fn new(key: Arc<ChatKey>) -> Decoder {
        Decoder { key: Some(key), next: Some(0), last_timestamp: 0 }
    }

    /// `SignedMessageChain.Decoder.unpack`: the message as others may be sent it.
    /// `secure`: messages without a signature are refused (enforce-secure-profile).
    pub fn unpack(&mut self, sender: Uuid, secure: bool, signature: Option<Signature>, body: Body, now: i64) -> Result<Signed, Refused> {
        let Some(key) = &self.key else {
            // No key yet: unsigned, whatever the client sent along.
            return if secure { Err(MISSING_KEY) } else { Ok(Signed::unsigned(sender, body.content, now)) };
        };
        let Some(signature) = signature else { return Err(MISSING_KEY) };
        if key.expired(now) {
            return Err(EXPIRED_KEY);
        }
        let Some(index) = self.next.take() else { return Err(CHAIN_BROKEN) };
        if body.timestamp < self.last_timestamp {
            return Err(OUT_OF_ORDER);
        }
        self.last_timestamp = body.timestamp;
        let said = signed_bytes(sender, key.session, index, &body);
        let good = rsa_from_spki(&key.key).is_some_and(|k| UnparsedPublicKey::new(&CHAT_SIGNATURE, k).verify(&said, &signature[..]).is_ok());
        if !good {
            return Err(INVALID_SIGNATURE);
        }
        self.next = index.checked_add(1);
        Ok(Signed { sender, body: body.content, timestamp: body.timestamp, salt: body.salt, index, signature: Some(signature), last_seen: body.last_seen })
    }

    /// `collectSignedArguments`: the message arguments of a command (`signables`: name and
    /// text), each with the signature the client sent under its name.
    pub fn unpack_command(&mut self, sender: Uuid, secure: bool, signables: Vec<(Box<str>, String)>, signatures: Vec<(String, Signature)>, sent: &Body, now: i64) -> Result<Vec<(Box<str>, Signed)>, Refused> {
        if signatures.is_empty() {
            return signables.into_iter().map(|(name, text)| Ok((name, self.unpack(sender, secure, None, Body { content: text, ..sent.clone() }, now)?))).collect();
        }
        let mut out: Vec<(Box<str>, Signed)> = Vec::with_capacity(signables.len());
        for (name, signature) in signatures {
            let Some((name, text)) = signables.iter().find(|(n, _)| **n == *name) else {
                self.next = None;
                return Err(INVALID_COMMAND);
            };
            let body = Body { content: text.clone(), ..sent.clone() };
            out.push((name.clone(), self.unpack(sender, secure, Some(signature), body, now)?));
        }
        if signables.iter().any(|(n, _)| !out.iter().any(|(o, _)| o == n)) {
            return Err(INVALID_COMMAND);
        }
        Ok(out)
    }
}

/// What a client says about the messages it saw (`LastSeenMessages.Update`).
pub struct SeenUpdate {
    offset: i32,
    /// One bit for each of the last 20 messages.
    acknowledged: u32,
    /// 0: the client gives none.
    checksum: u8,
}

impl SeenUpdate {
    pub fn read(r: &mut Reader) -> io::Result<SeenUpdate> {
        let offset = r.var()?;
        let bits = r.take(LAST_SEEN.div_ceil(8))?;
        let acknowledged = bits[0] as u32 | (bits[1] as u32) << 8 | (bits[2] as u32) << 16;
        Ok(SeenUpdate { offset, acknowledged, checksum: r.u8()? })
    }
}

/// `LastSeenMessages.computeChecksum`: Java's hash of the signatures' hashes, never 0.
fn checksum(seen: &[Signature]) -> u8 {
    let hash = |b: &[u8]| b.iter().fold(1i32, |h, &v| h.wrapping_mul(31).wrapping_add(v as i8 as i32));
    let sum = seen.iter().fold(1i32, |h, s| h.wrapping_mul(31).wrapping_add(hash(&s[..]))) as u8;
    sum.max(1)
}

/// The signed messages a client was sent and has yet to let go of.
pub struct LastSeen {
    /// The message, and whether the client has not acknowledged it yet; None: the client
    /// passed over it (or there never was one).
    tracked: VecDeque<Option<(Signature, bool)>>,
    last: Option<Signature>,
}

impl Default for LastSeen {
    fn default() -> LastSeen {
        LastSeen { tracked: (0..LAST_SEEN).map(|_| None).collect(), last: None }
    }
}

impl LastSeen {
    /// The client was sent this message. False when it has too many unacknowledged.
    fn add_pending(&mut self, s: &Signature) -> bool {
        // One message can come more than once in a row (/msg @a); it counts once.
        if self.last.as_ref() != Some(s) {
            self.tracked.push_back(Some((s.clone(), true)));
            self.last = Some(s.clone());
        }
        self.tracked.len() <= MAX_PENDING
    }

    /// The client moved on by this many messages; false when there are not so many.
    pub fn apply_offset(&mut self, offset: i32) -> bool {
        match usize::try_from(offset) {
            Ok(n) if n <= self.tracked.len() - LAST_SEEN => {
                self.tracked.drain(..n);
                true
            }
            _ => false,
        }
    }

    /// The messages the client had seen, or None when what it says can't be.
    pub fn apply(&mut self, u: &SeenUpdate) -> Option<Arc<[Signature]>> {
        if !self.apply_offset(u.offset) || u.acknowledged >> LAST_SEEN != 0 {
            return None;
        }
        let mut seen = Vec::with_capacity(u.acknowledged.count_ones() as usize);
        for (i, slot) in self.tracked.iter_mut().take(LAST_SEEN).enumerate() {
            if u.acknowledged >> i & 1 != 0 {
                let (s, pending) = slot.as_mut()?;
                *pending = false;
                seen.push(s.clone());
            } else {
                if slot.as_ref().is_some_and(|(_, pending)| !pending) {
                    return None; // it was acknowledged before
                }
                *slot = None;
            }
        }
        (u.checksum == 0 || u.checksum == checksum(&seen)).then(|| seen.into())
    }
}

/// The signatures the client can be told by number.
pub struct Cache {
    entries: [Option<Signature>; CACHE_SIZE],
    /// The first bytes of each entry, to search them quickly (signatures are random).
    keys: [u64; CACHE_SIZE],
}

impl Default for Cache {
    fn default() -> Cache {
        Cache { entries: [const { None }; CACHE_SIZE], keys: [0; CACHE_SIZE] }
    }
}

fn search_key(s: &Signature) -> u64 {
    u64::from_be_bytes(s[..8].try_into().expect("8 bytes"))
}

impl Cache {
    pub fn find(&self, s: &Signature) -> Option<usize> {
        let key = search_key(s);
        (0..CACHE_SIZE).find(|&i| self.keys[i] == key && self.entries[i].as_ref() == Some(s))
    }

    /// `MessageSignatureCache.push`: a message's signature and the ones it saw go first,
    /// newest in front, and what was there moves on.
    pub fn push(&mut self, seen: &[Signature], signature: &Signature) {
        let mut queue: VecDeque<Signature> = seen.iter().chain([signature]).cloned().collect();
        let new = queue.clone();
        for i in 0..CACHE_SIZE {
            let Some(s) = queue.pop_back() else { break };
            self.keys[i] = search_key(&s);
            if let Some(old) = self.entries[i].replace(s).filter(|old| !new.contains(old)) {
                queue.push_front(old);
            }
        }
    }
}

/// A Java connection's side of signed chat.
#[derive(Default)]
pub struct State {
    /// The login packet told the client that chat is secure here: it takes no unsigned
    /// player chat, and the player's own messages must be signed.
    pub secure: bool,
    pub decoder: Decoder,
    pub seen: LastSeen,
    pub cache: Cache,
}

/// What came of a chat key the client announced (`handleChatSessionUpdate`).
pub enum NewKey {
    /// Nothing changes.
    Ignored,
    Taken(Arc<ChatKey>),
    /// Disconnect with this translation key.
    Kick(&'static str),
}

impl State {
    pub fn key(&self) -> Option<&Arc<ChatKey>> {
        self.decoder.key.as_ref()
    }

    /// The client announced a chat key; `services`: Mojang's keys, if they are known.
    pub fn announce(&mut self, player: Uuid, key: ChatKey, services: Option<&[Box<[u8]>]>) -> NewKey {
        if let Some(old) = self.key() {
            if old.same_key(&key) {
                return NewKey::Ignored;
            }
            if key.expires < old.expires {
                return NewKey::Kick("multiplayer.disconnect.expired_public_key");
            }
        }
        let Some(services) = services else { return NewKey::Ignored };
        if !key.certified(player, services) {
            return NewKey::Kick("multiplayer.disconnect.invalid_public_key_signature");
        }
        let key = Arc::new(key);
        self.decoder = Decoder::new(key.clone());
        NewKey::Taken(key)
    }

    /// A signed message goes to the client: false when it has too many unacknowledged.
    pub fn sent(&mut self, seen: &[Signature], signature: &Signature) -> bool {
        self.cache.push(seen, signature);
        self.seen.add_pending(signature)
    }

    /// Everything the next server process needs to carry on (a live update).
    pub fn record(&self) -> Record {
        // Each signature once, in the order it is first named; the lists name them by number.
        let mut all: Vec<Signature> = Vec::new();
        let mut name = |s: &Signature| match all.iter().position(|a| a == s) {
            Some(i) => i,
            None => {
                all.push(s.clone());
                all.len() - 1
            }
        };
        let cache = self.cache.entries.iter().map_while(|e| e.as_ref().map(&mut name)).collect();
        let tracked = self.seen.tracked.iter().map(|t| t.as_ref().map(|(s, pending)| (name(s), *pending))).collect();
        let last = self.seen.last.as_ref().map(&mut name);
        Record {
            secure: self.secure,
            key: self.key().map(|k| (k.session.to_string(), k.expires, B64.encode(&k.key), B64.encode(&k.certificate))),
            next: self.decoder.next,
            last_timestamp: self.decoder.last_timestamp,
            cache,
            tracked,
            last,
            signatures: all.iter().map(|s| B64.encode(&s[..])).collect(),
        }
    }

    /// The state `record` wrote down. What does not fit together starts afresh.
    pub fn restore(rec: &Record) -> State {
        let mut st = State { secure: rec.secure, ..State::default() };
        if let Some((session, expires, key, certificate)) = &rec.key {
            let decode = |s: &String| B64.decode(s).unwrap_or_default().into_boxed_slice();
            if let Ok(session) = Uuid::parse_str(session) {
                let key = ChatKey { session, expires: *expires, key: decode(key), certificate: decode(certificate) };
                st.decoder = Decoder { key: Some(Arc::new(key)), next: rec.next, last_timestamp: rec.last_timestamp };
            }
        }
        let all: Vec<Option<Signature>> = rec.signatures.iter().map(|s| Some(Arc::new(<[u8; SIGNATURE_BYTES]>::try_from(B64.decode(s).ok()?).ok()?))).collect();
        let get = |i: usize| all.get(i).cloned().flatten();
        for (i, s) in rec.cache.iter().take(CACHE_SIZE).enumerate() {
            st.cache.entries[i] = get(*s);
            st.cache.keys[i] = st.cache.entries[i].as_ref().map_or(0, search_key);
        }
        if rec.tracked.len() >= LAST_SEEN {
            st.seen.tracked = rec.tracked.iter().map(|t| t.and_then(|(s, pending)| Some((get(s)?, pending)))).collect();
            st.seen.last = rec.last.and_then(get);
        }
        st
    }
}

/// `State` as a live update hands it on.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
#[serde(default)]
pub struct Record {
    secure: bool,
    /// The session, when the key runs out, the key and its certificate (base64).
    key: Option<(String, i64, String, String)>,
    next: Option<i32>,
    last_timestamp: i64,
    /// Every signature named below, base64.
    signatures: Vec<String>,
    cache: Vec<usize>,
    tracked: Vec<Option<(usize, bool)>>,
    last: Option<usize>,
}

#[cfg(test)]
#[path = "signed_tests.rs"]
mod tests;
