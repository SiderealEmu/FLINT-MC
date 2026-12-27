//! Worlds saved by older versions of the game: every record (a chunk, a player, a file of
//! `data/`) carries the version that wrote it, and is brought to today's form when it is read,
//! step by step as vanilla's data fixer does (`DataFixers`). The steps from 1.18 on are here;
//! an older world has to be opened with an older Minecraft first. Structure templates may be
//! older (`early`).

mod blocks;
mod early;
mod elsewhere;
pub(crate) mod entities;
pub mod folder;
pub(crate) mod items;
mod level;
mod steps;
#[cfg(test)]
mod tests;
pub(crate) mod text;
pub mod walk;

use crate::data::generated::DATA_VERSION;
use crate::nbt::{Compound, Tag};
pub use level::rule_today;
pub use walk::Kind;

/// The oldest version whose records can be read: 1.18.
pub const OLDEST: i32 = 2860;

/// What a step does, and to what.
enum Do {
    /// Everything of a kind.
    Each(Kind, fn(&mut Tag)),
    /// Everything of a kind that is a compound.
    All(Kind, fn(&mut Compound)),
    /// Entities of one type (without `minecraft:`).
    Entity(&'static str, fn(&mut Compound)),
    BlockEntity(&'static str, fn(&mut Compound)),
    /// Names that changed: new for old, both without `minecraft:`.
    Rename(Kind, &'static [(&'static str, &'static str)]),
}

/// The version a record says it was written by; one that says nothing is as old as can be.
pub fn version(c: &Compound) -> i32 {
    c.int("DataVersion").map_or(-1, |v| v as i32)
}

/// Brings `v`, a `kind` written by version `from`, to the form of version `to`.
pub fn upgrade_to(kind: Kind, v: &mut Tag, from: i32, to: i32) {
    if from < 3818 {
        walk::each(kind, v, Kind::Item, &mut |t| on(t, items::name_inner_data));
    }
    walk::each(kind, v, Kind::BlockName, &mut |t| match t {
        Tag::String(s) if !s.contains(':') && !s.starts_with('#') => s.insert_str(0, "minecraft:"),
        _ => {}
    });
    for (_, step) in early::STEPS.iter().copied().chain([steps::STEPS]).flatten().filter(|(v, _)| *v > from && *v <= to) {
        let mut go = |k: Kind, f: &mut dyn FnMut(&mut Tag)| walk::each(kind, v, k, f);
        match step {
            Do::Each(k, f) => go(*k, &mut |t| f(t)),
            Do::All(k, f) => go(*k, &mut |t| on(t, f)),
            Do::Entity(id, f) => go(Kind::Entity, &mut |t| on_type(t, id, f)),
            Do::BlockEntity(id, f) => go(Kind::BlockEntity, &mut |t| on_type(t, id, f)),
            Do::Rename(k, names) => go(*k, &mut |t| rename(t, names)),
        }
    }
}

/// Brings `c`, a `kind` written by an older version, to today's form.
pub fn upgrade(kind: Kind, c: &mut Compound, from: i32) {
    if from >= DATA_VERSION {
        return;
    }
    let mut v = Tag::Compound(std::mem::take(c));
    upgrade_to(kind, &mut v, from, DATA_VERSION);
    if let Tag::Compound(new) = v {
        *c = new;
    }
}

// ---------------- small tools for the steps ----------------

fn on(t: &mut Tag, f: impl FnOnce(&mut Compound)) {
    if let Tag::Compound(c) = t {
        f(c);
    }
}

fn on_type(t: &mut Tag, id: &str, f: impl FnOnce(&mut Compound)) {
    on(t, |c| {
        if c.str("id").is_some_and(|i| walk::short(i) == id) {
            f(c);
        }
    });
}

fn rename(t: &mut Tag, names: &[(&str, &str)]) {
    if let Tag::String(s) = t {
        if let Some((_, new)) = names.iter().find(|(old, _)| walk::short(s) == *old) {
            *s = format!("minecraft:{new}");
        }
    }
}

fn string(s: impl Into<String>) -> Tag {
    Tag::String(s.into())
}

fn compound(fields: impl IntoIterator<Item = (&'static str, Tag)>) -> Tag {
    Tag::Compound(Compound::of(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}

/// The elements of a list; of a number array too.
fn elements(t: Tag) -> Vec<Tag> {
    match t {
        Tag::List(_, l) => l,
        Tag::ByteArray(b) => b.into_iter().map(|b| Tag::Byte(b as i8)).collect(),
        Tag::IntArray(b) => b.into_iter().map(Tag::Int).collect(),
        Tag::LongArray(b) => b.into_iter().map(Tag::Long).collect(),
        _ => Vec::new(),
    }
}

/// What the steps do to compounds, in the words of vanilla's `Dynamic`.
pub(super) trait Fields {
    fn as_mut(&mut self) -> &mut Compound;

    /// Another name for a field.
    fn rename(&mut self, old: &str, new: &str) {
        self.rename_with(old, new, |t| t);
    }
    fn rename_with(&mut self, old: &str, new: &str, f: impl FnOnce(Tag) -> Tag) {
        if let Some(t) = self.as_mut().remove(old) {
            self.as_mut().insert(new, f(t));
        }
    }
    /// Another value for a field that is there.
    fn change(&mut self, field: &str, f: impl FnOnce(Tag) -> Tag) {
        if let Some(t) = self.as_mut().get_mut(field) {
            let old = std::mem::replace(t, Tag::Byte(0));
            *t = f(old);
        }
    }
    /// The compound in a field, if it is one.
    fn inner(&mut self, field: &str, f: impl FnOnce(&mut Compound)) {
        if let Some(Tag::Compound(c)) = self.as_mut().get_mut(field) {
            f(c);
        }
    }
    /// Every compound in a list.
    fn each(&mut self, field: &str, mut f: impl FnMut(&mut Compound)) {
        self.change(field, |t| match t {
            Tag::List(..) => {
                let mut l = elements(t);
                l.iter_mut().for_each(|e| on(e, &mut f));
                walk::list(l)
            }
            t => t,
        });
    }
    fn drop_all(&mut self, fields: &[&str]) {
        for f in fields {
            self.as_mut().remove(f);
        }
    }
    fn number(&self, field: &str, or: f64) -> f64;
    /// A flag: any number but 0.
    fn flag_or(&self, field: &str, or: bool) -> bool {
        self.number(field, or as u8 as f64) != 0.0
    }
}

impl Fields for Compound {
    fn as_mut(&mut self) -> &mut Compound {
        self
    }
    fn number(&self, field: &str, or: f64) -> f64 {
        self.float(field).unwrap_or(or)
    }
}

/// `{X, Y, Z}` as three numbers.
fn block_pos(t: Tag) -> Tag {
    let at = |k| t.as_compound().and_then(|c| c.whole(k)).map(|v| v as i32);
    match (at("X"), at("Y"), at("Z")) {
        (Some(x), Some(y), Some(z)) => Tag::IntArray(vec![x, y, z]),
        _ => t,
    }
}

/// Three number fields as one position.
fn inline_pos(c: &mut Compound, [x, y, z]: [&str; 3], field: &str) {
    if let (Some(a), Some(b), Some(d)) = (c.whole(x), c.whole(y), c.whole(z)) {
        c.drop_all(&[x, y, z]);
        c.insert(field, Tag::IntArray(vec![a as i32, b as i32, d as i32]));
    }
}

fn dye(id: i64) -> &'static str {
    const NAMES: [&str; 16] = [
        "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
    ];
    usize::try_from(id).ok().and_then(|i| NAMES.get(i)).unwrap_or(&"white")
}
