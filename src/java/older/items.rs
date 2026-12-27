//! Items for older versions. An item a version lacks is shown as its closest relative
//! (tools/older/stand_ins.py), under its own name and with what it can do; which one it
//! really is travels along in the stack's custom data, for what comes back from a creative
//! inventory.

use super::{Tables, V1_20_5, V1_21_2, V1_21_4, V1_21_5, V1_21_9, V26_1, V26_3};
use crate::data::items::{COMPONENT_TYPES, ITEMS, item_id};
use crate::game::ItemStack;
use crate::game::item::{component_id, component_name};
use crate::game::wire::earlier::{decode, encode};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use std::borrow::Cow;

/// Which item a stand-in is, in its custom data.
pub(super) const MARK: &str = "flint:stands_for";
const DATA: &str = "minecraft:custom_data";

/// Before 1.21.4 what a plugin's pack says of looks is known by a number (`plugin::earlier_pack`).
const LOOK: &str = "minecraft:custom_model_data";
const MODEL: &str = "minecraft:item_model";

/// The number of a stack's look, and whether that has a tint, for a version that goes by it.
fn number(t: &'static Tables, s: &ItemStack) -> Option<(i32, bool)> {
    let own = crate::plugin::content::get().filter(|own| t.protocol < V1_21_4 && s.id == own.carrier)?;
    own.look_number(s.component("item_model")?.as_str()?)
}

/// What a version draws a stack by: one whose look has a tint is an item with a tint there, in a dye
/// of that colour.
pub(super) fn drawn<'a>(t: &'static Tables, s: &'a ItemStack) -> Cow<'a, ItemStack> {
    let Some((n, _)) = number(t, s).filter(|n| n.1) else { return Cow::Borrowed(s) };
    let Some(id) = item_id(crate::plugin::earlier_pack::DYED) else { return Cow::Borrowed(s) };
    let tint = match s.component(short(LOOK)).and_then(Tag::as_compound).and_then(|c| c.get("colors")) {
        Some(Tag::IntArray(l)) => l.first().copied(),
        Some(Tag::List(_, l)) => l.first().and_then(Tag::as_i64).map(|n| n as i32),
        _ => None,
    };
    let mut out = s.clone();
    out.id = id;
    out.set_component("dyed_color", Tag::Int(tint.unwrap_or(-1) & 0xff_ffff));
    out.set_component(short(LOOK), look(n));
    if let Some(c) = &mut out.components {
        c.remove(MODEL);
    }
    Cow::Owned(out)
}

fn look(n: i32) -> Tag {
    let mut c = Compound::new();
    c.insert("floats", Tag::List(5, vec![Tag::Float(n as f32)]));
    Tag::Compound(c)
}

/// What a stand-in gets of the item it stands for.
const ITS_OWN: &[&str] = &[
    "max_stack_size", "max_damage", "rarity", "attribute_modifiers", "enchantment_glint_override", "food", "consumable", "tool", "equippable", "glider", "death_protection",
    "damage_resistant", "enchantable", "use_cooldown", "weapon", "blocks_attacks", "attack_range", "swing_animation", "attack_animation", "bundle_contents",
];

/// The item another one is shown as, by its number of today where it has one.
pub fn shown(t: &'static Tables, id: u16) -> (i32, Option<u16>) {
    let there = t.number("item", id as i32).unwrap_or(1);
    (there, t.our_number("item", there).map(|n| n as u16))
}

fn short(k: &str) -> &str {
    k.strip_prefix("minecraft:").unwrap_or(k)
}

fn full(k: &str) -> String {
    format!("minecraft:{k}")
}

