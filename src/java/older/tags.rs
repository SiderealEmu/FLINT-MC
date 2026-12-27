//! Items as they were before 1.20.5: a number, a count and one tag, with what is told apart
//! as components today under other names. (`world::datafix` does the same the other way round
//! for old worlds, and for what a client sends back.)

use super::{Tables, V1_20_2, V1_20_3, items};
use crate::data::items::ITEMS;
use crate::game::effect::{POTIONS, mix_color};
use crate::game::{ItemStack, item_defaults};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use crate::world::datafix;

/// The stack a tag was made of, for what comes back from a creative inventory: not all of it
/// had a place in a tag.
const WAS: &str = "flint:was";

/// What finds its way back without that.
const SIMPLE: &[&str] = &["damage", "enchantments", "stored_enchantments", "repair_cost", "unbreakable"];

/// `lies`: it can be in an inventory, from where it comes back.
pub fn stack(t: &'static Tables, s: &ItemStack, lies: bool, b: &mut Vec<u8>) {
    b.bool(!s.is_empty());
    if s.is_empty() {
        return;
    }
    let (id, like) = items::shown(t, s.id);
    b.var(id);
    b.u8(s.count);
    match if lies { tag(t, s, id, like) } else { told(t, s, like) } {
        Some(c) => super::nbt(t, &Tag::Compound(c), b),
        None => b.u8(0),
    }
}

pub fn read(t: &'static Tables, r: &mut Reader) -> DResult<ItemStack> {
    if !r.bool()? {
        return Ok(ItemStack::EMPTY);
    }
    let (id, count) = (r.var()?, r.u8()? as i8);
    let tag = read_tag(t, r)?;
    if count <= 0 {
        return Ok(ItemStack::EMPTY);
    }
    Ok(real(t, id, count as u8, tag))
}

/// A tag of a client's: with an empty name before 1.20.2.
pub fn read_tag(t: &'static Tables, r: &mut Reader) -> DResult<Option<Compound>> {
    if r.peek_rest().first() == Some(&0) {
        r.skip(1)?;
        return Ok(None);
    }
    if t.protocol >= V1_20_2 {
        return Ok(match crate::game::item::read_nbt(r)? {
            Tag::Compound(c) => Some(c),
            _ => None,
        });
    }
    let from = r.peek_rest();
    let name = from.get(1..3).ok_or(DecodeError("short tag"))?;
    let name = u16::from_be_bytes([name[0], name[1]]) as usize;
    let mut plain = vec![from[0]];
    plain.extend_from_slice(from.get(3 + name..).ok_or(DecodeError("short tag"))?);
    let mut p = Reader::new(&plain);
    let v = crate::game::item::read_nbt(&mut p)?;
    let used = plain.len() - p.remaining();
    r.skip(used + 2 + name)?;
    Ok(match v {
        Tag::Compound(c) => Some(c),
        _ => None,
    })
}

/// What a stack of theirs is today.
fn real(t: &'static Tables, id: i32, count: u8, tag: Option<Compound>) -> ItemStack {
    let mut tag = tag.unwrap_or_default();
    let mut ours = t.our_number("item", id).map(|n| n as u16);
    if let Some(Tag::Compound(was)) = tag.remove(WAS) {
        let mut s = ItemStack::from_nbt(&was);
        let (there, like) = items::shown(t, s.id);
        if !s.is_empty() && there == id {
            s.count = count;
            if told(t, &s, like).unwrap_or_default() == tag {
                return s;
            }
            ours = Some(s.id);
        }
    }
    let names: Vec<&'static str> = ITEMS.iter().map(|i| i.name).collect();
    let (Some(ours), Some(name)) = (ours.filter(|&n| n > 0), t.their_name("item", &names, id)) else { return ItemStack::EMPTY };
    if tag.0.is_empty() {
        return ItemStack::new(ours, count);
    }
    let mut c = Compound::new();
    c.insert("id", Tag::String(format!("minecraft:{name}")));
    c.insert("Count", Tag::Byte(count as i8));
    c.insert("tag", Tag::Compound(tag));
    let from = if t.protocol < V1_20_2 { 3465 } else if t.protocol < V1_20_3 { 3578 } else { 3700 };
    datafix::upgrade(datafix::Kind::Item, &mut c, from);
    let mut s = ItemStack::from_nbt(&c);
    if !s.is_empty() {
        s.id = ours;
    }
    s
}

