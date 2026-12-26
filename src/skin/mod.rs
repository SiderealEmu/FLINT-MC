//! Skins across editions: Java and Bedrock players see each other's skins.
//!
//! **Java skin, Bedrock viewer.** A Java player's profile names its skin and cape as images
//! on Mojang's texture server. They are downloaded once (and kept on disk), brought to the
//! standard 64×64 layout and encoded as a Bedrock skin on the standard player model. Whoever
//! has no skin gets the one Java clients draw then: one of the game's own eighteen, by the
//! player's id. The parts of the skin its player has turned off are left out.
//!
//! **Bedrock skin, Java viewer.** A Java client only shows skins whose profile property
//! Mojang signed, so a server cannot simply hand it an image. The Bedrock skin is flattened
//! to a Java skin (`flatten`), and that image is uploaded once to MineSkin, a service that
//! puts it on a Minecraft account of its own and returns the signed property. The result is
//! kept on disk by the image's hash, so each distinct skin is uploaded once, ever. Without a
//! MineSkin key, Geyser's public API is asked whether it already converted a skin for the
//! player (true for anyone who has played on a Geyser server).
//!
//! Everything here blocks on the network or the disk: connections call it from blocking
//! tasks, never from the game thread. A skin that is not ready when its player joins is
//! sent on later (`ToGame::SetSkin`).

pub mod flatten;
pub mod heads;
pub mod image;

use crate::bedrock::skin::SkinData;
use crate::config::{Config, SkinsConfig};
use crate::java::auth::Property;
use base64::{Engine, engine::general_purpose::STANDARD};
use flatten::JavaSkin;
use image::Image;
use parking_lot::Mutex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const USER_AGENT: &str = concat!("Flint-MC/", env!("CARGO_PKG_VERSION"));
/// Skin and cape files are a few kilobytes; nothing honest is larger than this.
const MAX_TEXTURE_BYTES: u64 = 256 << 10;
/// Encoded Java skins kept in memory (each about 20 KB).
const MAX_BEDROCK_SKINS: usize = 256;
/// Signed skins kept on disk (each about 1 KB).
const MAX_SIGNED: usize = 4096;
/// How long a profile looked up by name, or a skin borrowed from Geyser, is believed.
const BORROWED_FOR: Duration = Duration::from_secs(3600);
/// How long one skin may take at MineSkin (its queue usually answers in a few seconds).
const SIGN_TIMEOUT: Duration = Duration::from_secs(90);

static SERVICE: OnceLock<Service> = OnceLock::new();

/// Start the skin service (once, at startup).
pub fn init(cfg: &Config) {
    let _ = SERVICE.set(Service::new(cfg.skins.clone(), cfg.java.session_server.clone(), cfg.online_mode));
}

/// The skin service; `None` in tools and tests that never started it.
pub fn service() -> Option<&'static Service> {
    SERVICE.get()
}

pub struct Service {
    cfg: SkinsConfig,
    session_server: String,
    online: bool,
    dir: PathBuf,
    /// Java textures (skin, cape, arms) to the Bedrock skin made of them; `None`: they
    /// could not be used, and are not tried again.
    bedrock: Mutex<HashMap<String, Option<SkinData>>>,
    /// Signed Java skins by the hash of the image they show.
    signed: Mutex<BTreeMap<String, Signed>>,
    /// One upload at a time; holds when MineSkin wants the next one at the earliest.
    upload: Mutex<Instant>,
    /// Offline mode: profiles looked up by (lower case) name.
    profiles: Mutex<HashMap<String, (Instant, Arc<[Property]>)>>,
    /// How many Java players are online: Bedrock skins are only signed for someone to see.
    java_online: tokio::sync::watch::Sender<usize>,
}

#[derive(Clone)]
struct Signed {
    value: String,
    signature: String,
    /// Seconds since 1970 when it was signed (the oldest go first when the file is full).
    at: u64,
    /// Borrowed from Geyser: believed until then, and not written to disk.
    until: Option<Instant>,
}

impl Signed {
    fn property(&self) -> Property {
        Property { name: "textures".into(), value: self.value.clone(), signature: Some(self.signature.clone()) }
    }
}

/// What a `textures` profile property says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Textures {
    pub skin: Option<String>,
    pub slim: bool,
    pub cape: Option<String>,
}

