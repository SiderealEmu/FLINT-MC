//! Files of a plugin's own in the resource packs Flint builds (`content.pack-files` in the
//! plugin API), such as other pictures for the game's blocks, how they take light, or the
//! colours of the sky; and the look settings (`content.look`) that the optional companion mod
//! is sent, since a plain Java game has nothing that could use them.

use super::{LookSetting, PackEdition, PackFile};
use crate::net::buf::Put;
use std::collections::{BTreeMap, BTreeSet};

/// The largest file, and all of them together: every player downloads them.
const MAX_FILE_BYTES: usize = 8 << 20;
const MAX_ALL_BYTES: usize = 64 << 20;
const MAX_FILES: usize = 16_384;
/// Consoles take no longer paths.
const MAX_BEDROCK_PATH: usize = 80;
const MAX_SETTINGS: usize = 1024;
const MAX_SETTING_NAME: usize = 64;
const MAX_SETTING_VALUE: usize = 256;
/// The channel the companion mod is sent the look settings on, and their layout's version.
const LOOK_CHANNEL: &str = "flint:look";
const LOOK_VERSION: i32 = 1;

/// The plugins' own files for the two packs, by their full path in them, and the look
/// settings by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub java: BTreeMap<String, Vec<u8>>,
    pub bedrock: BTreeMap<String, Vec<u8>>,
    pub look: BTreeMap<String, String>,
}

impl Extra {
    pub fn is_empty(&self) -> bool {
        self.java.is_empty() && self.bedrock.is_empty() && self.look.is_empty()
    }

    /// Once the packs are made nobody needs the files a second time: which ones there are will
    /// do.
    pub fn packed(mut self) -> Extra {
        self.java.values_mut().chain(self.bedrock.values_mut()).for_each(|f| *f = Vec::new());
        self
    }

    /// The body of the configuration custom payload with the look settings: the version, how
    /// many there are, and each one's name and value. None when no plugin sets any.
    pub fn look_payload(&self) -> Option<Vec<u8>> {
        if self.look.is_empty() {
            return None;
        }
        let mut b = Vec::new();
        b.str(LOOK_CHANNEL);
        b.var(LOOK_VERSION);
        b.var(self.look.len() as i32);
        for (name, value) in &self.look {
            b.str(name);
            b.str(value);
        }
        Some(b)
    }
}

/// What is wrong with a file, if anything.
fn problem(f: &PackFile) -> Option<String> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-./".contains(c);
    if f.path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Some("that is not a path inside the pack".into());
    }
    // (Bedrock's texts are named after languages: `texts/en_US.lang`.)
    if !f.path.chars().all(plain) && !(f.edition == PackEdition::Bedrock && f.path.starts_with("texts/") && f.path.is_ascii()) {
        return Some("a path has only small letters, digits and _ - . / in it".into());
    }
    if f.edition == PackEdition::Java && !f.path.contains('/') {
        return Some("a path for Java starts with a namespace (minecraft/textures/...)".into());
    }
    if f.edition == PackEdition::Bedrock && f.path.len() > MAX_BEDROCK_PATH {
        return Some(format!("consoles take paths of at most {MAX_BEDROCK_PATH} letters"));
    }
    if f.edition == PackEdition::Bedrock && f.path == "manifest.json" {
        return Some("Flint writes the pack's manifest".into());
    }
    if f.contents.len() > MAX_FILE_BYTES {
        return Some(format!("it is larger than {} MiB", MAX_FILE_BYTES >> 20));
    }
    if f.path.ends_with(".json") || f.path.ends_with(".mcmeta") {
        return serde_json::from_slice::<serde_json::Value>(&f.contents).err().map(|e| format!("it is not JSON: {e}"));
    }
    if f.path.ends_with(".png") && !f.contents.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("it is not a PNG file".into());
    }
    None
}