/// What a stand-in is told of the item it stands for: the name, and what differs between the
/// two of what items are from the start.
fn told(t: &'static Tables, id: u16, like: Option<u16>) -> Vec<(String, Tag)> {
    use crate::game::item_defaults::get;
    let mut out = Vec::new();
    if let Some(name) = get(id, "item_name") {
        out.push((full("item_name"), name.into_owned()));
    }
    for name in ITS_OWN {
        let there = match t.protocol {
            // (What a tag has a place for.)
            ..V1_20_5 => matches!(*name, "rarity" | "max_damage" | "attribute_modifiers" | "enchantment_glint_override"),
            _ => component_id(name).and_then(|n| t.number("data_component_type", n as i32)).is_some() || (*name == "consumable" && t.protocol < V1_21_2),
        };
        if !there {
            continue;
        }
        let (ours, theirs) = (get(id, name), like.and_then(|l| get(l, name)));
        match ours {
            Some(v) if theirs.as_deref() != Some(&*v) => out.push((full(name), v.into_owned())),
            None if theirs.is_some() => out.push((format!("!{}", full(name)), Tag::Compound(Compound::new()))),
            _ => {}
        }
    }
    out
}

/// The components of a stack as a version is to have them, still in today's form.
pub(super) fn components(t: &'static Tables, s: &ItemStack, like: Option<u16>) -> Compound {
    let mut c = s.components.as_deref().cloned().unwrap_or_default();
    let has_number = c.get(LOOK).and_then(Tag::as_compound).is_some_and(|l| l.get("floats").is_some());
    if let Some((n, _)) = number(t, s).filter(|_| !has_number) {
        c.insert(LOOK, look(n));
        c.remove(MODEL);
    }
    if t.protocol < V1_21_9
        && let Some(Tag::Compound(look)) = c.get_mut(LOOK)
        && let Some(Tag::List(_, words)) = look.get_mut("strings")
    {
        // (No picture of copper armour is there for a mob of a plugin's to wear: `plugin::worn`.)
        words.iter_mut().filter(|w| w.as_str() == Some("minecraft:copper")).for_each(|w| *w = Tag::String(String::new()));
    }
    if like != Some(s.id) {
        for (k, v) in told(t, s.id, like) {
            let name = k.trim_start_matches('!').to_string();
            if c.get(&name).is_none() && c.get(&format!("!{name}")).is_none() {
                c.insert(k, v);
            }
        }
        let mark = Tag::String(ITEMS[s.id as usize].name.to_string());
        match c.get_mut(DATA) {
            Some(Tag::Compound(d)) => d.insert(MARK, mark),
            _ => {
                let mut d = Compound::new();
                d.insert(MARK, mark);
                c.insert(DATA, Tag::Compound(d));
            }
        }
    }
    c
}

/// The components that showed whether their lines are in the tooltip themselves, before
/// 1.21.5 gave that to `tooltip_display`.
const SAID_THEMSELVES: &[&str] =
    &["unbreakable", "enchantments", "stored_enchantments", "dyed_color", "trim", "attribute_modifiers", "can_break", "can_place_on", "jukebox_playable"];

/// Components in a version's own names and forms: their numbers with their bytes.
fn written(t: &'static Tables, c: &Compound) -> Vec<(i32, Vec<u8>)> {
    let mut out: Vec<(i32, Vec<u8>)> = Vec::with_capacity(c.0.len());
    let display = c.get("minecraft:tooltip_display").and_then(Tag::as_compound);
    let hidden = |name: &str| display.and_then(|d| d.list("hidden_components")).is_some_and(|l| l.iter().any(|n| n.as_str().map(short) == Some(name)));
    let number = |name: &str| component_id(name).and_then(|n| t.number("data_component_type", n as i32)).or_else(|| t.only_there("data_component_type", name));
    let mut put = |name: &str, v: &Tag| {
        let Some(n) = number(name) else { return };
        let mut b = Vec::new();
        if encode(t, name, v, &mut b) {
            if t.protocol < V1_21_5 && SAID_THEMSELVES.contains(&name) {
                b.bool(!hidden(name));
            }
            out.push((n, b));
        }
    };
    let unit = Tag::Compound(Compound::new());
    for (k, v) in &c.0 {
        if k.starts_with('!') {
            continue;
        }
        let name = short(k);
        match name {
            "tooltip_display" if t.protocol < V1_21_5 => {
                let d = v.as_compound();
                if d.is_some_and(|d| d.flag("hide_tooltip")) {
                    put("hide_tooltip", &unit);
                }
                // What `hide_additional_tooltip` hid: the lines of what an item holds or plays.
                let more = ["potion_contents", "written_book_content", "fireworks", "map_id", "banner_patterns", "instrument", "bundle_contents", "container"];
                if more.iter().any(|n| hidden(n)) {
                    put("hide_additional_tooltip", &unit);
                }
            }
            // How a thing swings was one matter for blows and for work.
            "attack_animation" if t.protocol < V26_3 => put("swing_animation", v),
            "damage_resistant" if t.protocol < V1_21_2 => {
                if v.as_compound().and_then(|c| c.str("types")) == Some("#minecraft:is_fire") {
                    put("fire_resistant", &unit);
                }
            }
            // How long a bite takes stood with the food.
            "food" if t.protocol < V1_21_2 => {
                let mut v = v.clone();
                if let (Tag::Compound(f), Some(s)) = (&mut v, c.get("minecraft:consumable").and_then(Tag::as_compound).and_then(|c| c.float("consume_seconds"))) {
                    f.insert("eat_seconds", Tag::Float(s as f32));
                }
                put(name, &v);
            }
            _ => put(name, v),
        }
    }
    out
}

