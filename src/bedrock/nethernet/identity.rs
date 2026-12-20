//! NetherNet identity assertions (`a=identity` in the SDP).
//!
//! Both sides sign the SHA-256 fingerprints of their DTLS certificates with an ES384 key and put
//! the signature, with a JWT carrying the public key (`cpk`), into the SDP:
//!
//! - the client's key is the one its login token vouches for, so checking that the login names
//!   the same key binds the Xbox Live identity to this WebRTC connection (NetherNet has no
//!   Minecraft-level encryption, so this is what stops a replayed login);
//! - the server's key is long-lived: clients that reached signaling over plain HTTP pin it on
//!   first use and ask the player once. It is kept in `nethernet-key.pem` so a restart does not
//!   make every player confirm the server again.
//!
//! The assertion only depends on the key and the DTLS certificate, which Flint shares between
//! all connections, so it is signed once and reused until its JWT gets old.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use p384::ecdsa::signature::{Signer, Verifier};
use p384::ecdsa::{Signature, SigningKey, VerifyingKey};
use p384::elliptic_curve::sec1::ToEncodedPoint;
use p384::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use p384::{PublicKey, SecretKey};
use parking_lot::Mutex;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a server assertion is reused; its JWT expires an hour after it was made.
const REUSE: Duration = Duration::from_secs(30 * 60);
const LIFETIME_SECS: u64 = 60 * 60;

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The canonical JSON both sides sign: every `a=fingerprint` line of one SDP, in order.
pub fn fingerprints_json(sdp: &str) -> String {
    let mut out = String::from(r#"{"fingerprint":["#);
    let mut first = true;
    for line in sdp.lines() {
        let Some(v) = line.trim_end().strip_prefix("a=fingerprint:") else { continue };
        let Some((alg, digest)) = v.split_once(' ') else { continue };
        if !first {
            out.push(',');
        }
        first = false;
        out.push_str(r#"{"algorithm":"#);
        out.push_str(&serde_json::to_string(alg.trim()).unwrap_or_default());
        out.push_str(r#","digest":"#);
        out.push_str(&serde_json::to_string(digest.trim()).unwrap_or_default());
        out.push('}');
    }
    out.push_str("]}");
    out
}

/// The server's long-lived signing key and its cached assertion.
pub struct ServerKey {
    key: SigningKey,
    /// The public key as an EC JWK (the `cpk` claim) and as base64 DER (the `x5u` header).
    jwk: serde_json::Value,
    spki: String,
    cached: Mutex<Option<(String, String, SystemTime)>>,
}

impl ServerKey {
    /// Load the key from `path`, creating it on first start.
    pub fn load_or_create(path: &Path) -> std::io::Result<Self> {
        let secret = match std::fs::read_to_string(path) {
            Ok(pem) => SecretKey::from_pkcs8_pem(&pem).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {e}", path.display())))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let secret = SecretKey::random(&mut rand_core::OsRng);
                let pem = secret.to_pkcs8_pem(LineEnding::LF).map_err(|e| std::io::Error::other(e.to_string()))?;
                write_private(path, pem.as_bytes())?;
                log::info!("Created {} (the key Bedrock players' games remember this server by)", path.display());
                secret
            }
            Err(e) => return Err(e),
        };
        Ok(Self::new(secret))
    }

    pub fn new(secret: SecretKey) -> Self {
        let public = secret.public_key();
        let point = public.to_encoded_point(false);
        let jwk = serde_json::json!({
            "crv": "P-384",
            "kty": "EC",
            "x": URL_SAFE_NO_PAD.encode(point.x().map(|x| x.as_slice()).unwrap_or_default()),
            "y": URL_SAFE_NO_PAD.encode(point.y().map(|y| y.as_slice()).unwrap_or_default()),
        });
        let spki = public.to_public_key_der().map(|d| STANDARD.encode(d.as_bytes())).unwrap_or_default();
        Self { key: SigningKey::from(&secret), jwk, spki, cached: Mutex::new(None) }
    }

    /// SHA-256 of the public key, as players see it when their game asks to trust the server.
    pub fn fingerprint(&self) -> String {
        use sha2::Digest;
        let der = STANDARD.decode(&self.spki).unwrap_or_default();
        sha2::Sha256::digest(der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
    }

    /// The `a=identity` value for an answer whose DTLS fingerprints are `fingerprints`
    /// (canonical JSON, see [`fingerprints_json`]).
    pub fn assertion(&self, fingerprints: &str) -> String {
        let mut cached = self.cached.lock();
        if let Some((fp, value, at)) = &*cached {
            if fp == fingerprints && at.elapsed().is_ok_and(|e| e < REUSE) {
                return value.clone();
            }
        }
        let iat = now_secs();
        let header = serde_json::json!({ "alg": "ES384", "x5u": self.spki });
        let claims = serde_json::json!({ "cpk": self.jwk, "exp": iat + LIFETIME_SECS, "iat": iat });
        let token = self.sign_compact(header.to_string().as_bytes(), claims.to_string().as_bytes());
        // Detached JWS: the payload (the fingerprints) is left out and rebuilt by the client.
        let h = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES384"}"#);
        let input = format!("{h}.{}", URL_SAFE_NO_PAD.encode(fingerprints));
        let sig: Signature = self.key.sign(input.as_bytes());
        let detached = format!("{h}..{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()));
        let assertion = serde_json::json!({ "fingerprints": detached, "token": token }).to_string();
        let envelope = serde_json::json!({ "assertion": assertion, "idp": { "domain": "self", "protocol": "default" } });
        let value = STANDARD.encode(envelope.to_string());
        *cached = Some((fingerprints.to_string(), value.clone(), SystemTime::now()));
        value
    }

    fn sign_compact(&self, header: &[u8], claims: &[u8]) -> String {
        let input = format!("{}.{}", URL_SAFE_NO_PAD.encode(header), URL_SAFE_NO_PAD.encode(claims));
        let sig: Signature = self.key.sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.write_all(data)
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data)
    }
}

fn b64url(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

/// The `cpk` claim: an EC JWK object, or a base64 DER public key (as in login tokens).
fn parse_cpk(v: &serde_json::Value) -> Option<PublicKey> {
    match v {
        serde_json::Value::String(s) => PublicKey::from_public_key_der(&STANDARD.decode(s).ok()?).ok(),
        serde_json::Value::Object(o) => {
            if o.get("kty")?.as_str()? != "EC" || o.get("crv")?.as_str()? != "P-384" {
                return None;
            }
            let (x, y) = (b64url(o.get("x")?.as_str()?)?, b64url(o.get("y")?.as_str()?)?);
            if x.len() != 48 || y.len() != 48 {
                return None;
            }
            let mut sec1 = Vec::with_capacity(97);
            sec1.push(4);
            sec1.extend_from_slice(&x);
            sec1.extend_from_slice(&y);
            PublicKey::from_sec1_bytes(&sec1).ok()
        }
        _ => None,
    }
}

/// Check the client's `a=identity` (base64 envelope) against its offer's DTLS fingerprints and
/// return the key that signed them. The token's own signature is not checked here: the login
/// that follows is verified as usual and must name this same key.
pub fn verify_client(identity: &str, fingerprints: &str) -> Result<PublicKey, String> {
    let raw = STANDARD.decode(identity.trim()).or_else(|_| STANDARD_NO_PAD.decode(identity.trim().trim_end_matches('='))).map_err(|_| "identity is not base64")?;
    let env: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| "identity is not JSON")?;
    let assertion: serde_json::Value = match &env["assertion"] {
        serde_json::Value::String(s) => serde_json::from_str(s).map_err(|_| "assertion is not JSON")?,
        v @ serde_json::Value::Object(_) => v.clone(),
        _ => return Err("identity without an assertion".into()),
    };
    let token = assertion["token"].as_str().ok_or("assertion without a token")?;
    let mut parts = token.split('.');
    let (_, claims) = (parts.next(), parts.next().and_then(b64url).ok_or("malformed token")?);
    let claims: serde_json::Value = serde_json::from_slice(&claims).map_err(|_| "malformed token claims")?;
    let key = parse_cpk(&claims["cpk"]).ok_or("token without a usable cpk")?;

    let jws = assertion["fingerprints"].as_str().ok_or("assertion without fingerprints")?;
    let mut parts = jws.split('.');
    let (Some(h), Some(""), Some(s), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err("fingerprints are not a detached JWS".into());
    };
    let header: serde_json::Value = serde_json::from_slice(&b64url(h).ok_or("malformed JWS header")?).map_err(|_| "malformed JWS header")?;
    if header["alg"] != "ES384" {
        return Err(format!("unsupported fingerprint signature {}", header["alg"]));
    }
    let sig = Signature::from_slice(&b64url(s).ok_or("malformed JWS signature")?).map_err(|_| "malformed JWS signature")?;
    let input = format!("{h}.{}", URL_SAFE_NO_PAD.encode(fingerprints));
    VerifyingKey::from(&key).verify(input.as_bytes(), &sig).map_err(|_| "fingerprint signature does not verify")?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SDP: &str = "v=0\r\na=fingerprint:sha-256 AA:BB\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\na=fingerprint:sha-256 CC:DD\r\n";

    #[test]
    fn canonical_fingerprints() {
        assert_eq!(fingerprints_json(SDP), r#"{"fingerprint":[{"algorithm":"sha-256","digest":"AA:BB"},{"algorithm":"sha-256","digest":"CC:DD"}]}"#);
    }

    #[test]
    fn server_assertion_verifies_as_client_would() {
        let key = ServerKey::new(SecretKey::random(&mut rand_core::OsRng));
        let fp = fingerprints_json(SDP);
        let a = key.assertion(&fp);
        assert_eq!(a, key.assertion(&fp), "cached");
        let pk = verify_client(&a, &fp).expect("verifies");
        assert_eq!(pk, key.key.verifying_key().into());
        assert!(verify_client(&a, &fingerprints_json("a=fingerprint:sha-256 EE:FF")).is_err());
        // The JWT is self-signed with the cpk key.
        let env: serde_json::Value = serde_json::from_slice(&STANDARD.decode(&a).unwrap()).unwrap();
        let asr: serde_json::Value = serde_json::from_str(env["assertion"].as_str().unwrap()).unwrap();
        let tok = asr["token"].as_str().unwrap();
        let (input, sig) = tok.rsplit_once('.').unwrap();
        let sig = Signature::from_slice(&b64url(sig).unwrap()).unwrap();
        assert!(VerifyingKey::from(&pk).verify(input.as_bytes(), &sig).is_ok());
        assert_eq!(env["idp"]["protocol"], "default");
    }

    #[test]
    fn der_cpk_accepted() {
        let secret = SecretKey::random(&mut rand_core::OsRng);
        let der = STANDARD.encode(secret.public_key().to_public_key_der().unwrap().as_bytes());
        assert_eq!(parse_cpk(&serde_json::Value::String(der)), Some(secret.public_key()));
    }
}
