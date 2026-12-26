//! Bedrock add-ons as plugins: a `.mcaddon` or `.mcpack` file in the plugins folder, as it is downloaded.
//! What it adds is there for players of both editions, and nobody has to download it.
//!
//! What runs scripts makes a plugin of it (plugin-sdk/js/scripts/addon). Here is what it cannot do itself:
//! read the file, its pictures, and Flint's lists of what Bedrock calls the things that Java has as well.

use super::java_pack;
use super::moving;
use super::powers::{Power, Powers};
use super::watch;
use crate::data::bedrock_states;
use crate::data::blocks::registry;
use crate::game::plugin_packs::Look;
use crate::game::sim::{ZipFile, state_string};
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The most there can be in an add-on, and in one of its files.
const MOST_FILES: usize = 65_536;
const MOST: usize = 1 << 30;
const MOST_IN_ONE: usize = 64 << 20;

/// How many folders deep an add-on that is not packed is looked through.
const DEEPEST: u32 = 12;

/// The larger side a picture can have here.
const LARGEST: u32 = 1024;

fn ends_in(name: &str, endings: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    endings.iter().any(|e| name.ends_with(e))
}

/// Whether something in the plugins folder is an add-on, or a resource pack for Java's game, by its name.
pub fn is_one(file: &Path) -> bool {
    file.file_name().is_some_and(|n| ends_in(&n.to_string_lossy(), &[".mcaddon", ".mcpack", ".zip"]))
}

/// The files of an add-on, by their paths in it.
pub struct Pack {
    files: BTreeMap<String, Place>,
    zips: Vec<ZipFile>,
    /// The files it was read from: more than one if its packs came as files of their own.
    pub from: Vec<PathBuf>,
}

enum Place {
    Disk(PathBuf),
    /// In which of the zip files, and where there.
    Zip(usize, usize),
}

impl Pack {
    /// The add-on in this file, or in the folder of that name, which is one that was unpacked.
    pub fn open(file: &Path) -> Result<Pack, String> {
        let mut pack = Pack::nothing();
        if file.is_dir() {
            pack.add_folder(file, "", DEEPEST)?;
        } else {
            let zip = std::fs::read(file).map_err(|e| format!("cannot be read: {e}"))?;
            pack.add_zip(zip, "", &mut 0)?;
        }
        pack.from.push(file.into());
        if pack.top("manifest.json").is_none() && !pack.is_java() {
            let either = "neither a manifest.json, as add-ons for Bedrock have, nor a pack.mcmeta, as resource packs for Java have";
            return Err(match ends_in(&file.to_string_lossy(), &[".zip"]) {
                true => format!("this is no plugin: there is {either}, in it"),
                false => "this is no add-on: there is no manifest.json in it".into(),
            });
        }
        Ok(pack)
    }

    /// How many folders deep the first file of that name lies.
    fn top(&self, name: &str) -> Option<usize> {
        self.files.keys().filter(|f| f.rsplit('/').next() == Some(name)).map(|f| f.matches('/').count()).min()
    }

    /// It is no add-on but a resource pack for Java's game.
    pub fn is_java(&self) -> bool {
        self.top(java_pack::META).is_some_and(|java| self.top("manifest.json").is_none_or(|bedrock| java < bedrock))
    }

    fn nothing() -> Pack {
        Pack { files: BTreeMap::new(), zips: Vec::new(), from: Vec::new() }
    }

    /// The add-on in this file, with the packs it needs that lie beside it as files of their own (`.mcpack`).
    pub fn whole(file: &Path) -> Result<Pack, String> {
        let mut pack = Pack::open(file)?;
        let beside: Vec<PathBuf> = single(file).then(|| packs_in(file.parent()?)).flatten().unwrap_or_default();
        let mut needs = pack.about().needs;
        let mut unpacked = 0;
        let mut others = Vec::new();
        for other in beside.iter().filter(|f| *f != file) {
            let Ok(about) = Pack::open(other).map(|p| p.about()) else { continue };
            if about.ids.iter().any(|id| needs.contains(id)) {
                needs.extend(about.needs);
                others.push(other.clone());
            }
        }
        if !others.is_empty() {
            // (Each in a folder of its own.)
            pack = Pack::nothing();
            for (n, file) in std::iter::once(file).chain(others.iter().map(PathBuf::as_path)).enumerate() {
                let zip = std::fs::read(file).map_err(|e| format!("{} cannot be read: {e}", file.display()))?;
                pack.add_zip(zip, &format!("{n}/"), &mut unpacked)?;
                pack.from.push(file.into());
            }
        }
        Ok(pack)
    }