/// The files and settings with nothing wrong. Where two plugins bring the same one, the first
/// plugin's counts, which is worth a word only when they differ: plugins that share a library
/// bring the same files.
pub fn check(files: Vec<(String, PackFile)>, look: Vec<(String, LookSetting)>) -> Extra {
    let mut out = Extra::default();
    let mut bytes = 0;
    let mut whose = BTreeMap::new();
    for (plugin, f) in files {
        let edition = if f.edition == PackEdition::Java { "Java" } else { "Bedrock" };
        let (into, path) = match f.edition {
            PackEdition::Java => (&mut out.java, format!("assets/{}", f.path)),
            PackEdition::Bedrock => (&mut out.bedrock, f.path.clone()),
        };
        if into.get(&path) == Some(&f.contents) {
            continue;
        }
        let why = problem(&f).or_else(|| match () {
            _ if into.contains_key(&path) => {
                let first = whose.get(&(edition, path.clone())).map_or("another plugin", String::as_str);
                Some(format!("{first} brings another one for that path, and the first one counts"))
            }
            _ if into.len() >= MAX_FILES => Some(format!("a pack holds at most {MAX_FILES} files of plugins")),
            _ if bytes + f.contents.len() > MAX_ALL_BYTES => Some(format!("all plugins' pack files together are at most {} MiB", MAX_ALL_BYTES >> 20)),
            _ => None,
        });
        match why {
            Some(why) => log::error!("plugin {plugin}: the {edition} pack file \"{}\" is left out: {why}", f.path),
            None => {
                bytes += f.contents.len();
                into.insert(path.clone(), f.contents);
                whose.insert((edition, path), plugin);
            }
        }
    }
    for (plugin, s) in look {
        let why = if s.name.is_empty()
            || s.name.len() > MAX_SETTING_NAME
            || !s.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.".contains(c))
        {
            Some(format!("a name has only small letters, digits, _ and . in it, at most {MAX_SETTING_NAME}"))
        } else if s.value.len() > MAX_SETTING_VALUE {
            Some(format!("a value is at most {MAX_SETTING_VALUE} bytes long"))
        } else if out.look.contains_key(&s.name) {
            Some("it is set already; the first one counts".into())
        } else if out.look.len() >= MAX_SETTINGS {
            Some(format!("there are at most {MAX_SETTINGS}"))
        } else {
            None
        };
        match why {
            Some(why) => log::error!("plugin {plugin}: the look setting \"{}\" is left out: {why}", s.name),
            None => {
                out.look.insert(s.name, s.value);
            }
        }
    }
    out
}

/// The files that go into a pack next to those Flint made for it, whose paths are taken. Those that
/// are a part of Flint's own file already (`joined`) are not among them either.
pub fn beside<'a>(edition: &str, own: &'a BTreeMap<String, Vec<u8>>, made: &BTreeSet<String>, joined: impl Fn(&str) -> bool) -> Vec<(&'a String, &'a Vec<u8>)> {
    let (taken, free): (Vec<_>, Vec<_>) = own.iter().filter(|(path, _)| !joined(path)).partition(|(path, _)| made.contains(*path));
    for (path, _) in taken {
        log::error!("plugins: the {edition} pack file \"{path}\" is left out: Flint makes that one from what plugins add");
    }
    free
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::buf::Reader;

    fn file(edition: PackEdition, path: &str, contents: &[u8]) -> (String, PackFile) {
        ("looks".into(), PackFile { edition, path: path.into(), contents: contents.into() })
    }

    #[test]
    fn bad_files_and_settings_are_left_out() {
        use PackEdition::{Bedrock, Java};
        let long = format!("textures/{}.json", "a".repeat(80));
        let files = vec![
            file(Java, "minecraft/textures/block/stone.png", b"\x89PNG\r\n\x1a\n"),
            file(Java, "minecraft/textures/block/dirt.png", b"GIF89a"),
            file(Java, "stone.json", b"{}"),
            file(Java, "minecraft/../../x.json", b"{}"),
            file(Java, &long, b"{}"),
            file(Bedrock, &long, b"{}"),
            file(Bedrock, "manifest.json", b"{}"),
            file(Bedrock, "lighting/global.json", b"{\"a\": 1}"),
            file(Bedrock, "lighting/global.json", b"{\"a\": 2}"),
            file(Bedrock, "lighting/other.json", b"{"),
            file(Bedrock, "Textures/a.json", b"{}"),
            file(Bedrock, "texts/en_US.lang", b""),
        ];
        let set = |name: &str, value: &str| ("looks".to_string(), LookSetting { name: name.into(), value: value.into() });
        let e = check(files, vec![set("sun.warmth", "0.5"), set("sun.warmth", "1"), set("No", "1"), set("fog", &"9".repeat(300))]);
        assert_eq!(e.java.keys().collect::<Vec<_>>(), ["assets/minecraft/textures/block/stone.png", &format!("assets/{long}")]);
        assert_eq!(e.bedrock.keys().collect::<Vec<_>>(), ["lighting/global.json", "texts/en_US.lang"]);
        assert_eq!(e.bedrock["lighting/global.json"], b"{\"a\": 1}", "the first one counts");
        assert_eq!(e.look.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(), [("sun.warmth", "0.5")]);
        let made = BTreeSet::from(["lighting/global.json".to_string()]);
        assert_eq!(beside("Bedrock", &e.bedrock, &made, |_| false).len(), 1);
        // As the companion mod reads it.
        let data = e.look_payload().unwrap();
        let mut r = Reader::new(&data);
        assert_eq!((r.str(64).unwrap(), r.var().unwrap(), r.var().unwrap()), ("flint:look", 1, 1));
        assert_eq!((r.str(64).unwrap(), r.str(256).unwrap(), r.remaining()), ("sun.warmth", "0.5", 0));
        // Two plugins with the same library: one copy.
        let shared = [file(Bedrock, "ui/panel.json", b"{}"), file(Java, "panels/font/a.json", b"{}")];
        let e = check([shared.clone(), shared].concat(), vec![]);
        assert_eq!((e.java.len(), e.bedrock.len()), (1, 1));
        assert!(Extra::default().look_payload().is_none() && Extra::default().is_empty());
    }
}