/// Read a profile's `textures` property (base64 JSON).
pub fn textures(props: &[Property]) -> Option<Textures> {
    let p = props.iter().find(|p| p.name == "textures")?;
    let v: Value = serde_json::from_slice(&STANDARD.decode(p.value.trim()).ok()?).ok()?;
    let t = &v["textures"];
    let url = |k: &str| t[k]["url"].as_str().filter(|u| u.len() <= 512).map(str::to_string);
    Some(Textures { skin: url("SKIN"), slim: t["SKIN"]["metadata"]["model"].as_str() == Some("slim"), cape: url("CAPE") })
}

/// What a texture of the game's own starts with, where others have an address.
const BUILT_IN: &str = "minecraft:";

/// The skins the game has itself, as Java's `DefaultPlayerSkin` lists them.
const DEFAULT_SKINS: [&str; 9] = ["alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"];

/// The skin Java clients draw on a player that brought none (`DefaultPlayerSkin.get`).
pub fn default_texture(id: uuid::Uuid) -> String {
    let (hi, lo) = id.as_u64_pair();
    // Java's `UUID.hashCode`.
    let x = hi ^ lo;
    let i = (((x >> 32) ^ x) as i32).rem_euclid(18) as usize;
    format!("{BUILT_IN}entity/player/{}/{}", if i < 9 { "slim" } else { "wide" }, DEFAULT_SKINS[i % 9])
}

/// Everything that makes up how a Java player is drawn. Pictures are named by their address, or
/// as `minecraft:entity/player/wide/alex` when they are the game's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub skin: String,
    pub slim: bool,
    pub cape: Option<String>,
    /// The parts of the skin that are shown (a Java client's `PlayerModelPart` bits).
    pub parts: u8,
    /// The skin to draw when the other cannot be had.
    fallback: String,
}

impl Look {
    /// The player with this profile, wearing these parts of its skin.
    pub fn new(props: &[Property], id: uuid::Uuid, parts: u8) -> Look {
        let fallback = default_texture(id);
        let t = textures(props).unwrap_or_default();
        let (skin, slim) = match t.skin {
            Some(url) => (url, t.slim),
            None => (fallback.clone(), fallback.contains("/slim/")),
        };
        Look { skin, slim, cape: t.cape, parts: parts & 0x7f, fallback }
    }

    /// With pictures of the game's own in place of the profile's (vanilla `PlayerSkin.Patch`).
    pub fn patched(mut self, skin: Option<&str>, cape: Option<&str>, slim: Option<bool>) -> Look {
        let own = |t: &str| t.starts_with(BUILT_IN).then(|| t.to_string());
        if let Some(skin) = skin.and_then(own) {
            self.skin = skin;
        }
        if let Some(cape) = cape.and_then(own) {
            self.cape = Some(cape);
        }
        self.slim = slim.unwrap_or(self.slim);
        self
    }

    fn key(&self) -> String {
        format!("{}|{}|{}|{:x}", self.skin, self.cape.as_deref().unwrap_or(""), self.slim as u8, self.parts)
    }
}

