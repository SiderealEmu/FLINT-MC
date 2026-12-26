//! What data packs give out that may look like none of the game's own items. The looks of a resource pack say nothing of what
//! an item with one is (a wand is a stick, or a carrot on a stick, or a bow), but the functions, recipes and loot tables that
//! hand it out do. So their texts are looked through at the start, and each item is told to Bedrock's players as what it is.

use super::{SAYS, plain};
use crate::command::reader::{Reader, is_id_char};
use crate::command::{args, snbt};
use crate::data::items;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use serde_json::Value as Json;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The kinds of files that hand out items.
const FOLDERS: [&str; 5] = ["function/", "recipe/", "loot_table/", "item_modifier/", "villager_trade/"];
/// Together no more than this is kept.
const MOST: usize = 32 << 20;

/// What is in a bottle that is none of the game's potions.
const FILLS: [&str; 2] = ["custom_color", "custom_effects"];
/// Heads with a skin of their own look as nobody's game knows them.
const HEADS: [&str; 1] = ["player_head"];

static WANTED: AtomicBool = AtomicBool::new(false);
/// A plugin fills bottles of its own.
static FILLED: AtomicBool = AtomicBool::new(false);
static TEXTS: parking_lot::Mutex<Vec<(bool, Vec<u8>)>> = parking_lot::Mutex::new(Vec::new());

/// From now on data packs are looked through: there are plugins, and may be looks to be had.
pub fn want() {
    WANTED.store(true, Ordering::Relaxed);
}

/// Whether a file of a data pack is to be shown to [`seen`], by its path after the namespace.
pub fn wants(path: &str) -> bool {
    WANTED.load(Ordering::Relaxed) && FOLDERS.iter().any(|f| path.starts_with(f))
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
    if ![&SAYS[..], &FILLS, &HEADS].iter().any(|words| names(bytes, words)) {
        return;
    }
    let mut texts = TEXTS.lock();
    if texts.iter().map(|t| t.1.len()).sum::<usize>() + bytes.len() <= MOST {
        texts.push((path.ends_with(".mcfunction"), bytes.to_vec()));
    }
}

/// Whether a file that was kept may hand out heads with a skin of their own.
pub fn has_heads() -> bool {
    TEXTS.lock().iter().any(|(_, text)| names(text, &HEADS) && names(text, &["profile"]))
}

/// The items in all files that were kept. (What an item may say is only known once all blocks are.)
pub fn stacks() -> Vec<ItemStack> {
    let mut out = Vec::new();
    for (function, bytes) in &*TEXTS.lock() {
        if *function {
            in_function(&String::from_utf8_lossy(bytes), &mut out);
        } else if let Ok(v) = crate::data::packjson::read(bytes) {
            in_json(&v, &mut out, 0);
        }
    }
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
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#') && SAYS.iter().chain(&FILLS).chain(&HEADS).any(|word| l.contains(word))) {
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