pub fn snbt(c: &Compound) -> String {
    crate::command::snbt::to_snbt(&Tag::Compound(c.clone()))
}

fn short(k: &str) -> &str {
    k.strip_prefix("minecraft:").unwrap_or(k)
}

fn full(k: &str) -> String {
    format!("minecraft:{}", short(k))
}

fn string(s: impl Into<String>) -> Tag {
    Tag::String(s.into())
}

fn list(l: Vec<Tag>) -> Tag {
    Tag::List(l.first().map_or(0, Tag::id), l)
}

fn elements(v: &Tag) -> Vec<Tag> {
    match v {
        Tag::List(_, l) => l.clone(),
        Tag::IntArray(l) => l.iter().map(|&n| Tag::Int(n)).collect(),
        // (A list of one may stand without its brackets.)
        v => vec![v.clone()],
    }
}

/// The compound of a name in another, made if it is not there.
fn part<'a>(c: &'a mut Compound, k: &str) -> &'a mut Compound {
    if c.get(k).and_then(Tag::as_compound).is_none() {
        c.insert(k, Tag::Compound(Compound::new()));
    }
    match c.get_mut(k) {
        Some(Tag::Compound(c)) => c,
        _ => unreachable!(),
    }
}

/// An item in another one, or in a block.
pub fn inner(t: &'static Tables, s: &ItemStack) -> Compound {
    let (there, like) = items::shown(t, s.id);
    let names: Vec<&'static str> = ITEMS.iter().map(|i| i.name).collect();
    let mut o = Compound::new();
    o.insert("id", string(full(t.their_name("item", &names, there).unwrap_or("stone"))));
    o.insert("Count", Tag::Byte(s.count as i8));
    if let Some(tag) = told(t, s, like) {
        o.insert("tag", Tag::Compound(tag));
    }
    o
}

/// A stack's tag as the client is to keep it: with what the stack was, where the tag alone
/// would come back as another one.
fn tag(t: &'static Tables, s: &ItemStack, id: i32, like: Option<u16>) -> Option<Compound> {
    let simple = like == Some(s.id) && s.components.as_deref().is_none_or(|c| c.0.iter().all(|(k, _)| SIMPLE.contains(&short(k))));
    let told = told(t, s, like);
    if simple || real(t, id, s.count, told.clone()) == *s {
        return told;
    }
    let mut c = told.unwrap_or_default();
    let mut was = s.to_nbt();
    was.remove("count");
    c.insert(WAS, Tag::Compound(was));
    Some(c)
}

fn inners(t: &'static Tables, v: &Tag) -> Vec<Tag> {
    elements(v).iter().map(|v| crate::game::item::template_stack(v)).filter(|s| !s.is_empty()).map(|s| Tag::Compound(inner(t, &s))).collect()
}

const DYES: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

pub fn dye(v: Option<&Tag>) -> i32 {
    v.and_then(Tag::as_str).and_then(|s| DYES.iter().position(|d| *d == s)).unwrap_or(0) as i32
}

/// The patterns of a banner, which had codes.
pub fn patterns(v: &Tag) -> Tag {
    let one = |e: &Tag| {
        let e = e.as_compound()?;
        let name = short(e.str("pattern")?);
        let (code, _) = datafix::entities::PATTERNS.iter().find(|p| p.1 == name)?;
        let mut c = Compound::new();
        c.insert("Pattern", string(*code));
        c.insert("Color", Tag::Int(dye(e.get("color"))));
        Some(Tag::Compound(c))
    };
    list(elements(v).iter().filter_map(one).collect())
}

