//! Bedrock Edition online mode: verifying the player's Xbox Live identity from the login
//! request, and the ECDH (P-384) key exchange plus AES-256-CTR encryption with per-batch
//! SHA-256 checksums.
//!
//! Who a player is says the multiplayer token (an OpenID Connect JWT, RS256, issued by
//! Minecraft's authorization service; keys come from its JWKS, found through service
//! discovery). The certificate chain that logins had before it is read for the name and the
//! key of a player without a token, and vouches for nobody: online mode takes the token only.
//!
//! Either way the client data JWT must be signed by the key the identity names.

use crate::net::tune::Device;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use p384::ecdsa::signature::{Signer, Verifier};
use p384::ecdsa::{Signature, SigningKey, VerifyingKey};
use p384::elliptic_curve::Generate;
use p384::pkcs8::{DecodePublicKey, EncodePublicKey};
use p384::{PublicKey, SecretKey};
use parking_lot::RwLock;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const AUDIENCE: &str = "api://auth-minecraft-services/multiplayer";
const AUTH_FALLBACK: &str = "https://authorization.franchise.minecraft-services.net";
/// The claim that ties a split-screen sub-client's login to its primary player.
const PRIMARY_PLAYFAB_ID: &str = "PrimaryPlayFabId";
const DISCOVERY: &str = "https://client.discovery.minecraft-services.net/api/v1.0/discovery/MinecraftPE/builds";

#[derive(Debug)]
pub struct Identity {
    pub name: String,
    pub uuid: Uuid,
    pub xuid: String,
    /// The client's key: signs client data, and is the other half of the key exchange.
    pub key: PublicKey,
    /// True when Xbox Live vouched for this identity.
    pub authenticated: bool,
    /// The player's skin, encoded for PlayerList (None: malformed or missing).
    pub skin: Option<super::skin::SkinData>,
    /// What kind of skin that is, for the log.
    pub skin_note: Option<String>,
    /// DeviceOS from the client data (BuildPlatform on the wire), -1 when unknown.
    pub platform: i32,
    pub device_id: String,
    /// The address its player typed or picked, as the client says it.
    pub came_by: String,
    /// What the client says it runs on (unsigned: for tuning, never for trust).
    pub device: Device,
    /// True when the identity is signed by Minecraft's services (a multiplayer token that
    /// verified), with or without an Xbox Live account.
    pub verified: bool,
    /// The account's PlayFab id (the token's `mid` claim), empty when the login has none.
    pub playfab_id: String,
    /// Split screen: the PlayFab id of the primary player a sub-client says it plays under
    /// (the `PrimaryPlayFabId` claim of its login request, signed like the rest of it).
    pub primary_playfab_id: Option<String>,
}

impl Identity {
    /// Split screen, online mode: is this sub-client's login signed and made out to the
    /// connection's primary player? Since 1.26.60 a sub-client's request names its primary;
    /// without that check a login recorded elsewhere could be replayed on someone else's
    /// connection, because sub-clients do no key exchange of their own. Mojang's server
    /// refuses the others with `SubClientLoginNotBound`.
    pub fn bound_to(&self, primary_playfab_id: &str) -> bool {
        self.verified && !primary_playfab_id.is_empty() && self.primary_playfab_id.as_deref() == Some(primary_playfab_id)
    }
}

struct Jwt<'a> {
    signed: &'a str,
    header: serde_json::Value,
    claims: serde_json::Value,
    sig: Vec<u8>,
}

fn b64url(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

fn parse_jwt(t: &str) -> Option<Jwt<'_>> {
    let mut it = t.rsplitn(2, '.');
    let sig = b64url(it.next()?)?;
    let signed = it.next()?;
    let (h, c) = signed.split_once('.')?;
    Some(Jwt { signed, header: serde_json::from_slice(&b64url(h)?).ok()?, claims: serde_json::from_slice(&b64url(c)?).ok()?, sig })
}

fn parse_key(b64: &str) -> Option<PublicKey> {
    PublicKey::from_public_key_der(&STANDARD.decode(b64).ok()?).ok()
}

