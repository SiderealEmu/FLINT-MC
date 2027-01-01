//! An entity's data in plain words. Who does not know the game's own names writes
//! `{ name: 'Boss', health: 200, baby: true }`, and vanilla would pass over all of it without
//! a word. What bears one of the game's names stays exactly as vanilla reads it.

use super::plugins::{block_state, game_stack};
use super::*;
use crate::nbt::{Compound, Tag};
use crate::plugin as pl;

/// The game's names that may be written in any case, with or without `_`: `customName`, `noAi`, `lineWidth`. (Not
/// here: those that are another thing for some entity when written small, as `Fuse`, `Variant`, `Item`.)
const NAMES: [&str; 63] = [
    "AbsorptionAmount",
    "Age",
    "Air",
    "CanBreakDoors",
    "CanPickUpLoot",
    "ChestedHorse",
    "CollarColor",
    "CustomName",
    "CustomNameVisible",
    "DeathLootTable",
    "DisabledSlots",
    "Duration",
    "ExplosionRadius",
    "Fire",
    "Fixed",
    "ForcedAge",
    "Glowing",
    "HasVisualFire",
    "Health",
    "InLove",
    "Invisible",
    "Invulnerable",
    "IsBaby",
    "ItemRotation",
    "LeftHanded",
    "Marker",
    "Motion",
    "NoAI",
    "NoBasePlate",
    "NoGravity",
    "Passengers",
    "PatrolLeader",
    "PersistenceRequired",
    "PickupDelay",
    "PlayerCreated",
    "PortalCooldown",
    "RabbitType",
    "Radius",
    "Rotation",
    "Sheared",
    "ShowArms",
    "Silent",
    "Sitting",
    "Small",
    "Tags",
    "Tame",
    "TicksFrozen",
    "active_effects",
    "block_state",
    "default_background",
    "drop_chances",
    "glow_color_override",
    "interpolation_duration",
    "item_display",
    "line_width",
    "see_through",
    "shadow_radius",
    "shadow_strength",
    "start_interpolation",
    "teleport_duration",
    "text_opacity",
    "view_range",
    "attributes",
];
/// Other words for them, small and without `_`.
const WORDS: [(&str, &str); 13] = [
    ("alwaysshowname", "CustomNameVisible"),
    ("baby", "IsBaby"),
    ("displayname", "CustomName"),
    ("effects", "active_effects"),
    ("hp", "Health"),
    ("name", "CustomName"),
    ("namevisible", "CustomNameVisible"),
    ("nametagvisible", "CustomNameVisible"),
    ("persistent", "PersistenceRequired"),
    ("showname", "CustomNameVisible"),
    ("tamed", "Tame"),
    ("velocity", "Motion"),
    ("visiblename", "CustomNameVisible"),
];
/// Words for a slot of `equipment`.
const SLOTS: [(&str, &str); 7] = [
    ("boots", "feet"),
    ("chestplate", "chest"),
    ("hand", "mainhand"),
    ("helmet", "head"),
    ("leggings", "legs"),
    ("offhand", "offhand"),
    ("mainhand", "mainhand"),
];

/// The same word, however large its letters are and with or without `_`.
fn same(a: &str, b: &str) -> bool {
    let small = |s: &str| s.bytes().filter(|&c| c != b'_').map(|c| c.to_ascii_lowercase()).collect::<smallvec::SmallVec<[u8; 32]>>();
    a.as_bytes().first().zip(b.as_bytes().first()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) && small(a) == small(b)
}

fn yes(is: bool) -> Tag {
    Tag::Byte(is as i8)
}

/// `'diamond_sword'` where the game wants `{id: "minecraft:diamond_sword", count: 1}`; a plugin's own item, too.
fn item(value: Tag) -> Result<Tag, String> {
    let Tag::String(id) = value else { return Ok(value) };
    let one = pl::ItemStack { id, count: 1, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None };
    Ok(Tag::Compound(game_stack(&one)?.to_nbt()))
}