/// Whose head it is.
pub fn owner(v: &Tag) -> Tag {
    let c = match v {
        Tag::Compound(c) => c,
        v => return v.clone(),
    };
    let mut o = Compound::new();
    if let Some(n) = c.str("name") {
        o.insert("Name", string(n));
    }
    if let Some(id) = c.get("id") {
        o.insert("Id", id.clone());
    }
    let mut all = Compound::new();
    for p in c.list("properties").unwrap_or_default().iter().filter_map(Tag::as_compound) {
        let mut one = Compound::new();
        one.insert("Value", string(p.str("value").unwrap_or("")));
        if let Some(s) = p.str("signature") {
            one.insert("Signature", string(s));
        }
        let name = p.str("name").unwrap_or("textures");
        match all.get_mut(name) {
            Some(Tag::List(_, l)) => l.push(Tag::Compound(one)),
            _ => all.insert(name, list(vec![Tag::Compound(one)])),
        }
    }
    if !all.0.is_empty() {
        o.insert("Properties", Tag::Compound(all));
    }
    Tag::Compound(o)
}

/// An effect's number, which 1.20.1 went by.
pub fn effect(t: &Tables, id: &str) -> Option<i32> {
    let n = crate::data::items::MOB_EFFECTS.iter().position(|&e| e == short(id))?;
    t.exact("mob_effect", n as i32)
}

fn effects(t: &Tables, v: &Tag) -> Vec<Tag> {
    let one = |e: &Tag| {
        let e = e.as_compound()?;
        let id = e.str("id")?;
        let n = effect(t, id)?;
        let old = t.protocol < V1_20_2;
        let name = |new: &'static str, then: &'static str| if old { then } else { new };
        let mut c = Compound::new();
        c.insert(name("id", "Id"), if old { Tag::Int(n) } else { string(full(id)) });
        c.insert(name("amplifier", "Amplifier"), Tag::Byte(e.int("amplifier").unwrap_or(0) as i8));
        c.insert(name("duration", "Duration"), Tag::Int(e.int("duration").unwrap_or(0) as i32));
        c.insert(name("ambient", "Ambient"), Tag::Byte(e.flag("ambient") as i8));
        let particles = e.bool("show_particles").unwrap_or(true);
        c.insert(name("show_particles", "ShowParticles"), Tag::Byte(particles as i8));
        c.insert(name("show_icon", "ShowIcon"), Tag::Byte(e.bool("show_icon").unwrap_or(particles) as i8));
        Some(Tag::Compound(c))
    };
    elements(v).iter().filter_map(one).collect()
}

fn explosion(v: &Tag) -> Tag {
    let mut c = Compound::new();
    let Some(e) = v.as_compound() else { return Tag::Compound(c) };
    let shape = ["small_ball", "large_ball", "star", "creeper", "burst"].iter().position(|s| Some(*s) == e.str("shape")).unwrap_or(0);
    c.insert("Type", Tag::Byte(shape as i8));
    for (new, old) in [("colors", "Colors"), ("fade_colors", "FadeColors")] {
        if let Some(v) = e.get(new) {
            c.insert(old, Tag::IntArray(elements(v).iter().filter_map(|n| n.as_i64()).map(|n| n as i32).collect()));
        }
    }
    for (new, old) in [("has_trail", "Trail"), ("has_twinkle", "Flicker")] {
        if e.flag(new) {
            c.insert(old, Tag::Byte(1));
        }
    }
    Tag::Compound(c)
}

/// `stone[a=b]{nbt}`, each block of its own.
fn block_predicates(v: &Tag) -> Tag {
    let mut out = Vec::new();
    for p in elements(v).iter().filter_map(Tag::as_compound) {
        let state = p.compound("state").map_or(String::new(), |s| {
            let l: Vec<String> = s.0.iter().filter_map(|(k, v)| Some(format!("{k}={}", v.as_str()?))).collect();
            if l.is_empty() { String::new() } else { format!("[{}]", l.join(",")) }
        });
        let nbt = p.get("nbt").map_or(String::new(), |n| match n {
            Tag::String(s) => s.clone(),
            n => crate::command::snbt::to_snbt(n),
        });
        for b in p.get("blocks").map(elements).unwrap_or_default().iter().filter_map(Tag::as_str) {
            out.push(string(format!("{b}{state}{nbt}")));
        }
    }
    list(out)
}