/// The name a signed skin is kept under: a hash of what it looks like.
pub fn java_key(skin: &JavaSkin) -> String {
    let mut h = Sha256::new();
    h.update(&skin.image.rgba);
    h.update([skin.slim as u8]);
    hex(&h.finalize())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Counts a Java player as online until dropped.
pub struct JavaOnline(());

impl Drop for JavaOnline {
    fn drop(&mut self) {
        if let Some(s) = service() {
            s.java_online.send_modify(|n| *n = n.saturating_sub(1));
        }
    }
}

impl Service {
    fn new(cfg: SkinsConfig, session_server: String, online: bool) -> Service {
        let dir = PathBuf::from(&cfg.cache);
        let signed = load_signed(&dir.join("signed.json"));
        Service {
            cfg,
            session_server,
            online,
            dir,
            bedrock: Default::default(),
            signed: Mutex::new(signed),
            upload: Mutex::new(Instant::now()),
            profiles: Default::default(),
            java_online: tokio::sync::watch::Sender::new(0),
        }
    }

    // ---------- Java skins for Bedrock viewers ----------

    /// The Bedrock form of a Java skin if it is at hand: `Some(None)` means there is none that
    /// can be shown, `None` that it has to be fetched (`bedrock_skin`).
    pub fn bedrock_skin_cached(&self, look: &Look) -> Option<Option<SkinData>> {
        if !self.cfg.java_to_bedrock {
            return Some(None);
        }
        self.bedrock.lock().get(&look.key()).cloned()
    }

    /// The Bedrock form of a Java skin, downloading the images if need be. Blocks.
    pub fn bedrock_skin(&self, look: &Look) -> Option<SkinData> {
        self.kept(look, look.key(), |look, key| self.make_bedrock_skin(look, key))
    }

    /// Only the head of that skin (`bedrock::heads`). Blocks as well.
    pub fn bedrock_head(&self, look: &Look) -> Option<SkinData> {
        self.kept(look, format!("head|{}", look.skin), |look, key| {
            let id = hex(&Sha256::digest(key.as_bytes())[..16]);
            crate::bedrock::heads::skin(&self.whole_picture(&look.skin)?, &id).encoded().ok_or_else(|| "too large".to_string())
        })
    }

    /// The skin that was made for this before, or it is made now.
    fn kept(&self, look: &Look, key: String, make: impl Fn(&Look, &str) -> Result<SkinData, String>) -> Option<SkinData> {
        if !self.cfg.java_to_bedrock {
            return None;
        }
        if let Some(known) = self.bedrock.lock().get(&key) {
            return known.clone();
        }
        let made = make(look, &key).or_else(|e| {
            // A Java client falls back to the game's own skins too.
            if look.fallback == look.skin {
                return Err(e);
            }
            log::warn!("a Java skin could not be shown to Bedrock players: {e}");
            let (skin, slim) = (look.fallback.clone(), look.fallback.contains("/slim/"));
            make(&Look { skin, slim, ..look.clone() }, &key)
        });
        if let Err(e) = &made {
            log::warn!("a skin of Minecraft's own could not be shown to Bedrock players: {e}");
        }
        let made: Option<SkinData> = made.ok();
        let mut map = self.bedrock.lock();
        if map.len() >= MAX_BEDROCK_SKINS {
            map.clear();
        }
        map.insert(key, made.clone());
        made
    }

    /// The picture of a skin as Java's game has it on a player, 64x64.
    fn whole_picture(&self, skin: &str) -> Result<Image, String> {
        let img = Image::decode_png(&self.texture(skin)?)?;
        if skin.starts_with(BUILT_IN) {
            // Drawn as it is, whatever its size: the model's places go by parts of the picture.
            Ok(if (img.w, img.h) == (64, 64) { img } else { img.scaled(64, 64) })
        } else {
            image::java_skin(&img).ok_or_else(|| format!("a skin of {}x{}", img.w, img.h))
        }
    }

    fn make_bedrock_skin(&self, look: &Look, key: &str) -> Result<SkinData, String> {
        let mut img = self.whole_picture(&look.skin)?;
        image::hide_parts(&mut img, look.parts);
        // A cape that cannot be fetched or read costs the cape, not the skin.
        let cape = look.cape.as_deref().filter(|_| look.parts & image::CAPE != 0).and_then(|u| match self.texture(u).and_then(|b| Image::decode_png(&b)) {
            Ok(c) if (c.w, c.h) == (64, 32) => Some(c),
            Ok(c) if c.w == 2 * c.h && c.w % 64 == 0 => Some(c.scaled(64, 32)),
            Ok(c) => {
                log::debug!("a cape of {}x{} is not shown", c.w, c.h);
                None
            }
            Err(e) => {
                log::debug!("cape {u}: {e}");
                None
            }
        });
        let id = format!("flint-java-{}", &hex(&Sha256::digest(key.as_bytes()))[..24]);
        Ok(SkinData::new(&crate::bedrock::skin::Skin::from_java(&img, look.slim, cape.as_ref(), &id).encode()))
    }

    /// A texture's address if it is on a host skins may come from, as it will be fetched.
    fn texture_url(&self, url: &str) -> Option<String> {
        let (scheme, rest) = url.split_once("://")?;
        let (host, path) = rest.split_once('/')?;
        if !self.cfg.texture_hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
            return None;
        }
        if path.is_empty() || !path.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.')) || path.contains("..") {
            return None;
        }
        // Profiles name Mojang's texture server with http; it serves https too.
        let scheme = match scheme {
            _ if host.eq_ignore_ascii_case("textures.minecraft.net") => "https",
            "http" => "http",
            "https" => "https",
            _ => return None,
        };
        Some(format!("{scheme}://{host}/{path}"))
    }

    /// Where a texture is kept, by its address as it is fetched.
    fn texture_file(&self, url: &str) -> PathBuf {
        self.dir.join("textures").join(format!("{}.png", &hex(&Sha256::digest(url.as_bytes()))[..40]))
    }

    /// A texture file, from the cache folder or the texture server, or one of the game's own.
    fn texture(&self, url: &str) -> Result<Vec<u8>, String> {
        if let Some(id) = url.strip_prefix(BUILT_IN) {
            return crate::vanilla::client::texture(id);
        }
        let url = self.texture_url(url).ok_or_else(|| format!("texture address {url} is not allowed"))?;
        let file = self.texture_file(&url);
        if let Ok(bytes) = std::fs::read(&file) {
            return Ok(bytes);
        }
        let (status, bytes) = http("GET", &url, &[], None, MAX_TEXTURE_BYTES, false)?;
        if status != 200 {
            return Err(format!("{url} answered {status}"));
        }
        write_file(&file, &bytes);
        Ok(bytes)
    }

    // ---------- offline mode: profiles by name ----------

    pub fn offline_lookup(&self) -> bool {
        self.cfg.offline_lookup && !self.online
    }

    /// The profile properties (the signed skin) of the Mojang account with this name; empty
    /// when there is none (offline mode players, mannequins named by a player). Blocks.
    pub fn offline_properties(&self, name: &str) -> Arc<[Property]> {
        self.borrowed(name.to_ascii_lowercase(), || self.lookup_profile(name), name)
    }

    /// The profile properties of the Mojang account with this id (a mannequin given only an
    /// id, which Java clients look up the same way); empty when there is none. Blocks.
    pub fn properties_by_id(&self, id: uuid::Uuid) -> Arc<[Property]> {
        let hex = id.simple().to_string();
        self.borrowed(format!("id:{hex}"), || self.session_properties(&hex), &hex)
    }

    /// A looked-up profile's properties, kept for an hour under `key`.
    fn borrowed(&self, key: String, fetch: impl FnOnce() -> Result<Vec<Property>, String>, who: &str) -> Arc<[Property]> {
        if let Some((at, props)) = self.profiles.lock().get(&key) {
            if at.elapsed() < BORROWED_FOR {
                return props.clone();
            }
        }
        let props: Arc<[Property]> = match fetch() {
            Ok(p) => p.into(),
            Err(e) => {
                log::debug!("no skin found for {who}: {e}");
                Vec::new().into()
            }
        };
        let mut map = self.profiles.lock();
        if map.len() >= 4096 {
            map.clear();
        }
        map.insert(key, (Instant::now(), props.clone()));
        props
    }

    fn lookup_profile(&self, name: &str) -> Result<Vec<Property>, String> {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("not an account name".into());
        }
        let (status, body) = http("GET", &format!("{}/users/profiles/minecraft/{name}", self.cfg.profile_api.trim_end_matches('/')), &[], None, 64 << 10, true)?;
        if status != 200 {
            return Err(format!("the name lookup answered {status}"));
        }
        let v: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        let id = v["id"].as_str().filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("no account id")?;
        self.session_properties(id)
    }

    /// The skin properties of an account by its id (32 hex digits) from the session server.
    fn session_properties(&self, id: &str) -> Result<Vec<Property>, String> {
        let (status, body) = http("GET", &format!("{}/session/minecraft/profile/{id}?unsigned=false", self.session_server.trim_end_matches('/')), &[], None, 64 << 10, true)?;
        if status != 200 {
            return Err(format!("the profile lookup answered {status}"));
        }
        let profile = crate::java::auth::parse_profile(&String::from_utf8_lossy(&body))?.ok_or("empty profile")?;
        Ok(profile.properties.into_iter().filter(|p| p.name == "textures").collect())
    }

    /// Whether Java skins are shown to Bedrock players at all (`[skins] java_to_bedrock`).
    pub fn java_to_bedrock(&self) -> bool {
        self.cfg.java_to_bedrock
    }

    // ---------- Bedrock skins for Java viewers ----------

    pub fn bedrock_to_java(&self) -> bool {
        self.cfg.bedrock_to_java
    }

    /// True when a skin that is not in the cache could still be had (`sign`).
    pub fn can_sign(&self) -> bool {
        self.cfg.bedrock_to_java && (!self.cfg.mineskin_key.is_empty() || (self.cfg.geyser_lookup && self.online))
    }

    /// The signed property for a Java skin, if it was signed before.
    pub fn signed_cached(&self, key: &str) -> Option<Property> {
        if !self.cfg.bedrock_to_java {
            return None;
        }
        let map = self.signed.lock();
        map.get(key).filter(|s| s.until.is_none_or(|u| Instant::now() < u)).map(Signed::property)
    }

    /// Get a Java skin signed so Java clients will show it: from the cache, by uploading it
    /// to MineSkin, or (for a signed-in Bedrock player, `xuid`) from Geyser's API. Blocks,
    /// for seconds when it uploads.
    pub fn sign(&self, skin: &JavaSkin, xuid: &str, who: &str) -> Option<Property> {
        let key = java_key(skin);
        if let Some(p) = self.signed_cached(&key) {
            return Some(p);
        }
        if !self.cfg.bedrock_to_java {
            return None;
        }
        if !self.cfg.mineskin_key.is_empty() {
            match self.mineskin(skin, &key) {
                Ok(p) => {
                    log::info!("{who}'s skin was signed for Java players");
                    return Some(p);
                }
                Err(e) => log::warn!("MineSkin could not sign {who}'s skin: {e}"),
            }
        }
        if self.cfg.geyser_lookup && self.online && !xuid.is_empty() && xuid.bytes().all(|b| b.is_ascii_digit()) {
            match self.geyser(xuid) {
                Ok(Some(s)) => {
                    log::info!("{who}'s skin for Java players comes from Geyser's API");
                    let p = s.property();
                    self.signed.lock().insert(key, s);
                    return Some(p);
                }
                Ok(None) => log::debug!("Geyser's API has no skin for {who}"),
                Err(e) => log::debug!("Geyser's API could not be asked about {who}: {e}"),
            }
        }
        None
    }

    fn remember(&self, key: &str, value: String, signature: String) -> Property {
        let s = Signed { value, signature, at: now_secs(), until: None };
        let p = s.property();
        let mut map = self.signed.lock();
        map.insert(key.to_string(), s);
        while map.values().filter(|s| s.until.is_none()).count() > MAX_SIGNED {
            let Some(oldest) = map.iter().filter(|(_, s)| s.until.is_none()).min_by_key(|(_, s)| s.at).map(|(k, _)| k.clone()) else { break };
            map.remove(&oldest);
        }
        save_signed(&self.dir.join("signed.json"), &map);
        p
    }

    /// Upload a skin to MineSkin's queue and wait for the signed result.
    fn mineskin(&self, skin: &JavaSkin, key: &str) -> Result<Property, String> {
        // One at a time: MineSkin limits how fast one key may upload.
        let mut next = self.upload.lock();
        // Someone with the same skin may have been ahead of us in the line.
        if let Some(p) = self.signed_cached(key) {
            return Ok(p);
        }
        let deadline = Instant::now() + SIGN_TIMEOUT;
        let base = self.cfg.mineskin_url.trim_end_matches('/');
        let auth = format!("Bearer {}", self.cfg.mineskin_key);
        let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
        let png = skin.image.encode_png();
        let boundary = format!("flint-{}", uuid::Uuid::new_v4().simple());
        let mut body = Vec::with_capacity(png.len() + 512);
        // "unlisted": players' skins are not put in MineSkin's public gallery.
        for (name, value) in [("variant", if skin.slim { "slim" } else { "classic" }), ("visibility", "unlisted")] {
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
        }
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes());
        body.extend_from_slice(&png);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let content_type = format!("multipart/form-data; boundary={boundary}");

        let mut tries = 0;
        let mut v = loop {
            let wait = next.saturating_duration_since(Instant::now());
            if Instant::now() + wait > deadline {
                return Err("its rate limit leaves no time".into());
            }
            std::thread::sleep(wait);
            let mut h = headers.to_vec();
            h.push(("Content-Type", content_type.as_str()));
            let (status, bytes) = http("POST", &format!("{base}/v2/queue"), &h, Some(&body), 1 << 20, true)?;
            let v: Value = serde_json::from_slice(&bytes).map_err(|_| format!("answer {status} is not JSON"))?;
            // When the next upload may be made, as the answer says (milliseconds from now).
            let pause = v["rateLimit"]["next"]["relative"].as_u64().unwrap_or(0).min(60_000);
            *next = Instant::now() + Duration::from_millis(pause);
            tries += 1;
            if status == 429 && tries < 3 {
                *next = Instant::now() + Duration::from_millis(pause.max(1000));
                continue;
            }
            if status != 200 && status != 202 {
                return Err(format!("{status}: {}", mineskin_error(&v)));
            }
            break v;
        };
        // The job is done at once for an image MineSkin has seen before; else ask until it is.
        loop {
            if let (Some(value), Some(signature)) = (v["skin"]["texture"]["data"]["value"].as_str(), v["skin"]["texture"]["data"]["signature"].as_str()) {
                return Ok(self.remember(key, value.to_string(), signature.to_string()));
            }
            let job = &v["job"];
            let url = match (job["status"].as_str().unwrap_or(""), job["result"].as_str(), job["id"].as_str()) {
                ("failed", ..) => return Err(format!("the job failed: {}", mineskin_error(&v))),
                ("completed", Some(skin), _) if safe_id(skin) => format!("{base}/v2/skins/{skin}"),
                ("waiting" | "processing" | "unknown" | "", _, Some(id)) if safe_id(id) => {
                    std::thread::sleep(Duration::from_millis(1000));
                    format!("{base}/v2/queue/{id}")
                }
                (status, ..) => return Err(format!("unexpected job state {status:?}")),
            };
            if Instant::now() > deadline {
                return Err("the job took too long".into());
            }
            let (status, bytes) = http("GET", &url, &headers, None, 1 << 20, true)?;
            let next_v: Value = serde_json::from_slice(&bytes).map_err(|_| format!("answer {status} is not JSON"))?;
            if status != 200 && status != 202 {
                return Err(format!("{status}: {}", mineskin_error(&next_v)));
            }
            // A finished job that names its skin without sending it must not be asked for
            // the same thing forever.
            if url.contains("/v2/skins/") && next_v["skin"]["texture"]["data"]["value"].as_str().is_none() {
                return Err("the skin came back without its signed data".into());
            }
            v = next_v;
        }
    }

    /// The skin Geyser's global API last converted for a Bedrock account, if any.
    fn geyser(&self, xuid: &str) -> Result<Option<Signed>, String> {
        let (status, bytes) = http("GET", &format!("{}/v2/skin/{xuid}", self.cfg.geyser_url.trim_end_matches('/')), &[], None, 64 << 10, true)?;
        if status != 200 {
            return Err(format!("answer {status}"));
        }
        let v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Ok(match (v["value"].as_str(), v["signature"].as_str()) {
            (Some(value), Some(signature)) if !value.is_empty() && !signature.is_empty() => {
                Some(Signed { value: value.into(), signature: signature.into(), at: now_secs(), until: Some(Instant::now() + BORROWED_FOR) })
            }
            _ => None,
        })
    }

    // ---------- who is there to see ----------

    /// A Java player came online (until the guard is dropped).
    pub fn java_player(&self) -> JavaOnline {
        self.java_online.send_modify(|n| *n += 1);
        JavaOnline(())
    }

    /// Wait until at least one Java player is online.
    pub async fn java_viewer(&self) {
        let mut rx = self.java_online.subscribe();
        let _ = rx.wait_for(|n| *n > 0).await;
    }
}

