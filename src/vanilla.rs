//! Vanilla game files Flint reads but does not ship: the structure templates, the data pack's
//! JSON and the English text. Mojang's EULA does not allow passing them around, so the first
//! time Flint starts it takes them from Mojang's official server jar (downloaded once from
//! Mojang and SHA-1 checked, or the jar `FLINT_SERVER_JAR` names) and keeps compact packs of
//! them in `cache/vanilla-<version>/` (`FLINT_VANILLA_DIR` moves it). The jar itself is not kept.
//!
//! A pack is `u32 index size`, the index (`u32 count`, then per file: `u16 name length`, name,
//! `u32 offset`, `u32 deflated size`, `u32 raw size`), then the raw-deflate bodies. Only the
//! index stays in memory; bodies are read from the file when asked for.

use crate::data::frozen::Frozen;
use parking_lot::Mutex;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub mod bedrock;
pub mod client;
pub mod languages;

pub const VERSION: &str = "26.4.1";
const JAR_URL: &str = "https://piston-data.mojang.com/v1/objects/20079a472e74225dc17f924ae69eb7710b372f58/server.jar";
const JAR_SHA1: &str = "20079a472e74225dc17f924ae69eb7710b372f58";
/// Bump when what goes into the packs changes, so older caches are rebuilt.
const FORMAT: u32 = 5;

const DATAPACK: &str = "datapack.pack";
const STRUCTURES: &str = "structures.pack";
const EXPERIMENTS: &str = "experiments.pack";
const LANG: &str = "lang_en.json";
const STAMP: &str = "ready";

/// Translation keys kept from en_us.json: the ones commands, deaths and the console use.
const LANG_KEEP: &[&str] = &[
    "commands.", "command.", "argument.", "arguments.", "parsing.", "gameMode.", "multiplayer.", "chat.", "death.", "team.", "permissions.", "gamerule.",
    "options.difficulty", "item.minecraft.", "block.minecraft.", "entity.minecraft.", "effect.minecraft.", "enchantment.", "attribute.", "biome.", "container.",
    "filled_map", "slot.", "particle.", "connect.", "disconnect.", "advancements.", "snbt.", "color.minecraft.", "difficulty.", "generator.", "stat.",
    "stat_type.", "clear.", "mirror.", "rotation.", "dataPack.", "pack.", "selectWorld.gameMode", "jukebox_song.", "painting.", "trim_", "instrument.",
    "sleep.", "gui.", "menu.", "title.", "potion.", "item_modifier.", "predicate.", "translation.", "filled_map.", "structure_block.", "test", "world_clock",
    "timeline",
];

/// Where the packs live.
pub fn dir() -> PathBuf {
    if let Some(d) = DIR.get() {
        return d.clone();
    }
    std::env::var_os("FLINT_VANILLA_DIR").map(PathBuf::from).unwrap_or_else(|| folder_in(Path::new("cache")))
}

/// Set where the server has no folder of its own (`crate::playtest`).
static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keep the packs in this folder. Said once, before anything asks for them.
pub fn keep_in(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// The packs' folder in a server's `cache`.
pub fn folder_in(cache: &Path) -> PathBuf {
    cache.join(format!("vanilla-{VERSION}"))
}

/// Whether a folder has the packs this Flint needs.
pub fn is_ready(dir: &Path) -> bool {
    fs::read_to_string(dir.join(STAMP)).is_ok_and(|s| s.trim() == stamp())
}

fn stamp() -> String {
    format!("{VERSION} {FORMAT}")
}

/// Makes sure the packs exist, building them from the server jar the first time. Called at
/// startup so a missing network shows up at once, not in the middle of a game.
pub fn ensure() -> Result<(), String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let d = dir();
    if is_ready(&d) {
        return Ok(());
    }
    let _g = LOCK.lock();
    if is_ready(&d) {
        return Ok(());
    }
    fs::create_dir_all(&d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    let jar = match std::env::var_os("FLINT_SERVER_JAR") {
        Some(p) => fs::read(&p).map_err(|e| format!("cannot read FLINT_SERVER_JAR {}: {e}", Path::new(&p).display()))?,
        None => {
            log::info!("First start: downloading Minecraft's server jar {VERSION} from Mojang (about 65 MB, once) to read vanilla data");
            download()?
        }
    };
    let started = std::time::Instant::now();
    build(&jar, &d)?;
    log::info!("Vanilla data ready in {} ({:.1} s)", d.display(), started.elapsed().as_secs_f32());
    Ok(())
}

/// Asks Mojang for a file. One client for all of them: it keeps its connections, and a new one
/// for each of the many small files takes far longer than the files do.
fn get(url: &str, seconds: u64) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    static AGENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
        #[allow(deprecated)] // ring has no post-quantum key exchange; fine for these requests
        let _ = rustls::crypto::ring::default_provider().install_default();
        ureq::Agent::new_with_defaults()
    });
    AGENT.get(url).config().timeout_global(Some(std::time::Duration::from_secs(seconds))).build()
}

