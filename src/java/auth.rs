//! Java Edition online mode, as changed in 26.4: an X25519 key exchange with HKDF-SHA256 key
//! derivation, AES-128-CFB8 stream encryption with its own key and IV in each direction, and
//! the Mojang session server check that proves a player owns their account.
//!
//! This mirrors vanilla's `SessionKeyExchange` and `SessionKeys` (side A is the server, side
//! B the client). The known-answer tests below use the vectors Velocity and Gate check their
//! ports against.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use uuid::Uuid;

/// The id the server names itself with in the key exchange: side A of every derivation.
/// The client mixes the value from the `key` packet into its own keys.
pub const SERVER_NAME: &str = "server";

/// X.509 SubjectPublicKeyInfo header of an X25519 public key (RFC 8410), the encoding both
/// sides send. The raw 32-byte key follows it.
const X25519_SPKI_PREFIX: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00];

/// The fixed part of every HKDF salt: vanilla appends these three big-endian longs to the
/// per-login salt.
const SESSION_SALT: [i64; 3] = [3195254534265565831, 8302438179253405948, 6794457759077931664];

/// Separator vanilla puts between the fields it MACs.
const SEPARATOR: u8 = b'+';

/// Bytes of the authentication MAC that go into the session server id (40 base32 digits).
const SERVER_ID_BYTES: usize = 25;

/// Length of the integrity signature the client sends back in its `key` packet.
pub const SIGNATURE_LEN: usize = 32;

/// X.509 encoding of a raw X25519 public key.
pub fn x25519_spki(raw: &[u8; 32]) -> [u8; 44] {
    let mut out = [0u8; 44];
    out[..12].copy_from_slice(&X25519_SPKI_PREFIX);
    out[12..].copy_from_slice(raw);
    out
}

/// The raw key inside an X.509-encoded X25519 public key, or `None` for anything else.
pub fn parse_x25519_spki(der: &[u8]) -> Option<[u8; 32]> {
    if der.len() != 44 || der[..12] != X25519_SPKI_PREFIX {
        return None;
    }
    der[12..].try_into().ok()
}

/// The server's half of one login's key exchange: a fresh X25519 key and salt, like vanilla
/// with `key-rotation-period-seconds=0`.
pub struct ServerExchange {
    private: ring::agreement::EphemeralPrivateKey,
    /// X.509-encoded public key, as sent in the `key` packet.
    pub public: [u8; 44],
    pub salt: i64,
}

impl ServerExchange {
    pub fn new() -> Option<Self> {
        let rng = ring::rand::SystemRandom::new();
        let private = ring::agreement::EphemeralPrivateKey::generate(&ring::agreement::X25519, &rng).ok()?;
        let raw: [u8; 32] = private.compute_public_key().ok()?.as_ref().try_into().ok()?;
        let mut salt = [0u8; 8];
        ring::rand::SecureRandom::fill(&rng, &mut salt).ok()?;
        Some(Self { private, public: x25519_spki(&raw), salt: i64::from_be_bytes(salt) })
    }

    /// Agree on the session keys with the client's X.509-encoded public key. `None` if the key
    /// is malformed or the agreement fails (e.g. a low-order point).
    pub fn finish(self, client_name: &str, client_public: &[u8], protocol: i32, authenticate: bool) -> Option<SessionKeys> {
        let raw = parse_x25519_spki(client_public)?;
        let peer = ring::agreement::UnparsedPublicKey::new(&ring::agreement::X25519, raw);
        let shared = ring::agreement::agree_ephemeral(self.private, &peer, |s| s.to_vec()).ok()?;
        Some(SessionKeys::derive(&shared, SERVER_NAME, &self.public, client_name, client_public, protocol, self.salt, authenticate))
    }
}

/// Everything one login's key exchange yields.
#[derive(Debug, PartialEq)]
pub struct SessionKeys {
    pub server_to_client_key: [u8; 16],
    pub server_to_client_iv: [u8; 16],
    pub client_to_server_key: [u8; 16],
    pub client_to_server_iv: [u8; 16],
    /// HMAC over the whole exchange; the client must send exactly this back.
    pub integrity: [u8; SIGNATURE_LEN],
    /// The `serverId` both sides give Mojang's session server (40 base32hex digits).
    pub server_id: String,
}

