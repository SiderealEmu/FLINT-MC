//! What data packs give out that may look like none of the game's own items. The looks of a resource pack say nothing of what
//! an item with one is (a wand is a stick, or a carrot on a stick, or a bow), but the functions, recipes and loot tables that
//! hand it out do. So their texts are looked through at the start, and each item is told to Bedrock's players as what it is.

use super::{SAYS, plain};
use crate::command::reader::{Reader, is_id_char};
use crate::command::{args, snbt};
use crate::data::items;
use crate::game::ItemStack;
use crate::memory::Cold;
use crate::nbt::{Compound, Tag};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The kinds of files that hand out items.
const FOLDERS: [&str; 5] = ["function/", "recipe/", "loot_table/", "item_modifier/", "villager_trade/"];
/// Those that have texts for players besides.
const TOLD: [&str; 6] = ["advancement/", "chat_type/", "dialog/", "enchantment/", "jukebox_song/", "painting_variant/"];
/// Together no more than this is kept.
const MOST: usize = 32 << 20;

/// What is in a bottle that is none of the game's potions.
const FILLS: [&str; 2] = ["custom_color", "custom_effects"];
/// What makes a thing one that is eaten, drunk or held, or wears out, though it may look as always.
const DOES: [&str; 2] = ["consumable", "max_damage"];
/// Heads with a skin of their own look as nobody's game knows them.
const HEADS: [&str; 1] = ["player_head"];
/// Texts that name pictures, and so many of those there are at most.
const PICTURES: [&str; 1] = ["sprite"];
const MOST_PICTURES: usize = 1024;

static WANTED: AtomicBool = AtomicBool::new(false);
/// A plugin fills bottles of its own.
static FILLED: AtomicBool = AtomicBool::new(false);
/// Whether each is a function, and what is in it. (They are read again when the plugins are, to see whether anything is another.)
static TEXTS: parking_lot::Mutex<Vec<(bool, Cold)>> = parking_lot::Mutex::new(Vec::new());

/// From now on data packs are looked through: there are plugins, and may be looks to be had.
pub fn want() {
    WANTED.store(true, Ordering::Relaxed);
}

/// Whether a file of a data pack is to be shown to [`seen`], by its path after the namespace.
pub fn wants(path: &str) -> bool {
    WANTED.load(Ordering::Relaxed) && FOLDERS.iter().chain(&TOLD).any(|f| path.starts_with(f))
}

/// The code of a plugin is about to run. (What it hands out is not known, but whether it knows these words is.)
pub fn plugin(code: &[u8]) {
    if !FILLED.load(Ordering::Relaxed) && names(code, &FILLS) {
        FILLED.store(true, Ordering::Relaxed);
    }
}

/// Whether plugins filled bottles of their own as the server started. (What players were told of then stays as it is.)
pub fn plugins_fill() -> bool {
    static THEN: OnceLock<bool> = OnceLock::new();
    // (Flint's tests run plugins side by side, and what one of them knows is nothing to another.)
    *THEN.get_or_init(|| !cfg!(test) && FILLED.load(Ordering::Relaxed))
}

fn names(text: &[u8], words: &[&str]) -> bool {
    words.iter().any(|word| memchr::memmem::find(text, word.as_bytes()).is_some())
}

/// Keep a file if it has anything to say of looks.
pub fn seen(path: &str, bytes: &[u8]) {
    if ![&SAYS[..], &FILLS, &DOES, &HEADS, &PICTURES].iter().any(|words| names(bytes, words)) {
        return;
    }
    let mut texts = TEXTS.lock();
    if texts.iter().map(|t| t.1.len()).sum::<usize>() + bytes.len() <= MOST {
        texts.push((path.ends_with(".mcfunction"), Cold::new(bytes.to_vec())));
    }
}

/// Do this with each of the files that were kept.
fn each(mut f: impl FnMut(bool, &[u8])) {
    for (function, text) in &*TEXTS.lock() {
        if let Ok(text) = text.read() {
            f(*function, &text);
        }
    }
}