/// A file's SHA-1 as Mojang writes it.
fn sha1_of(bytes: &[u8]) -> String {
    crate::skin::hex(&<sha1::Sha1 as sha1::Digest>::digest(bytes))
}

/// The seconds between the tries to get the server jar: without it there is no server, and a
/// network that has only just come up may not find Mojang yet.
const JAR_WAITS: [u64; 3] = [2, 5, 10];

fn download() -> Result<Vec<u8>, String> {
    let once = || {
        let jar = get(JAR_URL, 600).call().and_then(|mut r| r.body_mut().with_config().limit(256 << 20).read_to_vec());
        // (A refusal stays one.)
        let jar = jar.map_err(|e| (e.to_string(), !matches!(e, ureq::Error::StatusCode(400..=428))))?;
        let hash = sha1_of(&jar);
        if hash == JAR_SHA1 { Ok(jar) } else { Err((format!("SHA-1 is {hash}, expected {JAR_SHA1}"), true)) }
    };
    let jar = patiently(&JAR_WAITS.map(std::time::Duration::from_secs), once);
    jar.map_err(|e| format!("cannot download {JAR_URL}: {e}. Put the {VERSION} server jar somewhere and set FLINT_SERVER_JAR to its path"))
}

/// What `once` gets, which is tried again after each of the `waits` while it fails and says that
/// it may go better the next time.
fn patiently<T>(waits: &[std::time::Duration], mut once: impl FnMut() -> Result<T, (String, bool)>) -> Result<T, String> {
    for wait in waits {
        match once() {
            Ok(got) => return Ok(got),
            Err((e, true)) => log::warn!("The download failed ({e}), trying again in {} s", wait.as_secs()),
            Err((e, false)) => return Err(e),
        }
        std::thread::sleep(*wait);
    }
    once().map_err(|(e, _)| e)
}

