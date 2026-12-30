//! What a server's owner can set about a plugin (`setting` in the plugin API), and the file it is
//! kept in, `plugins/<id>/config.toml`.
//!
//! The plugin only names its settings. Flint writes the file, with what each is for as a comment,
//! and adds what a newer version of the plugin brings without touching the rest. What the owner
//! puts there is checked: a setting that does not fit stays as it was, and the owner is told
//! which line it is about. A plugin never sees a value that does not fit.

use super::{PluginInfo, Setting, SettingTakes, SettingValue, WholeSetting};
use parking_lot::Mutex;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use toml_edit::{Array, DocumentMut, ImDocument, Item, Table, TableLike, Value};

/// What the file is called, in the plugin's own folder.
pub const FILE: &str = "config.toml";

/// The most settings a plugin may have, letters of a name, of what it is for and of a text, and
/// entries of a list or table.
const SETTINGS: usize = 200;
const NAME: usize = 64;
const ABOUT: usize = 500;
const TEXT: usize = 4096;
const ENTRIES: usize = 1000;
/// How many of its lines may be wrong before a file is given up.
const WRONG: usize = 50;
/// A file with more bytes is not read.
const LARGE: u64 = 4 << 20;
/// How long the lines of a comment get.
const WIDE: usize = 96;
/// Ticks of a second.
const SECOND: u64 = 20;

/// A plugin's settings and what they are now.
pub struct Config {
    plugin: String,
    /// Who it is, for the head of the file.
    title: String,
    list: Vec<Setting>,
    file: PathBuf,
    now: Mutex<Now>,
}

/// What there is of a plugin's file.
#[derive(Clone, Default, PartialEq)]
pub enum OnDisk {
    #[default]
    Nothing,
    Text(String),
    /// It cannot be read. Why.
    Bad(String),
}

#[derive(Default)]
struct Now {
    /// One for each setting of the list.
    values: Vec<SettingValue>,
    /// The file when it was last read or written.
    file: OnDisk,
    /// What is wrong with the file, a line for each thing.
    troubles: Vec<String>,
    /// Why the file is not written now: a line in it is no TOML, or it cannot be read.
    broken: Option<String>,
    /// Settings that the owner changed in the file, which was noticed as another was changed: they
    /// are still to be told.
    untold: Vec<String>,
}

/// What an operator has before them of `/plugins settings`: the names of plugins and settings.
pub enum Page {
    /// The plugins that have settings.
    Plugins(Vec<String>),
    /// The parts of one plugin's settings.
    Parts { plugin: String, parts: Vec<Vec<String>> },
    /// A form with some of them: for each of its lines the setting it is for, if any, and what
    /// that was as it was shown. `alone`: the plugin has no others.
    Fields { plugin: String, part: Vec<String>, lines: Vec<Option<(String, SettingValue)>>, alone: bool },
    /// The entries of a list or a table, from this one on.
    Entries { plugin: String, setting: String, from: usize, alone: bool },
    /// One of them: the text, or the name of what is in the table. None: a new one.
    Entry { plugin: String, setting: String, which: Option<String>, alone: bool },
}

/// What a file says.
struct Read {
    values: Vec<SettingValue>,
    troubles: Vec<String>,
    broken: Option<String>,
    /// Settings that are not in it.
    missing: bool,
}

// ---------- what a plugin says ----------

/// Whether the settings of a plugin can be what it says. An error is one for whoever wrote it.
pub fn check(list: &[Setting]) -> Result<(), String> {
    if list.len() > SETTINGS {
        return Err(format!("it has {} settings, and a plugin may have {SETTINGS}", list.len()));
    }
    for (i, s) in list.iter().enumerate() {
        let part = |p: &str| !p.is_empty() && p.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'));
        if s.name.len() > NAME || !s.name.split('.').all(part) {
            return Err(format!("\"{}\" is no name for a setting: lowercase letters, digits, - and _, with dots between tables, {NAME} at most", s.name));
        }
        if s.about.chars().count() > ABOUT || s.about.chars().any(|c| c.is_control() && c != '\n') {
            return Err(format!("what the setting {} is for has to be a text of at most {ABOUT} letters", s.name));
        }
        for other in &list[..i] {
            if other.name == s.name {
                return Err(format!("it has the setting {} twice", s.name));
            }
            let within = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.starts_with('.'));
            if within(&s.name, &other.name) || within(&other.name, &s.name) {
                return Err(format!("the settings {} and {} cannot be in one file: one is a table of the other", other.name, s.name));
            }
        }
        if let SettingTakes::Choice(c) = &s.takes {
            let odd = |o: &String| o.is_empty() || o.len() > NAME || o.chars().any(char::is_control);
            if !(2..=64).contains(&c.options.len()) || c.options.iter().any(odd) {
                return Err(format!("the setting {} has to have 2 to 64 words to choose from", s.name));
            }
        }
        if let SettingTakes::Whole(WholeSetting { least: Some(least), most: Some(most), .. }) = s.takes
            && least > most
        {
            return Err(format!("the setting {} cannot be {least} or more and {most} at most", s.name));
        }
        fits(&s.takes, initial(&s.takes)).map_err(|why| format!("the setting {} begins as what it cannot be: it takes {why}", s.name))?;
    }
    Ok(())
}

/// What a setting is until somebody changes it.
fn initial(takes: &SettingTakes) -> SettingValue {
    match takes {
        SettingTakes::Toggle(on) => SettingValue::Toggle(*on),
        SettingTakes::Whole(w) => SettingValue::Whole(w.initial),
        SettingTakes::Number(n) => SettingValue::Number(n.initial),
        SettingTakes::Text(t) => SettingValue::Text(t.clone()),
        SettingTakes::Choice(c) => SettingValue::Text(c.initial.clone()),
        SettingTakes::Time(t) => SettingValue::Time(*t),
        SettingTakes::Texts(l) => SettingValue::Texts(l.clone()),
        SettingTakes::Numbers(l) => SettingValue::Numbers(l.clone()),
        SettingTakes::Words(l) => SettingValue::Words(l.clone()),
    }
}

/// `, 1 to 20`.
fn bounds<T: std::fmt::Display>(least: &Option<T>, most: &Option<T>) -> String {
    match (least, most) {
        (Some(a), Some(b)) => format!(", {a} to {b}"),
        (Some(a), None) => format!(", {a} or more"),
        (None, Some(b)) => format!(", {b} at most"),
        (None, None) => String::new(),
    }
}

/// What a setting takes, in words.
pub fn asked(takes: &SettingTakes) -> String {
    match takes {
        SettingTakes::Toggle(_) => "true or false".into(),
        SettingTakes::Whole(w) => format!("a whole number{}", bounds(&w.least, &w.most)),
        SettingTakes::Number(n) => format!("a number{}", bounds(&n.least, &n.most)),
        SettingTakes::Text(_) => "a text".into(),
        SettingTakes::Choice(c) => format!("one of {}", c.options.join(", ")),
        SettingTakes::Time(_) => "a time such as 30s, 10m, 1h 30m or 7d".into(),
        SettingTakes::Texts(_) => "a list of texts".into(),
        SettingTakes::Numbers(_) => "names with a number each".into(),
        SettingTakes::Words(_) => "names with a text each".into(),
    }
}