/// Whether a file that was kept may hand out heads with a skin of their own.
pub fn has_heads() -> bool {
    let mut found = false;
    each(|_, text| found |= names(text, &HEADS) && names(text, &["profile"]));
    found
}

/// The pictures that texts in all files that were kept name (`{atlas: "minecraft:items", sprite: "item/apple"}`), each with the
/// atlas it is in if that is said.
pub fn pictures() -> BTreeSet<(Option<String>, String)> {
    let mut out = BTreeSet::new();
    each(|_, bytes| {
        if names(bytes, &PICTURES) {
            in_text(&String::from_utf8_lossy(bytes), &mut out);
        }
    });
    out
}

/// The pictures that things in all files that were kept lay over the screen of who has them on (`equippable`, its `camera_overlay`).
pub fn overlays() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    each(|_, bytes| {
        if names(bytes, &["camera_overlay"]) {
            let text = String::from_utf8_lossy(bytes);
            let named = text.match_indices("camera_overlay").filter_map(|(at, _)| value(&text[at..], "camera_overlay"));
            let fine = named.filter(|name| !name.is_empty() && name.chars().all(is_id_char));
            out.extend(fine.map(|name| if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") }));
        }
    });
    out
}

fn in_text(text: &str, out: &mut BTreeSet<(Option<String>, String)>) {
    for (at, _) in text.match_indices("sprite") {
        // The object that it is in, as far as nothing else stands in between.
        let from = text[..at].rfind(['{', '}']).map_or(0, |i| i + 1);
        let to = text[at..].find(['{', '}']).map_or(text.len(), |i| at + i);
        let Some(sprite) = value(&text[at..to], "sprite") else { continue };
        if !sprite.is_empty() && sprite.chars().all(|c| is_id_char(c)) && out.len() < MOST_PICTURES {
            out.insert((value(&text[from..to], "atlas").map(str::to_string), sprite.to_string()));
        }
    }
}

/// What stands behind a name, as JSON or a command has it, or JSON in quotes in a command.
fn value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.match_indices(name).find_map(|(at, _)| {
        let rest = text[at + name.len()..].trim_start_matches(['\\', '"', '\'']).trim_start().strip_prefix(':')?.trim_start().trim_start_matches('\\');
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split([quote, '\\']).next()
    })
}

/// The items in all files that were kept. (What an item may say is only known once all blocks are.)
pub fn stacks() -> Vec<ItemStack> {
    let mut out = Vec::new();
    each(|function, bytes| {
        if function {
            in_function(&String::from_utf8_lossy(bytes), &mut out);
        } else if let Ok(v) = crate::data::packjson::read(bytes) {
            in_json(&v, &mut out, 0);
        }
    });
    out
}

/// A stack with these components, as data packs name both.
fn stack(name: &str, components: impl IntoIterator<Item = (String, Tag)>) -> Option<ItemStack> {
    let mut s = ItemStack::new(items::item_id(plain(name)).filter(|&i| i != 0)?, 1);
    for (key, value) in components {
        s.set_component(plain(&key), value);
    }
    Some(s)
}

/// Items in commands: `stick[item_model="pack:wand"]`, and `{id: "minecraft:stick", components: {…}}` in what is summoned.
pub fn in_function(text: &str, out: &mut Vec<ItemStack>) {
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#') && SAYS.iter().chain(&FILLS).chain(&DOES).chain(&HEADS).any(|word| l.contains(word)))
    {
        let mut r = Reader::new(line);
        let mut at = 0;
        while let Some(i) = r.s[at..].iter().position(|c| matches!(c, '[' | '{')).map(|i| at + i) {
            at = i + 1;
            if r.s[i] == '{' {
                r.pos = i;
                if let Ok(tag) = snbt::parse_tag(&mut r) {
                    in_tag(&tag, out);
                    at = r.pos.max(at);
                }
                continue;
            }
            let from = r.s[..i].iter().rposition(|c| !is_id_char(*c)).map_or(0, |p| p + 1);
            r.pos = from;
            if from < i
                && let Ok(s) = args::item_input(&mut r).and_then(|item| item.stack(1))
            {
                out.push(s);
                at = r.pos.max(at);
            }
        }
    }
}