fn patch(t: &'static Tables, c: &Compound, b: &mut Vec<u8>) {
    let added = written(t, c);
    let removed: Vec<i32> = c
        .0
        .iter()
        .filter_map(|(k, _)| {
            let name = short(k.strip_prefix('!')?);
            t.number("data_component_type", component_id(name)? as i32)
        })
        .collect();
    b.var(added.len() as i32);
    b.var(removed.len() as i32);
    for (n, v) in added {
        b.var(n);
        b.bytes(&v);
    }
    removed.into_iter().for_each(|n| b.var(n));
}

/// A stack that may be empty (`ItemStack.OPTIONAL_STREAM_CODEC`).
pub fn stack(t: &'static Tables, s: &ItemStack, b: &mut Vec<u8>) {
    let drawn = drawn(t, s);
    let s = &*drawn;
    if t.protocol < V1_20_5 {
        // (What has a tint is a part of a mob.)
        return super::tags::stack(t, s, matches!(drawn, Cow::Borrowed(_)), b);
    }
    if s.is_empty() {
        return b.var(0);
    }
    let (id, like) = shown(t, s.id);
    b.var(s.count as i32);
    b.var(id);
    patch(t, &components(t, s, like), b);
}

/// An item template; before 26.1 a stack that is not empty.
pub fn template(t: &'static Tables, s: &ItemStack, b: &mut Vec<u8>) {
    if t.protocol < V26_1 {
        return stack(t, s, b);
    }
    let (id, like) = shown(t, s.id);
    b.var(id);
    b.var(s.count.max(1) as i32);
    patch(t, &components(t, s, like), b);
}

/// What a trade asks for (`ItemCost`): an item with the components it must have. A stand-in
/// is asked for by all that tells it from the item it is shown as.
pub fn cost(t: &'static Tables, s: &ItemStack, b: &mut Vec<u8>) {
    let (id, like) = shown(t, s.id);
    b.var(id);
    b.var(s.count as i32);
    exact(t, &components(t, s, like), b);
}

/// The components a stack must have exactly (`DataComponentExactPredicate`).
pub fn exact(t: &'static Tables, c: &Compound, b: &mut Vec<u8>) {
    let l = written(t, c);
    b.var(l.len() as i32);
    for (n, v) in l {
        b.var(n);
        b.bytes(&v);
    }
}