    /// What its manifests say of its packs.
    fn about(&self) -> About {
        let mut about = About { data: false, ids: Vec::new(), needs: Vec::new() };
        for file in self.files.keys().filter(|f| f.rsplit('/').next() == Some("manifest.json")) {
            let text = self.read(file).unwrap_or_default();
            let text = String::from_utf8_lossy(&text);
            about.data |= ["\"data\"", "\"script\"", "\"javascript\""].iter().any(|kind| text.contains(kind));
            let (own, needs) = text.split_once("\"dependencies\"").unwrap_or((&text, ""));
            // (Which stand in any order: what comes after them is the packs' own.)
            let mut open = 0;
            let end = needs.char_indices().find(|(_, c)| {
                open += (*c == '[') as i32 - (*c == ']') as i32;
                *c == ']' && open <= 0
            });
            let (needs, more) = needs.split_at(end.map_or(needs.len(), |(at, _)| at));
            about.needs.extend(uuids(needs));
            about.ids.extend(uuids(own).chain(uuids(more)));
        }
        about
    }

    fn add(&mut self, name: String, place: Place) -> Result<(), String> {
        self.files.insert(name, place);
        if self.files.len() > MOST_FILES { Err(format!("it has more than {MOST_FILES} files")) } else { Ok(()) }
    }

    fn add_folder(&mut self, folder: &Path, within: &str, levels: u32) -> Result<(), String> {
        for file in std::fs::read_dir(folder).map_err(|e| format!("{} cannot be read: {e}", folder.display()))?.flatten() {
            let (path, name) = (file.path(), format!("{within}{}", file.file_name().to_string_lossy()));
            match path.is_dir() {
                true if levels > 0 => self.add_folder(&path, &format!("{name}/"), levels - 1)?,
                true => {}
                false => self.add(name, Place::Disk(path))?,
            }
        }
        Ok(())
    }

    /// `unpacked`: how much there is in it so far.
    fn add_zip(&mut self, zip: Vec<u8>, within: &str, unpacked: &mut usize) -> Result<(), String> {
        let zip = ZipFile::new(zip).map_err(|e| format!("it is damaged, or no add-on: {e}"))?;
        let at = self.zips.len();
        let mut packed = Vec::new();
        for (n, (name, size)) in zip.files().enumerate() {
            *unpacked = unpacked.saturating_add(size);
            if *unpacked > MOST {
                return Err(format!("there is more than {} MB in it", MOST >> 20));
            }
            // (Some programs of Windows write the paths its way.)
            let name = name.replace('\\', "/");
            if name.ends_with('/') || name.starts_with("__MACOSX/") {
                continue;
            }
            // An add-on often holds its packs as files of their own.
            if within.is_empty() && ends_in(&name, &[".mcpack", ".mcaddon", ".zip"]) {
                packed.push((n, name));
            } else {
                self.add(format!("{within}{name}"), Place::Zip(at, n))?;
            }
        }
        self.zips.push(zip);
        for (n, name) in packed {
            let inner = self.zips[at].read_up_to(n, MOST_IN_ONE).ok_or_else(|| format!("{name} in it is damaged"))?;
            self.add_zip(inner, &format!("{name}/"), unpacked)?;
        }
        Ok(())
    }

    pub fn names(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let damaged = || format!("{name} is damaged or too large");
        match self.files.get(name).ok_or_else(|| format!("there is no {name}"))? {
            Place::Zip(zip, n) => self.zips[*zip].read_up_to(*n, MOST_IN_ONE).ok_or_else(damaged),
            Place::Disk(path) if path.metadata().is_ok_and(|m| m.len() > MOST_IN_ONE as u64) => Err(damaged()),
            Place::Disk(path) => std::fs::read(path).map_err(|e| format!("{name} cannot be read: {e}")),
        }
    }

    /// The id of the plugin this is: what stands before the colon in the names of most of its things, which stays the
    /// same from one version to the next. Or what its owner put before a `=` in the file's name (`gems=Cool Pack.mcaddon`).
    pub fn id(&self, file: &Path) -> Result<String, String> {
        let stem = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some((id, _)) = stem.split_once('=') {
            let id = id.trim();
            return super::valid_name(id)
                .then(|| id.to_string())
                .ok_or_else(|| format!("\"{id}\" before the = in its name can be no plugin's id: lowercase letters, digits, - and _"));
        }
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        let java = self.is_java();
        let of_things = |f: &str| !java && ["items/", "blocks/", "entities/", "entity/"].iter().any(|of| f.starts_with(of) || f.contains(&format!("/{of}")));
        for file in self.files.keys().filter(|f| f.ends_with(".json") && of_things(f)) {
            let text = self.read(file).unwrap_or_default();
            if let Some((space, _)) = identifier(&String::from_utf8_lossy(&text)).and_then(|id| id.split_once(':')).filter(|(space, _)| *space != "minecraft") {
                *names.entry(as_id(space)).or_default() += 1;
            }
        }
        // (Of those that are named as often, the first.)
        let most = names.into_iter().rev().max_by_key(|(_, n)| *n).map(|(space, _)| space);
        // (Nor does an id by the file's name say which version it is.)
        let named = super::updates::pack_name(&stem);
        let id = most.unwrap_or_else(|| if java { pack_id(&named) } else { as_id(&named) });
        super::valid_name(&id)
            .then_some(id)
            .ok_or_else(|| "nothing in it says what it is called: put an id and a = before its name, as in gems=pack.mcaddon".into())
    }
}

