//! A resource pack for Java's game as a plugin (`plugins/cool.zip`): Java players get it as it is, and Bedrock players what
//! their game can show of it too, under its own names: pictures of the game's own things, sounds, names, signs in texts. It
//! goes the way of Bedrock's texture packs (plugin-sdk/js/scripts/addon/game-looks.js), the other way round.
//!
//! A data pack can be in the same file (`data/`), as many are that bring looks of their own, or alone. The server has it like
//! one in the world's `datapacks` folder, among the files that plugins bring (`game::plugin_packs`).

use super::addons::game_file;
use super::languages::Texts;
use super::repaint::{self, Bedrocks, FLIPBOOKS};
use super::{PackEdition, PackFile, PictureMoves, WorldFile, WorldFileMode};
use crate::game::sim::packmeta;
use crate::skin::image::Image;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What was made of a pack.
#[derive(Default)]
pub struct Made {
    pub files: Vec<PackFile>,
    /// What to tell the owner, each once.
    pub notes: BTreeSet<String>,
    pub pictures: usize,
    pub sounds: usize,
    pub texts: usize,
    /// What the pack says of how items look, which `plugin::item_looks` reads.
    pub items: usize,
    pub rest: Rest,
}

/// What of a pack is for the server itself.
#[derive(Default)]
pub struct Rest {
    /// The files of the data pack in it.
    pub world: Vec<WorldFile>,
    /// What that takes away of the packs below it: `pack.mcmeta` with its `filter`.
    pub filter: Option<Value>,
    /// The pack's words by their keys. Java's game puts them into texts itself, for Bedrock's the server does.
    pub words: Texts,
}

/// The file that says of a folder or an archive that it is a pack of Java's.
pub const META: &str = "pack.mcmeta";

type Files<'a> = dyn Fn(&str) -> Result<Vec<u8>, String> + Sync + 'a;

impl Made {
    /// What there is to say of it, as JSON.
    pub fn told(&self) -> Value {
        let java = self.files.iter().filter(|f| f.edition == PackEdition::Java).count();
        let (data, words) = (self.rest.world.len(), self.rest.words.values().map(BTreeMap::len).max());
        let (pictures, sounds) = (self.pictures, self.sounds);
        json!({ "java": java, "data": data, "words": words, "pictures": pictures, "sounds": sounds, "texts": self.texts, "items": self.items, "notes": self.notes })
    }
}

/// The words of a text as the game writes them in JSON, without colours.
fn words(text: &Value) -> String {
    match text {
        Value::String(s) => s.clone(),
        Value::Array(all) => all.iter().map(words).collect(),
        Value::Object(o) => ["text", "fallback", "extra"].iter().filter_map(|k| o.get(*k)).map(words).collect(),
        _ => String::new(),
    }
}