impl SessionKeys {
    /// Vanilla's derivation from the X25519 shared secret. `server_public` and `client_public`
    /// are the X.509 encodings sent on the wire.
    #[allow(clippy::too_many_arguments)]
    pub fn derive(shared: &[u8], server_name: &str, server_public: &[u8], client_name: &str, client_public: &[u8], protocol: i32, salt: i64, authenticate: bool) -> Self {
        let mut hkdf_salt = salt.to_be_bytes().to_vec();
        for v in SESSION_SALT {
            hkdf_salt.extend_from_slice(&v.to_be_bytes());
        }
        let hk = Hkdf::<Sha256>::new(Some(&hkdf_salt), shared);
        let connection = format!("a={server_name};b={client_name};protocol={protocol}");
        let auth = format!("a={server_name};b={client_name}");
        let expand = |info: String, out: &mut [u8]| hk.expand(info.as_bytes(), out).expect("HKDF output length");
        let (mut server_to_client_key, mut client_to_server_key) = ([0u8; 16], [0u8; 16]);
        let (mut auth_key, mut integrity_key) = ([0u8; 32], [0u8; 32]);
        expand(format!("a_to_b;{connection}"), &mut server_to_client_key);
        expand(format!("b_to_a;{connection}"), &mut client_to_server_key);
        expand(format!("authenticate;{auth}"), &mut auth_key);
        expand(format!("verify;{auth}"), &mut integrity_key);

        let mac = |key: &[u8], parts: &[&[u8]]| -> [u8; 32] {
            let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC key");
            for (i, p) in parts.iter().enumerate() {
                if i > 0 {
                    m.update(&[SEPARATOR]);
                }
                m.update(p);
            }
            m.finalize().into_bytes().into()
        };
        let integrity = mac(
            &integrity_key,
            &[
                &protocol.to_be_bytes(),
                &salt.to_be_bytes(),
                &[if authenticate { 1 } else { 2 }],
                server_name.as_bytes(),
                server_public,
                client_name.as_bytes(),
                client_public,
            ],
        );
        let server_id = base32hex(&mac(&auth_key, &[server_public, client_public])[..SERVER_ID_BYTES]);

        // The IVs come from java.util.Random seeded with Arrays.hashCode(integrity).
        let mut ivs = JavaRandom::new(java_array_hash(&integrity) as i64);
        let (mut server_to_client_iv, mut client_to_server_iv) = ([0u8; 16], [0u8; 16]);
        ivs.next_bytes(&mut server_to_client_iv);
        ivs.next_bytes(&mut client_to_server_iv);
        Self { server_to_client_key, server_to_client_iv, client_to_server_key, client_to_server_iv, integrity, server_id }
    }

    /// Whether the client's signature matches, in constant time.
    pub fn verify(&self, signature: &[u8]) -> bool {
        signature.len() == SIGNATURE_LEN && signature.iter().zip(&self.integrity).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    }
}

/// RFC 4648 base32 with the extended hex alphabet, no padding, whole 5-byte groups only
/// (vanilla drops a trailing partial group).
fn base32hex(data: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut out = String::with_capacity(data.len() / 5 * 8);
    for group in data.chunks_exact(5) {
        let v = group.iter().fold(0u64, |acc, &b| (acc << 8) | b as u64);
        for shift in (0..8).rev() {
            out.push(ALPHABET[((v >> (shift * 5)) & 31) as usize] as char);
        }
    }
    out
}

/// `java.util.Arrays.hashCode(byte[])`.
fn java_array_hash(data: &[u8]) -> i32 {
    data.iter().fold(1i32, |h, &b| h.wrapping_mul(31).wrapping_add(b as i8 as i32))
}

/// `java.util.Random`, enough of it for `nextBytes`.
struct JavaRandom(u64);