/// What an add-on's scripts may do beyond the game itself, by the names that Bedrock's calls have. Without scripts: nothing.
pub fn powers(pack: &Pack) -> Powers {
    const CALLS: [(&str, Power); 12] = [
        ("runCommand", Power::Commands),
        ("runCommandAsync", Power::Commands),
        ("queue_command", Power::Commands),
        ("addTag", Power::Commands),
        ("removeTag", Power::Commands),
        ("setDifficulty", Power::Commands),
        ("calculateClosestBiomeFromSeed", Power::Commands),
        ("findClosestBiome", Power::Commands),
        ("placeJigsaw", Power::Commands),
        ("placeJigsawStructure", Power::Commands),
        ("gameRules", Power::Settings),
        ("transferPlayer", Power::Transfers),
    ];
    let mut found = Powers::NONE;
    if !pack.files.keys().any(|f| f.ends_with(".js")) {
        return found;
    }
    // (What a mob's events do can be a command too, and scripts set them off.)
    for file in pack.files.keys().filter(|f| f.ends_with(".js") || (f.ends_with(".json") && f.contains("entities/"))) {
        let text = pack.read(file).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if let Some((_, power)) = CALLS.iter().find(|(call, _)| *call == word) {
                let _ = found.add(*power);
            }
        }
    }
    found
}

struct About {
    /// One of them is a behaviour pack.
    data: bool,
    ids: Vec<String>,
    /// The packs they cannot do without.
    needs: Vec<String>,
}

fn uuids(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split("\"uuid\"")
        .skip(1)
        .filter_map(|after| Some(after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split_once('"')?.0.to_lowercase()))
}

/// Whether it is one pack in a file, which may be only a part of an add-on.
fn single(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("mcpack")) && file.is_file()
}

fn packs_in(folder: &Path) -> Option<Vec<PathBuf>> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).filter(|p| single(p)).collect();
    all.sort();
    Some(all)
}

/// Of the files in the plugins folder, takes out the packs that belong to an add-on whose behaviour pack is a file of its
/// own beside them: they come with that one (`Pack::whole`).
pub fn without_parts(files: &mut Vec<PathBuf>) {
    let singles: Vec<(PathBuf, About)> = files.iter().filter(|f| single(f)).filter_map(|f| Some((f.clone(), Pack::open(f).ok()?.about()))).collect();
    if singles.len() < 2 {
        return;
    }
    let needed = |about: &About| singles.iter().any(|(_, other)| other.data && about.ids.iter().any(|id| other.needs.contains(id)));
    let parts: Vec<&PathBuf> = singles.iter().filter(|(_, about)| !about.data && needed(about)).map(|(file, _)| file).collect();
    files.retain(|f| !parts.contains(&f));
}

/// The files of an add-on that is a folder.
pub fn files_of(folder: &Path) -> Vec<PathBuf> {
    let mut pack = Pack::nothing();
    let _ = pack.add_folder(folder, "", DEEPEST);
    pack.files.into_values().filter_map(|place| if let Place::Disk(path) = place { Some(path) } else { None }).collect()
}

/// How its files look now: the one it is, or all that are in its folder.
pub fn look(file: &Path) -> Look {
    watch::looks(if file.is_dir() { files_of(file) } else { vec![file.into()] })
}

/// The data pack that is in a pack for Java's game, read for nothing but itself.
pub fn data_pack(file: &Path) -> Result<java_pack::Rest, String> {
    let pack = Pack::whole(file)?;
    java_pack::for_server(&pack.names(), &|name| pack.read(name))
        .ok_or_else(|| format!("there is no data pack in it ({} and data/) that can be read", java_pack::META))
}

/// The first `"identifier": "..."` in a file. (Comments are allowed in these, and all else that is no JSON.)
fn identifier(text: &str) -> Option<&str> {
    let after = text.split_once("\"identifier\"")?.1.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    after.split_once('"').map(|(id, _)| id)
}

/// A name as a plugin's id can be.
pub fn as_id(name: &str) -> String {
    id_within(name, 32)
}

/// The same for a pack for Java, whose name is all there is to tell it from the pack beside it (`...-resources`).
pub fn pack_id(name: &str) -> String {
    id_within(name, 64)
}

fn id_within(name: &str, most: usize) -> String {
    let plain: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let words: Vec<&str> = plain.split('_').filter(|w| !w.is_empty()).collect();
    words.join("_").chars().take(most).collect()
}

/// What Java calls an item (or a block, as an item) of Bedrock's, by its name of today or of older versions.
pub fn java_item(name: &str, data: u32) -> Option<String> {
    let plain = name.strip_prefix("minecraft:").unwrap_or(name).to_lowercase();
    crate::bedrock::java_item(&plain, data as u16).map(|n| format!("minecraft:{n}"))
}

/// What Java calls the potion in one of Bedrock's bottles, by its number.
pub fn java_potion(number: u32) -> Option<String> {
    crate::bedrock::potion_name(number).map(str::to_string)
}

/// What Bedrock calls one of Java's items (`minecraft:beef`).
pub fn bedrock_item(name: &str) -> Option<String> {
    let id = crate::data::items::item_id(name.strip_prefix("minecraft:").unwrap_or(name))?;
    crate::bedrock::item_name(id).map(str::to_string)
}