fn safe_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn mineskin_error(v: &Value) -> String {
    let first = |k: &str| v[k][0]["message"].as_str().or(v[k][0]["code"].as_str()).map(str::to_string);
    first("errors").or_else(|| first("messages")).or_else(|| v["error"].as_str().map(str::to_string)).unwrap_or_else(|| "no reason given".into())
}

/// One HTTP request; the status and the body (at most `limit` bytes).
fn http(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, limit: u64, redirects: bool) -> Result<(u16, Vec<u8>), String> {
    #[allow(deprecated)] // ring has no post-quantum key exchange; fine for these requests
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .max_redirects(if redirects { 3 } else { 0 })
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut resp = match body {
        Some(b) => {
            let mut req = agent.post(url);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            req.send(b)
        }
        None => {
            debug_assert_eq!(method, "GET");
            let mut req = agent.get(url);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            req.call()
        }
    }
    .map_err(|e| format!("{url}: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| format!("{url}: {e}"))?;
    Ok((status, bytes))
}

/// Write a cache file whole or not at all (a temporary file, then a rename).
fn write_file(path: &std::path::Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else { return };
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let done = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&tmp, bytes)).and_then(|_| std::fs::rename(&tmp, path));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        log::debug!("skin cache: {}: {e}", path.display());
    }
}

