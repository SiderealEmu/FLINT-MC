//! Texts for older versions: words they lack come along in English, and what a text does when
//! clicked or pointed at is said their way.

use super::{Tables, V1_20_3, V1_21_5, V1_21_6, V1_21_9, V1_21_11, V26_2};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, Put, Reader};

/// Write a text the way a version reads it.
pub fn put(t: &'static Tables, v: &Tag, b: &mut Vec<u8>) {
    let mut v = v.clone();
    turn(t, &mut v);
    if t.protocol >= V1_20_3 {
        crate::nbt::write_network(&v, b);
    } else {
        b.str(&json(&v));
    }
}

/// A text as JSON, as it went on the wire before 1.20.3.
pub fn json(v: &Tag) -> String {
    crate::game::sim::commands::packs::tag_to_json(v).to_string()
}

/// Read a text a client of the version sent.
pub fn take(t: &'static Tables, r: &mut Reader) -> DResult<Tag> {
    let mut v = if t.protocol >= V1_20_3 {
        crate::game::item::read_nbt(r)?
    } else {
        let s = r.str(262144)?;
        serde_json::from_str(s).map_or_else(|_| Tag::String(s.to_string()), |j| crate::world::worldgen::structure::template::json_to_nbt(&j))
    };
    back(t, &mut v);
    Ok(v)
}

/// Turn a text into what the version knows.
pub fn turn(t: &'static Tables, v: &mut Tag) {
    match v {
        Tag::List(_, l) => l.iter_mut().for_each(|e| turn(t, e)),
        Tag::Compound(c) => turn_one(t, c),
        _ => {}
    }
}

fn turn_one(t: &'static Tables, c: &mut Compound) {
    if let Some(key) = c.str("translate") {
        if c.get("fallback").is_none() && t.lacks_text(key) {
            if let Some(words) = crate::text::lang().get(key) {
                let words = words.to_string();
                c.insert("fallback", Tag::String(words));
            }
        }
    }
    // A picture in a text (1.21.9): its own fallback, or nothing.
    let sprite = c.str("sprite").map(|s| sprite(t, s));
    if t.protocol < V1_21_9 && (c.get("object").is_some() || sprite.is_some() || c.get("player").is_some()) || sprite == Some(None) {
        let instead = c.remove("fallback");
        ["type", "object", "sprite", "atlas", "player", "hat"].iter().for_each(|k| drop(c.remove(k)));
        c.insert("text", Tag::String(String::new()));
        if let Some(f) = instead {
            let extra = match c.remove("extra") {
                Some(Tag::List(_, mut l)) => {
                    l.insert(0, f);
                    l
                }
                _ => vec![f],
            };
            c.insert("extra", Tag::List(extra[0].id(), extra));
        }
    } else if let Some(Some(name)) = sprite {
        c.insert("sprite", Tag::String(name));
        // (Items had no atlas of their own before.)
        if t.protocol < V1_21_11 && c.str("atlas").is_some_and(|a| a.trim_start_matches("minecraft:") == "items") {
            c.insert("atlas", Tag::String("minecraft:blocks".into()));
        }
    }
    for k in ["with", "extra", "separator", "fallback"] {
        if let Some(v) = c.get_mut(k) {
            turn(t, v);
        }
    }
    if let Some(Tag::Compound(mut h)) = c.remove("hover_event") {
        if let Some(h) = hover(t, &mut h) {
            c.insert(if t.protocol < V1_21_5 { "hoverEvent" } else { "hover_event" }, Tag::Compound(h));
        }
    }
    if let Some(Tag::Compound(e)) = c.remove("click_event") {
        if let Some(e) = click(t, e) {
            c.insert(if t.protocol < V1_21_5 { "clickEvent" } else { "click_event" }, Tag::Compound(e));
        }
    }
}

/// What a version calls one of the game's pictures of today, or nothing where it has none: it would
/// draw a square of black and pink.
fn sprite(t: &Tables, name: &str) -> Option<String> {
    let plain = name.strip_prefix("minecraft:").unwrap_or(name);
    let items = crate::plugin::pictured::shown_by(plain);
    if !items.is_empty() && !items.iter().any(|&i| t.exact("item", i as i32).is_some()) {
        return None;
    }
    match plain {
        _ if t.protocol >= V26_2 => {}
        // (Beds were drawn like mobs.)
        _ if plain.starts_with("block/") && plain.ends_with("_bed_head_up") => return None,
        "block/purpur_pillar_side" | "block/quartz_pillar_side" => return Some(format!("minecraft:{}", plain.trim_end_matches("_side"))),
        _ => {}
    }
    Some(name.to_string())
}