fn verify_es384(j: &Jwt, key: &PublicKey) -> bool {
    let Ok(sig) = Signature::from_slice(&j.sig) else { return false };
    VerifyingKey::from(key).verify(j.signed.as_bytes(), &sig).is_ok()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn time_ok(claims: &serde_json::Value) -> bool {
    let t = now();
    let exp = claims["exp"].as_i64().unwrap_or(i64::MAX);
    let nbf = claims["nbf"].as_i64().unwrap_or(0);
    t <= exp.saturating_add(60) && t + 60 >= nbf
}

/// UUID vanilla derives from an XUID ("pocket-auth-1-xuid:" + xuid, MD5, version 3).
pub fn uuid_from_xuid(xuid: &str) -> Uuid {
    let d = md5_digest(format!("pocket-auth-1-xuid:{xuid}").as_bytes());
    let mut b = d;
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

fn md5_digest(data: &[u8]) -> [u8; 16] {
    // uuid's v3 does MD5 with a namespace prefix; reproduce plain MD5 via the java helper.
    crate::java::packets::md5(data)
}

// ---------------------------------------------------------------- OIDC keys

/// An RSA public key: its modulus and exponent.
type RsaKey = RsaPublicKeyComponents<Vec<u8>>;

/// From the big-endian numbers of a JWK (`ring` takes them without zeros in front).
fn rsa_key(n: Vec<u8>, e: Vec<u8>) -> RsaKey {
    let bare = |b: Vec<u8>| b.into_iter().skip_while(|&b| b == 0).collect();
    RsaPublicKeyComponents { n: bare(n), e: bare(e) }
}

/// Signing keys of Minecraft's authorization service, cached and refreshed.
pub struct OidcKeys {
    version: String,
    state: RwLock<Option<(String, HashMap<String, RsaKey>, Instant)>>,
    last_try: RwLock<Option<Instant>>,
}

impl OidcKeys {
    pub fn new(version: &str) -> Self {
        Self { version: version.to_string(), state: RwLock::new(None), last_try: RwLock::new(None) }
    }

    /// Fetch (blocking) discovery -> issuer -> OpenID configuration -> JWKS.
    fn fetch(&self) -> Result<(String, HashMap<String, RsaKey>), String> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
        let get = |url: &str| -> Result<serde_json::Value, String> {
            let body = agent.get(url).header("Accept", "application/json").call().map_err(|e| format!("{url}: {e}"))?.body_mut().read_to_string().map_err(|e| e.to_string())?;
            serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))
        };
        // Same lookup order as other servers: discovery, then the known service address.
        let base = match get(&format!("{DISCOVERY}/{}", self.version)) {
            Ok(d) => {
                let env = &d["result"]["serviceEnvironments"]["auth"]["prod"];
                env["issuer"].as_str().or(env["serviceUri"].as_str()).unwrap_or(AUTH_FALLBACK).trim_end_matches('/').to_string()
            }
            Err(e) => {
                log::debug!("service discovery failed ({e}); using {AUTH_FALLBACK}");
                AUTH_FALLBACK.to_string()
            }
        };
        let (issuer, jwks_uri) = match get(&format!("{base}/.well-known/openid-configuration")) {
            Ok(conf) => (
                conf["issuer"].as_str().unwrap_or(&base).to_string(),
                conf["jwks_uri"].as_str().map(str::to_string).unwrap_or_else(|| format!("{base}/.well-known/keys")),
            ),
            Err(_) => (base.clone(), format!("{base}/.well-known/keys")),
        };
        let jwks = get(&jwks_uri)?;
        let mut keys = HashMap::new();
        for k in jwks["keys"].as_array().into_iter().flatten() {
            if k["kty"] != "RSA" || k["use"].as_str().is_some_and(|u| u != "sig") {
                continue;
            }
            let (Some(kid), Some(n), Some(e)) = (k["kid"].as_str(), k["n"].as_str().and_then(b64url), k["e"].as_str().and_then(b64url)) else { continue };
            keys.insert(kid.to_string(), rsa_key(n, e));
        }
        if keys.is_empty() {
            return Err("JWKS has no RSA keys".into());
        }
        Ok((issuer, keys))
    }

    /// Refresh if never loaded, older than 30 minutes, or missing `kid` (at most once a
    /// minute). Blocking: call from a blocking task.
    pub fn ensure(&self, kid: Option<&str>) {
        let stale = match &*self.state.read() {
            None => true,
            Some((_, keys, at)) => at.elapsed() > Duration::from_secs(1800) || kid.is_some_and(|k| !keys.contains_key(k)),
        };
        if !stale || self.last_try.read().is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        *self.last_try.write() = Some(Instant::now());
        match self.fetch() {
            Ok((iss, keys)) => {
                log::info!("Loaded {} Xbox Live signing key(s) from {iss}", keys.len());
                *self.state.write() = Some((iss, keys, Instant::now()));
            }
            Err(e) => log::warn!("could not load Xbox Live signing keys: {e}"),
        }
    }

    fn verify(&self, j: &Jwt) -> Result<(), String> {
        if j.header["alg"] != "RS256" {
            return Err(format!("unsupported token algorithm {}", j.header["alg"]));
        }
        let st = self.state.read();
        let (issuer, keys, _) = st.as_ref().ok_or("Xbox Live signing keys are not available")?;
        let kid = j.header["kid"].as_str().unwrap_or("");
        let key = keys.get(kid).ok_or("token signed by an unknown key")?;
        key.verify(&RSA_PKCS1_2048_8192_SHA256, j.signed.as_bytes(), &j.sig).map_err(|_| "token signature does not verify")?;
        if j.claims["iss"].as_str().map(|s| s.trim_end_matches('/')) != Some(issuer.trim_end_matches('/')) {
            return Err("token from the wrong issuer".into());
        }
        let aud_ok = match &j.claims["aud"] {
            serde_json::Value::String(s) => s == AUDIENCE,
            serde_json::Value::Array(a) => a.iter().any(|v| v == AUDIENCE),
            _ => false,
        };
        if !aud_ok {
            return Err("token for another audience".into());
        }
        if !time_ok(&j.claims) {
            return Err("token expired".into());
        }
        Ok(())
    }
}