fn load_signed(path: &std::path::Path) -> BTreeMap<String, Signed> {
    let Ok(bytes) = std::fs::read(path) else { return BTreeMap::new() };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        log::warn!("{} is damaged; signed skins will be fetched again", path.display());
        return BTreeMap::new();
    };
    let Some(skins) = v["skins"].as_object() else { return BTreeMap::new() };
    skins
        .iter()
        .filter_map(|(k, s)| Some((k.clone(), Signed { value: s["value"].as_str()?.into(), signature: s["signature"].as_str()?.into(), at: s["at"].as_u64().unwrap_or(0), until: None })))
        .collect()
}

fn save_signed(path: &std::path::Path, map: &BTreeMap<String, Signed>) {
    let skins: serde_json::Map<String, Value> =
        map.iter().filter(|(_, s)| s.until.is_none()).map(|(k, s)| (k.clone(), serde_json::json!({"value": s.value, "signature": s.signature, "at": s.at}))).collect();
    let doc = serde_json::json!({"version": 1, "skins": skins});
    write_file(path, serde_json::to_string(&doc).unwrap_or_default().as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(dir: &std::path::Path) -> Service {
        let cfg = SkinsConfig { cache: dir.to_string_lossy().into_owned(), texture_hosts: vec!["textures.minecraft.net".into(), "127.0.0.1:8080".into()], ..Default::default() };
        Service::new(cfg, "https://sessionserver.mojang.com".into(), true)
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flint-skins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn textures_property(json: &str) -> Vec<Property> {
        vec![Property { name: "textures".into(), value: STANDARD.encode(json), signature: None }]
    }

    #[test]
    fn textures_property_is_read() {
        let props = textures_property(
            r#"{"timestamp":1,"profileId":"x","profileName":"y","textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc","metadata":{"model":"slim"}},"CAPE":{"url":"http://textures.minecraft.net/texture/def"}}}"#,
        );
        let t = textures(&props).unwrap();
        assert_eq!(t, Textures { skin: Some("http://textures.minecraft.net/texture/abc".into()), slim: true, cape: Some("http://textures.minecraft.net/texture/def".into()) });
        assert_eq!(textures(&textures_property(r#"{"textures":{}}"#)).unwrap(), Textures::default());
        assert!(textures(&[]).is_none());
        assert!(textures(&[Property { name: "textures".into(), value: "%%%".into(), signature: None }]).is_none());
    }

    /// `DefaultPlayerSkin`: the player's id picks one of eighteen.
    #[test]
    fn players_without_a_skin_get_the_games_own() {
        let id = |s: &str| uuid::Uuid::parse_str(s).unwrap();
        assert_eq!(default_texture(uuid::Uuid::nil()), "minecraft:entity/player/slim/alex");
        // `Math.floorMod` of a hash code below zero.
        assert_eq!(default_texture(id("00000000-0000-0000-0000-00000000000f")), "minecraft:entity/player/wide/steve");
        assert_eq!(default_texture(id("80000000-0000-0000-0000-000000000000")), "minecraft:entity/player/wide/sunny");
        let look = Look::new(&[], uuid::Uuid::nil(), 0xff).patched(Some("minecraft:entity/zombie/zombie"), Some("other:cape"), Some(false));
        assert_eq!((look.skin.as_str(), look.cape.as_deref(), look.slim, look.parts), ("minecraft:entity/zombie/zombie", None, false, 0x7f));
    }

    #[test]
    fn textures_only_come_from_allowed_hosts() {
        let dir = temp("hosts");
        let s = service(&dir);
        assert_eq!(s.texture_url("http://textures.minecraft.net/texture/abc123").as_deref(), Some("https://textures.minecraft.net/texture/abc123"));
        assert_eq!(s.texture_url("http://127.0.0.1:8080/texture/abc").as_deref(), Some("http://127.0.0.1:8080/texture/abc"));
        for bad in [
            "http://evil.example/texture/abc",
            "http://textures.minecraft.net.evil.example/texture/abc",
            "http://textures.minecraft.net@evil.example/texture/abc",
            "http://127.0.0.1:9/texture/abc",
            "file://textures.minecraft.net/etc/passwd?x",
            "http://textures.minecraft.net/texture/../../x",
            "http://textures.minecraft.net/texture/a?b=c",
            "textures.minecraft.net/texture/abc",
        ] {
            assert!(s.texture_url(bad).is_none(), "{bad}");
        }
        // Not at hand yet: a skin of its own, or the one of the game's own that stands in.
        let look = |p: &[Property]| Look::new(p, uuid::Uuid::nil(), 0x7f);
        assert_eq!(s.bedrock_skin_cached(&look(&[])), None);
        let props = textures_property(r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc"}}}"#);
        assert_eq!(s.bedrock_skin_cached(&look(&props)), None);
    }

    #[test]
    fn a_cached_texture_becomes_a_bedrock_skin() {
        let dir = temp("texture");
        let s = service(&dir);
        // Put the "downloaded" files where the cache keeps them.
        let mut skin = Image::new(64, 64);
        skin.set(8, 8, [10, 20, 30, 255]);
        skin.set(40, 8, [40, 50, 60, 255]);
        let mut cape = Image::new(64, 32);
        cape.set(1, 1, [1, 2, 3, 255]);
        for (url, img) in [("https://textures.minecraft.net/texture/skin1", &skin), ("https://textures.minecraft.net/texture/cape1", &cape)] {
            write_file(&dir.join("textures").join(format!("{}.png", &hex(&Sha256::digest(url.as_bytes()))[..40])), &img.encode_png());
        }
        let props = textures_property(
            r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/skin1","metadata":{"model":"slim"}},"CAPE":{"url":"http://textures.minecraft.net/texture/cape1"}}}"#,
        );
        let look = Look::new(&props, uuid::Uuid::nil(), 0x7f);
        let encoded = s.bedrock_skin(&look).expect("a skin");
        let back = crate::bedrock::skin::Skin::read(&mut crate::net::buf::Reader::new(&encoded.encoded())).unwrap();
        assert!(back.slim);
        assert_eq!((back.image.get(8, 8), back.image.get(40, 8)), ([10, 20, 30, 255], [40, 50, 60, 255]));
        assert_eq!(back.cape.as_ref(), Some(&cape));
        assert!(back.full_id.starts_with("flint-java-"));
        // From now on it is at hand without fetching.
        assert_eq!(s.bedrock_skin_cached(&look), Some(Some(encoded)));
        // Without its cape and hat.
        let bare = s.bedrock_skin(&Look { parts: 0x3e, ..look }).expect("a skin");
        let back = crate::bedrock::skin::Skin::read(&mut crate::net::buf::Reader::new(&bare.encoded())).unwrap();
        assert_eq!((back.cape, back.image.get(40, 8)), (None, [0; 4]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_skins_are_kept_on_disk_by_what_they_look_like() {
        let dir = temp("signed");
        let s = service(&dir);
        let skin = JavaSkin { image: Image::new(64, 64), slim: false };
        let slim = JavaSkin { image: Image::new(64, 64), slim: true };
        let key = java_key(&skin);
        assert_ne!(key, java_key(&slim), "the same image on the other model is another skin");
        assert!(s.signed_cached(&key).is_none());
        let p = s.remember(&key, "dmFsdWU=".into(), "c2ln".into());
        assert_eq!((p.name.as_str(), p.value.as_str(), p.signature.as_deref()), ("textures", "dmFsdWU=", Some("c2ln")));
        // A server started later finds it again.
        let again = service(&dir);
        assert_eq!(again.signed_cached(&key), Some(p));
        assert!(again.signed_cached(&java_key(&slim)).is_none());
        // A borrowed skin is used but not written down.
        again.signed.lock().insert("borrowed".into(), Signed { value: "v".into(), signature: "s".into(), at: 0, until: Some(Instant::now() + BORROWED_FOR) });
        assert!(again.signed_cached("borrowed").is_some());
        again.remember("other", "v2".into(), "s2".into());
        let third = service(&dir);
        assert!(third.signed_cached("borrowed").is_none() && third.signed_cached("other").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