fn click(t: &'static Tables, mut e: Compound) -> Option<Compound> {
    let action = e.str("action")?.to_string();
    // Dialogs and actions of a plugin's own came with 1.21.6.
    if t.protocol < V1_21_6 && matches!(action.as_str(), "show_dialog" | "custom") {
        return None;
    }
    if t.protocol >= V1_21_5 {
        return Some(e);
    }
    let value = match action.as_str() {
        "open_url" => e.remove("url")?,
        "run_command" | "suggest_command" => e.remove("command")?,
        "change_page" => Tag::String(e.int("page")?.to_string()),
        "copy_to_clipboard" => e.remove("value")?,
        _ => return None,
    };
    let mut o = Compound::new();
    o.insert("action", Tag::String(action));
    o.insert("value", value);
    Some(o)
}

fn hover(t: &'static Tables, h: &mut Compound) -> Option<Compound> {
    let action = h.str("action")?.to_string();
    let short = |c: &Compound| c.str("id").map(|s| s.strip_prefix("minecraft:").unwrap_or(s).to_string());
    let mut o = Compound::new();
    match action.as_str() {
        "show_text" => {
            let mut v = h.remove("value")?;
            turn(t, &mut v);
            o.insert("value", v);
        }
        "show_item" => {
            let s = crate::game::ItemStack::from_nbt(h);
            if s.is_empty() {
                return None;
            }
            o = super::items::saved(t, &s);
        }
        "show_entity" => {
            let kind = crate::data::items::entity_type(&short(h)?);
            let name = t.number("entity_type", kind).and_then(|n| t.their_name("entity_type", crate::data::items::ENTITY_TYPES, n))?;
            o.insert(if t.protocol < V1_21_5 { "type" } else { "id" }, Tag::String(format!("minecraft:{name}")));
            let mut uuid = h.remove("uuid")?;
            if t.protocol < V1_20_3 {
                if let Some(n) = uuid.ints::<4>() {
                    uuid = Tag::String(uuid::Uuid::from_u128(n.iter().fold(0, |a, &n| a << 32 | n as u32 as u128)).to_string());
                }
            }
            o.insert(if t.protocol < V1_21_5 { "id" } else { "uuid" }, uuid);
            if let Some(mut n) = h.remove("name") {
                turn(t, &mut n);
                o.insert("name", n);
            }
        }
        _ => return None,
    }
    if t.protocol < V1_21_5 {
        let contents = if action == "show_text" { o.remove("value")? } else { Tag::Compound(o) };
        o = Compound::new();
        o.insert("contents", contents);
    }
    o.insert("action", Tag::String(action));
    Some(o)
}

/// Turn a text of theirs into one of today.
pub fn back(t: &'static Tables, v: &mut Tag) {
    match v {
        Tag::List(_, l) => l.iter_mut().for_each(|e| back(t, e)),
        Tag::Compound(c) => {
            // (The words that came along for a key they lack.)
            if let Some(key) = c.str("translate") {
                if t.lacks_text(key) && c.str("fallback") == crate::text::lang().get(key) {
                    c.remove("fallback");
                }
            }
            for k in ["with", "extra", "separator"] {
                if let Some(v) = c.get_mut(k) {
                    back(t, v);
                }
            }
            if t.protocol < V1_21_5 && (c.get("clickEvent").is_some() || c.get("hoverEvent").is_some()) {
                crate::world::datafix::text::events(c);
            }
        }
        _ => {}
    }
}

/// A dialog: the texts and the items in it.
pub fn dialog(t: &'static Tables, v: &mut Tag) {
    match v {
        Tag::List(_, l) => l.iter_mut().for_each(|v| dialog(t, v)),
        Tag::Compound(c) => {
            for (k, v) in &mut c.0 {
                let words = matches!(k.as_str(), "title" | "external_title" | "contents" | "label" | "tooltip" | "description" | "display");
                match v {
                    Tag::Compound(i) if k == "item" => {
                        let s = crate::game::ItemStack::from_nbt(i);
                        if !s.is_empty() {
                            *i = super::items::saved(t, &s);
                        }
                    }
                    // (A description may be a text or a box with one.)
                    v if words && v.as_compound().is_none_or(|c| c.get("contents").is_none()) => turn(t, v),
                    v => dialog(t, v),
                }
            }
        }
        _ => {}
    }
}

/// How a number is dressed up.
pub fn style(t: &'static Tables, v: &Tag, b: &mut Vec<u8>) {
    let mut v = v.clone();
    turn(t, &mut v);
    crate::nbt::write_network(&v, b);
}