/// A value as the setting has it, if it is one that fits. An error says what it takes and what it
/// got.
fn fits(takes: &SettingTakes, value: SettingValue) -> Result<SettingValue, String> {
    let fine = match (takes, &value) {
        (SettingTakes::Toggle(_), SettingValue::Toggle(_)) | (SettingTakes::Time(_), SettingValue::Time(_)) => true,
        (SettingTakes::Whole(w), SettingValue::Whole(n)) => w.least.is_none_or(|l| *n >= l) && w.most.is_none_or(|m| *n <= m),
        (SettingTakes::Number(_), SettingValue::Whole(n)) => return fits(takes, SettingValue::Number(*n as f64)),
        (SettingTakes::Number(s), SettingValue::Number(n)) => n.is_finite() && s.least.is_none_or(|l| *n >= l) && s.most.is_none_or(|m| *n <= m),
        (SettingTakes::Text(_), SettingValue::Text(t)) => return short(t).map(|()| value),
        (SettingTakes::Choice(c), SettingValue::Text(t)) => match c.options.iter().find(|o| o.eq_ignore_ascii_case(t)) {
            Some(o) => return Ok(SettingValue::Text(o.clone())),
            None => false,
        },
        (SettingTakes::Texts(_), SettingValue::Texts(l)) => {
            few(l.len())?;
            l.iter().try_for_each(|t| short(t))?;
            true
        }
        (SettingTakes::Numbers(_), SettingValue::Numbers(l)) => {
            few(l.len())?;
            names(l.iter().map(|e| &e.0))?;
            l.iter().all(|e| e.1.is_finite())
        }
        (SettingTakes::Words(_), SettingValue::Words(l)) => {
            few(l.len())?;
            names(l.iter().map(|e| &e.0))?;
            l.iter().try_for_each(|e| short(&e.1))?;
            true
        }
        _ => false,
    };
    if fine { Ok(value) } else { Err(format!("{}, not {}", asked(takes), said(&value))) }
}

fn short(t: &str) -> Result<(), String> {
    if t.chars().count() > TEXT { Err(format!("a text of at most {TEXT} letters")) } else { Ok(()) }
}

fn few(n: usize) -> Result<(), String> {
    if n > ENTRIES { Err(format!("{ENTRIES} entries at most, not {n}")) } else { Ok(()) }
}

fn names<'a>(list: impl Iterator<Item = &'a String>) -> Result<(), String> {
    let mut had = std::collections::BTreeSet::new();
    for n in list {
        if n.is_empty() || n.chars().count() > 256 || n.chars().any(char::is_control) {
            return Err(format!("names of 1 to 256 letters, not {n:?}"));
        }
        if !had.insert(n) {
            return Err(format!("each name once, and {n} is there twice"));
        }
    }
    Ok(())
}

// ---------- values as words ----------

/// `1h 30m`. The shortest there is for so many ticks.
pub fn time(ticks: u32) -> String {
    let mut left = ticks as u64;
    let mut out = String::new();
    for (unit, long) in [("d", 86400 * SECOND), ("h", 3600 * SECOND), ("m", 60 * SECOND), ("s", SECOND), ("t", 1)] {
        if left >= long {
            let _ = write!(out, "{}{}{unit}", if out.is_empty() { "" } else { " " }, left / long);
            left %= long;
        }
    }
    if out.is_empty() { "0s".into() } else { out }
}

/// So many ticks: `30s`, `1.5 h`, `1h 30m`, `10 minutes`.
pub fn read_time(text: &str) -> Option<u32> {
    let mut rest = text.trim();
    if rest == "0" {
        return Some(0);
    }
    let mut ticks = 0.0f64;
    while !rest.is_empty() {
        let (number, more) = rest.split_at(rest.find(|c: char| !c.is_ascii_digit() && c != '.')?);
        let more = more.trim_start();
        let (unit, more) = more.split_at(more.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(more.len()));
        let long = match unit.to_ascii_lowercase().as_str() {
            "t" | "tick" | "ticks" => 1,
            "s" | "sec" | "second" | "seconds" => SECOND,
            "m" | "min" | "minute" | "minutes" => 60 * SECOND,
            "h" | "hour" | "hours" => 3600 * SECOND,
            "d" | "day" | "days" => 86400 * SECOND,
            "w" | "week" | "weeks" => 7 * 86400 * SECOND,
            _ => return None,
        };
        ticks += number.parse::<f64>().ok()? * long as f64;
        rest = more.trim_start();
    }
    (!text.trim().is_empty() && ticks <= u32::MAX as f64).then(|| ticks.round() as u32)
}

/// A value in a few words, for whoever reads the log or asks in the game.
pub fn said(v: &SettingValue) -> String {
    let some = |all: Vec<String>| match all.len() {
        0 => "none".to_string(),
        n if n > 8 => format!("{} and {} more", all[..8].join(", "), n - 8),
        _ => all.join(", "),
    };
    let cut = |t: &str| if t.chars().count() > 100 { format!("{}...", t.chars().take(100).collect::<String>()) } else { t.to_string() };
    match v {
        SettingValue::Toggle(on) => on.to_string(),
        SettingValue::Whole(n) => n.to_string(),
        SettingValue::Number(n) => n.to_string(),
        SettingValue::Text(t) => format!("\"{}\"", cut(t)),
        SettingValue::Time(t) => time(*t),
        SettingValue::Texts(l) => some(l.iter().map(|t| format!("\"{}\"", cut(t))).collect()),
        SettingValue::Numbers(l) => some(l.iter().map(|(n, x)| format!("{n} {x}")).collect()),
        SettingValue::Words(l) => some(l.iter().map(|(n, t)| format!("{n} \"{}\"", cut(t))).collect()),
    }
}

impl Setting {
    /// What it is now, for whoever may ask in the game or read the log.
    pub fn shown(&self, v: &SettingValue) -> String {
        match v {
            SettingValue::Text(t) if self.secret && t.is_empty() => said(v),
            _ if self.secret => "§o(secret)§r".into(),
            _ => said(v),
        }
    }