fn in_tag(t: &Tag, out: &mut Vec<ItemStack>) {
    match t {
        Tag::Compound(c) => {
            out.extend(said(c));
            c.0.iter().for_each(|(_, v)| in_tag(v, out));
        }
        Tag::List(_, l) => l.iter().for_each(|v| in_tag(v, out)),
        _ => {}
    }
}

fn said(c: &Compound) -> Option<ItemStack> {
    stack(c.str("id")?, c.compound("components")?.0.iter().cloned())
}

/// Items in the JSON of recipes, trades and loot tables, where functions say what is done to an item that an entry names.
pub fn in_json(v: &Json, out: &mut Vec<ItemStack>, deep: usize) {
    if deep > 64 {
        return;
    }
    let components = |v: &Json| -> Vec<(String, Tag)> {
        v.as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| !key.starts_with('!'))
            .map(|(key, v)| (key.clone(), crate::game::predicate::json_tag(v)))
            .collect()
    };
    match v {
        Json::Object(o) => {
            if let (Some(id), Some(has)) = (v["id"].as_str(), v.get("components")) {
                out.extend(stack(id, components(has)));
            }
            if let Some(name) = v["name"].as_str() {
                let mut all = Vec::new();
                let mut left = vec![&v["modifier"], &v["functions"]];
                while let Some(f) = left.pop() {
                    match f["function"].as_str().or(f["type"].as_str()).map(plain) {
                        Some("set_components") => all.extend(components(&f["components"])),
                        Some("set_custom_model_data") => all.extend(numbers(f).map(|data| ("custom_model_data".to_string(), data))),
                        Some("sequence") => left.push(&f["functions"]),
                        _ => left.extend(f.as_array().into_iter().flatten().rev()),
                    }
                }
                if !all.is_empty() {
                    out.extend(stack(name, all));
                }
            }
            o.values().for_each(|v| in_json(v, out, deep + 1));
        }
        Json::Array(all) => all.iter().for_each(|v| in_json(v, out, deep + 1)),
        _ => {}
    }
}

/// The `custom_model_data` of a loot function that says it outright: `{"floats": {"values": [7]}}`.
fn numbers(f: &Json) -> Option<Tag> {
    let mut c = serde_json::Map::new();
    for list in ["floats", "flags", "strings", "colors"] {
        let values = &f[list]["values"];
        if values.is_array() {
            c.insert(list.into(), values.clone());
        }
    }
    (!c.is_empty()).then(|| crate::game::predicate::json_tag(&Json::Object(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_in_texts_are_found() {
        let mut out = BTreeSet::new();
        in_text(r#"{"label": [" ", {"sprite": "minecraft:item/saddle", "atlas": "minecraft:items"}, {"sprite": "block/dirt"}]}"#, &mut out);
        in_text(r#"tellraw @a {object:"atlas",atlas:'minecraft:gui',sprite:'hud/heart/full',extra:[{sprite : "cool:item/a"}]}"#, &mut out);
        in_text(r#"give @s stick[custom_name='{"sprite":\"item/b\"}'] # a sprite: none, "sprite":"$(name)", sprite:"#, &mut out);
        let found: Vec<(Option<&str>, &str)> = out.iter().map(|(atlas, sprite)| (atlas.as_deref(), sprite.as_str())).collect();
        let all = [
            (None, "block/dirt"),
            (None, "cool:item/a"),
            (None, "item/b"),
            (Some("minecraft:gui"), "hud/heart/full"),
            (Some("minecraft:items"), "minecraft:item/saddle"),
        ];
        assert_eq!(found, all);
    }
}
