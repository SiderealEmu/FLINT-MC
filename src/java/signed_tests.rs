use super::*;
use p384::elliptic_curve::common::getrandom::SysRng;
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Sign, RsaPrivateKey};
use sha1::Digest;
use std::sync::OnceLock;

const NOW: i64 = 1_800_000_000_000;

/// One RSA key for all tests (making one takes a while), playing Mojang and the player.
fn rsa_key() -> &'static RsaPrivateKey {
    static KEY: OnceLock<RsaPrivateKey> = OnceLock::new();
    KEY.get_or_init(|| RsaPrivateKey::new(&mut SysRng, 2048).unwrap())
}

/// The DigestInfo header of each hash, as `SHA1withRSA` and `SHA256withRSA` sign it.
const SHA1_INFO: [u8; 15] = [0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14];
const SHA256_INFO: [u8; 19] = [0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20];

fn rsa_sign(info: &[u8], hash: &[u8]) -> Vec<u8> {
    rsa_key().sign(Pkcs1v15Sign::new_unprefixed(), &[info, hash].concat()).unwrap()
}

fn spki() -> Vec<u8> {
    rsa_key().to_public_key().to_public_key_der().unwrap().as_bytes().to_vec()
}

fn services() -> Vec<Box<[u8]>> {
    vec![rsa_from_spki(&spki()).unwrap().into()]
}

fn player() -> Uuid {
    Uuid::from_u128(0x069a79f4_44e9_4726_a5be_fca90e38aaf5)
}

fn chat_key(session: u128, expires: i64) -> ChatKey {
    let key = spki();
    let said = [&player().as_bytes()[..], &expires.to_be_bytes(), &key].concat();
    ChatKey { session: Uuid::from_u128(session), expires, certificate: rsa_sign(&SHA1_INFO, &sha1::Sha1::digest(&said)).into(), key: key.into() }
}

fn body(content: &str, timestamp: i64) -> Body {
    Body { content: content.into(), timestamp, salt: 7, last_seen: Arc::new([]) }
}

fn sign(session: u128, index: i32, body: &Body) -> Signature {
    let said = signed_bytes(player(), Uuid::from_u128(session), index, body);
    Arc::new(rsa_sign(&SHA256_INFO, &sha2::Sha256::digest(&said)).try_into().unwrap())
}

fn state(session: u128) -> State {
    let mut st = State { secure: true, ..Default::default() };
    assert!(matches!(st.announce(player(), chat_key(session, NOW + 1000), Some(&services())), NewKey::Taken(_)));
    st
}

/// A made-up signature.
fn sig(n: u8) -> Signature {
    Arc::new([n; SIGNATURE_BYTES])
}

#[test]
fn chat_keys_need_mojangs_signature() {
    let mut st = State::default();
    let good = chat_key(1, NOW + 1000);
    // The packet reads back as it was written.
    let mut wire = Vec::new();
    good.write(&mut wire);
    assert_eq!(ChatKey::read(&mut Reader::new(&wire)).unwrap(), good);
    // Without Mojang's keys the server can't tell: ignored.
    assert!(matches!(st.announce(player(), chat_key(1, NOW + 1000), None), NewKey::Ignored));
    // Certified for somebody else, or with another time.
    let kick = |k| matches!(k, NewKey::Kick("multiplayer.disconnect.invalid_public_key_signature"));
    assert!(kick(st.announce(Uuid::from_u128(5), chat_key(1, NOW + 1000), Some(&services()))));
    assert!(kick(st.announce(player(), ChatKey { expires: NOW + 2000, ..chat_key(1, NOW + 1000) }, Some(&services()))));
    assert!(st.key().is_none());
    assert!(matches!(st.announce(player(), good, Some(&services())), NewKey::Taken(_)));
    // The same key again says nothing new, an older one can't follow it.
    assert!(matches!(st.announce(player(), chat_key(2, NOW + 1000), Some(&services())), NewKey::Ignored));
    assert_eq!(st.key().unwrap().session, Uuid::from_u128(1));
    assert!(matches!(st.announce(player(), chat_key(3, NOW + 999), Some(&services())), NewKey::Kick("multiplayer.disconnect.expired_public_key")));
    assert!(matches!(st.announce(player(), chat_key(4, NOW + 3000), Some(&services())), NewKey::Taken(_)));
}