/// Writes the packs from a server jar: the bundler jar Mojang publishes, or the server jar
/// inside it.
fn build(jar: &[u8], d: &Path) -> Result<(), String> {
    let outer = Zip::parse(jar)?;
    let inner_name = format!("META-INF/versions/{VERSION}/server-{VERSION}.jar");
    let inner_buf;
    let zip = match outer.find(&inner_name) {
        Some(e) => {
            inner_buf = outer.read(e)?;
            Zip::parse(&inner_buf)?
        }
        None => outer,
    };
    let version = zip.find("version.json").map(|e| zip.read(e)).transpose()?.unwrap_or_default();
    let id = serde_json::from_slice::<serde_json::Value>(&version).ok().and_then(|v| v["id"].as_str().map(str::to_string));
    if id.as_deref() != Some(VERSION) {
        return Err(format!("the server jar is version {}, Flint needs {VERSION}", id.as_deref().unwrap_or("unknown")));
    }

    // data pack: every JSON file of the vanilla pack (tags included: predicates and
    // selectors read entity type, item and other tags) except structure templates; the
    // optional feature packs' files go into a pack of their own
    const ROOT: &str = "data/minecraft/";
    let mut files = Vec::new();
    let mut templates = Vec::new();
    let mut experiments = Vec::new();
    for e in &zip.entries {
        let Some(rel) = e.name.strip_prefix(ROOT) else { continue };
        if let Some(name) = rel.strip_prefix("structure/").and_then(|n| n.strip_suffix(".nbt")) {
            let mut raw = Vec::new();
            flate2::read::GzDecoder::new(&zip.read(e)?[..]).read_to_end(&mut raw).map_err(|err| format!("{}: {err}", e.name))?;
            templates.push((name.to_string(), raw));
            continue;
        }
        let Some(name) = rel.strip_suffix(".json") else { continue };
        if let Some(rest) = name.strip_prefix("datapacks/") {
            if let Some((pack, file)) = rest.split_once("/data/") {
                experiments.push((format!("{pack}/{file}"), zip.read(e)?));
            }
        } else if !name.starts_with("structure/") {
            files.push((name.to_string(), zip.read(e)?));
        }
    }
    if files.is_empty() || templates.is_empty() {
        return Err("the server jar holds no vanilla data pack".into());
    }
    write_pack(&d.join(DATAPACK), files)?;
    write_pack(&d.join(STRUCTURES), templates)?;
    write_pack(&d.join(EXPERIMENTS), experiments)?;

    let en = zip.find("assets/minecraft/lang/en_us.json").ok_or("the server jar has no en_us.json")?;
    let mut all: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&zip.read(en)?).map_err(|e| format!("en_us.json: {e}"))?;
    // Vanilla's Language applies deprecated.json: removed keys go, renamed ones move.
    if let Some(e) = zip.find("assets/minecraft/lang/deprecated.json") {
        let dep: serde_json::Value = serde_json::from_slice(&zip.read(e)?).map_err(|e| format!("deprecated.json: {e}"))?;
        for k in dep["removed"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
            all.remove(k);
        }
        // `DeprecatedTranslationsInfo.applyToMap`: the old key's text replaces the new
        // key's; a rename whose old key is missing removes the new key.
        for (old, new) in dep["renamed"].as_object().into_iter().flatten() {
            let Some(new) = new.as_str() else { continue };
            match all.remove(old) {
                Some(v) => {
                    all.insert(new.to_string(), v);
                }
                None => {
                    all.remove(new);
                }
            }
        }
    }
    let kept: serde_json::Map<_, _> = all.into_iter().filter(|(k, _)| LANG_KEEP.iter().any(|p| k.starts_with(p))).collect();
    write_atomic(&d.join(LANG), &serde_json::to_vec(&kept).unwrap())?;
    write_atomic(&d.join(STAMP), stamp().as_bytes())
}

fn write_pack(path: &Path, mut files: Vec<(String, Vec<u8>)>) -> Result<(), String> {
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut index = (files.len() as u32).to_le_bytes().to_vec();
    let mut body = Vec::new();
    for (name, raw) in &files {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(raw).unwrap();
        let z = z.finish().unwrap();
        index.extend((name.len() as u16).to_le_bytes());
        index.extend(name.as_bytes());
        for v in [body.len() as u32, z.len() as u32, raw.len() as u32] {
            index.extend(v.to_le_bytes());
        }
        body.extend(z);
    }
    let mut out = (index.len() as u32).to_le_bytes().to_vec();
    out.extend(index);
    out.extend(body);
    write_atomic(path, &out)
}

/// Writes through a temporary file, so a second process never reads half a file.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, path)).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

// ---------------------------------------------------------------- packs

pub struct Pack {
    /// Each file's place, its length there and its real length (u32).
    index: Frozen,
    file: Mutex<File>,
    body: u64,
}

