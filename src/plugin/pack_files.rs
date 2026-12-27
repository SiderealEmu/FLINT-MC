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
pub const LOOK_CHANNEL: &str = "flint:look";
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

    /// Whether there are files that say how the forms of Bedrock's game look, or their buttons.
    pub fn restyles_forms(&self) -> bool {
        let of_forms = |path: &str| match path.strip_prefix("textures/ui/").and_then(|p| p.split_once('.')) {
            Some((picture, _)) => matches!(picture, "button_borderless_light" | "dialog_background_hollow_3"),
            None => matches!(path, "ui/server_form.json" | "ui/ui_common.json" | "ui/ui_template_buttons.json" | "ui/ui_template_dialogs.json"),
        };
        self.bedrock.keys().any(|p| of_forms(p))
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
    // (Some of Bedrock's own have large ones: `texts/en_US.lang`, `textures/ui/White.png`. No folder at the top has.)
    let may_be_large = if f.edition == PackEdition::Bedrock { f.path.find('/').unwrap_or(f.path.len()) } else { f.path.len() };
    if !f.path.char_indices().all(|(i, c)| plain(c) || (i > may_be_large && c.is_ascii_uppercase())) {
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

/// Bedrock's files that list things by their names, of which each pack need only have what it changes.
const LISTS: [&str; 10] = [
    "biomes_client.json",
    "blocks.json",
    "sounds.json",
    "sounds/music_definitions.json",
    "sounds/sound_definitions.json",
    "textures/flipbook_textures.json",
    "textures/item_texture.json",
    "textures/terrain_texture.json",
    "ui/_global_variables.json",
    "ui/_ui_defs.json",
];

/// Whether what several say in a file of this name (its whole path in the pack) goes together.
pub fn is_list(path: &str) -> bool {
    let java = |rest: &str| match rest.split('/').collect::<Vec<_>>()[..] {
        [_, "sounds.json"] => true,
        [_, "lang" | "font" | "atlases", .., file] => file.ends_with(".json"),
        _ => false,
    };
    LISTS.contains(&path) || is_text(path) || path.strip_prefix("assets/").is_some_and(java)
}

/// Bedrock's texts: a line for each, `key=what it says`.
fn is_text(path: &str) -> bool {
    path.starts_with("texts/") && path.ends_with(".lang")
}

/// One list with all that is in two: of what both name, what the first says.
pub fn joined(path: &str, first: &[u8], second: &[u8]) -> Option<Vec<u8>> {
    use serde_json::{Map, Value};
    fn add(to: &mut Map<String, Value>, more: Map<String, Value>) {
        for (key, value) in more {
            match (to.get_mut(&key), value) {
                (Some(Value::Object(to)), Value::Object(more)) => add(to, more),
                (Some(Value::Array(to)), Value::Array(more)) if ["providers", "sources", "ui_defs"].contains(&key.as_str()) => {
                    to.extend(more.into_iter().filter(|m| !to.contains(m)).collect::<Vec<_>>());
                }
                (Some(_), _) => {}
                (None, value) => {
                    to.insert(key, value);
                }
            }
        }
    }
    let read = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).ok();
    is_list(path).then_some(())?;
    if is_text(path) {
        let key = |line: &str| line.split_once('=').map(|(key, _)| key.to_string());
        let (first, second) = (String::from_utf8_lossy(first), String::from_utf8_lossy(second));
        let have: BTreeSet<String> = first.lines().filter_map(key).collect();
        let more = second.lines().filter(|line| key(line).is_none_or(|key| !have.contains(&key)));
        return Some(first.lines().chain(more).flat_map(|line| [line, "\n"]).collect::<String>().into_bytes());
    }
    let mut both = read(first)?;
    match (&mut both, read(second)?) {
        (Value::Object(to), Value::Object(more)) => add(to, more),
        // (The game takes the last that is said of one.)
        (Value::Array(to), Value::Array(more)) => drop(to.splice(0..0, more)),
        _ => {}
    }
    Some(both.to_string().into_bytes())
}

/// The files and settings with nothing wrong. Where two plugins bring the same one, the first
/// plugin's counts, which is worth a word only when they differ: plugins that share a library
/// bring the same files.
pub fn check(files: Vec<(String, PackFile)>, look: Vec<(String, LookSetting)>) -> Extra {
    let mut out = Extra::default();
    // (Each edition's players download only theirs.)
    let mut bytes = [0; 2];
    let mut whose = BTreeMap::new();
    // What is left out, by why. (Two packs for the looks of the same things are nothing wrong.)
    let mut not: BTreeMap<(String, log::Level, String), Vec<String>> = BTreeMap::new();
    for (plugin, f) in files {
        let edition = if f.edition == PackEdition::Java { "Java" } else { "Bedrock" };
        let java = usize::from(f.edition == PackEdition::Java);
        let (into, path) = match f.edition {
            PackEdition::Java => (&mut out.java, format!("assets/{}", f.path)),
            PackEdition::Bedrock => (&mut out.bedrock, f.path.clone()),
        };
        if into.get(&path) == Some(&f.contents) {
            continue;
        }
        let error = |why: String| Some((log::Level::Error, why));
        let why = problem(&f).and_then(error).or_else(|| match () {
            _ if into.contains_key(&path) && !is_list(&path) => {
                let first = whose.get(&(edition, path.clone())).map_or("another plugin", String::as_str);
                Some((log::Level::Warn, format!("{first} brings another one for that path, and the first one counts")))
            }
            _ if into.len() >= MAX_FILES => error(format!("a pack holds at most {MAX_FILES} files of plugins")),
            _ if bytes[java] + f.contents.len() > MAX_ALL_BYTES => {
                error(format!("all plugins' files for one edition are together at most {} MiB", MAX_ALL_BYTES >> 20))
            }
            _ => None,
        });
        match why {
            Some((level, why)) => not.entry((plugin, level, why)).or_default().push(format!("the {edition} pack file \"{}\"", f.path)),
            None => {
                bytes[java] += f.contents.len();
                let both = into.get(&path).and_then(|first| joined(&path, first, &f.contents));
                into.insert(path.clone(), both.unwrap_or(f.contents));
                whose.insert((edition, path), plugin);
            }
        }
    }
    for ((plugin, level, why), files) in not {
        // (Whole packs that change the same things would fill the log.)
        let more = files.len().saturating_sub(4);
        let named = files[..files.len() - more].join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
        log::log!(level, "plugin {plugin}: {named} {} left out: {why}", if files.len() > 1 { "are" } else { "is" });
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
        assert_eq!((e.java.len(), e.bedrock.len(), e.restyles_forms()), (1, 1, false));
        for own in ["ui/server_form.json", "textures/ui/button_borderless_light.png"] {
            assert!(Extra { bedrock: BTreeMap::from([(own.to_string(), Vec::new())]), ..Default::default() }.restyles_forms());
        }
        assert!(Extra::default().look_payload().is_none() && Extra::default().is_empty());
    }

    #[test]
    fn lists_of_several_plugins_hold_what_each_says() {
        use PackEdition::Bedrock;
        let path = "textures/terrain_texture.json";
        let one = br#"{ "texture_data": { "stone": { "textures": "textures/one" }, "dirt": { "textures": "textures/one" } } }"#;
        let two = br#"{ "texture_data": { "stone": { "textures": "textures/two" }, "sand": { "textures": "textures/two" } }, "padding": 8 }"#;
        let both: serde_json::Value = serde_json::from_slice(&joined(path, one, two).unwrap()).unwrap();
        assert_eq!(both["texture_data"]["stone"]["textures"], "textures/one");
        assert_eq!(both["texture_data"]["sand"]["textures"], "textures/two");
        assert_eq!((both["texture_data"].as_object().unwrap().len(), both["padding"].as_i64()), (3, Some(8)));
        // Of what moves the game takes what stands last.
        let moving = "textures/flipbook_textures.json";
        assert_eq!(joined(moving, b"[1]", b"[2, 3]").unwrap(), b"[2,3,1]");
        assert!(joined("ui/hud_screen.json", b"{}", b"{}").is_none());
        let (first, second) = (b"a=1\n##\nb=2".as_slice(), b"b=3\nc=4=5\n".as_slice());
        assert_eq!(String::from_utf8(joined("texts/en_US.lang", first, second).unwrap()).unwrap(), "a=1\n##\nb=2\nc=4=5\n");
        let font = "assets/minecraft/font/default.json";
        assert_eq!(joined(font, br#"{"providers":[1]}"#, br#"{"providers":[2,1]}"#).unwrap(), br#"{"providers":[1,2]}"#);
        assert!(is_list("assets/minecraft/lang/en_us.json") && is_list("assets/minecraft/sounds.json"));
        assert!(!is_list("assets/minecraft/models/lang.json") && !is_list("lang/en_us.json"));
        let files = vec![file(Bedrock, path, one), file(Bedrock, path, two), file(Bedrock, "textures/ui/White.png", b"\x89PNG\r\n\x1a\n")];
        let kept = check(files, Vec::new());
        assert_eq!(kept.bedrock.len(), 2);
        assert!(String::from_utf8_lossy(&kept.bedrock[path]).contains("sand"));
    }
}