#[test]
fn messages_are_checked_in_order() {
    let mut st = state(1);
    let (a, b) = (body("hello", NOW), body("world é", NOW));
    let got = st.decoder.unpack(player(), true, Some(sign(1, 0, &a)), a.clone(), NOW).unwrap();
    assert_eq!((got.index, got.body.as_str(), got.salt, got.timestamp), (0, "hello", 7, NOW));
    // A message without a signature is refused, but breaks nothing.
    assert_eq!(st.decoder.unpack(player(), true, None, b.clone(), NOW).unwrap_err(), MISSING_KEY);
    assert_eq!(st.decoder.unpack(player(), true, Some(sign(1, 1, &b)), b.clone(), NOW).unwrap().index, 1);
    // An older one breaks the chain: nothing follows it.
    let old = body("old", NOW - 1);
    assert_eq!(st.decoder.unpack(player(), true, Some(sign(1, 2, &old)), old, NOW).unwrap_err(), OUT_OF_ORDER);
    assert_eq!(st.decoder.unpack(player(), true, Some(sign(1, 2, &b)), b.clone(), NOW).unwrap_err(), CHAIN_BROKEN);
    // A repeated number, another session's signature, changed words.
    for (index, session, signed) in [(0, 1, &b), (1, 2, &b), (1, 1, &a)] {
        let mut st = state(1);
        st.decoder.unpack(player(), true, Some(sign(1, 0, &a)), a.clone(), NOW).unwrap();
        assert_eq!(st.decoder.unpack(player(), true, Some(sign(session, index, signed)), b.clone(), NOW).unwrap_err(), INVALID_SIGNATURE);
        assert_eq!(st.decoder.unpack(player(), true, Some(sign(1, 1, &b)), b.clone(), NOW).unwrap_err(), CHAIN_BROKEN);
    }
    // The key runs out.
    let mut st = state(1);
    assert_eq!(st.decoder.unpack(player(), true, Some(sign(1, 0, &a)), a.clone(), NOW + 1001).unwrap_err(), EXPIRED_KEY);
    // Nobody announced a key: only a server that does not insist takes the message.
    let mut none = Decoder::default();
    assert_eq!(none.unpack(player(), true, Some(sign(1, 0, &a)), a.clone(), NOW).unwrap_err(), MISSING_KEY);
    let got = none.unpack(player(), false, Some(sign(1, 0, &a)), a.clone(), NOW + 5).unwrap();
    assert_eq!((got.signature.is_none(), got.salt, got.timestamp), (true, 0, NOW + 5));
}

#[test]
fn command_signatures_match_the_messages() {
    let args = || vec![(Box::from("message"), "hi".to_string())];
    let sent = body("", NOW);
    let good = || ("message".to_string(), sign(1, 0, &body("hi", NOW)));
    let mut st = state(1);
    let got = st.decoder.unpack_command(player(), true, args(), vec![good()], &sent, NOW).unwrap();
    assert_eq!((&*got[0].0, got[0].1.body.as_str(), got[0].1.index), ("message", "hi", 0));
    // No signature at all: as for a chat message without one.
    assert_eq!(st.decoder.unpack_command(player(), true, args(), vec![], &sent, NOW).unwrap_err(), MISSING_KEY);
    // Nothing to sign and nothing signed.
    assert!(st.decoder.unpack_command(player(), true, vec![], vec![], &sent, NOW).unwrap().is_empty());
    // A signature under another name breaks the chain.
    let mut st = state(1);
    assert_eq!(st.decoder.unpack_command(player(), true, args(), vec![("reason".into(), good().1)], &sent, NOW).unwrap_err(), INVALID_COMMAND);
    assert_eq!(st.decoder.unpack_command(player(), true, args(), vec![good()], &sent, NOW).unwrap_err(), CHAIN_BROKEN);
}