fn plain(text: &str) -> String {
    let mut parts = text.split('\u{a7}');
    let first = parts.next().unwrap_or_default().to_string();
    let all = parts.fold(first, |out, part| out + part.get(part.chars().next().map_or(0, char::len_utf8)..).unwrap_or_default());
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What it is called, as JSON. The pack says nothing of that but a description: its file's name does.
pub fn about(file: &Path, names: &[String], read: &Files) -> Value {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = stem.split_once('=').map_or(stem.as_str(), |(_, name)| name);
    let meta = root(names).and_then(|root| loose(&read(&format!("{root}{META}")).ok()?)).unwrap_or_default();
    let description: String = plain(&words(&meta["pack"]["description"])).chars().take(200).collect();
    json!({ "name": plain(&stem.replace('_', " ")), "description": description, "version": super::updates::version_in(stem).unwrap_or("1.0.0") })
}

/// JSON as the game reads it, which allows a little more than JSON does: comments, and whatever stands behind the end.
pub(super) fn loose(bytes: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let first = |text: &str| serde_json::Deserializer::from_str(text).into_iter().next()?.ok();
    first(text).or_else(|| first(&crate::vanilla::bedrock::without_comments(text)))
}

/// What the systems of those who make packs leave in them.
fn is_litter(path: &str) -> bool {
    path.split('/').any(|part| part.starts_with('.') || matches!(part, "__MACOSX" | "Thumbs.db" | "desktop.ini"))
}

/// The folder in it that the pack is in: some lie in one of their own.
fn root(names: &[String]) -> Option<&str> {
    names.iter().filter_map(|n| n.strip_suffix(META)).filter(|r| r.is_empty() || r.ends_with('/')).min_by_key(|r| r.len())
}

/// The files below `inner` (`assets/`, `data/`) that this version of the game takes out of the pack in `root`, and where
/// each is: some lie in `folders` of their own (`overlays`), which only some versions look into.
fn layers(names: &[String], root: &str, folders: &[String], inner: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for folder in std::iter::once(format!("{root}{inner}")).chain(folders.iter().map(|f| format!("{root}{f}/{inner}"))) {
        for name in names {
            if let Some(path) = name.strip_prefix(&folder).filter(|p| !p.is_empty() && !p.ends_with('/') && !is_litter(p)) {
                found.insert(path.to_string(), name.clone());
            }
        }
    }
    found
}

/// The folders of a pack's `overlays` that players' games look into.
fn for_players(about: &Value) -> Vec<String> {
    let all = about["overlays"]["entries"].as_array().into_iter().flatten();
    let fits = all.filter(|one| is_for(one, crate::java::RESOURCE_PACK_FORMAT.into()));
    fits.filter_map(|one| one["directory"].as_str().map(str::to_string)).collect()
}

/// Whether a folder is for the game with packs of this format, as `formats` or the newer two words say.
fn is_for(about: &Value, format: u64) -> bool {
    let major = |v: &Value| v.as_u64().or_else(|| v.get(0)?.as_u64());
    let formats = &about["formats"];
    let from = major(&about["min_format"]).or(formats.as_u64()).or(formats["min_inclusive"].as_u64()).or(formats[0].as_u64());
    let to = major(&about["max_format"]).or(formats.as_u64()).or(formats["max_inclusive"].as_u64()).or(formats[1].as_u64());
    from.is_none_or(|f| f <= format) && to.is_none_or(|t| format <= t)
}

/// How a picture moves by its `.mcmeta`. None: it stands still.
fn moves(meta: &Value) -> Option<PictureMoves> {
    let about = meta.get("animation")?;
    let ticks = about["frametime"].as_u64().unwrap_or(1).clamp(1, 32_767);
    let mut order = Vec::new();
    for one in about["frames"].as_array().into_iter().flatten() {
        let (index, time) = match one.as_u64() {
            Some(index) => (index, ticks),
            None => (one["index"].as_u64()?, one["time"].as_u64().unwrap_or(ticks)),
        };
        // (Bedrock shows each as long as the others: one that stays longer comes several times.)
        let times = ((time + ticks / 2) / ticks).clamp(1, 64) as usize;
        order.extend(std::iter::repeat_n(u16::try_from(index).ok()?, times));
    }
    order.truncate(1024);
    Some(PictureMoves { ticks: ticks as u16, blend: about["interpolate"].as_bool().unwrap_or(false), order })
}

/// All that there is in a pack with these files: what players of both editions get of it, and what the server has of it.
pub fn read(names: &[String], read: &Files) -> Result<Made, String> {
    let root = root(names).ok_or_else(|| format!("there is no {META} in it"))?;
    let about = loose(&read(&format!("{root}{META}"))?).ok_or_else(|| format!("{META} is not JSON"))?;
    let mut all = layers(names, root, &for_players(&about), "assets/");
    let mut made = Made::default();
    if names.iter().any(|n| n.strip_prefix(root).is_some_and(|n| n.split('/').take(2).any(|part| part == "data"))) {
        data(names, root, &about, read, &mut made);
    }
    if all.is_empty() && made.rest.world.is_empty() {
        let why = made.notes.pop_first().unwrap_or_else(|| "no assets/ for players' games, and no data/ for the server".into());
        return Err(format!("there is nothing in it to use: {why}"));
    }
    // (Copies that somebody forgot, for the most part.)
    let plain = |path: &str| path.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-./".contains(&b));
    let odd: Vec<String> = all.keys().filter(|path| !plain(path)).cloned().collect();
    if let Some(first) = odd.first() {
        let more = if odd.len() > 1 { format!(" and {} more like it", odd.len() - 1) } else { String::new() };
        made.notes.insert(format!("assets/{first}{more} left out, as Java's game does: it has other letters in its name than small ones"));
        all.retain(|path, _| plain(path));
    }
    for (path, file) in &all {
        let contents = match read(file) {
            Ok(contents) => contents,
            Err(why) => {
                made.notes.insert(why);
                continue;
            }
        };
        let is_json = path.ends_with(".json") || path.ends_with(".mcmeta");
        // (The game reads some that are not quite JSON.)
        let contents = match is_json && serde_json::from_slice::<serde::de::IgnoredAny>(&contents).is_err() {
            true => match loose(&contents) {
                Some(value) => value.to_string().into_bytes(),
                None => {
                    made.notes.insert(format!("{file} is left out: it is not JSON"));
                    continue;
                }
            },
            false => contents,
        };
        made.files.push(PackFile { edition: PackEdition::Java, path: path.clone(), contents });
    }
    let have = |path: &str| all.get(path).and_then(|file| read(file).ok());
    let value = |path: &str| have(path).and_then(|bytes| loose(&bytes));
    let bedrock = |path: String, contents: Vec<u8>| PackFile { edition: PackEdition::Bedrock, path, contents };

    let picture = |name: &str| {
        let path = format!("minecraft/textures/{name}.png");
        let bytes = have(&path)?;
        Some((bytes, value(&format!("{path}.mcmeta")).as_ref().and_then(moves)))
    };
    for path in all.keys() {
        let Some(language) = path.split_once("/lang/").and_then(|(_, file)| file.strip_suffix(".json")) else { continue };
        let words = made.rest.words.entry(language.to_string()).or_default();
        let texts = value(path).unwrap_or_default();
        words.extend(texts.as_object().into_iter().flatten().filter_map(|(key, text)| Some((key.clone(), text.as_str()?.to_string()))));
    }

    let names: Vec<&str> = all.keys().filter_map(|p| p.strip_prefix("minecraft/textures/")?.strip_suffix(".png")).collect();
    let Bedrocks { files, books, notes } = repaint::bedrock_files(&names, &picture);
    made.pictures = files.len();
    made.notes.extend(notes);
    made.files.extend(files.into_iter().map(|(path, contents)| bedrock(path, contents)));
    if !books.is_empty() {
        made.files.push(bedrock(FLIPBOOKS.into(), Value::Array(books).to_string().into_bytes()));
    }

    let languages: Vec<&str> = all.keys().filter_map(|p| p.strip_prefix("minecraft/lang/")?.strip_suffix(".json")).collect();
    if !languages.is_empty() {
        let names = names_of_texts();
        for language in languages {
            let Some(theirs) = super::languages::BEDROCK.iter().find(|b| b.eq_ignore_ascii_case(language)) else { continue };
            let texts = value(&format!("minecraft/lang/{language}.json")).unwrap_or_default();
            let mut file = String::new();
            for (key, text) in texts.as_object().into_iter().flatten().filter_map(|(k, t)| Some((k, t.as_str()?))) {
                for name in names(key) {
                    file.push_str(&format!("{name}={}\n", text.replace('\n', " ")));
                    made.texts += 1;
                }
            }
            if !file.is_empty() {
                made.files.push(bedrock(format!("texts/{theirs}.lang"), file.into_bytes()));
            }
        }
    }

    sounds(&all, &have, &value, &mut made);
    letters(&have, &value, &mut made);
    made.items = all.keys().filter(|p| super::item_looks::is_told_of(p)).count();
    if all.keys().any(|p| p.starts_with("minecraft/models/block/") || p.starts_with("minecraft/blockstates/")) {
        made.notes.insert("other shapes for the game's own blocks (models/block/, blockstates/) are for Java players only".into());
    }
    Ok(made)
}

/// The data pack that is in it as well. Vanilla's own reader says which of its folders count (`packmeta`).
fn data(names: &[String], root: &str, about: &Value, read: &Files, made: &mut Made) {
    let folders = match packmeta::overlays(about) {
        Ok(folders) => folders,
        Err(why) => {
            made.notes.insert(format!("the data pack in it (data/) is left out: {META} says it wrong: {why}"));
            return;
        }
    };
    for (path, file) in layers(names, root, &folders, "data/") {
        match read(&file) {
            Ok(contents) => made.rest.world.push(WorldFile { path, contents, mode: WorldFileMode::Replace }),
            Err(why) => {
                made.notes.insert(why);
            }
        }
    }
    made.rest.filter = about.get("filter").map(|filter| json!({ "filter": filter }));
    let experiments = about["features"]["enabled"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let experiments: Vec<&str> = experiments.filter(|e| !matches!(*e, "vanilla" | "minecraft:vanilla")).collect();
    if !experiments.is_empty() {
        made.notes.insert(format!("it is made for a world with experiments: {}", experiments.join(", ")));
    }
}

/// What Bedrock calls the texts that Java has under a key: those that say the same in English, of the same kind of thing.
fn names_of_texts() -> impl Fn(&str) -> Vec<String> {
    let plain = |text: &str| text.replace("%d", "%s").replace("$d", "$s").trim().to_string();
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let theirs = game_file("texts/en_US.lang").unwrap_or_default();
    for line in String::from_utf8_lossy(&theirs).lines().filter(|l| !l.starts_with("##")) {
        let Some((key, text)) = line.split_once('=') else { continue };
        let text = text.split_once("\t").map_or(text, |(text, _)| text);
        found.entry(plain(text)).or_default().push(key.trim_start_matches('\u{feff}').trim().to_string());
    }
    #[derive(PartialEq)]
    enum Kind {
        Item,
        Mob,
        Other,
    }
    let kind = |key: &str| match key.split('.').next() {
        Some("item" | "tile" | "block") if key.starts_with("item.minecraft.") || key.starts_with("block.minecraft.") || key.ends_with(".name") => Kind::Item,
        Some("entity") => Kind::Mob,
        _ => Kind::Other,
    };
    move |key| {
        let Some(english) = crate::text::lang().get(key).filter(|t| !t.is_empty()) else { return Vec::new() };
        found.get(&plain(english)).into_iter().flatten().filter(|name| kind(name) == kind(key)).cloned().collect()
    }
}

/// Sounds: the pack's own (`cool:boom`), others in place of the game's by their names, and files called like the game's own.
fn sounds(all: &BTreeMap<String, String>, have: &dyn Fn(&str) -> Option<Vec<u8>>, value: &dyn Fn(&str) -> Option<Value>, made: &mut Made) {
    let spaces: Vec<&str> = all.keys().filter_map(|p| p.strip_suffix("/sounds.json")).filter(|s| !s.contains('/')).collect();
    let files: Vec<&str> = all.keys().filter_map(|p| p.strip_prefix("minecraft/sounds/")?.strip_suffix(".ogg")).collect();
    if spaces.is_empty() && files.is_empty() {
        return;
    }
    let theirs = game_file("sounds/sound_definitions.json").and_then(|f| loose(&f)).unwrap_or_default();
    let theirs = theirs.get("sound_definitions").unwrap_or(&theirs);
    let name_of = |one: &Value| one.as_str().or_else(|| one["name"].as_str()).map(str::to_string);
    let known: BTreeSet<String> =
        theirs.as_object().into_iter().flatten().flat_map(|(_, about)| about["sounds"].as_array().into_iter().flatten().filter_map(name_of)).collect();
    let mut put: BTreeSet<String> = BTreeSet::new();
    let mut file = |from: &str, to: String, made: &mut Made| {
        if !put.insert(to.clone()) {
            return true;
        }
        have(from).map(|contents| made.files.push(PackFile { edition: PackEdition::Bedrock, path: to, contents })).is_some()
    };
    for name in files {
        let theirs = format!("sounds/{name}");
        if known.contains(&theirs) && file(&format!("minecraft/sounds/{name}.ogg"), format!("{theirs}.ogg"), made) {
            made.sounds += 1;
        }
    }
    let mut out = Map::new();
    for space in spaces {
        let list = value(&format!("{space}/sounds.json")).unwrap_or_default();
        for (event, about) in list.as_object().into_iter().flatten() {
            let own = space != "minecraft";
            let name = match own {
                true => format!("{space}:{event}"),
                false => {
                    let name = crate::bedrock::sounds::bedrock(event).0.to_string();
                    // (One of Bedrock's may be several of Java's: it takes the place of the one that is most like it.)
                    if theirs.get(&name).is_none() || crate::bedrock::sounds::java(&name).is_some_and(|java| java != event) {
                        continue;
                    }
                    name
                }
            };
            let was = theirs.get(&name).filter(|_| !own);
            let mut sounds = Vec::new();
            if !about["replace"].as_bool().unwrap_or(false) {
                sounds.extend(was.and_then(|w| w["sounds"].as_array()).cloned().unwrap_or_default());
            }
            let before = sounds.len();
            for one in about["sounds"].as_array().into_iter().flatten() {
                let Some(id) = name_of(one).filter(|_| one["type"].as_str().is_none_or(|t| t == "file")) else { continue };
                let (of, path) = id.split_once(':').unwrap_or(("minecraft", &id));
                let there = format!("{of}/sounds/{path}.ogg");
                let called = match (all.contains_key(&there), of) {
                    (true, _) => {
                        let called = format!("sounds/{of}/{path}");
                        if !file(&there, format!("{called}.ogg"), made) {
                            continue;
                        }
                        called
                    }
                    // One of the game's own, which is called the same there.
                    (false, "minecraft") if known.contains(&format!("sounds/{path}")) => format!("sounds/{path}"),
                    _ => continue,
                };
                let mut entry = json!({ "name": called });
                for key in ["volume", "pitch", "weight", "stream"] {
                    if let Some(v) = one.get(key).filter(|v| v.is_number() || v.is_boolean()) {
                        entry[key] = v.clone();
                    }
                }
                sounds.push(entry);
            }
            if sounds.len() == before {
                continue;
            }
            let mut entry = was.cloned().unwrap_or_else(|| json!({ "category": "neutral" }));
            entry["sounds"] = Value::Array(sounds);
            out.insert(name, entry);
            made.sounds += 1;
        }
    }
    if !out.is_empty() {
        let file = json!({ "format_version": "1.20.20", "sound_definitions": out });
        made.files.push(PackFile { edition: PackEdition::Bedrock, path: "sounds/sound_definitions.json".into(), contents: file.to_string().into_bytes() });
    }
}

/// The side of one letter's place on a page for Bedrock, at the most.
const LARGEST_LETTER: u32 = 64;

/// Signs that texts show in between (`\uE100`): Java's fonts name a picture for each, Bedrock has pages of 256.
fn letters(have: &dyn Fn(&str) -> Option<Vec<u8>>, value: &dyn Fn(&str) -> Option<Value>, made: &mut Made) {
    let font = value("minecraft/font/default.json").unwrap_or_default();
    // Each letter's picture, by its number.
    let mut drawn: BTreeMap<u32, Image> = BTreeMap::new();
    for one in font["providers"].as_array().into_iter().flatten().filter(|p| p["type"].as_str().is_some_and(|t| t.trim_start_matches("minecraft:") == "bitmap"))
    {
        let Some((space, path)) = one["file"].as_str().map(|f| f.split_once(':').unwrap_or(("minecraft", f))) else { continue };
        let rows: Vec<Vec<char>> = one["chars"].as_array().into_iter().flatten().filter_map(|r| Some(r.as_str()?.chars().collect())).collect();
        let columns = rows.first().map_or(0, Vec::len);
        let own = |c: &char| (0xe000..=0xf8ff).contains(&(*c as u32));
        if columns == 0 || rows.iter().any(|r| r.len() != columns) || !rows.iter().flatten().any(own) {
            continue;
        }
        let Some(page) = have(&format!("{space}/textures/{path}")).and_then(|png| Image::decode_png_within(&png, 8192).ok()) else { continue };
        let (w, h) = (page.w / columns as u32, page.h / rows.len() as u32);
        if w == 0 || h == 0 {
            continue;
        }
        for (y, x, c) in rows.iter().enumerate().flat_map(|(y, row)| row.iter().enumerate().map(move |(x, c)| (y as u32, x as u32, c))).filter(|(.., c)| own(c))
        {
            // (Of a letter that is there twice the first one counts.)
            drawn.entry(*c as u32).or_insert_with(|| {
                let mut letter = Image::new(w, h);
                letter.blit(&page, [x * w, y * h, w, h], [0, 0, w, h], false);
                letter
            });
        }
    }
    let pages: BTreeSet<u32> = drawn.keys().map(|c| c >> 8).collect();
    for page in pages {
        let name = format!("font/glyph_{page:02X}.png");
        let on_it = || drawn.range(page << 8..(page + 1) << 8);
        if page < 0xe2 {
            made.notes.insert(format!(
                "for Bedrock players its signs from U+{page:02X}00 on take the place of the game's own, which shows buttons of controllers and the like with them: from U+E200 on all are free"
            ));
        }
        let cell = on_it().map(|(_, l)| l.w.max(l.h)).max().unwrap_or(16).clamp(16, LARGEST_LETTER).next_power_of_two();
        let mut sheet = Image::new(cell * 16, cell * 16);
        for (c, letter) in on_it() {
            let (x, y) = ((c & 15) * cell, (c >> 4 & 15) * cell);
            // As tall as the line, unless it is wider than that.
            let (w, h) = match letter.w > letter.h {
                true => (cell, (letter.h * cell / letter.w).max(1)),
                false => ((letter.w * cell / letter.h).max(1), cell),
            };
            sheet.blit(letter, [0, 0, letter.w, letter.h], [x, y + (cell - h) / 2, w, h], false);
        }
        made.files.push(PackFile { edition: PackEdition::Bedrock, path: name, contents: sheet.encode_png() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(files: &[(&str, &str)]) -> Result<Made, String> {
        let names: Vec<String> = files.iter().map(|(n, _)| n.to_string()).collect();
        read(&names, &|name| files.iter().find(|(n, _)| *n == name).map(|(_, text)| text.as_bytes().to_vec()).ok_or_else(|| format!("there is no {name}")))
    }

    #[test]
    fn folders_for_other_versions_of_the_game_are_not_looked_into() {
        let format = u64::from(crate::java::RESOURCE_PACK_FORMAT);
        let meta = json!({ "pack": { "pack_format": 1 }, "overlays": { "entries": [
            { "directory": "all", "formats": [1, 9999] },
            { "directory": "old", "formats": { "min_inclusive": 1, "max_inclusive": 30 } },
            { "directory": "now", "min_format": [format, 0], "max_format": format },
            { "directory": "next", "min_format": format + 1, "max_format": format + 9 },
            { "directory": "one", "formats": 15 },
        ] } });
        let meta = meta.to_string();
        let names = ["all", "old", "now", "next", "one"].map(|of| format!("Pack/{of}/assets/cool/{of}.txt"));
        let mut files = vec![("Pack/pack.mcmeta", meta.as_str()), ("Pack/assets/cool/both.txt", "0"), ("Pack/now/assets/cool/both.txt", "1")];
        files.extend(names.iter().map(|n| (n.as_str(), "")));
        let made = made(&files).unwrap();
        let found: Vec<(&str, &[u8])> = made.files.iter().map(|f| (f.path.as_str(), f.contents.as_slice())).collect();
        assert_eq!(found, [("cool/all.txt", b"".as_slice()), ("cool/both.txt", b"1"), ("cool/now.txt", b"")]);
    }

    #[test]
    fn a_pack_with_something_wrong_does_what_it_can() {
        let why = |files: &[(&str, &str)]| made(files).err().unwrap_or_default();
        assert!(why(&[("assets/a.txt", "")]).contains("no pack.mcmeta"));
        assert!(why(&[("pack.mcmeta", "{"), ("assets/a/b.txt", "")]).contains("not JSON"));
        assert!(why(&[("pack.mcmeta", "{}"), ("other/a/b.json", "{}")]).contains("no assets/"));
        assert!(why(&[("pack.mcmeta", r#"{"overlays": {}}"#), ("data/a/b.json", "{}")]).contains("No key entries"));
        let made = made(&[
            ("pack.mcmeta", "{}"),
            ("assets/minecraft/models/a.json", "// a word\n{\"a\": 1}"),
            ("assets/minecraft/models/b.json", "{\"a\":"),
            ("assets/minecraft/models/c.json", "{\"a\":2}\n}"),
            ("assets/minecraft/models/.DS_Store", "x"),
            ("assets/minecraft/models/d copy.json", "{}"),
            ("assets/minecraft/textures/block/stone.png", "no picture"),
        ])
        .unwrap();
        assert_eq!(
            made.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["minecraft/models/a.json", "minecraft/models/c.json", "minecraft/textures/block/stone.png"]
        );
        assert_eq!((made.files[0].contents.as_slice(), made.files[1].contents.as_slice()), (b"{\"a\":1}".as_slice(), b"{\"a\":2}".as_slice()));
        let notes = format!("{:?}", made.notes);
        assert!(
            made.notes.len() == 3
                && notes.contains("b.json is left out")
                && notes.contains("models/d copy.json left out")
                && !notes.contains("DS_Store")
                && notes.contains("textures/blocks/stone is not changed"),
            "{notes}"
        );
    }

    #[test]
    fn a_data_pack_can_be_in_it() {
        let meta = json!({
            "pack": { "description": "" },
            "filter": { "block": [{ "namespace": "minecraft", "path": "recipe/.*" }] },
            "features": { "enabled": ["minecraft:vanilla", "redstone_experiments"] },
            "overlays": { "entries": [
                { "directory": "now", "formats": [1, 9999], "min_format": 1, "max_format": 9999 },
                { "directory": "old", "formats": [1, 30], "min_format": 1, "max_format": 30 },
            ] },
        });
        let meta = meta.to_string();
        let files = [
            ("P/pack.mcmeta", meta.as_str()),
            ("P/data/cool/function/a.mcfunction", "say 1"),
            ("P/data/cool/function/b.mcfunction", "say 2"),
            ("P/now/data/cool/function/b.mcfunction", "say 3"),
            ("P/old/data/cool/function/a.mcfunction", "say 4"),
            ("P/data/.DS_Store", ""),
            ("P/assets/cool/lang/en_us.json", r#"{"item.cool.wand": "Wand", "odd": 1}"#),
            ("P/assets/other/lang/en_us.json", r#"{"item.other": "Other"}"#),
        ];
        let Rest { world, filter, words } = made(&files).map(|m| m.rest).unwrap();
        let world: Vec<(&str, &[u8])> = world.iter().map(|f| (f.path.as_str(), f.contents.as_slice())).collect();
        assert_eq!(world, [("cool/function/a.mcfunction", b"say 1".as_slice()), ("cool/function/b.mcfunction", b"say 3")]);
        assert_eq!(filter.unwrap()["filter"]["block"][0]["namespace"], "minecraft");
        assert_eq!(words["en_us"], BTreeMap::from([("item.cool.wand".to_string(), "Wand".to_string()), ("item.other".into(), "Other".into())]));
        // It needs no other half.
        let alone = made(&files[..2]).unwrap();
        assert_eq!((alone.files.len(), alone.rest.world.len()), (0, 1));
        assert!(format!("{:?}", alone.notes).contains("experiments: redstone_experiments"));
    }

    #[test]
    fn it_says_how_pictures_move() {
        assert!(moves(&json!({ "texture": { "blur": true } })).is_none());
        let still = moves(&json!({ "animation": {} })).unwrap();
        assert_eq!((still.ticks, still.blend, still.order.len()), (1, false, 0));
        let odd = moves(&json!({ "animation": { "frametime": 4, "interpolate": true, "frames": [2, { "index": 0, "time": 8 }, { "index": 1 }] } })).unwrap();
        assert_eq!((odd.ticks, odd.blend, odd.order), (4, true, vec![2, 0, 0, 1]));
    }

    #[test]
    fn its_file_says_what_it_is_called() {
        let meta = r#"{"pack": {"description": ["§aGreen ", {"text": "and", "extra": [" more"]}]}}"#;
        let named = |file: &str| about(Path::new(file), &["x/pack.mcmeta".into()], &|_| Ok(meta.as_bytes().to_vec()));
        assert_eq!(named("plugins/cool=Cool_Pack-1.4.zip"), json!({ "name": "Cool Pack-1.4", "description": "Green and more", "version": "1.4" }));
        assert_eq!(named("plugins/§lCool.zip")["name"], "Cool");
        assert_eq!(named("plugins/§lCool.zip")["version"], "1.0.0");
    }
}
