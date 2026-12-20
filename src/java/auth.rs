//! Java Edition online mode: RSA key exchange, AES-128-CFB8 stream encryption and the
//! Mojang session server check that proves a player owns their account.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray};
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey};
use sha1::{Digest, Sha1};
use uuid::Uuid;

/// The server's RSA key pair, generated at startup like vanilla does.
pub struct ServerKey {
    key: RsaPrivateKey,
    /// X.509 SubjectPublicKeyInfo, as sent in the encryption request.
    pub der: Vec<u8>,
}

impl ServerKey {
    pub fn generate() -> Self {
        let key = RsaPrivateKey::new(&mut rand_core::OsRng, 1024).expect("RSA key generation");
        let der = key.to_public_key().to_public_key_der().expect("DER").as_bytes().to_vec();
        Self { key, der }
    }

    pub fn decrypt(&self, data: &[u8]) -> Option<Vec<u8>> {
        self.key.decrypt(Pkcs1v15Encrypt, data).ok()
    }
}

/// Minecraft's "server hash": SHA-1 of (server id, shared secret, public key), printed as
/// a signed two's-complement big integer in hex.
pub fn server_hash(server_id: &str, secret: &[u8], der: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(server_id.as_bytes());
    h.update(secret);
    h.update(der);
    let mut d: [u8; 20] = h.finalize().into();
    let negative = d[0] & 0x80 != 0;
    if negative {
        // Two's complement negate.
        let mut carry = true;
        for b in d.iter_mut().rev() {
            *b = !*b;
            if carry {
                let (v, c) = b.overflowing_add(1);
                *b = v;
                carry = c;
            }
        }
    }
    let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
    let trimmed = hex.trim_start_matches('0');
    format!("{}{}", if negative { "-" } else { "" }, if trimmed.is_empty() { "0" } else { trimmed })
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

/// AES-128 in CFB-8 mode, the Java Edition stream cipher (key = IV = shared secret).
pub struct Cfb8 {
    aes: Aes128,
    iv: u128,
}

impl Cfb8 {
    pub fn new(secret: &[u8; 16]) -> Self {
        Self { aes: Aes128::new(GenericArray::from_slice(secret)), iv: u128::from_be_bytes(*secret) }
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

    #[test]
    fn minecraft_hex_digests() {
        // Known values from wiki.vg (SHA-1 of the name alone).
        let d = |s: &str| server_hash(s, &[], &[]);
        assert_eq!(d("Notch"), "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
        assert_eq!(d("jeb_"), "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");
        assert_eq!(d("simon"), "88e16a1019277b15d58faf0541e11910eb756f6");
    }

    #[test]
    fn cfb8_roundtrip_and_known_vector() {
        // Reference from `openssl enc -aes-128-cfb8` with key = IV = 07..07.
        let mut v = *b"0123456789abcdefghijklmnopqrstuv";
        Cfb8::new(&[7u8; 16]).encrypt(&mut v);
        let hex: String = v.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "eb1a4359a8bc13020870f8ccd26b57543f1d8993d733d0de7b3dff099fdc470c");
        let key = [7u8; 16];
        let mut a = Cfb8::new(&key);
        let mut b = Cfb8::new(&key);
        let plain: Vec<u8> = (0..1000u32).map(|i| (i * 31) as u8).collect();
        let mut data = plain.clone();
        a.encrypt(&mut data[..10]);
        a.encrypt(&mut data[10..]);
        assert_ne!(data, plain);
        b.decrypt(&mut data[..333]);
        b.decrypt(&mut data[333..]);
        assert_eq!(data, plain);
    }

    #[test]
    fn rsa_key_roundtrip() {
        let k = ServerKey::generate();
        let pk = rsa::RsaPublicKey::from(&k.key);
        let enc = pk.encrypt(&mut rand_core::OsRng, Pkcs1v15Encrypt, b"0123456789abcdef").unwrap();
        assert_eq!(k.decrypt(&enc).unwrap(), b"0123456789abcdef");
        assert_eq!(k.der[0], 0x30);
    }
}

#[cfg(test)]
mod speed {
    #[test]
    #[ignore]
    fn cfb8_throughput() {
        let mut c = super::Cfb8::new(&[1u8; 16]);
        let mut d = vec![0u8; 64 << 20];
        let t = std::time::Instant::now();
        c.encrypt(&mut d);
        let s = t.elapsed().as_secs_f64();
        println!("CFB8: {:.1} MB/s, {:.1} ns/byte", 64.0 / s, s * 1e9 / (64 << 20) as f64);
    }
}