#[test]
fn last_seen_messages_have_to_add_up() {
    let update = |offset, acknowledged, checksum| SeenUpdate { offset, acknowledged, checksum };
    let bit = |i: usize| 1u32 << i;
    let mut seen = LastSeen::default();
    assert_eq!(seen.apply(&update(0, 0, 1)).unwrap().len(), 0);
    // Three messages, one of them twice in a row.
    for s in [sig(1), sig(2), sig(2), sig(3)] {
        assert!(seen.add_pending(&s));
    }
    assert!(seen.apply(&update(4, 0, 0)).is_none(), "only three came");
    let got = seen.apply(&update(3, bit(17) | bit(19), 0)).unwrap();
    assert_eq!(&got[..], &[sig(1), sig(3)]);
    // The one it passed over is gone, and the others can't be taken back.
    let mut again = |acknowledged| seen.apply(&update(0, acknowledged, 0)).is_some();
    assert!(again(bit(17) | bit(19)));
    assert!(!again(bit(17) | bit(18) | bit(19)));
    assert!(!again(bit(17)));
    // More than twenty at once.
    assert!(!again(bit(20)));
    // The checksum: Java's `Arrays.hashCode` over each, then over all of them.
    let mut seen = LastSeen::default();
    seen.add_pending(&sig(1));
    let one = (0..256).fold(1i32, |h, _| h.wrapping_mul(31).wrapping_add(1));
    let sum = 31i32.wrapping_add(one) as u8;
    assert!(seen.apply(&update(1, bit(19), sum.wrapping_add(1))).is_none());
    assert!(seen.apply(&update(0, bit(19), sum)).is_some());
    // A client that never answers is let go of in the end.
    let mut seen = LastSeen::default();
    let ok = (0..5000u32).take_while(|i| {
        let mut s = [0; SIGNATURE_BYTES];
        s[..4].copy_from_slice(&i.to_be_bytes());
        seen.add_pending(&Arc::new(s))
    });
    assert_eq!(ok.count(), MAX_PENDING - LAST_SEEN);
}

#[test]
fn the_cache_keeps_the_newest_in_front() {
    let mut c = Cache::default();
    c.push(&[], &sig(1));
    c.push(&[sig(1)], &sig(2));
    assert_eq!([1, 2, 3].map(|n| c.find(&sig(n))), [Some(1), Some(0), None]);
    // Messages that are not among the last seen move on behind them.
    c.push(&[sig(1)], &sig(3));
    assert_eq!([3, 1, 2].map(|n| c.find(&sig(n))), [Some(0), Some(1), Some(2)]);
    for n in 4..=200 {
        c.push(&[], &sig(n));
    }
    assert_eq!([200, 73, 72].map(|n| c.find(&sig(n))), [Some(0), Some(127), None]);
}

#[test]
fn a_live_update_carries_the_chain_on() {
    let mut st = state(1);
    let a = body("before", NOW);
    let first = st.decoder.unpack(player(), true, Some(sign(1, 0, &a)), a, NOW).unwrap();
    st.sent(&first.last_seen, first.signature.as_ref().unwrap());
    st.sent(&[sig(9)], &sig(8));
    let json = serde_json::to_string(&st.record()).unwrap();
    let mut next = State::restore(&serde_json::from_str(&json).unwrap());
    assert!(next.secure && next.key() == st.key());
    assert_eq!([sig(8), sig(9), first.signature.clone().unwrap()].map(|s| next.cache.find(&s)), [Some(0), Some(1), Some(2)]);
    let last_seen = next.seen.apply(&SeenUpdate { offset: 2, acknowledged: 3 << 18, checksum: 0 }).unwrap();
    assert_eq!(&last_seen[..], &[first.signature.unwrap(), sig(8)]);
    let b = Body { last_seen, ..body("after", NOW + 1) };
    assert_eq!(next.decoder.unpack(player(), true, Some(sign(1, 1, &b)), b, NOW).unwrap().index, 1);
    // From a version that knew no signed chat: as if the client had just joined.
    let fresh = State::restore(&Record::default());
    assert!(!fresh.secure && fresh.key().is_none() && fresh.seen.tracked.len() == LAST_SEEN);
}
