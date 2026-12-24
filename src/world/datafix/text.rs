//! Texts: JSON in a string until 1.21.4, data like any other since.

use super::{elements, on, string, walk, Fields};
use crate::nbt::{Compound, Tag};
use serde_json::Value;

/// JSON as data: whole numbers in the smallest type that holds them, as vanilla's `JsonOps`.
pub fn from_json(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::Compound(Compound::new()),
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::String(s) => string(s.as_str()),
        Value::Array(a) => walk::list(a.iter().map(from_json).collect()),
        Value::Object(o) => Tag::Compound(Compound::of(o.iter().map(|(k, v)| (k.clone(), from_json(v))).collect())),
        Value::Number(n) => match n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64)) {
            Some(i) => {
                if let Ok(b) = i8::try_from(i) {
                    Tag::Byte(b)
                } else if let Ok(s) = i16::try_from(i) {
                    Tag::Short(s)
                } else if let Ok(i) = i32::try_from(i) {
                    Tag::Int(i)
                } else {
                    Tag::Long(i)
                }
            }
            None => {
                let d = n.as_f64().unwrap_or(0.0);
                if d as f32 as f64 == d { Tag::Float(d as f32) } else { Tag::Double(d) }
            }
        },
    }
}

/// `UnflattenTextComponentFix`.
pub fn unflatten(t: &mut Tag) {
    if let Tag::String(s) = t {
        match serde_json::from_str::<Value>(s) {
            Ok(Value::Null) | Err(_) => {}
            Ok(v) => *t = from_json(&v),
        }
    }
}

/// The key of a JSON text that is a translation.
pub fn translation(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    match v.get("translate")? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The key of a text that is nothing but a translation.
pub fn plain_translation(t: &Tag) -> Option<&str> {
    t.as_compound().filter(|c| c.0.len() == 1)?.str("translate")
}

/// Data as JSON with its keys in order (`GsonHelper.toStableString`).
fn to_json(t: &Tag) -> Value {
    match t {
        Tag::String(s) => Value::String(s.clone()),
        Tag::Compound(c) => Value::Object(c.0.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
        Tag::List(..) | Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => Value::Array(elements(t.clone()).iter().map(to_json).collect()),
        Tag::Float(f) => serde_json::from_str(&f.to_string()).unwrap_or(Value::Null),
        Tag::Double(d) => (*d).into(),
        t => t.as_i64().unwrap_or(0).into(),
    }
}

/// `LegacyHoverEventFix`: what a hover showed was once called `value`.
pub fn legacy_hover(c: &mut Compound) {
    c.inner("hoverEvent", |e| {
        if e.get("value").is_none() {
            return;
        }
        if e.str("action") == Some("show_text") {
            e.rename("value", "contents");
            return;
        }
        let sorted: std::collections::BTreeMap<String, Value> = e.0.iter().map(|(k, v)| (k.clone(), to_json(v))).collect();
        let told = format!("Legacy hoverEvent: {}", serde_json::to_string(&sorted).unwrap_or_default());
        *e = Compound::of(vec![("action".into(), string("show_text")), ("contents".into(), super::compound([("text", string(told))]))]);
    });
}

/// `TextComponentStringifiedFlagsFix`.
pub fn flags(c: &mut Compound) {
    for k in ["bold", "italic", "underlined", "strikethrough", "obfuscated"] {
        c.change(k, |t| match &t {
            Tag::String(s) => Tag::Byte(s.eq_ignore_ascii_case("true") as i8),
            _ => t,
        });
    }
}

/// `TextComponentHoverAndClickEventFix`.
pub fn events(c: &mut Compound) {
    c.rename_with("hoverEvent", "hover_event", |mut t| {
        on(&mut t, hover);
        t
    });
    if let Some(Tag::Compound(mut e)) = c.remove("clickEvent") {
        if click(&mut e) {
            c.insert("click_event", Tag::Compound(e));
        }
    }
}

fn hover(e: &mut Compound) {
    let take = |e: &mut Compound, fields: &[&str]| {
        let from = match e.remove("contents") {
            Some(Tag::Compound(c)) => c,
            _ => Compound::new(),
        };
        for f in fields {
            if let Some(t) = from.get(f) {
                e.insert(*f, t.clone());
            }
        }
    };
    match e.str("action").unwrap_or("") {
        "show_text" => e.rename("contents", "value"),
        "show_item" => {
            // (An item that is only its name.)
            if let Some(id) = e.str("contents").map(string) {
                e.insert("contents", super::compound([("id", id), ("count", Tag::Int(1))]));
            }
            take(e, &["id", "count", "components"]);
        }
        "show_entity" => {
            take(e, &["id", "type", "name"]);
            e.rename("id", "uuid");
            e.rename("type", "id");
        }
        _ => {}
    }
}

/// Whether the click still does something.
fn click(e: &mut Compound) -> bool {
    let value = e.str("value").unwrap_or("").to_string();
    match e.str("action").unwrap_or("") {
        "open_url" => {
            let web = value.split_once(':').is_some_and(|(scheme, rest)| {
                (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
                    && !rest.is_empty()
                    && !rest.contains(|c: char| c.is_control() || c.is_whitespace() || "\"<>\\^`{|}".contains(c))
            });
            e.rename("value", "url");
            web
        }
        "open_file" => {
            e.rename("value", "path");
            true
        }
        "run_command" | "suggest_command" => {
            e.rename("value", "command");
            !value.contains(|c: char| c == '§' || c < ' ' || c == '\x7f')
        }
        "change_page" => {
            let Some(page) = e.whole("value").map(|p| p as i32).or_else(|| value.strip_prefix('+').unwrap_or(&value).parse().ok()) else { return false };
            e.remove("value");
            e.insert("page", Tag::Int(page.max(1)));
            true
        }
        _ => true,
    }
}