/// Java's block for one of Bedrock's and its states as JSON: `minecraft:oak_log[axis=x]` for `minecraft:oak_log` and
/// `{"pillar_axis": "x"}`. What the states leave out is as it usually is.
pub fn java_block(name: &str, states: &str) -> Option<String> {
    let mut all = Compound::new();
    if let Ok(Value::Object(given)) = serde_json::from_str(states) {
        for (state, value) in given {
            let value = match value {
                Value::Bool(is) => Tag::Byte(is as i8),
                Value::Number(n) => Tag::Int(n.as_i64()? as i32),
                Value::String(s) => Tag::String(s),
                _ => return None,
            };
            all.insert(state, value);
        }
    }
    let mut block = Compound::new();
    block.insert("name", Tag::String(name.to_string()));
    block.insert("states", Tag::Compound(all));
    crate::world::building::state_of_bedrock(&block).map(state_string)
}

/// An add-on's function whose lines name blocks as Bedrock does, between two marks: `\x01minecraft:oak_log {"pillar_axis":"x"}\x02`,
/// or without the states where any will do. (What a plugin brings is asked for before there are any blocks, see api/ids.js.)
pub fn blocks_named(text: Cow<str>) -> Cow<str> {
    if !text.contains('\x01') {
        return text;
    }
    let line = |line: &str| {
        let mut out = String::new();
        let mut rest = line;
        while let Some((before, (named, after))) = rest.split_once('\x01').and_then(|(b, r)| Some((b, r.split_once('\x02')?))) {
            let (name, states) = named.split_once(' ').unwrap_or((named, ""));
            let Some(block) = java_block(name, states) else {
                log::warn!("a line of an add-on's function is left out, there is no block {name}: {}", line.replace(['\x01', '\x02'], ""));
                return String::new();
            };
            out += before;
            out += if states.is_empty() { block.split('[').next().unwrap_or_default() } else { &block };
            rest = after;
        }
        out + rest
    };
    Cow::Owned(text.lines().map(line).collect::<Vec<_>>().join("\n"))
}

/// The other way: what Bedrock calls one of the game's blocks, and its states as JSON.
pub fn bedrock_block(block: &str) -> Option<(String, String)> {
    let (name, given) = block.split_once('[').unwrap_or((block, "]"));
    let given: Vec<(&str, &str)> = given.trim_end_matches(']').split(',').filter_map(|p| p.split_once('=')).collect();
    let state = registry().state(name.strip_prefix("minecraft:").unwrap_or(name), |k| given.iter().find(|p| p.0 == k).map(|p| p.1))?;
    let found = bedrock_states::named(state)?;
    let states = found.compound("states")?.0.iter().map(|(state, value)| {
        let value = match value {
            Tag::Byte(is) => Value::Bool(*is != 0),
            Tag::String(s) => Value::String(s.to_string()),
            n => Value::from(n.as_i64().unwrap_or(0)),
        };
        (state.to_string(), value)
    });
    let states = Value::Object(states.collect());
    Some((found.str("name")?.to_string(), states.to_string()))
}

/// What Java calls a sound of Bedrock's: of several the first.
pub fn java_sound(name: &str) -> Option<String> {
    crate::bedrock::sounds::java(name).map(|n| format!("minecraft:{n}"))
}

/// The keys of Java's texts that say just this in English, for each.
pub fn java_keys(english: &[String]) -> Vec<Vec<String>> {
    // (Both games write numbers otherwise: `%d`, `%1$d`.)
    let plain = |text: &str| text.replace("%d", "%s").replace("$d", "$s").trim().to_string();
    let mut found: BTreeMap<String, Vec<String>> = english.iter().filter(|t| !t.is_empty()).map(|t| (plain(t), Vec::new())).collect();
    for (key, text) in crate::text::lang().iter() {
        if let Some(keys) = found.get_mut(&plain(text)) {
            keys.push(key.to_string());
        }
    }
    found.values_mut().for_each(|keys| keys.sort_unstable());
    english.iter().map(|t| found.get(&plain(t)).cloned().unwrap_or_default()).collect()
}

/// Whether there is such a file in the game's own data pack, without its ending: `worldgen/template_pool/trail_ruins/tower`,
/// `structure/trail_ruins/tower/one_room_1`.
pub fn java_has(path: &str) -> bool {
    path.strip_prefix("structure/").map_or_else(|| crate::vanilla::datapack().contains(path), |building| crate::vanilla::structures().contains(building))
}

/// Mojang could not be asked for a file.
static AWAY: AtomicBool = AtomicBool::new(false);