fn modifiers(t: &'static Tables, v: &Tag) -> Tag {
    use crate::game::attribute::NAMES;
    let all = match v {
        Tag::Compound(c) => c.get("modifiers").map(elements).unwrap_or_default(),
        v => elements(v),
    };
    let mut out = Vec::new();
    for m in all.iter().filter_map(Tag::as_compound) {
        let there = m.str("type").map(short).and_then(|n| NAMES.iter().position(|a| *a == n)).and_then(|n| t.exact("attribute", n as i32));
        let Some(name) = there.and_then(|n| t.their_name("attribute", &NAMES, n)) else { continue };
        let id = full(m.str("id").unwrap_or(""));
        let uuid = u128::from_be_bytes(super::modifier_uuid(&id));
        let slots: &[&str] = match m.str("slot").unwrap_or("any") {
            "any" => &[""],
            "hand" => &["mainhand", "offhand"],
            "armor" => &["feet", "legs", "chest", "head"],
            "body" | "saddle" => continue,
            "mainhand" => &["mainhand"],
            "offhand" => &["offhand"],
            "feet" => &["feet"],
            "legs" => &["legs"],
            "chest" => &["chest"],
            _ => &["head"],
        };
        for slot in slots {
            let mut c = Compound::new();
            c.insert("AttributeName", string(full(name)));
            c.insert("Name", string(id.clone()));
            c.insert("Amount", Tag::Double(m.float("amount").unwrap_or(0.0)));
            let how = ["add_value", "add_multiplied_base", "add_multiplied_total"].iter().position(|o| Some(*o) == m.str("operation")).unwrap_or(0);
            c.insert("Operation", Tag::Int(how as i32));
            c.insert("UUID", Tag::IntArray([96, 64, 32, 0].map(|s| (uuid >> s) as i32).to_vec()));
            if !slot.is_empty() {
                c.insert("Slot", string(*slot));
            }
            out.push(Tag::Compound(c));
        }
    }
    list(out)
}

/// A name as one a player gave, though the game gave it: not leaning.
fn upright(v: Tag) -> Compound {
    let mut c = match v {
        Tag::Compound(c) => c,
        Tag::String(s) => Compound::of(vec![("text".into(), Tag::String(s))]),
        v => Compound::of(vec![("text".into(), string("")), ("extra".into(), list(vec![v]))]),
    };
    if c.get("italic").is_none() {
        c.insert("italic", Tag::Byte(0));
    }
    c
}

/// The colour of a name by how rare the item is.
fn rarity(of: Option<&str>, enchanted: bool) -> &'static str {
    match (of.unwrap_or("common"), enchanted) {
        ("common", false) => "white",
        ("uncommon", false) => "yellow",
        ("common" | "uncommon", true) | ("rare", false) => "aqua",
        _ => "light_purple",
    }
}

/// The potion's bottle, arrow or cloud with what is in it.
fn potion(t: &'static Tables, v: &Tag, o: &mut Compound) {
    let one;
    let c = match v {
        Tag::Compound(c) => c,
        v => {
            one = Compound::of(vec![("potion".into(), v.clone())]);
            &one
        }
    };
    let mut color = c.int("custom_color");
    if let Some(id) = c.str("potion").map(short) {
        let n = crate::data::items::POTION_TYPES.iter().position(|&p| p == id);
        if n.and_then(|n| t.exact("potion", n as i32)).is_some() {
            o.insert("Potion", string(full(id)));
        } else if let Some(n) = n {
            let l: Vec<(u8, u8)> = POTIONS.iter().filter(|p| p.0 == crate::data::items::POTION_TYPES[n]).flat_map(|p| p.1).map(|e| (e.0, e.2)).collect();
            color = color.or(mix_color(&l).map(|c| (c & 0xff_ffff) as i64));
        }
    }
    if let Some(n) = color {
        o.insert("CustomPotionColor", Tag::Int(n as i32));
    }
    let l = c.get("custom_effects").map(|v| effects(t, v)).unwrap_or_default();
    if !l.is_empty() {
        o.insert(if t.protocol < V1_20_2 { "CustomPotionEffects" } else { "custom_potion_effects" }, list(l));
    }
}