impl Pack {
    fn open(path: &Path) -> Result<Pack, String> {
        let fail = |e: std::io::Error| format!("cannot read {}: {e}", path.display());
        let mut f = File::open(path).map_err(fail)?;
        let mut n = [0u8; 4];
        f.read_exact(&mut n).map_err(fail)?;
        let n = u32::from_le_bytes(n) as usize;
        let mut buf = vec![0u8; n];
        f.read_exact(&mut buf).map_err(fail)?;
        let count = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        let mut starts = Vec::with_capacity(count);
        let mut i = 4;
        for _ in 0..count {
            starts.push(i as u32);
            let len = u16::from_le_bytes([buf[i], buf[i + 1]]) as usize;
            std::str::from_utf8(&buf[i + 2..i + 2 + len]).map_err(|e| e.to_string())?;
            i += 2 + len + 12;
        }
        let index = Frozen::new(buf.into(), &starts);
        Ok(Pack { index, file: Mutex::new(f), body: 4 + n as u64 })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.index.names()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index.get(name).is_some()
    }

    /// A file's bytes.
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let at = self.index.get(name)?;
        let [off, len, raw] = [0, 4, 8].map(|i| u32::from_le_bytes(at[i..i + 4].try_into().expect("four bytes")));
        let mut z = vec![0u8; len as usize];
        {
            let mut f = self.file.lock();
            f.seek(SeekFrom::Start(self.body + off as u64)).ok()?;
            f.read_exact(&mut z).ok()?;
        }
        let mut out = Vec::with_capacity(raw as usize);
        crate::net::deflate::inflate(false, &z, &mut out, raw as usize + 1).then_some(out)
    }
}

fn open(name: &str) -> Pack {
    ensure().and_then(|_| Pack::open(&dir().join(name))).unwrap_or_else(|e| panic!("vanilla data: {e}"))
}

/// The vanilla data pack's JSON files, by path without extension ("loot_table/blocks/stone").
pub fn datapack() -> &'static Pack {
    static P: OnceLock<Pack> = OnceLock::new();
    P.get_or_init(|| open(DATAPACK))
}

/// The JSON files of vanilla's experiments (the built-in feature packs), by pack, namespace
/// and path without extension ("trade_rebalance/minecraft/loot_table/chests/ancient_city").
pub fn experiments() -> &'static Pack {
    static P: OnceLock<Pack> = OnceLock::new();
    P.get_or_init(|| open(EXPERIMENTS))
}

/// The vanilla structure templates as uncompressed NBT, by name without namespace or extension.
pub fn structures() -> &'static Pack {
    static P: OnceLock<Pack> = OnceLock::new();
    P.get_or_init(|| open(STRUCTURES))
}

/// The English text of the translation keys Flint uses (a JSON object).
pub fn lang_json() -> Vec<u8> {
    ensure().and_then(|_| fs::read(dir().join(LANG)).map_err(|e| e.to_string())).unwrap_or_else(|e| panic!("vanilla data: {e}"))
}

// ---------------------------------------------------------------- zip

struct Entry<'a> {
    name: &'a str,
    method: u16,
    size: u32,
    raw_size: u32,
    offset: u32,
}

/// One file out of a zip.
pub fn file_in(zip: &[u8], name: &str) -> Option<Vec<u8>> {
    let zip = Zip::parse(zip).ok()?;
    zip.read(zip.find(name)?).ok()
}

/// Just enough of a zip reader for Mojang's jars (stored and deflated entries, no zip64).
struct Zip<'a> {
    data: &'a [u8],
    entries: Vec<Entry<'a>>,
}