/// Words for one burst of a firework, small and without `_`.
const BURST: [(&str, &str); 15] = [
    ("color", "colors"),
    ("colors", "colors"),
    ("colour", "colors"),
    ("colours", "colors"),
    ("fade", "fade_colors"),
    ("fadecolor", "fade_colors"),
    ("fadecolors", "fade_colors"),
    ("fadecolours", "fade_colors"),
    ("flicker", "has_twinkle"),
    ("hastrail", "has_trail"),
    ("hastwinkle", "has_twinkle"),
    ("shape", "shape"),
    ("trail", "has_trail"),
    ("twinkle", "has_twinkle"),
    ("type", "shape"),
];
/// The shapes of a burst, and what else they are called.
const SHAPES: [(&str, &str); 11] = [
    ("ball", "small_ball"),
    ("balllarge", "large_ball"),
    ("big", "large_ball"),
    ("bigball", "large_ball"),
    ("burst", "burst"),
    ("creeper", "creeper"),
    ("large", "large_ball"),
    ("largeball", "large_ball"),
    ("small", "small_ball"),
    ("smallball", "small_ball"),
    ("star", "star"),
];
/// How many bursts one rocket has at most (vanilla: as many).
const MOST_BURSTS: usize = 256;

/// `'red'` as fireworks have it, `'#ffcc00'`, or the number itself.
fn colour(value: &Tag) -> Result<i32, String> {
    let Some(text) = value.as_str() else { return value.as_f64().map(|n| n as i32).ok_or_else(|| "a colour is a name such as 'red', or '#ffcc00'".into()) };
    if let Some(hex) = text.strip_prefix('#').filter(|hex| hex.len() == 6) {
        return i32::from_str_radix(hex, 16).map_err(|_| format!("{text} is not a colour such as #ffcc00"));
    }
    let dye = crate::game::banner::dye_id(&text.to_ascii_lowercase().replace(' ', "_"));
    dye.map(|dye| crate::game::recipe::FIREWORK_TINT[dye as usize] as i32)
        .ok_or_else(|| format!("{text:?} is not a colour: it is one of the dyes', such as 'red' or 'light_blue', or '#ffcc00'"))
}

/// One burst: `{ colors: ['red', '#ffcc00'], fade: 'white', shape: 'star', trail: true, twinkle: true }`.
fn burst(words: &Compound) -> Result<Compound, String> {
    let mut made = Compound::new();
    for (key, value) in words.0.iter() {
        let Some((_, name)) = BURST.iter().find(|(word, _)| same(word, key)) else {
            return Err(format!("{key} means nothing for a firework: a burst has colors, fade, shape, trail and twinkle"));
        };
        let value = match (*name, value) {
            ("colors" | "fade_colors", Tag::List(_, all)) => Tag::IntArray(all.iter().map(colour).collect::<Result<_, _>>()?),
            ("colors" | "fade_colors", Tag::IntArray(_)) => value.clone(),
            ("colors" | "fade_colors", one) => Tag::IntArray(vec![colour(one)?]),
            ("shape", shape) => {
                let known = shape.as_str().and_then(|shape| SHAPES.iter().find(|(word, _)| same(word, shape)));
                Tag::String(known.ok_or("the shape of a firework is small_ball, large_ball, star, creeper or burst")?.1.into())
            }
            (_, is) => yes(is.as_f64() != Some(0.0)),
        };
        made.insert(*name, value);
    }
    if made.get("shape").is_none() {
        made.insert("shape", Tag::String("small_ball".into()));
    }
    if made.get("colors").is_none() {
        made.insert("colors", Tag::IntArray(vec![0xf0f0f0]));
    }
    Ok(made)
}

/// Turns the words for a firework into the rocket that goes off like that: those of one burst, or of several in `explosions`,
/// and `flight`, how high it goes (0: it goes off where it is).
fn rocket(data: &mut Compound) -> Result<(), String> {
    if data.get("FireworksItem").is_some() {
        return Ok(());
    }
    let (mut one, mut all, mut rest, mut flight) = (Compound::new(), Vec::new(), Compound::new(), 1);
    for (key, value) in std::mem::take(data).0.iter() {
        if same(key, "flight") || same(key, "power") || same(key, "flight_duration") {
            flight = value.as_f64().map_or(1, |n| n.clamp(0.0, 127.0) as i32);
        } else if same(key, "explosions") || same(key, "bursts") {
            let Tag::List(_, bursts) = value else { return Err(format!("{key} is a list: [{{ colors: ['red'] }}]")) };
            for words in bursts.iter().take(MOST_BURSTS) {
                let Tag::Compound(words) = words else { return Err(format!("each of the {key} is such as {{ colors: ['red'] }}")) };
                all.push(Tag::Compound(burst(words)?));
            }
        } else if BURST.iter().any(|(word, _)| same(word, key)) {
            one.insert(key, value.clone());
        } else {
            rest.insert(key, value.clone());
        }
    }
    *data = rest;
    if !one.0.is_empty() {
        all.push(Tag::Compound(burst(&one)?));
    }
    if all.is_empty() {
        return Ok(());
    }
    let compound = |all: Vec<(&str, Tag)>| {
        let mut made = Compound::new();
        all.into_iter().for_each(|(key, value)| made.insert(key, value));
        Tag::Compound(made)
    };
    let fireworks = compound(vec![("flight_duration", Tag::Byte(flight as i8)), ("explosions", Tag::List(10, all))]);
    let components = compound(vec![("minecraft:fireworks", fireworks)]);
    data.insert("FireworksItem", compound(vec![("id", Tag::String("minecraft:firework_rocket".into())), ("count", Tag::Int(1)), ("components", components)]));
    if data.get("LifeTime").is_none() {
        // (Vanilla's, which add up to 11 ticks to it by chance.)
        data.insert("LifeTime", Tag::Int(if flight == 0 { 0 } else { 10 * (flight + 1) + 5 }));
    }
    Ok(())
}