/// Key id of the multiplayer token in a login request, to pre-fetch keys.
pub fn token_kid(req: &[u8]) -> Option<String> {
    let (outer, _) = split_request(req)?;
    let tok = outer["Token"].as_str().filter(|t| !t.is_empty())?;
    parse_jwt(tok)?.header["kid"].as_str().map(str::to_string)
}

fn split_request(req: &[u8]) -> Option<(serde_json::Value, String)> {
    let mut r = crate::net::buf::Reader::new(req);
    let n = r.i32_le().ok()? as usize;
    let outer = serde_json::from_slice(r.take(n).ok()?).ok()?;
    let n = r.i32_le().ok()? as usize;
    let raw = String::from_utf8(r.take(n).ok()?.to_vec()).ok()?;
    Some((outer, raw))
}

/// Verify a login request. `keys` = None skips token signature checks (offline mode).
pub fn verify_login(req: &[u8], keys: Option<&OidcKeys>) -> Result<Identity, String> {
    read_login(req, keys.map_or(Voucher::Nobody, Voucher::Services)).map(|(id, _)| id)
}

/// Why a login through a proxy does not count.
#[derive(Debug, PartialEq)]
pub enum Unproven {
    /// The proxy does not say where the player is (`use_login_extras` in WaterdogPE's settings).
    NoExtras,
    NotSignedIn,
    Broken(String),
}

/// Who a proxy says a player is, and where they are. WaterdogPE has checked the login that the player's game sent
/// and writes another, signed with a key of its own for this player. That anybody can do, so whoever calls this
/// knows that it is the proxy (net/proxy.rs).
///
/// Who it is stands in the token. What the proxy adds to the client's own words (`Waterdog_*`) says the rest;
/// it overwrites what a client says there itself. `online`: only who is signed in to Xbox Live.
pub fn verify_by_proxy(req: &[u8], online: bool) -> Result<(Identity, std::net::IpAddr), Unproven> {
    let (mut id, said) = read_login(req, Voucher::Itself).map_err(Unproven::Broken)?;
    let address = said["Waterdog_IP"].as_str().ok_or(Unproven::NoExtras)?;
    let address = address.split('%').next().and_then(|a| a.parse::<std::net::IpAddr>().ok()).ok_or_else(|| Unproven::Broken("the proxy names no address of the player".into()))?;
    if online {
        if id.xuid.is_empty() || said["Waterdog_Auth"] != true {
            return Err(Unproven::NotSignedIn);
        }
        (id.authenticated, id.verified) = (true, true);
    } else if id.xuid.is_empty() {
        // (WaterdogPE has one UUID for all who are not signed in.)
        id.uuid = uuid_from_xuid(&format!("offline:{}", id.name.to_lowercase()));
    }
    Ok((id, address.to_canonical()))
}

/// Who says that a token is true.
enum Voucher<'a> {
    Nobody,
    /// Minecraft's services.
    Services(&'a OidcKeys),
    /// The key it names.
    Itself,
}