    /// Something typed for it in the game or on the console. `now` is what it is: a list or a
    /// table can be told what to add (`+ say hello`, `+ minecraft:diamond 5`) or to take away.
    pub fn typed(&self, text: &str, now: &SettingValue) -> Result<SettingValue, String> {
        let t = text.trim();
        let wrong = || format!("{}, not {t:?}", asked(&self.takes));
        let plus = t.strip_prefix("+ ").map(str::trim);
        let minus = t.strip_prefix("- ").map(str::trim);
        let whole = |what: &str| -> Result<Item, String> {
            let doc = format!("v = {what}").parse::<DocumentMut>().map_err(|_| wrong())?;
            Ok(doc["v"].clone())
        };
        let entry = |e: &str| e.rsplit_once(' ').map(|(n, x)| (n.trim().to_string(), x.to_string())).ok_or_else(wrong);
        let value = match (&self.takes, now) {
            (SettingTakes::Toggle(_), _) => match t.to_ascii_lowercase().as_str() {
                "true" | "yes" | "on" => SettingValue::Toggle(true),
                "false" | "no" | "off" => SettingValue::Toggle(false),
                _ => return Err(wrong()),
            },
            (SettingTakes::Whole(_), _) => SettingValue::Whole(t.parse().map_err(|_| wrong())?),
            (SettingTakes::Number(_), _) => SettingValue::Number(t.parse().map_err(|_| wrong())?),
            (SettingTakes::Time(_), _) => SettingValue::Time(read_time(t).ok_or_else(wrong)?),
            // (In quotes, or not: nobody wants the quotes themselves.)
            (SettingTakes::Text(_), _) => match whole(t) {
                Ok(Item::Value(Value::String(s))) => SettingValue::Text(s.into_value()),
                _ => SettingValue::Text(t.to_string()),
            },
            (SettingTakes::Choice(_), _) => SettingValue::Text(t.to_string()),
            (SettingTakes::Texts(_), SettingValue::Texts(had)) if plus.is_some() || minus.is_some() => {
                let mut l = had.clone();
                match (plus, minus) {
                    (Some(new), _) => l.push(new.to_string()),
                    (_, Some(old)) => {
                        let at = l.iter().position(|x| x == old).ok_or_else(|| format!("an entry it has, not {old:?}"))?;
                        l.remove(at);
                    }
                    _ => {}
                }
                SettingValue::Texts(l)
            }
            (SettingTakes::Numbers(_), SettingValue::Numbers(had)) if plus.is_some() || minus.is_some() => {
                let mut l = had.clone();
                match plus {
                    Some(new) => {
                        let (name, number) = entry(new)?;
                        put(&mut l, name, number.parse().map_err(|_| wrong())?);
                    }
                    None => take(&mut l, minus.unwrap_or_default())?,
                }
                SettingValue::Numbers(l)
            }
            (SettingTakes::Words(_), SettingValue::Words(had)) if plus.is_some() || minus.is_some() => {
                let mut l = had.clone();
                match plus {
                    // (The name is the first word here: the text may have many.)
                    Some(new) => {
                        let (name, words) = new.split_once(' ').ok_or_else(wrong)?;
                        put(&mut l, name.to_string(), words.trim().to_string());
                    }
                    None => take(&mut l, minus.unwrap_or_default())?,
                }
                SettingValue::Words(l)
            }
            _ => return from_toml(&self.takes, &whole(t)?),
        };
        fits(&self.takes, value)
    }
}

/// Put an entry into a table, in place of the one of that name.
fn put<T>(l: &mut Vec<(String, T)>, name: String, value: T) {
    match l.iter_mut().find(|e| e.0 == name) {
        Some(e) => e.1 = value,
        None => l.push((name, value)),
    }
}

fn take<T>(l: &mut Vec<(String, T)>, name: &str) -> Result<(), String> {
    let at = l.iter().position(|e| e.0 == name).ok_or_else(|| format!("a name it has, not {name:?}"))?;
    l.remove(at);
    Ok(())
}

// ---------- values in the file ----------

/// What a setting is, from the file. An error says what it takes and what it got.
fn from_toml(takes: &SettingTakes, item: &Item) -> Result<SettingValue, String> {
    let wrong = |got: &str| Err(format!("{}, not {got}", asked(takes)));
    let other = || {
        let is = match item {
            Item::Value(Value::Array(_)) => "a list".to_string(),
            Item::None | Item::Table(_) | Item::ArrayOfTables(_) | Item::Value(Value::InlineTable(_)) => "a table".into(),
            Item::Value(v) => v.clone().decorated("", "").to_string(),
        };
        wrong(&is)
    };
    let number = |v: &Item| v.as_float().or_else(|| v.as_integer().map(|n| n as f64));
    let value = match takes {
        SettingTakes::Toggle(_) => item.as_bool().map(SettingValue::Toggle),
        SettingTakes::Whole(_) => item.as_integer().map(SettingValue::Whole),
        SettingTakes::Number(_) => number(item).map(SettingValue::Number),
        SettingTakes::Text(_) | SettingTakes::Choice(_) => item.as_str().map(|t| SettingValue::Text(t.into())),
        SettingTakes::Time(_) => match item.as_str() {
            Some(t) => return read_time(t).map(SettingValue::Time).map_or_else(|| wrong(&format!("{t:?}")), Ok),
            None => (item.as_integer() == Some(0)).then_some(SettingValue::Time(0)),
        },
        SettingTakes::Texts(_) => item.as_array().and_then(|a| a.iter().map(|v| v.as_str().map(String::from)).collect::<Option<_>>()).map(SettingValue::Texts),
        SettingTakes::Numbers(_) => match item.as_table_like() {
            Some(t) => {
                let mut l = Vec::new();
                for (k, v) in t.iter() {
                    l.push((k.to_string(), number(v).ok_or_else(|| format!("a number for {k}, not {}", v.to_string().trim()))?));
                }
                Some(SettingValue::Numbers(l))
            }
            None => None,
        },
        SettingTakes::Words(_) => match item.as_table_like() {
            Some(t) => {
                let mut l = Vec::new();
                for (k, v) in t.iter() {
                    l.push((k.to_string(), v.as_str().ok_or_else(|| format!("a text in quotes for {k}, not {}", v.to_string().trim()))?.to_string()));
                }
                Some(SettingValue::Words(l))
            }
            None => None,
        },
    };
    match value {
        Some(v) => fits(takes, v),
        None => other(),
    }
}

/// A value for the file. (A table of its own for what has names.)
fn to_toml(v: &SettingValue) -> Item {
    fn table<T: Clone + Into<Value>>(l: &[(String, T)]) -> Item {
        let mut t = Table::new();
        l.iter().for_each(|(n, x)| _ = t.insert(n, Item::Value(x.clone().into())));
        Item::Table(t)
    }
    match v {
        SettingValue::Toggle(on) => (*on).into(),
        SettingValue::Whole(n) => (*n).into(),
        SettingValue::Number(n) => Item::Value(tidy(*n)),
        SettingValue::Text(t) => t.as_str().into(),
        SettingValue::Time(t) => time(*t).into(),
        SettingValue::Texts(l) => {
            let mut a = Array::from_iter(l.iter().map(String::as_str));
            // One to a line, unless they are few and short.
            if l.iter().map(|t| t.chars().count() + 4).sum::<usize>() > 60 {
                a.iter_mut().for_each(|v| v.decor_mut().set_prefix("\n    "));
                a.set_trailing("\n");
                a.set_trailing_comma(true);
            }
            a.into()
        }
        SettingValue::Numbers(l) => table(&l.iter().map(|(n, x)| (n.clone(), tidy(*x))).collect::<Vec<_>>()),
        SettingValue::Words(l) => table(l),
    }
}

/// `5` instead of `5.0`: owners write whole numbers so.
fn tidy(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 { (x as i64).into() } else { x.into() }
}