/// What the game has no data for, or only together with other data: attributes.
#[derive(Default)]
pub(crate) struct Besides {
    health: Option<f64>,
    attributes: Vec<(&'static str, f64)>,
    /// Whether the world keeps it (`set-saved`).
    saved: Option<bool>,
    /// The only players who see it (`set-seen-by`).
    seen_by: Option<Vec<String>>,
}

impl Besides {
    /// Writes it into the data of somebody who is only going to be made.
    pub(crate) fn write(self, data: &mut Compound) {
        if self.attributes.is_empty() {
            return;
        }
        let mut all = data.list("attributes").unwrap_or(&[]).to_vec();
        for (name, base) in self.attributes {
            let mut one = Compound::new();
            one.insert("id", Tag::String(name.into()));
            one.insert("base", Tag::Double(base));
            all.push(Tag::Compound(one));
        }
        data.insert("attributes", Tag::List(10, all));
    }
}

/// Turns the plain words in the data of a `kind` (without `minecraft:`) into the game's.
pub(super) fn in_the_games_words(kind: &str, data: &mut Compound) -> Result<Besides, String> {
    turn(kind, data, None)
}

/// The same while the server starts, when nobody may ask for blocks and the items of plugins yet: blocks have to be written as the
/// game has them, and an item that is not the game's is one of the plugin `whose`.
pub(crate) fn before_the_start(whose: &str, kind: &str, data: &mut Compound) -> Result<(), String> {
    turn(kind, data, Some(whose))?.write(data);
    Ok(())
}

/// `early`: the plugin whose data it is, while the server starts.
fn turn(kind: &str, data: &mut Compound, early: Option<&str>) -> Result<Besides, String> {
    let item = |value: Tag| match (early, &value) {
        (Some(whose), Tag::String(id)) => {
            let own = !id.contains(':') && crate::data::items::item_id(id).is_none();
            let mut one = Compound::new();
            one.insert(
                "id",
                Tag::String(match own {
                    _ if id.contains(':') => id.clone(),
                    true => format!("{whose}:{id}"),
                    false => format!("minecraft:{id}"),
                }),
            );
            one.insert("count", Tag::Int(1));
            Ok(Tag::Compound(one))
        }
        (Some(_), _) => Ok(value),
        (None, _) => item(value),
    };
    let mut besides = Besides::default();
    // (Displays are told where to go many times a second: nothing to turn in that.)
    if data.0.iter().all(|(k, _)| k == "transformation" || k == "text" || (k != "block_state" && NAMES.contains(&k.as_str()))) {
        return Ok(besides);
    }
    if kind == "firework_rocket" {
        rocket(data)?;
    }
    let of = std::mem::take(data);
    let shown = kind.ends_with("_display");
    let mut turned = Compound::new();
    for (key, value) in of.0.iter() {
        let (key, value) = (key.as_str(), value.clone());
        let number = value.as_f64();
        match key {
            "item" | "Item" => {
                turned.insert(key, item(value)?);
                continue;
            }
            "equipment" => {
                let Tag::Compound(worn) = value else {
                    turned.insert(key, value);
                    continue;
                };
                let mut slots = Compound::new();
                for (slot, one) in worn.0.iter() {
                    let slot = SLOTS.iter().find(|(word, _)| same(word, slot)).map_or(slot.as_str(), |(_, is)| is);
                    slots.insert(slot, item(one.clone())?);
                }
                turned.insert(key, Tag::Compound(slots));
                continue;
            }
            "BlockState" | "block_state" | "blockState" => {
                let is = match &value {
                    Tag::String(block) if early.is_none() => crate::world::chunk::state_tag(block_state(block.as_str())?),
                    _ => value,
                };
                turned.insert(if key == "blockState" { "block_state" } else { key }, is);
                continue;
            }
            // (Of a sheep and a shulker it is a number.)
            "Color" | "color" if matches!(kind, "sheep" | "shulker") => {
                let is = value.as_str().and_then(|name| crate::game::banner::dye_id(name.strip_prefix("minecraft:").unwrap_or(name)));
                turned.insert("Color", is.map_or(value, |dye| Tag::Byte(dye as i8)));
                continue;
            }
            "size" if matches!(kind, "slime" | "magma_cube") => {
                turned.insert("Size", value);
                continue;
            }
            "value" | "amount" | "experience" | "xp" if kind == "experience_orb" => {
                turned.insert("Value", number.map_or(value, |n| Tag::Short(n.clamp(0.0, 32767.0) as i16)));
                continue;
            }
            "ai" | "AI" | "gravity" | "hasAi" | "hasAI" | "hasGravity" => {
                turned.insert(if key.ends_with('y') { "NoGravity" } else { "NoAI" }, yes(number == Some(0.0)));
                continue;
            }
            "scale" if !shown => {
                besides.attributes.extend(number.map(|n| ("minecraft:scale", n)));
                continue;
            }
            "saved" => {
                besides.saved = number.map(|n| n != 0.0);
                continue;
            }
            "seenBy" | "seen_by" => {
                let who = match &value {
                    Tag::List(_, all) => all.iter().map(Tag::as_str).collect::<Option<Vec<_>>>(),
                    one => one.as_str().map(|one| vec![one]),
                };
                let who = who.filter(|who| who.iter().all(|one| uuid::Uuid::parse_str(one).is_ok()));
                besides.seen_by = Some(who.ok_or_else(|| format!("{key} is a list of players' UUIDs, as their `uuid` has it"))?.into_iter().map(String::from).collect());
                continue;
            }
            "maxHealth" | "max_health" => {
                besides.attributes.extend(number.map(|n| ("minecraft:max_health", n)));
                besides.health = besides.health.or(number);
                continue;
            }
            _ => {}
        }
        if NAMES.contains(&key) {
            turned.insert(key, value);
            continue;
        }
        let name = NAMES.iter().find(|name| same(name, key)).copied().or_else(|| WORDS.iter().find(|(word, _)| same(word, key)).map(|(_, is)| *is));
        match (name, value) {
            (Some("CustomName"), value) => {
                let text = number.map(|n| Tag::String(n.to_string()));
                turned.insert("CustomName", text.unwrap_or(value));
            }
            (Some("Health"), value) => {
                besides.health = number;
                turned.insert("Health", value);
            }
            (Some("Motion"), Tag::Compound(by)) => {
                let along = ["x", "y", "z"].map(|k| Tag::Double(by.get(k).and_then(Tag::as_f64).unwrap_or(0.0)));
                turned.insert("Motion", Tag::List(6, along.into()));
            }
            // (A zombie is one, an animal is so many ticks from being grown up.)
            (Some("IsBaby"), value) => {
                if number.is_some_and(|n| n != 0.0) && of.get("Age").is_none() {
                    turned.insert("Age", Tag::Int(-24_000));
                }
                turned.insert("IsBaby", value);
            }
            (name, value) => turned.insert(name.unwrap_or(key), value),
        }
    }
    *data = turned;
    Ok(besides)
}

impl Sim {
    /// `health: 200` for a zombie means that it can have as much.
    pub(super) fn has_besides(&mut self, id: i32, besides: &Besides) {
        // (It is there and no player, so neither fails.)
        if let Some(saved) = besides.saved {
            let _ = self.plug_set_saved(id, saved);
        }
        if let Some(who) = &besides.seen_by {
            let _ = self.plug_set_seen_by(id, Some(who.clone()));
        }
        // (Who is not alive has no attributes: what is meant for them says nothing of others.)
        for (name, base) in &besides.attributes {
            let _ = self.set_attr_base(id, name, *base);
        }
        let Some(health) = besides.health.filter(|h| *h > 0.0) else { return };
        if self.mob_mut(id).is_some_and(|m| (m.max_health() as f64) < health) && !besides.attributes.iter().any(|(name, _)| *name == "minecraft:max_health") {
            let _ = self.set_attr_base(id, "minecraft:max_health", health);
        }
        if let Some(m) = self.mob_mut(id) {
            m.set_health((health as f32).min(m.max_health()));
        }
    }
}