impl JavaRandom {
    const MULTIPLIER: u64 = 0x5DEECE66D;
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        Self((seed as u64 ^ Self::MULTIPLIER) & Self::MASK)
    }

    fn next_int(&mut self) -> i32 {
        self.0 = (self.0.wrapping_mul(Self::MULTIPLIER).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> 16) as u32 as i32
    }

    fn next_bytes(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(4) {
            let mut r = self.next_int();
            for b in chunk {
                *b = r as u8;
                r >>= 8;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    pub value: String,
    pub signature: Option<String>,
}

#[derive(Debug)]
pub struct Profile {
    pub uuid: Uuid,
    pub name: String,
    pub properties: Vec<Property>,
}

/// Ask the session server whether `name` joined with `hash`. `Ok(None)` means the player is
/// not authenticated; `Err` means the session server could not be reached. Blocking.
/// With `ip` (vanilla prevent-proxy-connections) the session server also checks that the
/// client authenticated from that address.
pub fn has_joined(base: &str, name: &str, hash: &str, ip: Option<std::net::IpAddr>) -> Result<Option<Profile>, String> {
    #[allow(deprecated)] // ring has no post-quantum key exchange; fine for this one request
    let _ = rustls::crypto::ring::default_provider().install_default();
    let url = has_joined_url(base, name, hash, ip);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut resp = agent.get(&url).call().map_err(|e| e.to_string())?;
    match resp.status().as_u16() {
        200 => {}
        204 | 403 | 404 => return Ok(None),
        s => return Err(format!("session server answered {s}")),
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    parse_profile(&body)
}

fn has_joined_url(base: &str, name: &str, hash: &str, ip: Option<std::net::IpAddr>) -> String {
    let mut url = format!("{}/session/minecraft/hasJoined?username={}&serverId={}", base.trim_end_matches('/'), name, hash);
    if let Some(ip) = ip {
        // Java's `getHostAddress` (IPv6 written out in full), URL-encoded.
        url.push_str("&ip=");
        match ip.to_canonical() {
            std::net::IpAddr::V4(a) => url.push_str(&a.to_string()),
            std::net::IpAddr::V6(a) => url.push_str(&a.segments().map(|s| format!("{s:x}")).join("%3A")),
        }
    }
    url
}

/// A session server profile (`{"id", "name", "properties"}`); `Ok(None)` for an empty body.
pub fn parse_profile(body: &str) -> Result<Option<Profile>, String> {
    if body.trim().is_empty() {
        return Ok(None);
    }
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let uuid = v["id"].as_str().and_then(|s| Uuid::parse_str(s).ok()).ok_or("profile without id")?;
    let name = v["name"].as_str().ok_or("profile without name")?.to_string();
    let properties = v["properties"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    Some(Property {
                        name: p["name"].as_str()?.to_string(),
                        value: p["value"].as_str()?.to_string(),
                        signature: p["signature"].as_str().map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(Profile { uuid, name, properties }))
}

/// AES-128 in CFB-8 mode, the Java Edition stream cipher (one per direction).
pub struct Cfb8 {
    aes: Aes128,
    key: [u8; 16],
    iv: u128,
}

impl Cfb8 {
    pub fn new(key: &[u8; 16], iv: &[u8; 16]) -> Self {
        Self { aes: Aes128::new(GenericArray::from_slice(key)), key: *key, iv: u128::from_be_bytes(*iv) }
    }

    /// The key and where the stream is now: `new` with these continues it (a live update
    /// hands the connection to the next server process).
    pub fn state(&self) -> ([u8; 16], [u8; 16]) {
        (self.key, self.iv.to_be_bytes())
    }

    #[inline]
    fn keystream(&self) -> u8 {
        let mut b = GenericArray::from(self.iv.to_be_bytes());
        self.aes.encrypt_block(&mut b);
        b[0]
    }

    pub fn encrypt(&mut self, data: &mut [u8]) {
        for x in data {
            let c = *x ^ self.keystream();
            *x = c;
            self.iv = (self.iv << 8) | c as u128;
        }
    }

    pub fn decrypt(&mut self, data: &mut [u8]) {
        for x in data {
            let c = *x;
            *x = c ^ self.keystream();
            self.iv = (self.iv << 8) | c as u128;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn has_joined_url_carries_the_client_address_when_asked() {
        assert_eq!(has_joined_url("https://s.example/", "Steve", "-1a2b", None), "https://s.example/session/minecraft/hasJoined?username=Steve&serverId=-1a2b");
        let v4 = "203.0.113.7".parse().unwrap();
        assert!(has_joined_url("https://s.example", "Steve", "ab", Some(v4)).ends_with("&serverId=ab&ip=203.0.113.7"));
        let v6 = "2001:db8::1".parse().unwrap();
        assert!(has_joined_url("https://s.example", "Steve", "ab", Some(v6)).ends_with("&ip=2001%3Adb8%3A0%3A0%3A0%3A0%3A0%3A1"));
        let mapped = "::ffff:203.0.113.7".parse().unwrap();
        assert!(has_joined_url("https://s.example", "Steve", "ab", Some(mapped)).ends_with("&ip=203.0.113.7"));
    }

    /// Known answers for the 26.4 derivation, from the vectors Velocity and Gate test their
    /// ports with. The shared secrets are X25519 of each vector's server private key and
    /// client public key.
    #[test]
    fn session_keys_known_answers() {
        struct V {
            shared: &'static str,
            client: &'static str,
            protocol: i32,
            salt: i64,
            auth: bool,
            server_pub: &'static str,
            client_pub: &'static str,
            digest: &'static str,
            server_id: &'static str,
            s2c: [&'static str; 3],
            c2s: [&'static str; 3],
        }
        let vectors = [
            V {
                shared: "47df5b1706819f04c9d5e4c321ca0c6bb3a417327f7065832594139f8740fd4d",
                client: "Notch",
                protocol: 1073742174,
                salt: 81985529216486895,
                auth: true,
                server_pub: "302a300506032b656e0321009ae55a19e16e7cca1090d28a0a0bfdf3f6520baa21396b47f6c5d674a5223700",
                client_pub: "302a300506032b656e0321000c3663bd4d628c6631ddced483ebb76e191ef4fde62c542d8b2c188f2879296b",
                digest: "3eefb2ea1d95bb3bd207aa58f9a88b945f48be3e53e495c48c8efac18d9d6360",
                server_id: "0TE8IQADBPBPAVDLKLA1GAB3RV2I4SMO70PVR0KT",
                s2c: ["3c66b44c0119a5559cc5b953c65f4a3e", "5a1715088275f81730b426785b2fdfd3", "81fb4e4676a3b50bfbb87fd71a057e43e332065b238d2b3db420"],
                c2s: ["2c2b3e679fc77fe1b5a8e5d2664357be", "ac4217eb7a356e779a4f3003b45f6c56", "56c76158ed4885db198b9fc2700773d6ebe4367bf88337e22ece"],
            },
            V {
                shared: "8f787ad28c475f1516ff38d36a6feec9530af91ee41c3833fa31ff866cd1ac3a",
                client: "jeb_",
                protocol: 778,
                salt: -6066532066870390270,
                auth: false,
                server_pub: "302a300506032b656e032100613def833aa695f6230f4af2aff7b04a2808d9dbfe72f7abd5a62e1bbc9cae1e",
                client_pub: "302a300506032b656e032100c7e04f4d9e5fc4a8be68ef5cc5fd3284d2b2979fd65eee51c662750daff4912a",
                digest: "4687badc15ec05eba3e9d58bf374f9f58a81d2b33104ccf96c64eb0fe7693c95",
                server_id: "7CVI49CH73VC35CK9GSSPT1SKODQMFNMIPUDHB2R",
                s2c: ["bfc18072ffc000dfc11d396e152eb3ff", "d9c89dcf53074fdc8ca632eeb89e73f1", "2910000c58f24830980113b3d63bee8cdfde90fd0ecfb30dfc6d"],
                c2s: ["cb01a8fcd46a15435ecab7f39b4dcee5", "33795b90bd6bc2b1798aa680a0d814a8", "fe87bd0aa8e81ab37a6e79d10d98de94604db18c6321e6d03fc6"],
            },
        ];
        for v in vectors {
            let k = SessionKeys::derive(&unhex(v.shared), "server", &unhex(v.server_pub), v.client, &unhex(v.client_pub), v.protocol, v.salt, v.auth);
            assert_eq!(hex(&k.integrity), v.digest, "{}", v.client);
            assert_eq!(k.server_id, v.server_id);
            assert_eq!(hex(&k.server_to_client_key), v.s2c[0]);
            assert_eq!(hex(&k.server_to_client_iv), v.s2c[1]);
            assert_eq!(hex(&k.client_to_server_key), v.c2s[0]);
            assert_eq!(hex(&k.client_to_server_iv), v.c2s[1]);
            for (key, iv, cipher) in [(&k.server_to_client_key, &k.server_to_client_iv, v.s2c[2]), (&k.client_to_server_key, &k.client_to_server_iv, v.c2s[2])] {
                let mut data = *b"Velocity 26.4 known answer";
                Cfb8::new(key, iv).encrypt(&mut data);
                assert_eq!(hex(&data), cipher);
                Cfb8::new(key, iv).decrypt(&mut data);
                assert_eq!(&data, b"Velocity 26.4 known answer");
            }
            assert!(k.verify(&unhex(v.digest)));
            let mut bad = unhex(v.digest);
            bad[31] ^= 1;
            assert!(!k.verify(&bad) && !k.verify(&bad[..31]));
        }
    }

    /// Both ends of a real X25519 exchange agree on every key.
    #[test]
    fn exchange_roundtrip() {
        let server = ServerExchange::new().unwrap();
        let (server_pub, salt) = (server.public, server.salt);
        let rng = ring::rand::SystemRandom::new();
        let client = ring::agreement::EphemeralPrivateKey::generate(&ring::agreement::X25519, &rng).unwrap();
        let client_pub = x25519_spki(client.compute_public_key().unwrap().as_ref().try_into().unwrap());
        let peer = ring::agreement::UnparsedPublicKey::new(&ring::agreement::X25519, parse_x25519_spki(&server_pub).unwrap());
        let shared = ring::agreement::agree_ephemeral(client, &peer, |s| s.to_vec()).unwrap();
        let client_keys = SessionKeys::derive(&shared, SERVER_NAME, &server_pub, "Steve", &client_pub, 779, salt, true);
        let server_keys = server.finish("Steve", &client_pub, 779, true).unwrap();
        assert_eq!(client_keys, server_keys);
        assert_eq!(server_keys.server_id.len(), 40);
        assert!(parse_x25519_spki(&[0u8; 44]).is_none() && parse_x25519_spki(&server_pub[..43]).is_none());
    }

    #[test]
    fn java_random_and_base32hex() {
        // new java.util.Random(42).nextInt() and nextBytes(new byte[6])
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(), -1170105035);
        let mut r = JavaRandom::new(42);
        let mut b = [0u8; 6];
        r.next_bytes(&mut b);
        assert_eq!(b, [0x35, 0x9d, 0x41, 0xba, 0xf7, 0x8a]); // -1170105035 = 0xba419d35, low byte first
        assert_eq!(java_array_hash(&[]), 1);
        assert_eq!(java_array_hash(&[0xff, 1]), 31 * (31 - 1) + 1);
        assert_eq!(base32hex(b"fooba"), "CPNMUOJ1");
        assert_eq!(base32hex(b"foobarbaz"), "CPNMUOJ1");
        assert_eq!(base32hex(&[0xff; 5]), "VVVVVVVV");
    }

    #[test]
    fn cfb8_roundtrip_and_known_vector() {
        // Reference from `openssl enc -aes-128-cfb8` with key = IV = 07..07.
        let mut v = *b"0123456789abcdefghijklmnopqrstuv";
        Cfb8::new(&[7u8; 16], &[7u8; 16]).encrypt(&mut v);
        assert_eq!(hex(&v), "eb1a4359a8bc13020870f8ccd26b57543f1d8993d733d0de7b3dff099fdc470c");
        let (key, iv) = ([7u8; 16], [9u8; 16]);
        let mut a = Cfb8::new(&key, &iv);
        let mut b = Cfb8::new(&key, &iv);
        let plain: Vec<u8> = (0..1000u32).map(|i| (i * 31) as u8).collect();
        let mut data = plain.clone();
        a.encrypt(&mut data[..10]);
        a.encrypt(&mut data[10..]);
        assert_ne!(data, plain);
        b.decrypt(&mut data[..333]);
        b.decrypt(&mut data[333..]);
        assert_eq!(data, plain);
    }
}

#[cfg(test)]
mod speed {
    #[test]
    #[ignore]
    fn cfb8_throughput() {
        let mut c = super::Cfb8::new(&[1u8; 16], &[1u8; 16]);
        let mut d = vec![0u8; 64 << 20];
        let t = std::time::Instant::now();
        c.encrypt(&mut d);
        let s = t.elapsed().as_secs_f64();
        println!("CFB8: {:.1} MB/s, {:.1} ns/byte", 64.0 / s, s * 1e9 / (64 << 20) as f64);
    }
}