/// Put `new` in the place of `old`, and leave everything round it as the owner has it.
fn replace(old: &mut Item, new: Item) {
    let new = match (&*old, new) {
        // A table that was written in one line stays so.
        (Item::Value(Value::InlineTable(_)), Item::Table(t)) => Item::Value(Value::InlineTable(t.into_inline_table())),
        (_, new) => new,
    };
    fn entries(had: &mut dyn TableLike, new: &dyn TableLike) {
        let gone: Vec<String> = had.iter().map(|(k, _)| k.to_string()).filter(|k| !new.contains_key(k)).collect();
        gone.iter().for_each(|k| _ = had.remove(k));
        for (k, v) in new.iter() {
            match had.get_mut(k) {
                Some(old) => replace(old, v.clone()),
                None => _ = had.insert(k, v.clone()),
            }
        }
    }
    let same = |a: &Item, b: &Item| match (a, b) {
        (Item::Value(Value::String(a)), Item::Value(Value::String(b))) => a.value() == b.value(),
        (Item::Value(Value::Integer(a)), Item::Value(Value::Integer(b))) => a.value() == b.value(),
        (Item::Value(Value::Float(a)), Item::Value(Value::Float(b))) => a.value() == b.value(),
        (Item::Value(Value::Float(a)), Item::Value(Value::Integer(b))) => *a.value() == *b.value() as f64,
        (Item::Value(Value::Boolean(a)), Item::Value(Value::Boolean(b))) => a.value() == b.value(),
        _ => false,
    };
    if same(old, &new) {
        return;
    }
    match (old, new) {
        (Item::Table(had), Item::Table(new)) => entries(had, &new),
        (Item::Value(Value::InlineTable(had)), Item::Value(Value::InlineTable(new))) => entries(had, &new),
        (Item::Value(had), Item::Value(mut new)) => {
            *new.decor_mut() = had.decor().clone();
            *had = new;
        }
        (old, new) => *old = new,
    }
}

// ---------- the file ----------

/// The line of the file (from 1) that a place in it is on.
fn line_of(text: &str, at: usize) -> usize {
    text.as_bytes()[..at.min(text.len())].iter().filter(|b| **b == b'\n').count() + 1
}

/// The file as TOML, without the lines that are none: they are told with their numbers.
fn parsed(text: &str) -> (ImDocument<String>, Vec<(usize, String)>) {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let mut wrong = Vec::new();
    while wrong.len() < WRONG {
        let now = lines.join("\n");
        let e = match ImDocument::parse(now.clone()) {
            Ok(doc) => return (doc, wrong),
            Err(e) => e,
        };
        // (What was begun and never ended is found at the end of the file.)
        let at = e.span().map_or(0, |s| line_of(&now, s.start) - 1);
        let full = |i: &usize| !lines[*i].trim().is_empty();
        let Some(i) = (0..=at.min(lines.len() - 1)).rev().find(full).or_else(|| (0..lines.len()).find(full)) else { break };
        lines[i] = "";
        wrong.push((i + 1, e.message().trim().replace('\n', ", ")));
    }
    (ImDocument::parse(String::new()).unwrap_or_else(|e| unreachable!("{e}")), wrong)
}

/// The item a setting is, with dots between the tables. An error: what has to be a table and is not.
fn find<'a>(doc: &'a Item, name: &'a str) -> Result<Option<&'a Item>, &'a str> {
    let mut at = doc;
    let mut from = 0;
    for part in name.split('.') {
        let Some(table) = at.as_table_like() else { return Err(&name[..from - 1]) };
        match table.get(part) {
            Some(i) if !i.is_none() => at = i,
            _ => return Ok(None),
        }
        from += part.len() + 1;
    }
    Ok(Some(at))
}