/// A stack for the line shown when a text about it is pointed at, as saved: what it is, its
/// name, its enchantments and its lore.
pub fn saved(t: &'static Tables, s: &ItemStack) -> Compound {
    let (there, like) = shown(t, s.id);
    let names: Vec<&'static str> = ITEMS.iter().map(|i| i.name).collect();
    let mut o = Compound::new();
    o.insert("id", Tag::String(full(t.their_name("item", &names, there).unwrap_or("stone"))));
    o.insert("count", Tag::Int(s.count as i32));
    if t.protocol < V1_20_5 {
        if let Some(tag) = super::tags::told(t, s, like) {
            o.insert("tag", Tag::String(super::tags::snbt(&tag)));
        }
        return o;
    }
    let mut c = Compound::new();
    for (k, v) in components(t, s, like).0 {
        let v = match short(&k) {
            "custom_name" | "item_name" => said(t, v),
            "lore" => match v {
                Tag::List(_, l) => {
                    let l: Vec<Tag> = l.into_iter().map(|v| said(t, v)).collect();
                    Tag::List(l.first().map_or(0, Tag::id), l)
                }
                _ => continue,
            },
            "enchantments" | "stored_enchantments" => {
                let Tag::Compound(mut e) = v else { continue };
                if let Some(Tag::Compound(l)) = e.remove("levels") {
                    e = l;
                }
                e.0.retain(|(k, _)| t.knows("enchantment", short(k)));
                if t.protocol < V1_21_5 {
                    let mut l = Compound::new();
                    l.insert("levels", Tag::Compound(e));
                    e = l;
                }
                Tag::Compound(e)
            }
            "damage" | "max_damage" | "max_stack_size" | "rarity" => v,
            _ => continue,
        };
        c.insert(k, v);
    }
    if !c.0.is_empty() {
        o.insert("components", Tag::Compound(c));
    }
    o
}

/// A text inside of saved data: a string of JSON before 1.21.5.
pub fn said(t: &'static Tables, mut v: Tag) -> Tag {
    super::text::turn(t, &mut v);
    if t.protocol < V1_21_5 { Tag::String(super::text::json(&v)) } else { v }
}

// ---------------- what clients send ----------------

/// The components of a stack of theirs, in today's names and forms.
fn read_patch(t: &'static Tables, r: &mut Reader, delimited: bool) -> DResult<Compound> {
    let _in = crate::nbt::in_stack()?;
    let (added, removed) = (r.var()?, r.var()?);
    if !(0..=128).contains(&added) || !(0..=128).contains(&removed) {
        return Err(DecodeError("too many components"));
    }
    let mut c = Compound::new();
    let mut hidden = Vec::new();
    for _ in 0..added {
        let n = r.var()?;
        if delimited {
            let len = usize::try_from(r.var()?).map_err(|_| DecodeError("bad component length"))?;
            let mut body = Reader::new(r.take(len)?);
            // (One that cannot be read is left out, as with today's clients.)
            let _ = read_one(t, n, &mut body, &mut c, &mut hidden);
        } else {
            read_one(t, n, r, &mut c, &mut hidden)?;
        }
    }
    for _ in 0..removed {
        if let Some(name) = t.our_number("data_component_type", r.var()?).and_then(component_name) {
            c.insert(format!("!minecraft:{name}"), Tag::Compound(Compound::new()));
        }
    }
    if !hidden.is_empty() {
        let mut d = match c.remove("minecraft:tooltip_display") {
            Some(Tag::Compound(d)) => d,
            _ => Compound::new(),
        };
        d.insert("hidden_components", Tag::List(8, hidden));
        c.insert("minecraft:tooltip_display", Tag::Compound(d));
    }
    Ok(c)
}

fn read_one(t: &'static Tables, n: i32, r: &mut Reader, c: &mut Compound, hidden: &mut Vec<Tag>) -> DResult<()> {
    let name = t.their_name("data_component_type", COMPONENT_TYPES, n).ok_or(DecodeError("bad component type"))?;
    let v = decode(t, name, r)?;
    if t.protocol < V1_21_5 && SAID_THEMSELVES.contains(&name) && !r.bool()? {
        hidden.push(Tag::String(full(name)));
    }
    match name {
        "hide_tooltip" => {
            let mut d = Compound::new();
            d.insert("hide_tooltip", Tag::Byte(1));
            c.insert("minecraft:tooltip_display", Tag::Compound(d));
        }
        "swing_animation" => c.insert("minecraft:attack_animation", v),
        "fire_resistant" => {
            let mut d = Compound::new();
            d.insert("types", Tag::String("#minecraft:is_fire".into()));
            c.insert("minecraft:damage_resistant", Tag::Compound(d));
        }
        _ if component_id(name).is_none() => {}
        _ => c.insert(full(name), v),
    }
    Ok(())
}