impl<'a> Zip<'a> {
    fn parse(data: &'a [u8]) -> Result<Zip<'a>, String> {
        Self::parse_end(data, 0)
    }

    /// The table of contents alone, from the end of a file: `data` starts `at` bytes into it.
    /// `read` only works on a file that is there from its start.
    fn parse_end(data: &'a [u8], at: u64) -> Result<Zip<'a>, String> {
        let u16_at = |i: usize| data.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or("truncated zip");
        let u32_at = |i: usize| data.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or("truncated zip");
        if data.len() < 22 {
            return Err("not a zip file".into());
        }
        let lowest = data.len().saturating_sub(22 + 65535);
        let end = (lowest..=data.len() - 22).rev().find(|&i| data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).ok_or("not a zip file")?;
        let count = u16_at(end + 10)? as usize;
        let start = u32_at(end + 16)?;
        if count == 0xffff || start == 0xffff_ffff {
            return Err("zip64 jars are not supported".into());
        }
        let mut i = (start as u64).checked_sub(at).ok_or("bad zip directory")? as usize;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if u32_at(i)? != 0x0201_4b50 {
                return Err("bad zip directory".into());
            }
            let (name_len, extra_len, comment_len) = (u16_at(i + 28)? as usize, u16_at(i + 30)? as usize, u16_at(i + 32)? as usize);
            let name = data.get(i + 46..i + 46 + name_len).and_then(|b| std::str::from_utf8(b).ok()).ok_or("bad zip entry name")?;
            entries.push(Entry { name, method: u16_at(i + 10)?, size: u32_at(i + 20)?, raw_size: u32_at(i + 24)?, offset: u32_at(i + 42)? });
            i += 46 + name_len + extra_len + comment_len;
        }
        Ok(Zip { data, entries })
    }

    fn find(&self, name: &str) -> Option<&Entry<'a>> {
        self.entries.iter().find(|e| e.name == name)
    }

    fn read(&self, e: &Entry) -> Result<Vec<u8>, String> {
        let h = e.offset as usize;
        let field = |i: usize| self.data.get(h + i..h + i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or("truncated zip");
        if self.data.get(h..h + 4) != Some(&[0x50, 0x4b, 0x03, 0x04][..]) {
            return Err(format!("bad zip entry {}", e.name));
        }
        let start = h + 30 + field(26)? + field(28)?;
        let body = self.data.get(start..start + e.size as usize).ok_or("truncated zip")?;
        match e.method {
            0 => Ok(body.to_vec()),
            8 => {
                let mut out = Vec::with_capacity(e.raw_size as usize);
                if crate::net::deflate::inflate(false, body, &mut out, e.raw_size as usize + 1) && out.len() == e.raw_size as usize {
                    Ok(out)
                } else {
                    Err(format!("cannot inflate {}", e.name))
                }
            }
            m => Err(format!("{}: zip method {m} is not supported", e.name)),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_download_is_tried_again_unless_it_was_refused() {
        // How often it is asked for when these are the answers, and what comes of it.
        let of = |answers: &[Result<u8, (&str, bool)>]| {
            let mut asked = 0;
            let got = super::patiently(&[std::time::Duration::ZERO; 2], || {
                asked += 1;
                answers[asked - 1].map_err(|(e, again)| (e.to_string(), again))
            });
            (asked, got)
        };
        let lost = Err(("no such host", true));
        assert_eq!(of(&[Ok(1)]), (1, Ok(1)));
        assert_eq!(of(&[lost, lost, Ok(2)]), (3, Ok(2)));
        assert_eq!(of(&[lost, lost, lost]), (3, Err("no such host".to_string())));
        assert_eq!(of(&[lost, Err(("http status: 404", false)), Ok(3)]), (2, Err("http status: 404".to_string())));
    }

    #[test]
    fn packs_hold_vanilla_files() {
        let d = super::datapack();
        assert!(d.contains("loot_table/blocks/stone") && d.contains("worldgen/noise_settings/overworld"));
        assert!(!d.names().any(|n| n.starts_with("structure/") || n.starts_with("datapacks/")));
        // Every tag folder is kept: predicates and selectors look up item and entity tags.
        assert!(d.names().any(|n| n.starts_with("tags/item/")) && d.names().any(|n| n.starts_with("tags/entity_type/undead")));
        let s = super::structures();
        assert_eq!(s.names().count(), 1511);
        assert!(s.get("igloo/top").is_some_and(|nbt| nbt[0] == 10));
        let lang: serde_json::Value = serde_json::from_slice(&super::lang_json()).unwrap();
        assert_eq!(lang["block.minecraft.stone"], "Stone");
    }
}