/// How many letters have to be changed to make one word another.
fn apart(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut before = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.bytes().enumerate() {
            let here = (before + (x != y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            before = std::mem::replace(&mut row[j + 1], here);
        }
    }
    row[b.len()]
}

/// Read a file. A setting that is not in it is what it is at first, and one that does not fit is
/// what it was `before`.
fn read(list: &[Setting], text: &str, before: Option<&[SettingValue]>) -> Read {
    let (doc, wrong) = parsed(text);
    let mut troubles: Vec<(usize, String)> = wrong.iter().map(|(n, why)| (*n, format!("this is no TOML and passed over: {why}"))).collect();
    let broken = wrong.iter().min().map(|(n, _)| format!("line {n} has to be put right first"));
    let mut values = Vec::new();
    let mut missing = false;
    for (i, s) in list.iter().enumerate() {
        let kept = || before.and_then(|b| b.get(i)).cloned().unwrap_or_else(|| initial(&s.takes));
        values.push(match find(doc.as_item(), &s.name) {
            Ok(Some(item)) => match from_toml(&s.takes, item) {
                Ok(v) => v,
                Err(why) => {
                    let kept = kept();
                    let line = item.span().map_or(0, |at| line_of(doc.raw(), at.start));
                    let why = if s.secret { asked(&s.takes) } else { why };
                    troubles.push((line, format!("{} takes {why}. It is {} for now", s.name, s.shown(&kept))));
                    kept
                }
            },
            Ok(None) => {
                missing = true;
                initial(&s.takes)
            }
            Err(table) => {
                let line = find(doc.as_item(), table).ok().flatten().and_then(Item::span).map_or(0, |at| line_of(doc.raw(), at.start));
                troubles.push((line, format!("{table} has to be a table ([{table}]) with {} in it", s.name)));
                kept()
            }
        });
    }
    unknown(list, doc.as_item(), "", &mut |name, key| {
        let line = key.map_or(0, |at| line_of(doc.raw(), at));
        let close = list.iter().map(|s| (apart(&s.name, name), &s.name)).min().filter(|(n, _)| *n <= 1 + name.len() / 4);
        let meant = close.map_or(String::new(), |(_, n)| format!(" (is it {n}?)"));
        troubles.push((line, format!("there is no setting {name}{meant}")));
    });
    troubles.sort();
    let troubles = troubles.into_iter().map(|(n, why)| if n == 0 { why } else { format!("line {n}: {why}") }).collect();
    Read { values, troubles, broken, missing }
}

/// Go through what is in the file and no setting.
fn unknown(list: &[Setting], item: &Item, within: &str, tell: &mut dyn FnMut(&str, Option<usize>)) {
    let Some(table) = item.as_table_like() else { return };
    for (key, item) in table.iter() {
        let name = if within.is_empty() { key.to_string() } else { format!("{within}.{key}") };
        if list.iter().any(|s| s.name == name) {
            continue;
        }
        let inside = |s: &Setting| s.name.strip_prefix(&name).is_some_and(|r| r.starts_with('.'));
        if list.iter().any(inside) && item.is_table_like() {
            unknown(list, item, &name, tell);
        } else if !list.iter().any(inside) {
            let at = table.get_key_value(key).and_then(|(k, _)| k.span()).or_else(|| item.span());
            tell(&name, at.map(|s| s.start));
        }
    }
}

/// What a setting is for and what it takes, as the comment above it.
fn comment(s: &Setting) -> String {
    let takes = asked(&s.takes);
    let first = initial(&s.takes);
    let first = match &first {
        SettingValue::Text(t) if t.is_empty() => String::new(),
        SettingValue::Texts(_) | SettingValue::Numbers(_) | SettingValue::Words(_) => String::new(),
        _ if s.secret => String::new(),
        // (Not to be torn apart at the end of a line.)
        v => match format!("At first: {}.", said(v)) {
            t if t.len() < 40 => format!(" {}", t.replace(' ', "\u{1}")),
            t => format!(" {t}"),
        },
    };
    let mut words = format!("{} {}{}.{first}", s.about.trim(), takes[..1].to_uppercase(), &takes[1..]).trim_start().to_string();
    // (A text needs no telling.)
    if matches!(s.takes, SettingTakes::Text(_)) && !s.about.is_empty() {
        words = format!("{}{first}", s.about.trim());
    }
    let mut out = String::new();
    for line in words.lines() {
        let mut len = usize::MAX;
        for word in line.split_whitespace() {
            let n = word.chars().count() + 1;
            if len.saturating_add(n) > WIDE {
                out.push_str(if out.is_empty() { "#" } else { "\n#" });
                len = 1;
            }
            let _ = write!(out, " {word}");
            len += n;
        }
        if len == usize::MAX {
            out.push_str("\n#");
        }
    }
    out.push('\n');
    out.replace('\u{1}', " ")
}

/// The text of a file with these settings in it: `text` with what is missing added, and with what
/// `changed` puts in another place.
fn written(title: &str, list: &[Setting], text: &str, changed: Option<(usize, &SettingValue)>) -> Result<String, String> {
    let mut doc = text.parse::<DocumentMut>().map_err(|e| e.message().to_string())?;
    for (i, s) in list.iter().enumerate() {
        let new = changed.filter(|(at, _)| *at == i).map(|(_, v)| v);
        let (tables, key) = s.name.rsplit_once('.').map_or(("", s.name.as_str()), |(t, k)| (t, k));
        let mut table: &mut dyn TableLike = doc.as_table_mut();
        for part in tables.split('.').filter(|p| !p.is_empty()) {
            let inner = table.entry(part).or_insert_with(|| {
                let mut t = Table::new();
                t.decor_mut().set_prefix("\n");
                Item::Table(t)
            });
            table = inner.as_table_like_mut().ok_or_else(|| format!("{tables} has to be a table"))?;
        }
        match (table.get_mut(key).filter(|i| !i.is_none()), new) {
            (Some(old), Some(v)) => replace(old, to_toml(v)),
            (Some(_), None) => {}
            (None, v) => {
                let first = initial(&s.takes);
                let mut item = to_toml(v.unwrap_or(&first));
                let above = format!("\n{}", comment(s));
                if let Item::Table(t) = &mut item {
                    t.decor_mut().set_prefix(above);
                    table.insert(key, item);
                } else {
                    table.insert(key, item);
                    if let Some(mut k) = table.key_mut(key) {
                        k.leaf_decor_mut().set_prefix(above);
                    }
                }
            }
        }
    }
    // (An owner's own words stay on top.)
    if !text.trim().is_empty() {
        return Ok(doc.to_string());
    }
    let head = format!(
        "# {title}. Operators can change this in the game, too: /plugins settings {}\n# What is changed here counts as soon as the file is saved.\n",
        title.split_whitespace().next().unwrap_or_default()
    );
    Ok(head + &doc.to_string())
}

impl Now {
    fn text(&self) -> &str {
        if let OnDisk::Text(t) = &self.file { t } else { "" }
    }
}

/// Read a plugin's file.
pub fn on_disk(file: &Path) -> OnDisk {
    if std::fs::metadata(file).is_ok_and(|m| m.len() > LARGE) {
        return OnDisk::Bad(format!("it is larger than {} KiB", LARGE >> 10));
    }
    match crate::files::read(file) {
        Ok(bytes) => String::from_utf8(bytes).map_or_else(|_| OnDisk::Bad("it is no text in UTF-8".into()), OnDisk::Text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => OnDisk::Nothing,
        Err(e) => OnDisk::Bad(format!("it cannot be read: {e}")),
    }
}

impl Config {
    /// The settings of a plugin as its file has them. (`begin` writes it.)
    pub fn open(info: &PluginInfo, folder: &Path) -> Config {
        let file = folder.join(&info.id).join(FILE);
        let title = format!("{} {}", info.id, info.version);
        let c = Config { plugin: info.id.clone(), title, list: info.settings.clone(), file, now: Mutex::default() };
        if !c.list.is_empty() {
            *c.now.lock() = c.now_with(on_disk(&c.file), None);
        }
        c
    }

    /// What is so with this file. A setting that is wrong in it is what it was `before`.
    fn now_with(&self, file: OnDisk, before: Option<&[SettingValue]>) -> Now {
        let (text, bad) = match &file {
            OnDisk::Nothing => ("", None),
            OnDisk::Text(t) => (t.as_str(), None),
            OnDisk::Bad(why) => ("", Some(why)),
        };
        if let Some(why) = bad {
            let values = before.map_or_else(|| self.list.iter().map(|s| initial(&s.takes)).collect(), <[_]>::to_vec);
            return Now { values, troubles: vec![why.clone()], broken: Some(format!("{}: {why}", self.place())), file, untold: Vec::new() };
        }
        let r = read(&self.list, text, before);
        Now { values: r.values, troubles: r.troubles, broken: r.broken.map(|b| format!("{}: {b}", self.place())), file, untold: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The file, as the owner knows it.
    fn place(&self) -> String {
        format!("plugins/{}/{FILE}", self.plugin)
    }

    /// The plugin starts: read the file once more (it may have been loaded a while ago) and write
    /// what it lacks, all of it the first time, or what a newer version of the plugin brings. The
    /// log says what is wrong with it.
    pub fn begin(&self) {
        if self.list.is_empty() {
            return;
        }
        let file = on_disk(&self.file);
        let mut now = self.now.lock();
        if now.file != file {
            *now = self.now_with(file, None);
        }
        now.troubles.iter().for_each(|t| log::warn!("plugin {}: {}, {t}", self.plugin, self.place()));
        if now.broken.is_some() {
            return;
        }
        if (now.file == OnDisk::Nothing || read(&self.list, now.text(), None).missing)
            && let Err(why) = self.write(&mut now, None)
        {
            log::warn!("plugin {}: {why}", self.plugin);
        }
    }

    fn write(&self, now: &mut Now, changed: Option<(usize, &SettingValue)>) -> Result<(), String> {
        let text = written(&self.title, &self.list, now.text(), changed).map_err(|e| format!("cannot write {}: {e}", self.place()))?;
        if text != now.text() {
            crate::files::write(&self.file, text.clone().into_bytes()).map_err(|e| format!("cannot write {}: {e}", self.place()))?;
            now.file = OnDisk::Text(text);
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<SettingValue> {
        let i = self.list.iter().position(|s| s.name == name)?;
        self.now.lock().values.get(i).cloned()
    }

    /// Change one, in the file, too. Whether it is another value than before.
    pub fn set(&self, name: &str, value: SettingValue) -> Result<bool, String> {
        let i = self.list.iter().position(|s| s.name == name).ok_or_else(|| format!("{} has no setting {name}", self.plugin))?;
        let value = fits(&self.list[i].takes, value).map_err(|why| format!("{name} takes {why}"))?;
        let mut now = self.now.lock();
        // (The owner may have changed the file a moment ago: that is not to be lost.)
        let changed = self.look_again(&mut now, on_disk(&self.file));
        now.untold.extend(changed);
        if let Some(line) = &now.broken {
            return Err(line.clone());
        }
        if same(&now.values[i], &value) {
            return Ok(false);
        }
        self.write(&mut now, Some((i, &value)))?;
        now.values[i] = value;
        // (What was wrong about this one is not any more.)
        now.troubles = read(&self.list, now.text(), Some(&now.values)).troubles;
        Ok(true)
    }

    /// The file has changed: what it says counts from now on. The names of the settings that are
    /// not what they were.
    pub fn reread(&self, seen: OnDisk) -> Vec<String> {
        let mut now = self.now.lock();
        // (The watcher looked a moment ago. What was set in the game since is in the file by now, and
        // is not to be undone by what it held before.)
        let file = if now.file == seen { seen } else { on_disk(&self.file) };
        let mut changed = std::mem::take(&mut now.untold);
        for name in self.look_again(&mut now, file) {
            if !changed.contains(&name) {
                changed.push(name);
            }
        }
        changed
    }

    fn look_again(&self, now: &mut Now, file: OnDisk) -> Vec<String> {
        if now.file == file {
            return Vec::new();
        }
        let new = self.now_with(file, Some(&now.values));
        for t in new.troubles.iter().filter(|t| !now.troubles.contains(t)) {
            log::warn!("plugin {}: {}, {t}", self.plugin, self.place());
        }
        let changed = self.list.iter().zip(new.values.iter().zip(&now.values)).filter(|(_, (a, b))| !same(a, b)).map(|(s, _)| s.name.clone()).collect();
        *now = Now { untold: std::mem::take(&mut now.untold), ..new };
        // (Whoever takes the file away wants a new one.)
        if now.file == OnDisk::Nothing
            && let Err(why) = self.write(now, None)
        {
            log::warn!("plugin {}: {why}", self.plugin);
        }
        changed
    }

    /// What is wrong with the file, for the owner.
    pub fn troubles(&self) -> Vec<String> {
        self.now.lock().troubles.iter().map(|t| format!("{}, {t}", self.place())).collect()
    }

    /// The settings and what they are.
    pub fn all(&self) -> Vec<(Setting, SettingValue)> {
        self.list.iter().cloned().zip(self.now.lock().values.iter().cloned()).collect()
    }
}

/// Whether two values are the same.
pub fn same(a: &SettingValue, b: &SettingValue) -> bool {
    use SettingValue::*;
    match (a, b) {
        (Toggle(a), Toggle(b)) => a == b,
        (Whole(a), Whole(b)) => a == b,
        (Number(a), Number(b)) => a == b,
        (Text(a), Text(b)) => a == b,
        (Time(a), Time(b)) => a == b,
        (Texts(a), Texts(b)) => a == b,
        (Numbers(a), Numbers(b)) => a == b,
        (Words(a), Words(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ChoiceSetting, NumberSetting};
    use super::*;

    fn setting(name: &str, about: &str, takes: SettingTakes) -> Setting {
        Setting { name: name.into(), about: about.into(), takes, secret: false }
    }

    fn whole(initial: i64, least: Option<i64>, most: Option<i64>) -> SettingTakes {
        SettingTakes::Whole(WholeSetting { initial, least, most })
    }

    /// One of every kind.
    fn list() -> Vec<Setting> {
        let options = ["easy", "hard"].map(String::from).to_vec();
        vec![
            setting("welcome", "Greet players who join.", SettingTakes::Toggle(true)),
            setting("homes.most", "How many homes a player may have.", whole(3, Some(1), Some(20))),
            setting("homes.wait", "How long to stand still before going home.", SettingTakes::Time(60)),
            setting("rate", "", SettingTakes::Number(NumberSetting { initial: 1.5, least: Some(0.0), most: None })),
            setting("mode", "", SettingTakes::Choice(ChoiceSetting { initial: "easy".into(), options })),
            Setting { secret: true, ..setting("token", "What the other side knows us by.", SettingTakes::Text(String::new())) },
            setting("rewards", "Commands for whoever votes.", SettingTakes::Texts(vec!["say hello".into()])),
            setting("prices", "What things cost.", SettingTakes::Numbers(vec![("minecraft:diamond".into(), 50.0), ("dirt".into(), 0.5)])),
            setting("servers", "", SettingTakes::Words(Vec::new())),
        ]
    }

    fn info(settings: Vec<Setting>) -> PluginInfo {
        PluginInfo {
            id: "homes".into(),
            name: "Homes".into(),
            version: "1.0.0".into(),
            description: String::new(),
            authors: Vec::new(),
            needs: Vec::new(),
            clashes: Vec::new(),
            offers: Vec::new(),
            asked: super::super::Asked::Normally,
            updates: String::new(),
            settings,
        }
    }

    /// A plugin's settings with its file in a folder of the test's own.
    struct Here(Config, PathBuf);
    impl Here {
        fn new(name: &str, text: Option<&str>, settings: Vec<Setting>) -> Here {
            let dir = std::env::temp_dir().join(format!("flint-plugins-settings-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("homes")).unwrap();
            if let Some(text) = text {
                std::fs::write(dir.join("homes").join(FILE), text).unwrap();
            }
            check(&settings).unwrap();
            let c = Config::open(&info(settings), &dir);
            c.begin();
            Here(c, dir)
        }
        fn text(&self) -> String {
            std::fs::read_to_string(self.0.file()).unwrap()
        }
        fn is(&self, name: &str) -> String {
            said(&self.0.get(name).unwrap())
        }
        /// The owner saves the file.
        fn save(&self, text: &str) -> Vec<String> {
            std::fs::write(self.0.file(), text).unwrap();
            self.0.reread(on_disk(self.0.file()))
        }
        /// Somebody types this for a setting.
        fn put(&self, name: &str, typed: &str) -> Result<bool, String> {
            let (s, now) = self.0.all().into_iter().find(|(s, _)| s.name == name).unwrap();
            self.0.set(name, s.typed(typed, &now)?)
        }
    }
    impl Drop for Here {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    #[test]
    fn a_new_file_says_what_everything_is_for() {
        let h = Here::new("new", None, list());
        assert_eq!(
            h.text(),
            r##"# homes 1.0.0. Operators can change this in the game, too: /plugins settings homes
# What is changed here counts as soon as the file is saved.

# Greet players who join. True or false. At first: true.
welcome = true

# A number, 0 or more. At first: 1.5.
rate = 1.5

# One of easy, hard. At first: "easy".
mode = "easy"

# What the other side knows us by.
token = ""

# Commands for whoever votes. A list of texts.
rewards = ["say hello"]

[homes]

# How many homes a player may have. A whole number, 1 to 20. At first: 3.
most = 3

# How long to stand still before going home. A time such as 30s, 10m, 1h 30m or 7d.
# At first: 3s.
wait = "3s"

# What things cost. Names with a number each.
[prices]
"minecraft:diamond" = 50
dirt = 0.5

# Names with a text each.
[servers]
"##
        );
        assert!(h.0.troubles().is_empty(), "{:?}", h.0.troubles());
        // Reading it gives what was written.
        let again = Config::open(&info(list()), &h.1);
        for ((s, a), (_, b)) in h.0.all().iter().zip(again.all()) {
            assert!(same(a, &b) && same(a, &initial(&s.takes)), "{}: {} and {}", s.name, said(a), said(&b));
        }
    }

    #[test]
    fn the_owners_words_stay() {
        let mine = "# my own words\nwelcome = false # not on this server\nrate=2\nold = 1\n\n[homes] # houses\n  most = 7   # enough\n\n[prices]\ndirt = 1 # cheap\nstone = 2\n";
        let h = Here::new("words", Some(mine), list());
        assert_eq!([h.is("welcome"), h.is("rate"), h.is("homes.most"), h.is("homes.wait"), h.is("prices")], ["false", "2", "7", "3s", "dirt 1, stone 2"]);
        // What was missing is there now, and the rest is as it was.
        let text = h.text();
        for line in mine.lines() {
            assert!(text.lines().any(|l| l == line), "{line:?} is gone from\n{text}");
        }
        assert!(
            text.starts_with("# my own words\nwelcome = false # not on this server\n") && text.contains("wait = \"3s\"") && text.contains("[servers]"),
            "{text}"
        );
        assert_eq!(h.0.troubles(), ["plugins/homes/config.toml, line 4: there is no setting old"]);
        // Changing one changes that and nothing else.
        assert_eq!(h.put("homes.most", "9"), Ok(true));
        assert_eq!(h.text(), text.replace("most = 7   # enough", "most = 9   # enough"));
        assert_eq!(h.put("homes.most", "9"), Ok(false));
        assert_eq!(h.put("prices", "- stone"), Ok(true));
        assert_eq!(h.put("prices", "+ minecraft:iron_ingot 2.5"), Ok(true));
        let text = h.text();
        assert!(text.contains("[prices]\ndirt = 1 # cheap\n\"minecraft:iron_ingot\" = 2.5\n"), "{text}");
        // (Nothing of that is told to the plugin again as the watcher sees the file.)
        assert_eq!(h.0.reread(on_disk(h.0.file())), Vec::<String>::new());
    }

    /// The watcher reads the file, somebody sets something in the game, and only then the game
    /// hears of what the watcher read.
    #[test]
    fn what_the_watcher_read_before_a_change_does_not_undo_it() {
        let h = Here::new("before", Some("rate = 2\n"), list());
        let seen = on_disk(h.0.file());
        assert_eq!(h.put("rate", "5"), Ok(true));
        assert_eq!(h.0.reread(seen), Vec::<String>::new());
        assert_eq!(h.is("rate"), "5");
        assert!(h.text().contains("rate = 5\n"), "{}", h.text());
    }

    #[test]
    fn what_does_not_fit_stays_as_it_was() {
        let h = Here::new("wrong", None, list());
        let changed = h.save(
            "welcom = false\nrate = -1\nmode = \"HARD\"\ntoken = 5\nrewards = \"say\"\nhomes.most = 21\nhomes.wait = \"soon\"\n[prices]\ndirt = \"much\"\n",
        );
        assert_eq!(changed, ["mode"]);
        assert_eq!([h.is("mode"), h.is("rate"), h.is("homes.most")], ["\"hard\"", "1.5", "3"]);
        let place = "plugins/homes/config.toml, line";
        assert_eq!(
            h.0.troubles(),
            [
                format!("{place} 1: there is no setting welcom (is it welcome?)"),
                format!("{place} 2: rate takes a number, 0 or more, not -1. It is 1.5 for now"),
                format!("{place} 4: token takes a text. It is \"\" for now"),
                format!("{place} 5: rewards takes a list of texts, not \"say\". It is \"say hello\" for now"),
                format!("{place} 6: homes.most takes a whole number, 1 to 20, not 21. It is 3 for now"),
                format!("{place} 7: homes.wait takes a time such as 30s, 10m, 1h 30m or 7d, not \"soon\". It is 3s for now"),
                format!("{place} 8: prices takes a number for dirt, not \"much\". It is minecraft:diamond 50, dirt 0.5 for now"),
            ]
        );
        // Changing one of them in the game puts it right.
        assert_eq!(h.put("homes.most", "20"), Ok(true));
        assert!(h.text().contains("homes.most = 20\n"), "{}", h.text());
        assert_eq!(h.0.troubles().len(), 6);
        // What they had is kept, not what they are at first.
        assert_eq!(h.save("homes = 5\n"), ["mode"]);
        assert_eq!([h.is("homes.most"), h.is("mode")], ["20", "\"easy\""]);
        assert_eq!(h.0.troubles().len(), 2, "{:?}", h.0.troubles());
        assert!(h.put("homes.most", "4").unwrap_err().contains("homes has to be a table"), "{}", h.text());
    }

    #[test]
    fn a_line_that_is_no_toml_does_not_take_the_others_along() {
        let h = Here::new("lines", None, list());
        assert_eq!(h.save("rate = 4\nwelcome = no\nmode = \"hard\n[homes]\nmost = 5\n"), ["homes.most", "rate"]);
        assert_eq!([h.is("rate"), h.is("welcome"), h.is("mode"), h.is("homes.most")], ["4", "true", "\"easy\"", "5"]);
        let told = h.0.troubles();
        assert!(told.len() == 2 && told[0].contains("line 2: this is no TOML") && told[1].contains("line 3: this is no TOML"), "{told:?}");
        // Flint does not write into such a file: the owner's lines would be lost.
        let text = h.text();
        assert_eq!(h.put("rate", "5"), Err("plugins/homes/config.toml: line 2 has to be put right first".into()));
        assert_eq!((h.text(), h.is("rate")), (text, "4".into()));
        assert_eq!(h.save("rate = 4\nwelcome = false\n[homes]\nmost = 5\n"), ["welcome"]);
        assert_eq!(h.put("rate", "5"), Ok(true));
    }

    #[test]
    fn files_from_anywhere() {
        // From Windows, with its line ends and the mark that some editors put before everything.
        let h = Here::new("windows", Some("\u{feff}welcome = false\r\n[homes]\r\nmost = 5\r\n"), list());
        assert_eq!([h.is("welcome"), h.is("homes.most")], ["false", "5"]);
        assert!(h.0.troubles().is_empty(), "{:?}", h.0.troubles());
        assert_eq!(h.put("homes.most", "6"), Ok(true));
        assert_eq!([h.is("welcome"), h.is("homes.most")], ["false", "6"]);
        // No text at all.
        std::fs::write(h.0.file(), [0xff, 0xfe, 0]).unwrap();
        assert_eq!(h.0.reread(on_disk(h.0.file())), Vec::<String>::new());
        assert_eq!(h.0.troubles(), ["plugins/homes/config.toml, it is no text in UTF-8"]);
        assert_eq!(h.put("homes.most", "7"), Err("plugins/homes/config.toml: it is no text in UTF-8".into()));
        // Gone: a new one with everything as it was at first.
        std::fs::remove_file(h.0.file()).unwrap();
        assert_eq!(h.0.reread(on_disk(h.0.file())), ["welcome", "homes.most"]);
        assert!(h.text().contains("\nwelcome = true\n"), "{}", h.text());
    }

    #[test]
    fn what_the_owner_just_saved_is_not_lost() {
        let h = Here::new("both", None, list());
        let text = h.text();
        std::fs::write(h.0.file(), text.replace("welcome = true", "welcome = false")).unwrap();
        // Another is changed in the game before anybody looked at the file again.
        assert_eq!(h.put("rate", "3"), Ok(true));
        assert!(h.text().contains("\nwelcome = false\n") && h.text().contains("\nrate = 3\n"), "{}", h.text());
        // The plugin still hears of the first.
        assert_eq!(h.0.reread(on_disk(h.0.file())), ["welcome"]);
        assert_eq!(h.0.reread(on_disk(h.0.file())), Vec::<String>::new());
    }

    #[test]
    fn typed_words() {
        let h = Here::new("typed", None, list());
        for (name, typed, is) in [
            ("welcome", "off", "false"),
            ("homes.wait", "1h 30m", "1h 30m"),
            ("homes.wait", "0", "0s"),
            ("rate", "2.25", "2.25"),
            ("mode", "Hard", "\"hard\""),
            ("token", "two words", "\"two words\""),
            ("token", "\"in quotes\"", "\"in quotes\""),
            ("rewards", "+ give @s diamond", "\"say hello\", \"give @s diamond\""),
            ("rewards", "- say hello", "\"give @s diamond\""),
            ("rewards", "[\"a\", \"b\"]", "\"a\", \"b\""),
            ("rewards", "[]", "none"),
            ("prices", "+ dirt 2", "minecraft:diamond 50, dirt 2"),
            ("prices", "{ stone = 1 }", "stone 1"),
            ("servers", "+ lobby play.example.com:25565", "lobby \"play.example.com:25565\""),
            ("servers", "+ hall a b c", "lobby \"play.example.com:25565\", hall \"a b c\""),
        ] {
            assert_eq!(h.put(name, typed), Ok(true), "{name} {typed}");
            assert_eq!(h.is(name), is);
        }
        for (name, typed, why) in [
            ("welcome", "maybe", "true or false, not \"maybe\""),
            ("homes.most", "0", "a whole number, 1 to 20, not 0"),
            ("homes.most", "2.5", "a whole number, 1 to 20, not \"2.5\""),
            ("rate", "nan", "a number, 0 or more, not NaN"),
            ("homes.wait", "5 parsecs", "a time such as 30s, 10m, 1h 30m or 7d, not \"5 parsecs\""),
            ("mode", "nightmare", "one of easy, hard, not \"nightmare\""),
            ("prices", "+ dirt", "names with a number each, not \"+ dirt\""),
            ("prices", "- gold", "a name it has, not \"gold\""),
            ("prices", "gold", "names with a number each, not \"gold\""),
        ] {
            assert_eq!(h.put(name, typed), Err(why.to_string()), "{name} {typed}");
        }
        // All of it is in the file as it is here.
        let again = Config::open(&info(list()), &h.1);
        for ((s, a), (_, b)) in h.0.all().iter().zip(again.all()) {
            assert!(same(a, &b), "{}: {} and {} in\n{}", s.name, said(a), said(&b), h.text());
        }
    }

    #[test]
    fn times() {
        for (ticks, text) in [(0, "0s"), (1, "1t"), (30, "1s 10t"), (600, "30s"), (108_000, "1h 30m"), (12_096_000, "7d")] {
            assert_eq!((time(ticks), read_time(text)), (text.to_string(), Some(ticks)));
        }
        for (text, ticks) in [("1.5 h", 108_000), ("10 minutes", 12_000), ("2w", 24_192_000), (" 1h30m ", 108_000), ("0", 0)] {
            assert_eq!(read_time(text), Some(ticks), "{text}");
        }
        for text in ["", "5", "h", "1.2.3s", "-5s", "9999999d", "1h und 5m", "٣s"] {
            assert_eq!(read_time(text), None, "{text}");
        }
    }

    #[test]
    fn plugins_whose_settings_cannot_be() {
        let refused = |list: &[Setting], why: &str| {
            let e = check(list).unwrap_err();
            assert!(e.contains(why), "{e:?} says nothing of {why:?}");
        };
        let on = || SettingTakes::Toggle(true);
        for name in ["", "Welcome", "a b", "a..b", ".a", "a.", "ä", &"x".repeat(65)] {
            refused(&[setting(name, "", on())], "is no name for a setting");
        }
        refused(&[setting("a", "", on()), setting("a", "", on())], "it has the setting a twice");
        refused(&[setting("a.b", "", on()), setting("a", "", on())], "one is a table of the other");
        refused(&[setting("a", "\u{1b}", on())], "what the setting a is for");
        refused(&[setting("a", "", whole(0, Some(1), None))], "it takes a whole number, 1 or more, not 0");
        refused(&[setting("a", "", whole(0, Some(5), Some(1)))], "5 or more and 1 at most");
        refused(
            &[setting("a", "", SettingTakes::Choice(ChoiceSetting { initial: "x".into(), options: vec!["y".into(), "z".into()] }))],
            "it takes one of y, z, not \"x\"",
        );
        refused(&[setting("a", "", SettingTakes::Choice(ChoiceSetting { initial: "x".into(), options: vec!["x".into()] }))], "2 to 64 words");
        refused(&[setting("a", "", SettingTakes::Numbers(vec![("n".into(), 1.0), ("n".into(), 2.0)]))], "n is there twice");
        refused(&(0..201).map(|i| setting(&format!("s{i}"), "", on())).collect::<Vec<_>>(), "a plugin may have 200");
        assert_eq!(check(&list()), Ok(()));
    }

    #[test]
    fn secrets_are_not_shown() {
        let h = Here::new("secret", Some("token = \"hunter2\"\n"), list());
        let (s, v) = h.0.all().into_iter().find(|(s, _)| s.name == "token").unwrap();
        assert_eq!(s.shown(&v), "§o(secret)§r");
        assert_eq!(h.save("token = [\"hunter3\"]\n"), Vec::<String>::new());
        assert!(h.0.troubles().iter().all(|t| !t.contains("hunter")), "{:?}", h.0.troubles());
    }
}
