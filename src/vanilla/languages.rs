//! The game's texts in other languages than English, which the server jar does not have. The
//! game fetches them from Mojang by an index of all its files, and so does this, one language at
//! a time, the first time it is asked for. They are kept in the cache as they came.
//!
//! Fetching happens on a thread of its own: whoever asks gets nothing until a language is
//! there, and shows English meanwhile.

use super::{VERSION, dir, get, write_atomic};
use parking_lot::Mutex;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The index of the files of this version (`assetIndex` in the version's own description).
const INDEX_URL: &str = "https://piston-meta.mojang.com/v1/packages/0ce67b61b37acccf33b9851b92095c2b8343f9a9/36.json";
const INDEX_SHA1: &str = "0ce67b61b37acccf33b9851b92095c2b8343f9a9";
const FILES_URL: &str = "https://resources.download.minecraft.net/";
/// More than the index or any language takes.
const MAX: u64 = 8 << 20;
/// How many languages are kept in memory, the ones asked for last.
const KEPT: usize = 16;
/// How long after a failure Mojang is asked again.
const AGAIN: Duration = Duration::from_secs(600);
/// How long a plugin's job waits for a language.
const PATIENCE: Duration = Duration::from_secs(10);

/// What only players' games say, and data packs by its key, besides `LANG_KEEP` (`text::client_only` has the English).
const ALSO: &[&str] = &["key.", "chat_screen.title", "book.", "event.minecraft.", "options.on", "options.off", "selectWorld.dataPacks", "item.modifiers.", "effect."];

/// The texts of one language, by the game's keys (`block.minecraft.stone`).
#[derive(Clone, Debug, PartialEq)]
pub struct Words(Vec<(Box<str>, Box<str>)>);

impl Words {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.binary_search_by(|(k, _)| (**k).cmp(key)).ok().map(|i| &*self.0[i].1)
    }

    pub fn of(texts: BTreeMap<String, String>) -> Words {
        Words(texts.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
    }

    /// From one of Mojang's files. A text that changed its meaning has its new wording under
    /// a key of its own until all languages have it (`….new`, `….rebindable`).
    fn read(file: &[u8]) -> Result<Words, String> {
        let mut texts: BTreeMap<String, String> = serde_json::from_slice(file).map_err(|e| format!("not understood: {e}"))?;
        for end in [".new", ".rebindable"] {
            let newer: Vec<String> = texts.keys().filter(|k| k.ends_with(end)).cloned().collect();
            for key in newer {
                if let Some(text) = texts.remove(&key) {
                    texts.insert(key[..key.len() - end.len()].to_string(), text);
                }
            }
        }
        texts.retain(|k, _| super::LANG_KEEP.iter().chain(ALSO).any(|p| k.starts_with(p)));
        Ok(Words::of(texts))
    }
}

/// What is known and what is on its way. Nothing the simulation does rests on it but the words
/// that players and plugins are given.
struct Shelf {
    /// The SHA-1 of each language's file.
    index: Option<Arc<BTreeMap<String, String>>>,
    /// The one asked for last at the end.
    here: Vec<(String, Arc<Words>)>,
    wanted: VecDeque<String>,
    /// A thread is at it.
    busy: bool,
    failed: Option<Instant>,
}

static SHELF: Mutex<Shelf> = Mutex::new(Shelf { index: None, here: Vec::new(), wanted: VecDeque::new(), busy: false, failed: None });

/// A language as Minecraft Java names it (`de_de`), from what a client of either edition says
/// (`de_DE`). `en_us` for what cannot be a language.
pub fn named(said: &str) -> String {
    let name = said.to_ascii_lowercase().replace('-', "_");
    match name.as_str() {
        // (Bedrock's name for Norwegian.)
        "nb_no" => "no_no".into(),
        n if (2..=16).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') => name,
        _ => "en_us".into(),
    }
}

/// The game's texts in a language (`de_de`). None for English, which `text::lang` has, for one
/// the game does not have, and as long as it is not there yet: then it is on its way.
pub fn words(language: &str) -> Option<Arc<Words>> {
    if language == "en_us" {
        return None;
    }
    let mut shelf = SHELF.lock();
    if let Some(i) = shelf.here.iter().position(|(l, _)| l == language) {
        shelf.here[i..].rotate_left(1);
        return shelf.here.last().map(|(_, w)| w.clone());
    }
    // One fetched earlier takes a few milliseconds to read.
    if shelf.index.is_none() {
        shelf.index = kept_index().map(Arc::new);
    }
    if let Some(index) = shelf.index.clone() {
        let sha1 = index.get(language)?;
        if let Some(words) = fs::read(file(language)).ok().filter(|f| super::sha1_of(f) == *sha1).and_then(|f| Words::read(&f).ok()) {
            return Some(shelf.put(language, words));
        }
    }
    shelf.want(language);
    None
}

/// Wait until a language is there, if it can be had at all, for no longer than `PATIENCE`. (Not
/// for the game's own thread.)
pub fn wait(language: &str, stopped: &dyn Fn() -> bool) {
    let until = Instant::now() + PATIENCE;
    while words(language).is_none() && SHELF.lock().wanted.iter().any(|l| l == language) && Instant::now() < until && !stopped() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Have a language at hand soon: a player speaks it.
pub fn soon(language: &str) {
    if language != "en_us" {
        let mut shelf = SHELF.lock();
        if !shelf.here.iter().any(|(l, _)| l == language) {
            shelf.want(language);
        }
    }
}

fn file(language: &str) -> std::path::PathBuf {
    dir().join("languages").join(format!("{language}.json"))
}

impl Shelf {
    fn put(&mut self, language: &str, words: Words) -> Arc<Words> {
        let words = Arc::new(words);
        self.here.retain(|(l, _)| l != language);
        if self.here.len() >= KEPT {
            self.here.remove(0);
        }
        self.here.push((language.to_string(), words.clone()));
        words
    }

    fn want(&mut self, language: &str) {
        // (Tests have the languages they put there.)
        let known = self.index.as_ref().is_none_or(|index| index.contains_key(language));
        if cfg!(test) || !known || self.wanted.len() >= 32 || self.wanted.iter().any(|l| l == language) {
            return;
        }
        if self.failed.is_some_and(|at| at.elapsed() < AGAIN) {
            return;
        }
        self.wanted.push_back(language.to_string());
        if !self.busy {
            self.busy = std::thread::Builder::new().name("languages".into()).spawn(work).is_ok();
        }
    }
}

/// Fetches what is wanted, one after the other.
fn work() {
    loop {
        let (language, index) = {
            let mut shelf = SHELF.lock();
            let Some(language) = shelf.wanted.front().cloned() else {
                shelf.busy = false;
                return;
            };
            (language, shelf.index.clone())
        };
        let fetched = index.map_or_else(|| fetch_index().map(Arc::new), Ok).and_then(|index| {
            let words = index.get(&language).map(|sha1| fetch_words(&language, sha1)).transpose()?;
            Ok((index, words))
        });
        let mut shelf = SHELF.lock();
        shelf.wanted.pop_front();
        match fetched {
            Ok((index, words)) => {
                shelf.index = Some(index);
                if let Some(words) = words {
                    shelf.put(&language, words);
                }
            }
            Err(e) => {
                log::warn!("Minecraft's texts in {language} are not there, English takes their place: {e}");
                shelf.failed = Some(Instant::now());
                shelf.wanted.clear();
            }
        }
    }
}

const INDEX: &str = "languages/index.txt";

/// The languages and their files' SHA-1, a line each, as `fetch_index` leaves them.
fn kept_index() -> Option<BTreeMap<String, String>> {
    let text = fs::read_to_string(dir().join(INDEX)).ok()?;
    let mut lines = text.lines();
    (lines.next() == Some(INDEX_SHA1)).then(|| lines.filter_map(|l| l.split_once(' ')).map(|(l, h)| (l.to_string(), h.to_string())).collect())
}

fn fetch_index() -> Result<BTreeMap<String, String>, String> {
    let bytes = fetch(INDEX_URL, INDEX_SHA1)?;
    let index = languages_in(&bytes)?;
    let mut text = format!("{INDEX_SHA1}\n");
    index.iter().for_each(|(l, h)| text.push_str(&format!("{l} {h}\n")));
    fs::create_dir_all(dir().join("languages")).map_err(|e| e.to_string())?;
    write_atomic(&dir().join(INDEX), text.as_bytes())?;
    log::debug!("Minecraft {VERSION} has {} languages besides English", index.len());
    Ok(index)
}

/// The languages in the index of the game's files.
fn languages_in(index: &[u8]) -> Result<BTreeMap<String, String>, String> {
    let index: serde_json::Value = serde_json::from_slice(index).map_err(|e| format!("Mojang's index of files is not understood: {e}"))?;
    let files = index["objects"].as_object().ok_or("Mojang's index of files has none")?;
    let one = |(name, f): (&String, &serde_json::Value)| {
        let language = name.strip_prefix("minecraft/lang/")?.strip_suffix(".json")?;
        let sha1 = f["hash"].as_str().filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        (named(language) == language).then(|| (language.to_string(), sha1.to_string()))
    };
    Ok(files.iter().filter_map(one).collect())
}

fn fetch_words(language: &str, sha1: &str) -> Result<Words, String> {
    let file = file(language);
    let bytes = match fs::read(&file).ok().filter(|b| super::sha1_of(b) == sha1) {
        Some(b) => b,
        None => {
            let bytes = fetch(&format!("{FILES_URL}{}/{sha1}", &sha1[..2]), sha1)?;
            write_atomic(&file, &bytes)?;
            log::info!("Fetched Minecraft's texts in {language} from Mojang ({} KiB, once)", bytes.len() / 1024);
            bytes
        }
    };
    Words::read(&bytes)
}

fn fetch(url: &str, sha1: &str) -> Result<Vec<u8>, String> {
    let fail = |e: String| format!("cannot fetch {url}: {e}");
    let mut resp = get(url, 60).call().map_err(|e| fail(e.to_string()))?;
    let bytes = resp.body_mut().with_config().limit(MAX).read_to_vec().map_err(|e| fail(e.to_string()))?;
    if super::sha1_of(&bytes) != sha1 {
        return Err(fail("it did not arrive whole".into()));
    }
    Ok(bytes)
}

/// Put a language there, for a test.
#[cfg(test)]
pub fn put(language: &str, texts: &[(&str, &str)]) {
    let texts = texts.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    SHELF.lock().put(language, Words::of(texts));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_editions_name_languages_alike() {
        for (said, is) in [("de_de", "de_de"), ("de_DE", "de_de"), ("pt-BR", "pt_br"), ("nb_NO", "no_no"), ("bar", "bar"), ("zlm_arab", "zlm_arab")] {
            assert_eq!(named(said), is);
        }
        for not in ["", "x", "../../x", "de/de", "a_language_of_no_people", "de de", "d\u{e9}_fr"] {
            assert_eq!(named(not), "en_us", "{not}");
        }
    }

    #[test]
    fn newer_wordings_take_the_older_ones_place() {
        let file = r#"{"block.minecraft.stone":"Stein","commands.x":"alt","commands.x.new":"neu","realms.y":"nie"}"#;
        let w = Words::read(file.as_bytes()).unwrap();
        assert_eq!((w.get("block.minecraft.stone"), w.get("commands.x"), w.get("commands.x.new"), w.get("realms.y")), (Some("Stein"), Some("neu"), None, None));
        assert!(Words::read(b"[]").is_err());
    }

    #[test]
    fn the_index_tells_of_languages_only() {
        let h = "0ce67b61b37acccf33b9851b92095c2b8343f9a9";
        let index = serde_json::json!({ "objects": {
            "minecraft/lang/de_de.json": { "hash": h, "size": 3 },
            "minecraft/lang/fr_fr.json": { "hash": "../../etc/passwd", "size": 3 },
            "minecraft/lang/De/x.json": { "hash": h, "size": 3 },
            "minecraft/sounds/x.ogg": { "hash": h, "size": 3 },
        } });
        let found = languages_in(index.to_string().as_bytes()).unwrap();
        assert_eq!(found, BTreeMap::from([("de_de".to_string(), h.to_string())]));
    }
}