fn book_text(v: &Tag) -> Option<&Tag> {
    match v {
        Tag::Compound(c) if c.get("raw").is_some() => c.get("raw"),
        v => Some(v),
    }
}

/// All that is in a stack beside its number and count.
pub fn told(t: &'static Tables, s: &ItemStack, like: Option<u16>) -> Option<Compound> {
    if s.components.is_none() && like == Some(s.id) {
        return None;
    }
    let c = items::components(t, s, like);
    let get = |k: &str| c.get(&full(k));
    let mut o = match get("custom_data") {
        Some(Tag::Compound(d)) => d.clone(),
        _ => Compound::new(),
    };
    o.remove(items::MARK);
    let hidden: Vec<&str> = get("tooltip_display").and_then(Tag::as_compound).and_then(|d| d.list("hidden_components")).unwrap_or_default().iter().filter_map(Tag::as_str).map(short).collect();
    let mut hides = 0;
    if get("tooltip_display").and_then(Tag::as_compound).is_some_and(|d| d.flag("hide_tooltip")) {
        hides = 255;
    }
    let bits: [(&str, i32); 16] = [
        ("enchantments", 1), ("attribute_modifiers", 2), ("unbreakable", 4), ("can_break", 8), ("can_place_on", 16), ("dyed_color", 64), ("trim", 128),
        ("stored_enchantments", 32), ("potion_contents", 32), ("written_book_content", 32), ("fireworks", 32), ("map_id", 32), ("banner_patterns", 32),
        ("instrument", 32), ("bundle_contents", 32), ("container", 32),
    ];
    bits.iter().filter(|b| hidden.contains(&b.0)).for_each(|b| hides |= b.1);

    let mut enchanted = false;
    for (name, field) in [("enchantments", "Enchantments"), ("stored_enchantments", "StoredEnchantments")] {
        let Some(Tag::Compound(e)) = get(name) else { continue };
        let e = e.compound("levels").unwrap_or(e);
        if e.0.is_empty() {
            continue;
        }
        let mut l = Vec::new();
        for (k, v) in &e.0 {
            let k = if short(k) == "sweeping_edge" { "sweeping" } else { short(k) };
            if t.knows("enchantment", k) {
                let mut one = Compound::new();
                one.insert("id", string(full(k)));
                one.insert("lvl", Tag::Short(v.as_i64().unwrap_or(0) as i16));
                l.push(Tag::Compound(one));
            }
        }
        enchanted |= name == "enchantments";
        // (It shines, whatever is on it.)
        if l.is_empty() {
            l.push(Tag::Compound(Compound::new()));
        }
        o.insert(field, list(l));
    }
    if o.get("Enchantments").is_none() && matches!(get("enchantment_glint_override"), Some(Tag::Byte(1))) {
        o.insert("Enchantments", list(vec![Tag::Compound(Compound::new())]));
    }

    // The name, the lines under it, and colours.
    let rare = |id: u16| item_defaults::get(id, "rarity").and_then(|v| v.as_str().map(str::to_string));
    let color = rarity(get("rarity").and_then(Tag::as_str).map(str::to_string).or_else(|| rare(s.id)).as_deref(), enchanted);
    let recolor = like.is_none_or(|l| rarity(rare(l).as_deref(), enchanted) != color);
    let name = match (get("custom_name"), get("item_name")) {
        (Some(v), _) if !recolor => Some(v.clone()),
        (Some(v), _) => Some(match v {
            Tag::String(s) => Tag::Compound(Compound::of(vec![("text".into(), string(s.clone()))])),
            v => v.clone(),
        }),
        (None, Some(v)) => Some(Tag::Compound(upright(v.clone()))),
        (None, None) if recolor => item_defaults::get(s.id, "item_name").map(|v| Tag::Compound(upright(v.into_owned()))),
        _ => None,
    };
    if let Some(mut v) = name {
        if let (Tag::Compound(c), true) = (&mut v, recolor) {
            if c.get("color").is_none() {
                c.insert("color", string(color));
            }
        }
        part(&mut o, "display").insert("Name", items::said(t, v));
    }
    if let Some(v) = get("lore") {
        let l: Vec<Tag> = elements(v).into_iter().map(|v| items::said(t, v)).collect();
        part(&mut o, "display").insert("Lore", list(l));
    }
    let rgb = |v: &Tag| v.as_compound().map_or(v.as_i64(), |c| c.int("rgb"));
    if let Some(n) = get("dyed_color").and_then(rgb) {
        part(&mut o, "display").insert("color", Tag::Int(n as i32));
    }
    if let Some(n) = get("map_color").and_then(Tag::as_i64) {
        part(&mut o, "display").insert("MapColor", Tag::Int(n as i32));
    }

    // How worn it is, of what the client takes it to bear.
    if let Some(d) = get("damage").and_then(Tag::as_i64).filter(|&d| d > 0) {
        let theirs = like.and_then(|l| item_defaults::get(l, "max_damage")).and_then(|v| v.as_i64()).unwrap_or(0);
        let ours = get("max_damage").and_then(Tag::as_i64).or_else(|| item_defaults::get(s.id, "max_damage").and_then(|v| v.as_i64())).unwrap_or(0);
        if theirs == ours || ours <= 0 {
            o.insert("Damage", Tag::Int(d as i32));
        } else if theirs > 1 {
            o.insert("Damage", Tag::Int((d * theirs / ours).clamp(1, theirs - 1) as i32));
        }
    }
    if get("unbreakable").is_some() {
        o.insert("Unbreakable", Tag::Byte(1));
    }
    if let Some(n) = get("repair_cost").and_then(Tag::as_i64) {
        o.insert("RepairCost", Tag::Int(n as i32));
    }
    if let Some(v) = get("attribute_modifiers") {
        o.insert("AttributeModifiers", modifiers(t, v));
    } else if c.get("!minecraft:attribute_modifiers").is_some() {
        o.insert("AttributeModifiers", list(Vec::new()));
    }
    let model = match get("custom_model_data") {
        Some(Tag::Compound(c)) => c.list("floats").and_then(|l| l.first()).and_then(Tag::as_f64),
        v => v.and_then(Tag::as_f64),
    };
    if let Some(n) = model {
        o.insert("CustomModelData", Tag::Int(n as i32));
    }
    for (name, field) in [("can_break", "CanDestroy"), ("can_place_on", "CanPlaceOn")] {
        if let Some(v) = get(name) {
            o.insert(field, block_predicates(v));
        }
    }
    if let Some(Tag::Compound(v)) = get("trim") {
        let known = |k: &str, registry: &str| v.str(k).filter(|n| t.knows(registry, short(n)));
        if let (Some(material), Some(pattern)) = (known("material", "trim_material"), known("pattern", "trim_pattern")) {
            let l = part(&mut o, "Trim");
            l.insert("material", string(full(material)));
            l.insert("pattern", string(full(pattern)));
        }
    }

    // What is in it.
    if let Some(v) = get("charged_projectiles") {
        let l = inners(t, v);
        o.insert("Charged", Tag::Byte(!l.is_empty() as i8));
        o.insert("ChargedProjectiles", list(l));
    }
    if let Some(v) = get("bundle_contents") {
        o.insert("Items", list(inners(t, v)));
    }
    if let Some(v) = get("potion_contents") {
        potion(t, v, &mut o);
        if o.get("Potion").is_none() && o.get("display").and_then(Tag::as_compound).is_none_or(|d| d.get("Name").is_none()) {
            // (Today's potions have names there too.)
            let key = v.as_compound().map_or(v.as_str(), |c| c.str("potion"));
            if let Some(key) = key.map(short) {
                let key = key.strip_prefix("long_").or(key.strip_prefix("strong_")).unwrap_or(key);
                let name = Compound::of(vec![("translate".into(), string(format!("{}.effect.{key}", item_defaults::get(s.id, "item_name").and_then(|n| n.as_compound()?.str("translate").map(str::to_string)).unwrap_or_default())))]);
                part(&mut o, "display").insert("Name", items::said(t, Tag::Compound(upright(Tag::Compound(name)))));
            }
        }
    }
    if let Some(v) = get("suspicious_stew_effects") {
        let old = t.protocol < V1_20_2;
        let one = |e: &Tag| {
            let e = e.as_compound()?;
            let id = e.str("id")?;
            let n = effect(t, id)?;
            let mut c = Compound::new();
            c.insert(if old { "EffectId" } else { "id" }, if old { Tag::Int(n) } else { string(full(id)) });
            c.insert(if old { "EffectDuration" } else { "duration" }, Tag::Int(e.int("duration").unwrap_or(160) as i32));
            Some(Tag::Compound(c))
        };
        o.insert(if old { "Effects" } else { "effects" }, list(elements(v).iter().filter_map(one).collect()));
    }
    if let Some(v) = get("writable_book_content").and_then(Tag::as_compound) {
        let l = v.list("pages").unwrap_or_default();
        o.insert("pages", list(l.iter().filter_map(book_text).cloned().collect()));
    }
    if let Some(v) = get("written_book_content").and_then(Tag::as_compound) {
        let l = v.list("pages").unwrap_or_default();
        o.insert("pages", list(l.iter().filter_map(book_text).map(|p| items::said(t, p.clone())).collect()));
        let title = v.get("title").and_then(book_text).and_then(Tag::as_str).unwrap_or("");
        o.insert("title", string(title));
        o.insert("author", string(v.str("author").unwrap_or("")));
        if let Some(n) = v.int("generation") {
            o.insert("generation", Tag::Int(n as i32));
        }
        if v.flag("resolved") {
            o.insert("resolved", Tag::Byte(1));
        }
    }
    if let Some(v) = get("fireworks").and_then(Tag::as_compound) {
        let f = part(&mut o, "Fireworks");
        f.insert("Flight", Tag::Byte(v.int("flight_duration").unwrap_or(1) as i8));
        if let Some(l) = v.list("explosions").filter(|l| !l.is_empty()) {
            f.insert("Explosions", list(l.iter().map(explosion).collect()));
        }
    }
    if let Some(v) = get("firework_explosion") {
        o.insert("Explosion", explosion(v));
    }
    if let Some(v) = get("profile") {
        o.insert("SkullOwner", owner(v));
    }
    if let Some(v) = get("lodestone_tracker").and_then(Tag::as_compound) {
        if let Some(target) = v.compound("target") {
            if let Some([x, y, z]) = target.ints("pos") {
                let p = part(&mut o, "LodestonePos");
                [("X", x), ("Y", y), ("Z", z)].into_iter().for_each(|(k, v)| p.insert(k, Tag::Int(v)));
            }
            if let Some(d) = target.get("dimension") {
                o.insert("LodestoneDimension", d.clone());
            }
        }
        o.insert("LodestoneTracked", Tag::Byte(v.bool("tracked").unwrap_or(true) as i8));
    }
    if let Some(n) = get("map_id").and_then(Tag::as_i64) {
        o.insert("map", Tag::Int(n as i32));
    }
    if let Some(Tag::Compound(v)) = get("map_decorations") {
        let one = |(id, d): &(String, Tag)| {
            let d = d.as_compound()?;
            let mut c = Compound::new();
            c.insert("id", string(id.clone()));
            c.insert("type", Tag::Byte(datafix::items::MAP_MARKS.iter().position(|m| Some(*m) == d.str("type").map(short))? as i8));
            for (k, new) in [("x", "x"), ("z", "z"), ("rot", "rotation")] {
                c.insert(k, Tag::Double(d.float(new).unwrap_or(0.0)));
            }
            Some(Tag::Compound(c))
        };
        o.insert("Decorations", list(v.0.iter().filter_map(one).collect()));
    }
    for (name, field) in [("instrument", "instrument"), ("recipes", "Recipes"), ("debug_stick_state", "DebugProperty"), ("block_state", "BlockStateTag")] {
        if let Some(v) = get(name).filter(|v| name != "instrument" || v.as_str().is_some()) {
            o.insert(field, v.clone());
        }
    }

    // The block or the mob it becomes.
    let mut b = get("block_entity_data").and_then(|v| items::data_then(t, v)).and_then(|v| if let Tag::Compound(c) = v { Some(c) } else { None }).unwrap_or_default();
    let block = |b: &mut Compound| {
        if b.get("id").is_none() {
            if let Some(kind) = crate::data::block_entities::of_block(ITEMS[like.unwrap_or(s.id) as usize].name) {
                b.insert("id", string(full(kind)));
            }
        }
    };
    if let Some(v) = get("container") {
        let mut l = Vec::new();
        for e in elements(v).iter().filter_map(Tag::as_compound) {
            let Some(i) = e.get("item").map(crate::game::item::template_stack).filter(|s| !s.is_empty()) else { continue };
            let mut i = inner(t, &i);
            i.insert("Slot", Tag::Byte(e.int("slot").unwrap_or(0) as i8));
            l.push(Tag::Compound(i));
        }
        b.insert("Items", list(l));
    }
    if let Some(v) = get("banner_patterns") {
        b.insert("Patterns", patterns(v));
    }
    if let Some(v) = get("base_color") {
        b.insert("Base", Tag::Int(dye(Some(v))));
    }
    if let Some(v) = get("pot_decorations") {
        b.insert("sherds", super::blocks::sherds(t, v));
    }
    if let Some(v) = get("container_loot").and_then(Tag::as_compound) {
        b.insert("LootTable", string(v.str("loot_table").unwrap_or("")));
        if let Some(n) = v.long("seed") {
            b.insert("LootTableSeed", Tag::Long(n));
        }
    }
    if let Some(v) = get("note_block_sound") {
        b.insert("note_block_sound", v.clone());
    }
    if !b.0.is_empty() {
        block(&mut b);
        o.insert("BlockEntityTag", Tag::Compound(b));
    }
    if let Some(Tag::Compound(v)) = get("entity_data").and_then(|v| items::data_then(t, v)) {
        o.insert("EntityTag", Tag::Compound(v));
    }
    if let Some(v) = get("painting/variant").filter(|v| v.as_str().is_some()) {
        let e = part(&mut o, "EntityTag");
        e.insert("id", string("minecraft:painting"));
        e.insert("variant", v.clone());
    }
    if let Some(Tag::Compound(v)) = get("bucket_entity_data") {
        v.0.iter().filter(|(k, _)| k != "type").for_each(|(k, v)| o.insert(k.as_str(), v.clone()));
    }
    if let Some(n) = get("axolotl/variant").and_then(Tag::as_str).and_then(|v| ["lucy", "wild", "gold", "cyan", "blue"].iter().position(|n| *n == v)) {
        o.insert("Variant", Tag::Int(n as i32));
    }
    if let Some(p) = get("tropical_fish/pattern").and_then(Tag::as_str) {
        let kinds = [
            ("kob", 0), ("flopper", 1), ("sunstreak", 256), ("stripey", 257), ("snooper", 512), ("glitter", 513), ("dasher", 768), ("blockfish", 769),
            ("brinely", 1024), ("betty", 1025), ("spotty", 1280), ("clayfish", 1281),
        ];
        let kind = kinds.iter().find(|k| k.0 == p).map_or(0, |k| k.1);
        o.insert("BucketVariantTag", Tag::Int(kind | dye(get("tropical_fish/base_color")) << 16 | dye(get("tropical_fish/pattern_color")) << 24));
    }
    if hides != 0 {
        o.insert("HideFlags", Tag::Int(hides));
    }

    if o.0.is_empty() { None } else { Some(o) }
}