pub fn read_exact(t: &'static Tables, r: &mut Reader) -> DResult<Compound> {
    let _in = crate::nbt::in_stack()?;
    let mut c = Compound::new();
    let n = r.var()?;
    if !(0..=128).contains(&n) {
        return Err(DecodeError("too many components"));
    }
    for _ in 0..n {
        let n = r.var()?;
        read_one(t, n, r, &mut c, &mut Vec::new())?;
    }
    Ok(c)
}

/// What a stack of theirs really is: a stand-in becomes its item again, without what Flint
/// told the client of it.
pub fn real(t: &'static Tables, id: u16, count: i32, mut c: Compound) -> ItemStack {
    let mut id = id;
    if t.protocol < V1_21_4
        && let Some(own) = crate::plugin::content::get()
        && let Some(item) = c.get(DATA).and_then(Tag::as_compound).and_then(|d| d.str(crate::plugin::content::MARK)).and_then(|id| own.item(id))
        && c.get(LOOK) == own.look_number(&item.id).map(|n| look(n.0)).as_ref()
    {
        c.remove(LOOK);
        c.insert(MODEL, Tag::String(item.id.clone()));
    }
    let mark = match c.get_mut(DATA) {
        Some(Tag::Compound(d)) => d.remove(MARK),
        _ => None,
    };
    if let Some(item) = mark.as_ref().and_then(Tag::as_str).and_then(item_id) {
        if c.get(DATA).and_then(Tag::as_compound).is_some_and(|d| d.0.is_empty()) {
            c.remove(DATA);
        }
        let (_, like) = shown(t, item);
        if like == Some(id) || like.is_none() {
            for (k, v) in told(t, item, like) {
                let same = match (c.get(&k), short(k.trim_start_matches('!'))) {
                    (Some(_), _) if k.starts_with('!') => true,
                    (Some(now), name) => {
                        let (mut a, mut b) = (Vec::new(), Vec::new());
                        encode(t, name, now, &mut a);
                        encode(t, name, &v, &mut b);
                        a == b
                    }
                    _ => false,
                };
                if same {
                    c.remove(&k);
                }
            }
            id = item;
        }
    }
    ItemStack { id, count: count.clamp(1, 99) as u8, components: (!c.0.is_empty()).then(|| Box::new(c)) }
}

/// A stack of theirs that may be empty. `delimited`: each component comes with its length.
pub fn read(t: &'static Tables, r: &mut Reader, delimited: bool) -> DResult<ItemStack> {
    if t.protocol < V1_20_5 {
        return super::tags::read(t, r);
    }
    let count = r.var()?;
    if count <= 0 {
        return Ok(ItemStack::EMPTY);
    }
    let id = r.var()?;
    rest(t, r, id, count, delimited)
}

fn rest(t: &'static Tables, r: &mut Reader, id: i32, count: i32, delimited: bool) -> DResult<ItemStack> {
    let ours = t.our_number("item", id);
    let c = read_patch(t, r, delimited)?;
    match ours {
        Some(n) if n > 0 => Ok(real(t, n as u16, count, c)),
        // (An item without a name of today's, which only a stand-in's mark can give one.)
        None if c.get(DATA).and_then(Tag::as_compound).is_some_and(|d| d.get(MARK).is_some()) => Ok(real(t, 0, count, c)),
        _ => Ok(ItemStack::EMPTY),
    }
}

pub fn read_template(t: &'static Tables, r: &mut Reader) -> DResult<Tag> {
    let s = if t.protocol < V26_1 {
        read(t, r, false)?
    } else {
        let (id, count) = (r.var()?, r.var()?);
        rest(t, r, id, count, false)?
    };
    Ok(Tag::Compound(s.to_template()))
}

/// What an entity or a block entity in an item is, as it was before 1.21.9: one tag with its
/// kind inside, under a name the version has.
pub fn data_then(t: &'static Tables, v: &Tag) -> Option<Tag> {
    let mut c = v.as_compound()?.clone();
    let id = short(c.str("id")?).to_string();
    let entity = crate::data::items::ENTITY_TYPES.iter().position(|&e| e == id);
    if let Some(n) = entity.and_then(|n| t.number("entity_type", n as i32)) {
        let name = t.their_name("entity_type", crate::data::items::ENTITY_TYPES, n)?;
        c.insert("id", Tag::String(full(name)));
    }
    Some(Tag::Compound(c))
}