/// A file of Bedrock's own resource pack, or of its behaviour pack with that before its name
/// (`behavior_pack/entities/zombie.json`), which an add-on may name without bringing it. When Mojang cannot be reached,
/// nobody is made to wait for it again and again: what is missing then comes with the next start.
pub fn game_file(path: &str) -> Option<Vec<u8>> {
    const FOLDERS: [&str; 15] = [
        "biomes/",
        "fogs/",
        "behavior_pack/biomes/",
        "textures/",
        "models/",
        "animations/",
        "render_controllers/",
        "entity/",
        "attachables/",
        "sounds/",
        "texts/",
        "behavior_pack/entities/",
        "behavior_pack/loot_tables/",
        "behavior_pack/trading/",
        "behavior_pack/spawn_rules/",
    ];
    let fine = |b: u8| b.is_ascii_alphanumeric() || b"/_-.".contains(&b);
    let named = path.len() <= 200
        && path.bytes().all(fine)
        && !path.contains("..")
        && (FOLDERS.iter().any(|f| path.starts_with(f)) || ["blocks.json", "sounds.json", "biomes_client.json"].contains(&path));
    if !named {
        return None;
    }
    let path = if path.starts_with("behavior_pack/") { path.to_string() } else { format!("resource_pack/{path}") };
    let found = crate::vanilla::bedrock::file(&path, !AWAY.load(Relaxed));
    found.unwrap_or_else(|why| {
        if !AWAY.swap(true, Relaxed) {
            log::warn!("an add-on uses files of the game's that are not there yet, they are looked for again at the next start: {why}");
        }
        None
    })
}

/// Asks Mojang for these files of the game's, those that are not there yet, several at a time.
pub fn fetch(paths: &[String]) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..paths.len().min(8) {
            s.spawn(|| while paths.get(next.fetch_add(1, Relaxed)).is_some_and(|p| game_file(p).is_some() || !AWAY.load(Relaxed)) {});
        }
    });
}

/// What is in a PNG or TGA file.
pub fn image(bytes: &[u8]) -> Result<Image, String> {
    if bytes.starts_with(b"\x89PNG") {
        Image::decode_png_within(bytes, moving::MAX_HEIGHT)
    } else {
        targa(bytes).ok_or_else(|| "it is no PNG or TGA file".into())
    }
}

/// A picture of an add-on, as PNG or TGA, made what Flint can use: a PNG whose sides are at most `most` long. `how` it
/// gets there: `whole` as it is, `first` of several that lie below one another in it (which the game shows in turn) the
/// first, `square` that one drawn out to a square, `middle` the same but with nothing around it to make it one; whole
/// with every pixel there or not, `cut` those that are there by half, `any` those that are there at all, `full` each.
/// `column` is all of those that lie below one another, each drawn out to a square (or `first`, where they are too many
/// for Flint). And how large it was.
pub fn picture(bytes: &[u8], how: &str, most: u32) -> Result<(Vec<u8>, u32, u32), String> {
    let was = image(bytes)?;
    let (w, h) = (was.w, was.h);
    let mut now = was;
    if how == "column" && h > w && h % w == 0 {
        let side = w.next_power_of_two().clamp(16, most.clamp(16, LARGEST));
        if h / w <= moving::MAX_PICTURES && side * (h / w) <= moving::MAX_HEIGHT {
            let all = if side == w { now } else { now.scaled(side, side * (h / w)) };
            return Ok((all.encode_png(), w, h));
        }
    }
    // From how much of a pixel is there it counts as there.
    let there = match how {
        "cut" => Some(128),
        "any" => Some(1),
        "full" => Some(0),
        _ => None,
    };
    if let Some(from) = there {
        now.rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = if *a >= from { 255 } else { 0 });
    } else if how != "whole" && h > w && h % w == 0 {
        now = Image { w, h: w, rgba: now.rgba[..(w * w * 4) as usize].to_vec() };
    }
    if how == "middle" && now.w != now.h {
        let side = now.w.max(now.h);
        let mut around = Image::new(side, side);
        around.blit(&now, [0, 0, now.w, now.h], [(side - now.w) / 2, (side - now.h) / 2, now.w, now.h], false);
        now = around;
    }
    let most = most.clamp(1, LARGEST);
    let larger = now.w.max(now.h);
    let (nw, nh) = match how {
        // (As models have them: 16, 32, 64...)
        "square" => {
            let side = larger.next_power_of_two().clamp(16, most.max(16));
            (side, side)
        }
        _ if larger > most => ((now.w * most / larger).max(1), (now.h * most / larger).max(1)),
        _ => (now.w, now.h),
    };
    if (nw, nh) != (now.w, now.h) {
        now = now.scaled(nw, nh);
    }
    Ok((now.encode_png(), w, h))
}

