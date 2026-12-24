//! The server's RSA key, under which clients before 26.4 send the secret they made.

use p384::elliptic_curve::common::getrandom::SysRng;
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey};
use sha1::{Digest, Sha1};
use std::sync::OnceLock;

pub struct RsaKey {
    key: RsaPrivateKey,
    /// The public half as the packet has it (X.509).
    pub public: Vec<u8>,
}

impl RsaKey {
    /// Made when the first of these clients comes, as vanilla's: 1024 bits, for as long as the
    /// server runs.
    pub fn get() -> &'static RsaKey {
        static K: OnceLock<RsaKey> = OnceLock::new();
        K.get_or_init(|| {
            let key = RsaPrivateKey::new(&mut SysRng, 1024).expect("an RSA key");
            let public = key.to_public_key().to_public_key_der().expect("an RSA key").as_bytes().to_vec();
            RsaKey { key, public }
        })
    }

    pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        // (Blinded: how long it takes says nothing of the key.)
        self.key.decrypt_blinded(&mut SysRng, Pkcs1v15Encrypt, sealed).ok()
    }

    /// What the session server is asked about.
    pub fn server_hash(&self, secret: &[u8]) -> String {
        hex(Sha1::new().chain_update(secret).chain_update(&self.public).finalize().into())
    }
}

/// `new BigInteger(digest).toString(16)`: signed, without leading zeros.
fn hex(digest: [u8; 20]) -> String {
    let below = digest[0] & 0x80 != 0;
    let mut n = digest;
    if below {
        let mut carry = true;
        for b in n.iter_mut().rev() {
            (*b, carry) = (!*b).overflowing_add(carry as u8);
        }
    }
    let s: String = n.iter().map(|b| format!("{b:02x}")).collect();
    let s = s.trim_start_matches('0');
    format!("{}{}", if below { "-" } else { "" }, if s.is_empty() { "0" } else { s })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples everybody checks against.
    #[test]
    fn hashes_as_java_does() {
        let of = |s: &str| hex(Sha1::digest(s.as_bytes()).into());
        assert_eq!(of("Notch"), "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
        assert_eq!(of("jeb_"), "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");
        assert_eq!(of("simon"), "88e16a1019277b15d58faf0541e11910eb756f6");
    }

    #[test]
    fn opens_what_clients_seal() {
        let k = RsaKey::get();
        let sealed = k.key.to_public_key().encrypt(&mut SysRng, Pkcs1v15Encrypt, b"sixteen bytes ok").unwrap();
        assert_eq!(k.open(&sealed).unwrap(), b"sixteen bytes ok");
        assert_eq!(k.public.len(), 162);
    }
}