/// Who a login request is from, and what the client says besides.
fn read_login(req: &[u8], voucher: Voucher) -> Result<(Identity, serde_json::Value), String> {
    let (outer, raw) = split_request(req).ok_or("malformed login request")?;
    let chain: Vec<String> = match &outer["Certificate"] {
        serde_json::Value::String(s) => serde_json::from_str::<serde_json::Value>(s).ok().and_then(|c| c["chain"].as_array().cloned()),
        _ => outer["chain"].as_array().cloned(),
    }
    .unwrap_or_default()
    .iter()
    .filter_map(|v| v.as_str().map(str::to_string))
    .collect();

    let token = outer["Token"].as_str().filter(|t| !t.is_empty());
    let mut id = if let Some(tok) = token {
        let j = parse_jwt(tok).ok_or("malformed multiplayer token")?;
        let mut authenticated = false;
        let c = &j.claims;
        let key = c["cpk"].as_str().and_then(parse_key).ok_or("token without a client key")?;
        match voucher {
            Voucher::Nobody => {}
            Voucher::Services(k) => {
                k.verify(&j)?;
                authenticated = c["xid"].as_str().is_some_and(|x| !x.is_empty());
            }
            Voucher::Itself if j.header["alg"] == "ES384" && verify_es384(&j, &key) && time_ok(c) => {}
            Voucher::Itself => return Err("the login is none of the proxy's own".into()),
        }
        let verified = matches!(voucher, Voucher::Services(_));
        let xuid = c["xid"].as_str().unwrap_or("").to_string();
        let uuid = c["leguuid"].as_str().and_then(|u| Uuid::parse_str(u).ok()).unwrap_or_else(|| if xuid.is_empty() { Uuid::new_v4() } else { uuid_from_xuid(&xuid) });
        Identity {
            name: c["xname"].as_str().unwrap_or("").to_string(),
            uuid,
            xuid,
            key,
            authenticated,
            skin: None,
            skin_note: None,
            platform: -1,
            device_id: String::new(),
            came_by: String::new(),
            verified,
            playfab_id: c["mid"].as_str().unwrap_or("").to_string(),
            primary_playfab_id: c[PRIMARY_PLAYFAB_ID].as_str().map(str::to_string),
            device: Device::unknown(),
        }
    } else if matches!(voucher, Voucher::Itself) {
        return Err("login without a token".into());
    } else {
        legacy_chain(&chain)?
    };

    // Client data must be signed by the identity's key.
    let cd = parse_jwt(&raw).ok_or("malformed client data")?;
    if !matches!(voucher, Voucher::Nobody) && !verify_es384(&cd, &id.key) {
        return Err("client data is not signed by the player's key".into());
    }
    if id.name.is_empty() {
        id.name = cd.claims["ThirdPartyName"].as_str().unwrap_or("").to_string();
    }
    // The client data is signed by the identity's key (checked above), so a claim in it is
    // as good as one in the token.
    if id.primary_playfab_id.is_none() {
        id.primary_playfab_id = cd.claims[PRIMARY_PLAYFAB_ID].as_str().map(str::to_string);
    }
    let skin = super::skin::Skin::from_client_data(&cd.claims);
    id.skin_note = skin.as_ref().map(|s| s.describe());
    id.skin = skin.and_then(|s| s.encoded());
    if id.skin.is_none() {
        id.skin_note = None;
    }
    id.platform = cd.claims["DeviceOS"].as_i64().filter(|v| (-1..=64).contains(v)).unwrap_or(-1) as i32;
    id.device_id = cd.claims["DeviceId"].as_str().unwrap_or("").chars().take(64).collect();
    id.came_by = cd.claims["ServerAddress"].as_str().unwrap_or("").chars().take(300).collect();
    id.device = device_of(&cd.claims, id.platform);
    id.name = id.name.chars().filter(|c| !c.is_control()).take(32).collect();
    if id.name.is_empty() {
        return Err("login without a name".into());
    }
    Ok((id, cd.claims))
}

/// The device details in the client data. Missing or out-of-range values count as not said.
fn device_of(c: &serde_json::Value, os: i32) -> Device {
    let int = |key: &str, lo: i64, hi: i64, none: i32| c[key].as_i64().filter(|v| (lo..=hi).contains(v)).map_or(none, |v| v as i32);
    let text = |key: &str| c[key].as_str().unwrap_or("").chars().filter(|ch| !ch.is_control()).take(64).collect::<String>();
    Device {
        java: false,
        os,
        model: text("DeviceModel"),
        memory_tier: int("MemoryTier", 0, 4, -1),
        max_view: int("MaxViewDistance", 1, 128, 0),
        ui_profile: int("UIProfile", 0, 2, -1),
        graphics_mode: int("GraphicsMode", 0, 16, -1),
        platform_type: int("PlatformType", 0, 16, -1),
        input_mode: int("CurrentInputMode", 0, 16, -1),
        game_version: text("GameVersion"),
        language: crate::vanilla::languages::named(&text("LanguageCode")),
    }
}

/// The identity in a certificate chain: whatever the client says of itself. Only that each
/// link is signed by the key the one before names is checked, so it is never `authenticated`
/// or `verified`.
fn legacy_chain(chain: &[String]) -> Result<Identity, String> {
    // (Mojang's have three links, a client's own one.)
    if chain.len() > 3 {
        return Err("login chain too long".into());
    }
    let first = chain.first().and_then(|t| parse_jwt(t)).ok_or("empty login chain")?;
    let mut key = first.header["x5u"].as_str().and_then(parse_key).ok_or("chain without x5u")?;
    let mut last = None;
    for t in chain {
        let j = parse_jwt(t).ok_or("malformed chain token")?;
        if !verify_es384(&j, &key) || !time_ok(&j.claims) {
            return Err("login chain does not verify".into());
        }
        if let Some(k) = j.claims["identityPublicKey"].as_str() {
            key = parse_key(k).ok_or("bad identityPublicKey")?;
        }
        last = Some(j.claims);
    }
    let c = last.ok_or("empty login chain")?;
    let x = &c["extraData"];
    let xuid = x["XUID"].as_str().unwrap_or("").to_string();
    let uuid = x["identity"].as_str().and_then(|u| Uuid::parse_str(u).ok()).unwrap_or_else(Uuid::new_v4);
    Ok(Identity {
        name: x["displayName"].as_str().unwrap_or("").to_string(),
        uuid,
        authenticated: false,
        xuid,
        key,
        skin: None,
        skin_note: None,
        platform: -1,
        device_id: String::new(),
        came_by: String::new(),
        verified: false,
        playfab_id: String::new(),
        primary_playfab_id: None,
        device: Device::unknown(),
    })
}