/// A Truevision TGA file, which Bedrock takes as well: plain or run-length encoded, with 8 to 32 bits a pixel.
fn targa(d: &[u8]) -> Option<Image> {
    let u16_at = |i: usize| Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize);
    let (kind, map) = (*d.get(2)?, *d.get(1)? == 1);
    let (first, colours, map_bits) = (u16_at(3)?, u16_at(5)?, *d.get(7)? as usize);
    let (w, h, bits, about) = (u16_at(12)?, u16_at(14)?, *d.get(16)? as usize, *d.get(17)?);
    if w == 0 || h == 0 || w.max(h) > LARGEST as usize || !matches!(bits, 8 | 15 | 16 | 24 | 32) {
        return None;
    }
    let colour = |p: &[u8], bits: usize| -> Option<[u8; 4]> {
        Some(match bits {
            8 => [p[0], p[0], p[0], 255],
            15 | 16 => {
                let v = u16::from_le_bytes([p[0], p[1]]);
                let five = |s: u32| ((v >> s & 31) as u32 * 255 / 31) as u8;
                [five(10), five(5), five(0), if bits == 16 && about & 15 == 1 && v >> 15 == 0 { 0 } else { 255 }]
            }
            24 => [p[2], p[1], p[0], 255],
            32 => [p[2], p[1], p[0], p[3]],
            _ => return None,
        })
    };
    let mut at = 18 + *d.first()? as usize;
    let table = d.get(at..)?;
    let map_size = map_bits.div_ceil(8);
    if map {
        at += colours * map_size;
    }
    let size = bits.div_ceil(8);
    let one = |p: &[u8]| -> Option<[u8; 4]> {
        if kind & 7 != 1 {
            return colour(p, bits);
        }
        let n = if size == 2 { u16::from_le_bytes([p[0], p[1]]) as usize } else { p[0] as usize };
        let i = n.checked_sub(first)? * map_size;
        colour(table.get(i..i + map_size)?, map_bits)
    };
    let all = w * h;
    let mut pixels = Vec::with_capacity(all);
    match kind {
        1..=3 => {
            for p in d.get(at..at + all * size)?.chunks_exact(size) {
                pixels.push(one(p)?);
            }
        }
        9..=11 => {
            while pixels.len() < all {
                let head = *d.get(at)? as usize;
                let n = (head & 127) + 1;
                at += 1;
                if head & 128 != 0 {
                    let p = one(d.get(at..at + size)?)?;
                    pixels.extend(std::iter::repeat_n(p, n));
                    at += size;
                } else {
                    for p in d.get(at..at + n * size)?.chunks_exact(size) {
                        pixels.push(one(p)?);
                    }
                    at += n * size;
                }
            }
            pixels.truncate(all);
        }
        _ => return None,
    }
    let mut out = Image::new(w as u32, h as u32);
    for (i, p) in pixels.into_iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let x = if about & 16 != 0 { w - 1 - x } else { x };
        let y = if about & 32 != 0 { y } else { h - 1 - y };
        out.set(x as u32, y as u32, p);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = super::super::zip::Zip::new();
        files.iter().for_each(|(name, data)| out.file(name, data));
        out.finish()
    }

    #[test]
    fn an_add_on_is_read_packed_twice_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("flint-tests-addon-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("open.mcpack/items")).unwrap();
        let item = br#"{ /* one */ "minecraft:item": { "description": { "identifier" : "Cool_Gems:ruby" } } }"#;
        let inner = zip(&[("manifest.json", b"{}"), ("items/ruby.json", item)]);
        std::fs::write(dir.join("Cool Pack v1.2.mcaddon"), zip(&[("bp.mcpack", &inner), ("rp/manifest.json", b"{}"), ("rp\\a.txt", b"a")])).unwrap();
        std::fs::write(dir.join("open.mcpack/manifest.json"), "{}").unwrap();
        std::fs::write(dir.join("open.mcpack/items/x.json"), "nothing").unwrap();
        let packed = dir.join("Cool Pack v1.2.mcaddon");
        let pack = Pack::open(&packed).unwrap();
        assert_eq!(pack.names(), ["bp.mcpack/items/ruby.json", "bp.mcpack/manifest.json", "rp/a.txt", "rp/manifest.json"]);
        assert_eq!((pack.read("rp/a.txt"), pack.read("rp/b.txt")), (Ok(b"a".to_vec()), Err("there is no rp/b.txt".into())));
        assert_eq!(pack.id(&packed), Ok("cool_gems".into()));
        assert_eq!(pack.id(&dir.join("mine=Cool Pack.mcaddon")), Ok("mine".into()));
        assert!(pack.id(&dir.join("My Own=Cool Pack.mcaddon")).unwrap_err().contains("\"My Own\""));
        let open = Pack::open(&dir.join("open.mcpack")).unwrap();
        assert_eq!((open.names(), open.id(&dir.join("Open Ä (1).mcpack"))), (vec!["items/x.json".into(), "manifest.json".into()], Ok("open_1".into())));
        std::fs::write(&packed, zip(&[("a.txt", b"")])).unwrap();
        assert!(Pack::open(&packed).is_err_and(|e| e.contains("manifest.json")));
        std::fs::write(&packed, "no zip").unwrap();
        assert!(Pack::open(&packed).is_err_and(|e| e.contains("damaged")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn packs_that_came_as_files_of_their_own_are_one_add_on() {
        let dir = std::env::temp_dir().join(format!("flint-tests-packs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pack = |name: &str, kind: &str, own: &str, needs: &[&str]| {
            let needs: Vec<String> = needs.iter().map(|id| format!(r#"{{ "uuid" : "{id}", "version": [1, 0, 0] }}"#)).collect();
            let manifest = format!(
                r#"{{ "header": {{ "uuid": "{own}" }}, "dependencies": [{}], "modules": [{{ "type": "{kind}", "uuid": "{own}-m" }}] }}"#,
                needs.join(",")
            );
            let file = dir.join(name);
            std::fs::write(&file, zip(&[("manifest.json", manifest.as_bytes()), (&format!("{kind}.txt"), b"")])).unwrap();
            file
        };
        let (behaviour, looks, more) =
            (pack("a.mcpack", "data", "A", &["x", "B"]), pack("b.mcpack", "resources", "b", &["a"]), pack("c.mcpack", "resources", "c", &[]));
        let found = Pack::whole(&behaviour).unwrap();
        assert_eq!(found.names(), ["0/data.txt", "0/manifest.json", "1/manifest.json", "1/resources.txt"]);
        assert_eq!(found.from, [behaviour.clone(), looks.clone()]);
        assert_eq!(Pack::whole(&more).unwrap().names(), ["manifest.json", "resources.txt"]);
        let mut files = vec![behaviour.clone(), looks, more.clone(), dir.join("d.wasm")];
        without_parts(&mut files);
        assert_eq!(files, [behaviour, more, dir.join("d.wasm")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bedrocks_names_are_javas() {
        for (name, data, java) in [
            ("minecraft:diamond", 0, "diamond"),
            ("minecraft:planks", 1, "spruce_planks"),
            ("wool", 14, "red_wool"),
            ("minecraft:red_wool", 0, "red_wool"),
            ("minecraft:dye", 15, "bone_meal"),
            ("minecraft:grass", 0, "grass_block"),
            ("minecraft:grass_block", 0, "grass_block"),
            ("minecraft:stone", 0, "stone"),
            ("minecraft:beef", 0, "beef"),
            ("minecraft:cooked_porkchop", 0, "cooked_porkchop"),
            ("minecraft:horsearmorgold", 0, "golden_horse_armor"),
            ("minecraft:banner_pattern", 3, "mojang_banner_pattern"),
            ("minecraft:chest_boat", 7, "bamboo_chest_raft"),
            ("minecraft:chest_boat", 8, "cherry_chest_boat"),
            ("minecraft:muttonRaw", 0, "mutton"),
            ("minecraft:concretePowder", 1, "orange_concrete_powder"),
            ("minecraft:emptyMap", 0, "map"),
            ("minecraft:record_pigstep", 0, "music_disc_pigstep"),
        ] {
            assert_eq!(java_item(name, data).as_deref(), Some(format!("minecraft:{java}").as_str()), "{name} {data}");
        }
        assert_eq!(java_item("minecraft:no_such_thing", 0), None);
        assert_eq!(java_sound("random.orb").as_deref(), Some("minecraft:entity.experience_orb.pickup"));
        assert_eq!(java_sound("no.such.sound"), None);
        assert_eq!(bedrock_item("minecraft:beef").as_deref(), Some("minecraft:beef"));
        assert_eq!(bedrock_item("minecraft:end_crystal").as_deref(), Some("minecraft:end_crystal"));
        assert_eq!(bedrock_item("minecraft:no_such_thing"), None);
    }

    /// Nobody asks Mojang for what is no file of a resource pack, wherever an add-on's words may lead.
    #[test]
    fn only_files_of_the_resource_pack_are_the_games() {
        for path in ["", "../x.json", "textures/../../x.png", "manifest.json", "https://example.com/textures/a.png", "textures/a b.png", "textures/ä.png"] {
            assert_eq!(game_file(path), None, "{path}");
        }
    }

    #[test]
    fn blocks_have_the_names_of_both_editions() {
        for (name, states, java) in [
            ("minecraft:stone", "", "minecraft:stone"),
            ("minecraft:oak_log", r#"{"pillar_axis": "x"}"#, "minecraft:oak_log[axis=x]"),
            ("minecraft:unpowered_repeater", r#"{"repeater_delay": 2}"#, "minecraft:repeater[delay=3,facing=south,locked=false,powered=false]"),
            ("minecraft:light_block_7", "{}", "minecraft:light[level=7,waterlogged=false]"),
            ("minecraft:snow_layer", r#"{"height": 3}"#, "minecraft:snow[layers=4]"),
            ("minecraft:lever", r#"{"open_bit": true, "lever_direction": "north"}"#, "minecraft:lever[face=wall,facing=north,powered=true]"),
        ] {
            assert_eq!(java_block(name, states).as_deref(), Some(java), "{name} {states}");
            // And back again, but for what the states left out.
            let (back, all) = bedrock_block(java).unwrap();
            assert_eq!(back, name);
            let (all, given): (Value, Value) = (serde_json::from_str(&all).unwrap(), serde_json::from_str(states).unwrap_or_default());
            given.as_object().into_iter().flatten().for_each(|(state, value)| assert_eq!(all[state], *value, "{name} {state}"));
        }
        assert_eq!((java_block("minecraft:no_such_block", "{}"), bedrock_block("minecraft:no_such_block")), (None, None));
    }

    #[test]
    fn functions_name_their_blocks_when_there_are_some() {
        let named = |text: &str| blocks_named(Cow::Borrowed(text)).into_owned();
        assert_eq!(named("say hi\r\n"), "say hi\r\n");
        let text = "say hi\nfill ~ ~ ~ ~ ~2 ~ \x01minecraft:oak_log {\"pillar_axis\":\"z\"}\x02 replace \x01minecraft:oak_log\x02\nsetblock ~ ~ ~ \x01minecraft:nothing {}\x02\nsay bye";
        assert_eq!(named(text), "say hi\nfill ~ ~ ~ ~ ~2 ~ minecraft:oak_log[axis=z] replace minecraft:oak_log\n\nsay bye");
    }

    /// Owners hear of what an add-on's scripts may do, as of any plugin's.
    #[test]
    fn scripts_may_do_what_their_words_say() {
        let may = |files: &[(&str, &str)]| {
            let files: Vec<(&str, &[u8])> = files.iter().map(|(path, text)| (*path, text.as_bytes())).collect();
            let mut pack = Pack::nothing();
            pack.add_zip(zip(&files), "", &mut 0).unwrap();
            let powers = powers(&pack);
            Power::ALL.into_iter().filter(|p| powers.has(*p)).collect::<Vec<_>>()
        };
        assert_eq!(may(&[("p/entities/cow.json", r#"{"queue_command": 1}"#)]), []);
        assert_eq!(may(&[("p/scripts/main.js", "world.sendMessage('hi')")]), []);
        assert_eq!(may(&[("p/scripts/main.js", "player.runCommand('say hi')")]), [Power::Commands]);
        assert_eq!(may(&[("p/scripts/main.js", ""), ("p/entities/cow.json", r#"{"queue_command": 1}"#)]), [Power::Commands]);
        assert_eq!(may(&[("p/scripts/main.js", "world.gameRules.pvp = false; transferPlayer(player, to)")]), [Power::Settings, Power::Transfers]);
    }

    #[test]
    fn pictures_are_made_what_flint_can_use() {
        let mut two = Image::new(4, 8);
        two.set(1, 1, [255, 0, 0, 255]);
        two.set(1, 5, [0, 0, 255, 255]);
        let made = |how: &str, most: u32| {
            let (png, w, h) = picture(&two.encode_png(), how, most).unwrap();
            assert_eq!((w, h), (4, 8));
            Image::decode_png(&png).unwrap()
        };
        assert_eq!(made("whole", 64), two);
        let first = made("first", 64);
        assert_eq!((first.w, first.h, first.get(1, 1)), (4, 4, [255, 0, 0, 255]));
        let square = made("square", 64);
        assert_eq!((square.w, square.h, square.get(4, 4), square.get(7, 7), square.get(8, 8)), (16, 16, [255, 0, 0, 255], [255, 0, 0, 255], [0; 4]));
        assert_eq!((made("whole", 4).w, made("whole", 4).h), (2, 4));
        let mut wide = Image::new(6, 2);
        wide.set(0, 0, [1, 2, 3, 255]);
        let middle = Image::decode_png(&picture(&wide.encode_png(), "middle", 64).unwrap().0).unwrap();
        assert_eq!((middle.w, middle.h, middle.get(0, 2)), (6, 6, [1, 2, 3, 255]));
        assert!(picture(b"neither", "whole", 64).is_err());
        let mut thin = Image::new(16, 16);
        thin.set(0, 0, [9, 9, 9, 200]);
        thin.set(1, 0, [9, 9, 9, 3]);
        let there = |how: &str| {
            let made = Image::decode_png(&picture(&thin.encode_png(), how, 64).unwrap().0).unwrap();
            [0, 1, 2].map(|x| made.get(x, 0)[3])
        };
        assert_eq!((there("whole"), there("cut"), there("any"), there("full")), ([200, 3, 0], [255, 0, 0], [255, 255, 0], [255; 3]));
    }

    #[test]
    fn targa_files_are_read() {
        // Two by two: red, green below blue, a clear one. (From the lower left, blue first.)
        let head = |kind: u8, bits: u8, about: u8| [&[0, 0, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, bits, about][..]].concat();
        let rows = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [0, 0, 0, 0]].concat();
        let plain = targa(&[head(2, 32, 8), rows.clone()].concat()).unwrap();
        let all = |i: &Image| [i.get(0, 1), i.get(1, 1), i.get(0, 0), i.get(1, 0)];
        let wanted = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0; 4]];
        assert_eq!(all(&plain), wanted);
        // The same in runs: two single ones, then two of the same.
        let runs = targa(&[head(10, 24, 32), vec![1, 0, 0, 255, 0, 255, 0, 129, 255, 0, 0]].concat()).unwrap();
        assert_eq!((runs.get(0, 0), runs.get(1, 0), runs.get(0, 1), runs.get(1, 1)), ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]));
        // Cut short, or with a size nobody has: no picture, and no harm.
        for cut in 0..18 + rows.len() {
            assert!(targa(&[head(2, 32, 8), rows.clone()].concat()[..cut]).is_none(), "{cut}");
        }
        assert!(targa(&[255; 40]).is_none());
    }
}