// ---------------------------------------------------------------- encryption

/// Server side of the handshake: returns the ServerToClientHandshake JWT and the key.
pub fn server_handshake(client: &PublicKey) -> (String, [u8; 32]) {
    let secret = SecretKey::generate();
    let shared = p384::ecdh::diffie_hellman(secret.to_nonzero_scalar(), client.as_affine());
    let salt: [u8; 16] = rand::random_bytes();
    let mut h = Sha256::new();
    h.update(salt);
    h.update(shared.raw_secret_bytes());
    let key: [u8; 32] = h.finalize().into();

    let der = secret.public_key().to_public_key_der().expect("DER");
    let header = serde_json::json!({ "alg": "ES384", "x5u": STANDARD.encode(der.as_bytes()) });
    let claims = serde_json::json!({ "salt": STANDARD_NO_PAD.encode(salt) });
    let signed = format!("{}.{}", URL_SAFE_NO_PAD.encode(header.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
    let sig: Signature = SigningKey::from(&secret).sign(signed.as_bytes());
    (format!("{signed}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes())), key)
}

mod rand {
    pub fn random_bytes<const N: usize>() -> [u8; N] {
        let mut b = [0u8; N];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
        b
    }
}

type Aes256Ctr = ctr::Ctr128BE<aes::Aes256>;

/// One direction of an encrypted Bedrock stream.
pub struct BatchCipher {
    ctr: Aes256Ctr,
    key: [u8; 32],
    counter: u64,
}

impl BatchCipher {
    pub fn new(key: &[u8; 32]) -> Self {
        use aes::cipher::KeyIvInit;
        let mut iv = [0u8; 16];
        iv[..12].copy_from_slice(&key[..12]);
        iv[15] = 2;
        Self { ctr: Aes256Ctr::new(key.into(), &iv.into()), key: *key, counter: 0 }
    }

    /// Where the stream stands: the key, how many bytes of key stream were used and how
    /// many batches were counted. A live update carries this to the next server process.
    pub fn state(&self) -> ([u8; 32], u64, u64) {
        use aes::cipher::StreamCipherSeek;
        (self.key, self.ctr.current_pos::<u64>(), self.counter)
    }

    /// A cipher that carries on from `state`.
    pub fn resume(key: &[u8; 32], pos: u64, counter: u64) -> Self {
        use aes::cipher::StreamCipherSeek;
        let mut c = Self::new(key);
        c.ctr.seek(pos);
        c.counter = counter;
        c
    }

    fn checksum(&mut self, data: &[u8]) -> [u8; 8] {
        let mut h = Sha256::new();
        h.update(self.counter.to_le_bytes());
        h.update(data);
        h.update(self.key);
        self.counter += 1;
        h.finalize()[..8].try_into().unwrap()
    }

    /// `batch` = 0xFE + payload: append the checksum and encrypt everything after 0xFE.
    pub fn seal(&mut self, batch: &mut Vec<u8>) {
        use aes::cipher::StreamCipher;
        let sum = self.checksum(&batch[1..]);
        batch.extend_from_slice(&sum);
        self.ctr.apply_keystream(&mut batch[1..]);
    }

    /// Decrypt a received payload (after 0xFE) in place; returns the length without the
    /// checksum, or None if the checksum is wrong.
    pub fn open(&mut self, body: &mut [u8]) -> Option<usize> {
        use aes::cipher::StreamCipher;
        if body.len() < 8 {
            return None;
        }
        self.ctr.apply_keystream(body);
        let n = body.len() - 8;
        let sum = self.checksum(&body[..n]);
        (sum[..] == body[n..]).then_some(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_details_come_from_the_client_data() {
        let c = serde_json::json!({"DeviceModel": "iPhone18,3", "MemoryTier": 3, "MaxViewDistance": 20, "UIProfile": 1, "GraphicsMode": 2, "PlatformType": 1, "CurrentInputMode": 2, "GameVersion": "1.26.71"});
        let d = device_of(&c, 2);
        assert_eq!((d.os, d.model.as_str(), d.memory_tier, d.max_view, d.ui_profile, d.game_version.as_str()), (2, "iPhone18,3", 3, 20, 1, "1.26.71"));
        assert_eq!(d.class(), crate::net::tune::Class::High);
        // Nothing said, or nonsense: unknown, not zero.
        let d = device_of(&serde_json::json!({"MemoryTier": 99, "MaxViewDistance": -4, "DeviceModel": 7}), -1);
        assert_eq!((d.memory_tier, d.max_view, d.ui_profile, d.model.as_str()), (-1, 0, -1, ""));
    }

    #[test]
    fn cipher_state_carries_on() {
        let key = [7u8; 32];
        let (mut seal, mut open) = (BatchCipher::new(&key), BatchCipher::new(&key));
        for n in [5usize, 40, 1000] {
            let mut b = vec![0xfe; n];
            seal.seal(&mut b);
            assert_eq!(open.open(&mut b[1..]), Some(n - 1));
        }
        // Both ends move to "another process" in the middle of the stream.
        let (k, pos, count) = seal.state();
        let mut seal = BatchCipher::resume(&k, pos, count);
        let (k, pos, count) = open.state();
        let mut open = BatchCipher::resume(&k, pos, count);
        for n in [3usize, 77, 4096] {
            let mut b: Vec<u8> = (0..n).map(|i| if i == 0 { 0xfe } else { i as u8 }).collect();
            let plain = b.clone();
            seal.seal(&mut b);
            assert_eq!(open.open(&mut b[1..]), Some(n - 1));
            assert_eq!(b[1..n], plain[1..]);
        }
    }

    #[test]
    fn handshake_and_batches() {
        // Client side of the exchange, as a real client would do it.
        let client = SecretKey::generate();
        let (jwt, server_key) = server_handshake(&client.public_key());
        let j = parse_jwt(&jwt).unwrap();
        let spk = parse_key(j.header["x5u"].as_str().unwrap()).unwrap();
        assert!(verify_es384(&j, &spk));
        let salt = STANDARD_NO_PAD.decode(j.claims["salt"].as_str().unwrap()).unwrap();
        let shared = p384::ecdh::diffie_hellman(client.to_nonzero_scalar(), spk.as_affine());
        let mut h = Sha256::new();
        h.update(&salt);
        h.update(shared.raw_secret_bytes());
        let client_key: [u8; 32] = h.finalize().into();
        assert_eq!(client_key, server_key);

        let (mut tx, mut rx) = (BatchCipher::new(&server_key), BatchCipher::new(&client_key));
        for msg in [&b"hello"[..], &[0u8; 3000][..], b"x"] {
            let mut b = vec![0xfe];
            b.extend_from_slice(msg);
            tx.seal(&mut b);
            let n = rx.open(&mut b[1..]).unwrap();
            assert_eq!(&b[1..1 + n], msg);
        }
        let mut bad = vec![0xfe, 1, 2, 3];
        tx.seal(&mut bad);
        bad[2] ^= 1;
        assert!(rx.open(&mut bad[1..]).is_none());
    }

    #[test]
    fn xuid_uuid() {
        // Derived the same way as vanilla/gophertunnel: v3-style MD5 over the prefix.
        let u = uuid_from_xuid("2535428000000000");
        assert_eq!(u.to_string(), "044270ca-b103-37ab-b0a2-5fb3cf141c5b"); // python hashlib reference
    }

    #[test]
    fn certificate_chain_vouches_for_nobody() {
        let k = SecretKey::generate();
        let der = STANDARD.encode(k.public_key().to_public_key_der().unwrap().as_bytes());
        let sign = |claims: serde_json::Value| {
            let h = serde_json::json!({ "alg": "ES384", "x5u": der });
            let s = format!("{}.{}", URL_SAFE_NO_PAD.encode(h.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
            let sig: Signature = SigningKey::from(&k).sign(s.as_bytes());
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
        };
        let link = sign(serde_json::json!({ "identityPublicKey": der }));
        let cd = sign(serde_json::json!({ "ThirdPartyName": "Steve", "PrimaryPlayFabId": "HOST1111" }));
        for (links, xuid) in [(0, ""), (0, "2535428000000000"), (2, "2535428000000000")] {
            let mut chain = vec![link.clone(); links];
            chain.push(sign(serde_json::json!({ "identityPublicKey": der, "extraData": { "displayName": "Steve", "identity": "00000000-0000-3000-8000-000000000001", "XUID": xuid } })));
            let outer = serde_json::json!({ "chain": chain }).to_string();
            let mut req = Vec::new();
            req.extend_from_slice(&(outer.len() as i32).to_le_bytes());
            req.extend_from_slice(outer.as_bytes());
            req.extend_from_slice(&(cd.len() as i32).to_le_bytes());
            req.extend_from_slice(cd.as_bytes());
            let id = verify_login(&req, Some(&OidcKeys::new("1.26.70"))).unwrap();
            assert_eq!(id.name, "Steve");
            assert!(!id.authenticated && !id.verified && !id.bound_to("HOST1111"));
        }
    }

    fn request(token: &str, client_data: &str) -> Vec<u8> {
        let outer = serde_json::json!({ "AuthenticationType": 0, "Certificate": "{\"chain\":[]}", "Token": token }).to_string();
        let mut req = Vec::new();
        req.extend_from_slice(&(outer.len() as i32).to_le_bytes());
        req.extend_from_slice(outer.as_bytes());
        req.extend_from_slice(&(client_data.len() as i32).to_le_bytes());
        req.extend_from_slice(client_data.as_bytes());
        req
    }

    /// A key as Minecraft's authorization service has them, and its public half as Flint keeps it.
    fn service_key() -> (rsa::PrivateKey, RsaKey) {
        use p384::elliptic_curve::common::getrandom::SysRng;
        use rsa::traits::PublicKeyParts;
        let key = rsa::PrivateKey::new(&mut SysRng, 2048).unwrap();
        // With zeros in front, which a key service may leave there.
        let public = rsa_key([&[0], &key.n_bytes()[..]].concat(), [&[0], &key.e_bytes()[..]].concat());
        (key, public)
    }

    fn rs256(key: &rsa::PrivateKey, said: &str) -> Vec<u8> {
        use rsa::sha2::Digest as _;
        key.sign(rsa::Pkcs1v15Sign::new::<rsa::sha2::Sha256>(), &rsa::sha2::Sha256::digest(said)).unwrap()
    }

    #[test]
    fn multiplayer_token_rs256() {
        let issuer = "https://authorization.example/";
        let (service, public) = service_key();
        let keys = OidcKeys::new("1.26.70");
        *keys.state.write() = Some((issuer.into(), HashMap::from([("k1".to_string(), public)]), Instant::now()));

        let player = SecretKey::generate();
        let cpk = STANDARD.encode(player.public_key().to_public_key_der().unwrap().as_bytes());
        let token = |aud: &str, kid: &str| {
            let h = serde_json::json!({ "alg": "RS256", "kid": kid, "typ": "JWT" });
            let c = serde_json::json!({ "iss": issuer, "aud": aud, "exp": now() + 3600, "nbf": now() - 10,
                "xid": "2535428000000000", "xname": "Alex", "cpk": cpk, "ipt": "PlayFab", "mid": "AAAA1111" });
            let s = format!("{}.{}", URL_SAFE_NO_PAD.encode(h.to_string()), URL_SAFE_NO_PAD.encode(c.to_string()));
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(rs256(&service, &s)))
        };
        let cd = {
            let h = serde_json::json!({ "alg": "ES384", "x5u": cpk });
            let s = format!("{}.{}", URL_SAFE_NO_PAD.encode(h.to_string()), URL_SAFE_NO_PAD.encode(serde_json::json!({ "ThirdPartyName": "Alex" }).to_string()));
            let sig: Signature = SigningKey::from(&player).sign(s.as_bytes());
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
        };
        let id = verify_login(&request(&token(AUDIENCE, "k1"), &cd), Some(&keys)).unwrap();
        assert!(id.authenticated && id.verified);
        assert_eq!((id.name.as_str(), id.xuid.as_str()), ("Alex", "2535428000000000"));
        // A primary login names no primary of its own: replayed as a sub-client login on
        // someone else's connection it is not bound to that connection.
        assert_eq!((id.playfab_id.as_str(), id.primary_playfab_id.as_deref()), ("AAAA1111", None));
        assert!(!id.bound_to("AAAA1111") && !id.bound_to(""));
        assert_eq!(id.uuid, uuid_from_xuid("2535428000000000"));
        assert!(verify_login(&request(&token("api://other", "k1"), &cd), Some(&keys)).is_err());
        assert!(verify_login(&request(&token(AUDIENCE, "k2"), &cd), Some(&keys)).is_err());
        // Client data signed by someone else.
        let other = SecretKey::generate();
        let forged = {
            let s = cd.rsplit_once('.').unwrap().0.to_string();
            let sig: Signature = SigningKey::from(&other).sign(s.as_bytes());
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
        };
        assert!(verify_login(&request(&token(AUDIENCE, "k1"), &forged), Some(&keys)).is_err());
    }

    /// WaterdogPE signs a player's login anew, with a key of its own (its `HandshakeUtils`).
    #[test]
    fn a_proxy_says_who_a_player_is() {
        let (own, other) = (SecretKey::generate(), SecretKey::generate());
        let cpk = STANDARD.encode(own.public_key().to_public_key_der().unwrap().as_bytes());
        let sign = |claims: serde_json::Value, key: &SecretKey| {
            let h = serde_json::json!({ "alg": "ES384", "x5u": cpk });
            let s = format!("{}.{}", URL_SAFE_NO_PAD.encode(h.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
            let sig: Signature = SigningKey::from(key).sign(s.as_bytes());
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
        };
        let token = |xuid: &str, name: &str| serde_json::json!({ "cpk": cpk, "leguuid": uuid_from_xuid(xuid).to_string(), "iat": now(), "exp": now() + 86400, "xname": name, "mid": "AAAA1111", "iss": "self", "aud": AUDIENCE, "xid": xuid });
        let extras = |auth: bool| {
            let mut c = serde_json::json!({ "ThirdPartyName": "Somebody", "Waterdog_XUID": "1", "Waterdog_IP": "203.0.113.9" });
            if auth {
                c["Waterdog_Auth"] = true.into();
            }
            c
        };
        let login = |t: &serde_json::Value, c: &serde_json::Value| request(&sign(t.clone(), &own), &sign(c.clone(), &own));
        let alex = token("2535428000000000", "Alex");
        let (id, address) = verify_by_proxy(&login(&alex, &extras(true)), true).unwrap();
        assert!(id.authenticated && id.verified && address == std::net::IpAddr::from([203, 0, 113, 9]));
        // The same player as without the proxy, by the token and not by what stands beside it.
        assert_eq!((id.name.as_str(), id.xuid.as_str(), id.uuid), ("Alex", "2535428000000000", uuid_from_xuid("2535428000000000")));
        let why = |req: &[u8], online| verify_by_proxy(req, online).map(|(id, _)| id.name).unwrap_err();
        assert_eq!(why(&login(&alex, &extras(false)), true), Unproven::NotSignedIn);
        assert_eq!(why(&login(&token("", "Alex"), &extras(true)), true), Unproven::NotSignedIn);
        assert_eq!(why(&login(&alex, &serde_json::json!({ "Waterdog_Auth": true })), true), Unproven::NoExtras);
        let broken = |req: &[u8]| matches!(why(req, false), Unproven::Broken(_));
        assert!(broken(&request(&sign(alex.clone(), &other), &sign(extras(true), &own))));
        assert!(broken(&request(&sign(alex.clone(), &own), &sign(extras(true), &other))));
        assert!(broken(&login(&serde_json::json!({ "cpk": cpk, "xname": "Alex", "xid": "1", "exp": now() - 3600 }), &extras(true))));
        // Such a login is worth nothing to a server without a proxy.
        assert!(verify_login(&login(&alex, &extras(true)), Some(&OidcKeys::new("1.26.70"))).is_err());
        // Offline: everybody is somebody else, and the same one again.
        let who = |name: &str| verify_by_proxy(&login(&token("", name), &extras(false)), false).map(|(id, _)| (id.uuid, id.authenticated)).unwrap();
        assert!(who("Alex") == who("alex") && who("Alex") != who("Steve") && !who("Alex").1);
    }

    /// Split screen in online mode: a sub-client's login must be signed and name the
    /// connection's primary player, in the token or in the signed client data.
    #[test]
    fn sub_client_binding() {
        let issuer = "https://authorization.example/";
        let (service, public) = service_key();
        let keys = OidcKeys::new("1.26.70");
        *keys.state.write() = Some((issuer.into(), HashMap::from([("k1".to_string(), public)]), Instant::now()));
        let player = SecretKey::generate();
        let cpk = STANDARD.encode(player.public_key().to_public_key_der().unwrap().as_bytes());
        let token = |extra: serde_json::Value| {
            let h = serde_json::json!({ "alg": "RS256", "kid": "k1", "typ": "JWT" });
            let mut c = serde_json::json!({ "iss": issuer, "aud": AUDIENCE, "exp": now() + 3600, "nbf": now() - 10, "cpk": cpk, "ipt": "PlayFab", "mid": "GUEST2222" });
            c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            let s = format!("{}.{}", URL_SAFE_NO_PAD.encode(h.to_string()), URL_SAFE_NO_PAD.encode(c.to_string()));
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(rs256(&service, &s)))
        };
        let client_data = |claims: serde_json::Value, signer: &SecretKey| {
            let h = serde_json::json!({ "alg": "ES384", "x5u": cpk });
            let s = format!("{}.{}", URL_SAFE_NO_PAD.encode(h.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
            let sig: Signature = SigningKey::from(signer).sign(s.as_bytes());
            format!("{s}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
        };
        // A guest on the second controller: no Xbox Live account, the claim in the token.
        let guest = verify_login(&request(&token(serde_json::json!({ "PrimaryPlayFabId": "HOST1111" })), &client_data(serde_json::json!({ "ThirdPartyName": "Guest" }), &player)), Some(&keys)).unwrap();
        assert!(guest.verified && !guest.authenticated && guest.xuid.is_empty());
        assert!(guest.bound_to("HOST1111"));
        assert!(!guest.bound_to("OTHER3333"), "a login made out to another primary is refused");
        assert!(!guest.bound_to(""), "a primary without a PlayFab id binds nobody");
        // The claim in the signed client data counts as well.
        let in_data = verify_login(&request(&token(serde_json::json!({ "xid": "2535428000000001", "xname": "Kid" })), &client_data(serde_json::json!({ "PrimaryPlayFabId": "HOST1111" }), &player)), Some(&keys)).unwrap();
        assert!(in_data.authenticated && in_data.bound_to("HOST1111"));
        // Client data signed by another key does not verify at all.
        let other = SecretKey::generate();
        assert!(verify_login(&request(&token(serde_json::json!({})), &client_data(serde_json::json!({ "PrimaryPlayFabId": "HOST1111" }), &other)), Some(&keys)).is_err());
        // Offline mode checks no signatures: the claim is read but binds nothing.
        let offline = verify_login(&request(&token(serde_json::json!({ "PrimaryPlayFabId": "HOST1111", "xname": "Kid" })), &client_data(serde_json::json!({}), &player)), None).unwrap();
        assert!(!offline.verified && !offline.bound_to("HOST1111"));
    }
}
