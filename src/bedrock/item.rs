//! Bedrock item stacks.
//!
//! The game keeps Java item stacks (item id + vanilla component patch). Bedrock sees them as
//! `ItemInstance`s: a Bedrock network id and meta from the GeyserMC mapping, the block's runtime
//! id for block items, and little-endian NBT for damage, enchantments, names and dye colours.
//! The server stays authoritative, so Bedrock item data is never trusted for anything but
//! picking from the creative inventory, which is resolved by creative id to a Java stack.

use crate::data::{self, items};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use crate::plugin::{content, item_looks};
use crate::text::{Style, Text};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

pub mod saved;
mod tooltip;
pub mod wings;

/// Bedrock potion ids (`PotionType`) as Java potion names. Java has no potion of decay: it is
/// a potion with an effect of its own (`decay`).
pub const POTIONS: [&str; 49] = [
    "water", "mundane", "luck", "thick", "awkward", "night_vision", "long_night_vision", "invisibility",
    "long_invisibility", "leaping", "long_leaping", "strong_leaping", "fire_resistance", "long_fire_resistance",
    "swiftness", "long_swiftness", "strong_swiftness", "slowness", "long_slowness", "water_breathing",
    "long_water_breathing", "healing", "strong_healing", "harming", "strong_harming", "poison", "long_poison",
    "strong_poison", "regeneration", "long_regeneration", "strong_regeneration", "strength", "long_strength",
    "strong_strength", "weakness", "long_weakness", "decay", "turtle_master", "long_turtle_master",
    "strong_turtle_master", "slow_falling", "long_slow_falling", "strong_slowness", "wind_charged", "weaving",
    "oozing", "infested", "freezing", "long_freezing",
];

/// Suspicious stews by Bedrock meta: the effect in Java's stew, and its ticks.
const STEWS: [(&str, i32); 13] = [
    ("night_vision", 100), // poppy
    ("jump_boost", 100),   // cornflower
    ("weakness", 140),     // tulips
    ("blindness", 220),    // azure bluet
    ("poison", 220),       // lily of the valley
    ("saturation", 7),     // dandelion
    ("saturation", 7),     // blue orchid
    ("fire_resistance", 60),
    ("regeneration", 140),
    ("wither", 140),
    ("night_vision", 100), // torchflower
    ("blindness", 220),    // open eyeblossom
    ("nausea", 140),
];

/// Bedrock enchantment ids as Java enchantment names.
pub const ENCHANTMENTS: [&str; 42] = [
    "protection", "fire_protection", "feather_falling", "blast_protection", "projectile_protection", "thorns",
    "respiration", "depth_strider", "aqua_affinity", "sharpness", "smite", "bane_of_arthropods", "knockback",
    "fire_aspect", "looting", "efficiency", "silk_touch", "unbreaking", "fortune", "power", "punch", "flame",
    "infinity", "luck_of_the_sea", "lure", "frost_walker", "mending", "binding_curse", "vanishing_curse", "impaling",
    "riptide", "loyalty", "channeling", "multishot", "piercing", "quick_charge", "soul_speed", "swift_sneak",
    "wind_burst", "density", "breach", "lunge",
];

/// What Bedrock paints each dye's things in (ARGB), in Java's dye order.
pub const DYE_COLOR: [u32; 16] = [
    0xfff0f0f0, 0xfff9801d, 0xffc74ebd, 0xff3ab3da, 0xfffed83d, 0xff80c71f, 0xfff38baa, 0xff474f52, 0xff9d9d97, 0xff169c9c, 0xff8932b8, 0xff3c44aa, 0xff835432,
    0xff5e7c16, 0xffb02e26, 0xff1d1d21,
];

/// Goat horn instruments by Bedrock meta.
const GOAT_HORNS: [&str; 8] = [
    "ponder_goat_horn", "sing_goat_horn", "seek_goat_horn", "feel_goat_horn", "admire_goat_horn", "call_goat_horn",
    "yearn_goat_horn", "dream_goat_horn",
];

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

pub fn potion_of(s: &ItemStack) -> Option<u16> {
    let contents = s.component("potion_contents")?;
    let p = match contents {
        Tag::String(p) => p.as_str(),
        Tag::Compound(c) => match c.str("potion") {
            Some(p) => p,
            None => return (*contents == decay()).then(|| POTIONS.iter().position(|&x| x == "decay")).flatten().map(|i| i as u16),
        },
        _ => return None,
    };
    POTIONS.iter().position(|&x| x != "decay" && x == strip(p)).map(|i| i as u16)
}

/// The `potion_contents` of a Bedrock potion by name.
pub fn potion_contents(name: &str) -> Tag {
    if name == "decay" {
        return decay();
    }
    let mut c = Compound::new();
    c.insert("potion", Tag::String(format!("minecraft:{name}")));
    Tag::Compound(c)
}

/// Bedrock's potion of decay as Java can have it: Wither II for 40 seconds.
fn decay() -> Tag {
    let mut e = Compound::new();
    e.insert("id", Tag::String("minecraft:wither".into()));
    e.insert("amplifier", Tag::Byte(1));
    e.insert("duration", Tag::Int(800));
    let mut c = Compound::new();
    c.insert("custom_effects", Tag::List(10, vec![Tag::Compound(e)]));
    Tag::Compound(c)
}

/// The Bedrock meta of a suspicious stew, by the first effect in it (0 without one).
fn stew_meta(s: &ItemStack) -> u16 {
    let Some(Tag::List(_, l)) = s.component("suspicious_stew_effects") else { return 0 };
    let first = l.first().and_then(Tag::as_compound).and_then(|c| c.str("id"));
    first.and_then(|id| STEWS.iter().position(|(e, _)| *e == strip(id))).unwrap_or(0) as u16
}

/// Bedrock network id, meta and block runtime id of a Java stack.
pub fn ids(s: &ItemStack) -> (i16, u16, u32) {
    // A plugin's own item is a real item of its own on Bedrock, and a plugin block's
    // item says which block it is like any block item: by the block's network id.
    if let Some((c, it)) = content::get().and_then(|c| Some((c, c.of(s)?))) {
        let block = |k: usize| {
            let b = &c.blocks[k];
            c.state_of(b).and_then(|st| data::bedrock_blocks().get(st as usize).copied()).unwrap_or_else(|| data::bedrock_block_hash(&b.id))
        };
        // (A plant's item is one of its own that places the plant: Mojang's server names no
        // block with such a one.)
        return (it.bedrock_id, 0, it.block.filter(|_| it.is_of_block()).map_or(0, block));
    }
    let info = s.info();
    if info.name == "player_head" && s.components.is_some() && content::get().is_some() {
        crate::skin::heads::met(s);
    }
    // One that looks otherwise by a pack is an item of its own too.
    if let Some(it) = item_looks::of(s) {
        return (it.bedrock_id, 0, 0);
    }
    if let Some(other) = item_looks::instead(s) {
        return ids(&ItemStack::new(other, 1));
    }
    if info.name == "compass" && s.component("lodestone_tracker").is_some() {
        return (lodestone_compass_id(), 0, 0);
    }
    let meta = match info.name {
        "potion" | "splash_potion" | "lingering_potion" => potion_of(s).unwrap_or(0),
        "tipped_arrow" => potion_of(s).map_or(0, |m| m + 1),
        "goat_horn" => s
            .component("instrument")
            .and_then(Tag::as_str)
            .and_then(|i| GOAT_HORNS.iter().position(|&x| x == strip(i)))
            .unwrap_or(0) as u16,
        "suspicious_stew" => stew_meta(s),
        // Bedrock has a map without players on it and one with them, which Java's always is.
        "map" => 2,
        // A star goes by its first colour.
        "firework_star" => match s.component("firework_explosion") {
            Some(Tag::Compound(e)) => ints(e.get("colors")).first().map_or(info.bedrock_meta, |&c| firework_color(c) as u16),
            _ => info.bedrock_meta,
        },
        "ominous_bottle" => s.component("ominous_bottle_amplifier").and_then(Tag::as_i64).unwrap_or(0).clamp(0, 4) as u16,
        // Bedrock has one filled map item with a meta per explorer map (Geyser's table).
        n if n.ends_with("_map") => match n {
            "ocean_monument_map" => 3,
            "woodland_mansion_map" => 4,
            "buried_treasure_map" => 5,
            "snowy_village_map" => 7,
            "taiga_village_map" => 8,
            "plains_village_map" => 9,
            "savanna_village_map" => 10,
            "desert_village_map" => 11,
            "jungle_pyramid_map" => 12,
            "swamp_hut_map" => 13,
            "buried_trial_chambers_map" => 14,
            "abandoned_camp_map" => 18,
            "buried_ancient_city_map" => 23,
            "buried_mineshaft_map" => 24,
            "desert_pyramid_map" => 25,
            "warm_ocean_ruins_map" => 26,
            _ => info.bedrock_meta,
        },
        _ => info.bedrock_meta,
    };
    (info.bedrock_id, meta, item_blocks().get(s.id as usize).copied().unwrap_or(0))
}

/// The block runtime id each Java item's Bedrock item carries, by Java item id.
///
/// The game only shows a recipe (and only finds an item's place in the creative inventory)
/// when the stack carries the very id Mojang's server gives that item, and that is not the
/// id of the Java default state: it is the chest facing north but the furnace facing south,
/// the barrel facing down, and 0 for doors, signs and beds, which are plain items on
/// Bedrock. `assets/bedrock_item_blocks.txt` holds Mojang's ids
/// (tools/gen_bedrock_item_blocks.py); the few block items it does not list (blocks that
/// are in no creative tab and no recipe) fall back to the block's default state.
fn item_blocks() -> &'static [u32] {
    static T: OnceLock<Vec<u32>> = OnceLock::new();
    T.get_or_init(|| {
        let mojang: std::collections::HashMap<&str, u32> = include_str!("../../assets/bedrock_item_blocks.txt")
            .lines()
            .filter_map(|l| {
                let (name, id) = l.split_once(' ')?;
                Some((name, id.parse().ok()?))
            })
            .collect();
        items::ITEMS
            .iter()
            .map(|info| {
                let listed = super::recipes::bedrock_name(info.bedrock_id).and_then(|n| mojang.get(strip(n)));
                match listed {
                    Some(&id) => id,
                    None if info.bedrock_block && info.block != items::NONE => {
                        data::bedrock_blocks().get(info.block as usize).copied().unwrap_or(0)
                    }
                    None => 0,
                }
            })
            .collect()
    })
}

/// The block Bedrock's item of this kind carries, by Java item id; 0 if it is a plain item there.
pub fn carried_block(item: u16) -> u32 {
    item_blocks().get(item as usize).copied().unwrap_or(0)
}

/// A compass that has met a lodestone is an item of its own on Bedrock.
fn lodestone_compass_id() -> i16 {
    static ID: OnceLock<i16> = OnceLock::new();
    *ID.get_or_init(|| super::recipes::bedrock_id("minecraft:lodestone_compass").unwrap_or(0))
}

/// The lodestones Bedrock clients were given a tracking handle for (dimension id, block).
/// The handle is a hash of the place, so it means the same after a restart.
static TRACKED: Mutex<BTreeMap<i32, (i32, [i32; 3])>> = Mutex::new(BTreeMap::new());

fn tracking_handle(dim: i32, pos: [i32; 3]) -> i32 {
    let mut h = 0x811c_9dc5u32;
    for v in [dim, pos[0], pos[1], pos[2]] {
        for b in v.to_le_bytes() {
            h = (h ^ b as u32).wrapping_mul(0x0100_0193);
        }
    }
    let handle = ((h & 0x7fff_ffff) as i32).max(1);
    TRACKED.lock().unwrap_or_else(|e| e.into_inner()).insert(handle, (dim, pos));
    handle
}

/// The place behind a compass's tracking handle.
pub fn tracked_place(handle: i32) -> Option<(i32, [i32; 3])> {
    TRACKED.lock().unwrap_or_else(|e| e.into_inner()).get(&handle).copied()
}

/// `can_place_on` or `can_break` as Bedrock has it: a list of block names.
fn write_block_names(d: &mut Vec<u8>, s: &ItemStack, component: &str) {
    let mut names: Vec<String> = Vec::new();
    for p in crate::game::block_predicates(s, component) {
        for block in p.blocks.iter().flat_map(|h| h.0.iter()) {
            // A block goes by the name of its item, which is its Bedrock name.
            let item = items::item_id(strip(block)).and_then(|i| super::recipes::bedrock_name(items::item(i).bedrock_id));
            let name = item.map_or_else(|| format!("minecraft:{}", strip(block)), str::to_string);
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    d.u32_le(names.len() as u32);
    for n in &names {
        d.i16_le(n.len() as i16);
        d.extend_from_slice(n.as_bytes());
    }
}

fn shield_id() -> i16 {
    static ID: OnceLock<i16> = OnceLock::new();
    *ID.get_or_init(|| items::item_id("shield").map_or(i16::MIN, |i| items::item(i).bedrock_id))
}

/// Whether Bedrock clients know an item's `item_name` by themselves: a plugin item's own, and
/// that of the ominous banner. With a name such a stack would not go onto one from the menu.
fn own_name(s: &ItemStack, name: &Tag) -> bool {
    let plugin = || content::get().and_then(|c| c.of(s)).is_some_and(|i| name.as_str() == Some(i.display.as_str()));
    name.as_compound().is_some_and(|c| c.str("translate") == Some("block.minecraft.ominous_banner")) || plugin()
}

/// What Mojang's server puts even on a plain item of these kinds. The game looks for a recipe's
/// result among the creative items, this included.
fn plain_nbt(s: &ItemStack) -> Option<Compound> {
    let mut c = Compound::new();
    match s.info().name {
        // Not an ominous banner.
        n if n.ends_with("_banner") => c.insert("Type", Tag::Int(0)),
        "firework_rocket" => {
            let mut fw = Compound::new();
            fw.insert("flight_duration", Tag::Int(1));
            c.insert("Fireworks", Tag::Compound(bedrock_fireworks(&fw)));
        }
        _ => return None,
    }
    Some(c)
}

/// What one of the game's own items or blocks is called.
fn games_name(name: &str) -> Option<String> {
    let lang = crate::text::lang();
    let key = ["block", "item"].map(|k| format!("{k}.minecraft.{name}")).into_iter().find(|k| lang.contains_key(k))?;
    Some(Text::tr(&key, Vec::new()).to_bedrock())
}

/// The Bedrock item NBT for what Bedrock can show of a Java stack.
fn user_nbt(s: &ItemStack) -> Option<Compound> {
    let own_lines = crate::plugin::item_lines::bedrock(s);
    if s.components.is_none() && tooltip::name(s).is_none() && own_lines.is_empty() {
        return plain_nbt(s);
    }
    let mut c = Compound::new();
    let damage = s.damage();
    if damage > 0 {
        c.insert("Damage", Tag::Int(damage as i32));
    }
    let mut ench = Vec::new();
    let mut lines = Vec::new();
    for key in ["enchantments", "stored_enchantments"] {
        let Some(Tag::Compound(e)) = s.component(key) else { continue };
        let levels = e.compound("levels").unwrap_or(e);
        for (name, lvl) in &levels.0 {
            if let Some(id) = ENCHANTMENTS.iter().position(|&x| x == strip(name)) {
                let mut en = Compound::new();
                en.insert("id", Tag::Short(id as i16));
                en.insert("lvl", Tag::Short(lvl.as_i64().unwrap_or(1).clamp(1, 255) as i16));
                ench.push(Tag::Compound(en));
            } else if let Some(e) = crate::game::enchant::by_key(strip(name)).filter(|e| e.key.contains(':')) {
                // A data pack's enchantment, which Bedrock does not know: a line of text.
                let text = e.full_name(lvl.as_i64().unwrap_or(1) as i32).to_bedrock();
                lines.push(Tag::String(format!("§r{text}")));
            }
        }
    }
    // (An empty list makes an item shimmer too.)
    if !ench.is_empty() || !lines.is_empty() {
        c.insert("ench", Tag::List(10, ench));
    }
    // A loaded crossbow shows its first projectile (Geyser's CrossbowItem).
    if let Some(Tag::List(_, l)) = s.component("charged_projectiles") {
        if let Some(first) = l.iter().filter_map(|t| t.as_compound()).map(ItemStack::from_nbt).find(|x| !x.is_empty()) {
            let (net, meta, _) = ids(&first);
            if let Some(name) = super::recipes::bedrock_name(net) {
                let mut p = Compound::new();
                p.insert("Count", Tag::Byte(first.count as i8));
                p.insert("Name", Tag::String(name.into()));
                p.insert("Damage", Tag::Short(meta as i16));
                c.insert("chargedItem", Tag::Compound(p));
            }
        }
    }
    let mut display = Compound::new();
    if let Some(name) = s.component("custom_name") {
        display.insert("Name", Tag::String(Text(name.clone()).to_bedrock_on(Style::ITEM_NAME)));
    } else if let Some(name) = tooltip::name(s) {
        display.insert("Name", Tag::String(format!("§r{}", name.to_bedrock())));
    } else if let Some(name) = s.component("item_name").filter(|n| !own_name(s, n)) {
        // The item's name as it is, not one that was given to it: not leaning.
        display.insert("Name", Tag::String(format!("§r{}", Text(name.clone()).to_bedrock())));
    } else if item_looks::of(s).is_some_and(|it| it.display != s.info().display) || item_looks::instead(s).is_some() {
        // (It is sent as another item, and is still called what it is.)
        display.insert("Name", Tag::String(format!("§r{}", games_name(s.info().name).unwrap_or_else(|| s.info().display.into()))));
    }
    // What a plugin says of its item, then what the stack itself says.
    lines.extend(crate::plugin::arts::bedrock_lines(s).into_iter().chain(crate::plugin::traits::bedrock_lines(s)).map(Tag::String));
    lines.extend(tooltip::before(s).into_iter().map(Tag::String));
    if let Some(Tag::List(_, lore)) = s.component("lore").filter(|_| tooltip::shows(s, "lore")) {
        lines.extend(lore.iter().map(|l| Tag::String(Text(l.clone()).to_bedrock_on(Style::ITEM_LORE))));
    }
    lines.extend(tooltip::after(s).into_iter().chain(own_lines).map(Tag::String));
    if !lines.is_empty() {
        display.insert("Lore", Tag::List(8, lines));
    }
    if !display.0.is_empty() {
        c.insert("display", Tag::Compound(display));
    }
    if let Some(v) = s.component("dyed_color") {
        let rgb = match v {
            Tag::Compound(d) => d.int("rgb").unwrap_or(0),
            t => t.as_i64().unwrap_or(0),
        };
        c.insert("customColor", Tag::Int((0xff00_0000u32 | (rgb as u32 & 0xff_ffff)) as i32));
    }
    if let Some(id) = s.component("map_id").and_then(Tag::as_i64) {
        // The client asks for the picture by this id (MapInfoRequest).
        c.insert("map_uuid", Tag::Long(id));
        c.insert("map_name_index", Tag::Int(id as i32));
        c.insert("map_display_players", Tag::Byte(1));
    }
    if let Some(t) = s.component("sulfur_cube_content") {
        // The block in the cube in a bucket: the client puts this text under the name.
        let name = strip(t.as_compound().map_or_else(|| t.as_str(), |c| c.str("id")).unwrap_or(""));
        if let Some(name) = games_name(name) {
            c.insert("ColorID", Tag::String(name));
        }
    }
    if let Some(cost) = s.component("repair_cost").and_then(Tag::as_i64) {
        c.insert("RepairCost", Tag::Int(cost as i32));
    }
    if let Some(plain) = plain_nbt(s) {
        plain.0.into_iter().for_each(|(k, v)| c.insert(k, v));
    }
    if s.component("lodestone_tracker").is_some() {
        let place = crate::game::lodestone_target(s).and_then(|(d, p)| Some((crate::world::dim::Dim::from_key(d)?, p)));
        c.insert("trackingHandle", Tag::Int(place.map_or(0, |(d, p)| tracking_handle(d.bedrock_id(), p))));
    }
    if s.component("unbreakable").is_some() {
        c.insert("Unbreakable", Tag::Byte(1));
    }
    // (Bedrock knows none of a data pack's trims.)
    if let Some((material, pattern)) = games_trim(s) {
        let mut tr = Compound::new();
        tr.insert("Material", Tag::String(material.to_string()));
        tr.insert("Pattern", Tag::String(pattern.to_string()));
        c.insert("Trim", Tag::Compound(tr));
    }
    // Banners and shields: pattern layers (and a shield's base colour, which a banner gets
    // from its item meta instead).
    let layers = crate::game::banner::layers(s.component("banner_patterns"));
    crate::game::banner::bedrock_patterns(&layers, &mut c);
    if let Some(Tag::String(base)) = s.component("base_color") {
        if let Some(d) = crate::game::banner::dye_id(base) {
            c.insert("Base", Tag::Int(15 - d as i32));
            if c.get("Type").is_none() {
                c.insert("Type", Tag::Int(0)); // not the ominous banner
            }
        }
    }
    if let Some(Tag::Compound(sides)) = s.component("pot_decorations") {
        c.insert("sherds", crate::game::blockfx::bedrock_sherds(Some(sides)));
    }
    // Firework rockets and stars (Geyser's FireworkRocketItem and FireworkStarItem).
    if let Some(Tag::Compound(fw)) = s.component("fireworks") {
        c.insert("Fireworks", Tag::Compound(bedrock_fireworks(fw)));
    }
    if let Some(Tag::Compound(e)) = s.component("firework_explosion") {
        c.insert("FireworksItem", Tag::Compound(bedrock_explosion(e)));
        // The colour it is drawn in: the mix of its dyes' colours.
        let colors = ints(e.get("colors"));
        if !colors.is_empty() {
            let n = colors.len() as u32;
            let dyes = colors.iter().map(|&c| DYE_COLOR[15 - firework_color(c) as usize]);
            let avg = |shift: u32| dyes.clone().map(|c| (c >> shift) & 255).sum::<u32>() / n;
            let rgb = avg(16) << 16 | avg(8) << 8 | avg(0);
            c.insert("customColor", Tag::Int((0xff00_0000u32 | rgb) as i32));
        }
    }
    // Books: their pages, title and author (blockfx.rs).
    crate::game::blockfx::bedrock_item_nbt(s, &mut c);
    if c.0.is_empty() { None } else { Some(c) }
}

/// The numbers of an int array or a list.
fn ints(t: Option<&Tag>) -> Vec<i32> {
    match t {
        Some(Tag::IntArray(v)) => v.clone(),
        Some(Tag::List(_, l)) => l.iter().filter_map(|n| Some(n.as_i64()? as i32)).collect(),
        _ => Vec::new(),
    }
}

/// The Bedrock dye id of a Java firework colour (Geyser's `FireworkColor.fromJavaRGB`): the
/// dye whose firework colour it is, else the nearest.
fn firework_color(rgb: i32) -> u8 {
    let tints = crate::game::recipe::FIREWORK_TINT;
    let d2 = |t: u32| {
        let (a, b) = (rgb as u32, t);
        let c = |s: u32| ((a >> s) & 255) as i32 - ((b >> s) & 255) as i32;
        c(16) * c(16) + c(8) * c(8) + c(0) * c(0)
    };
    let java = (0..16).min_by_key(|&i| d2(tints[i])).unwrap_or(0);
    15 - java as u8
}

/// A Java `firework_explosion` as Bedrock writes a firework star (`FireworkType`,
/// `FireworkColor`, `FireworkFade`, `FireworkTrail`, `FireworkFlicker`).
fn bedrock_explosion(e: &Compound) -> Compound {
    let shape = match e.str("shape").map(strip) {
        Some("large_ball") => 1,
        Some("star") => 2,
        Some("creeper") => 3,
        Some("burst") => 4,
        _ => 0,
    };
    let colors = |k: &str| Tag::ByteArray(ints(e.get(k)).iter().map(|&c| firework_color(c)).collect());
    let mut b = Compound::new();
    b.insert("FireworkType", Tag::Byte(shape));
    b.insert("FireworkColor", colors("colors"));
    b.insert("FireworkFade", colors("fade_colors"));
    b.insert("FireworkTrail", Tag::Byte(e.flag("has_trail") as i8));
    b.insert("FireworkFlicker", Tag::Byte(e.flag("has_twinkle") as i8));
    b
}

/// A Java `fireworks` component as Bedrock's `Fireworks` (`Flight`, `Explosions`).
fn bedrock_fireworks(fw: &Compound) -> Compound {
    let explosions: Vec<Tag> = fw.list("explosions").unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(|e| Tag::Compound(bedrock_explosion(e))).collect();
    let mut b = Compound::new();
    b.insert("Flight", Tag::Byte(fw.int("flight_duration").unwrap_or(0) as i8));
    b.insert("Explosions", Tag::List(10, explosions));
    b
}

/// What a firework rocket entity shows Bedrock clients (`DISPLAY_FIREWORK`): its item's
/// `Fireworks`, which the client draws the burst from.
pub fn firework_display(s: &ItemStack) -> Compound {
    let mut c = Compound::new();
    let fw = match s.component("fireworks") {
        Some(Tag::Compound(fw)) => bedrock_fireworks(fw),
        // (The item's own: one flight.)
        _ => {
            let mut plain = Compound::new();
            plain.insert("flight_duration", Tag::Int(1));
            bedrock_fireworks(&plain)
        }
    };
    c.insert("Fireworks", Tag::Compound(fw));
    c
}

fn write_user_data(b: &mut Vec<u8>, s: &ItemStack, net_id: i16, bundle: Option<u32>) {
    let mut nbt = user_nbt(s);
    if let Some(id) = bundle {
        // The container the client finds this bundle's contents in (conn/bundle.rs).
        nbt.get_or_insert_with(Compound::new).insert("bundle_id", Tag::Int(id as i32));
    }
    write_data(b, s, net_id, nbt.as_ref());
}

fn write_data(b: &mut Vec<u8>, s: &ItemStack, net_id: i16, nbt: Option<&Compound>) {
    let mut d = Vec::new();
    match nbt {
        Some(c) => {
            d.i16_le(-1);
            d.u8(1); // NBT version
            le::write_root(c, &mut d);
        }
        None => d.i16_le(0),
    }
    write_block_names(&mut d, s, "can_place_on");
    write_block_names(&mut d, s, "can_break");
    if net_id == shield_id() {
        d.extend_from_slice(&0i64.to_le_bytes()); // blocking tick
    }
    b.uvar(d.len() as u32);
    b.bytes(&d);
}

/// The item as Bedrock saves it inside a block actor (`Name`, `Count`, `Damage`, `tag`), as
/// a campfire's food is sent. None for an empty stack or an item Bedrock lacks.
pub fn disk_nbt(s: &ItemStack) -> Option<Compound> {
    if s.is_empty() {
        return None;
    }
    let (net, meta, _) = ids(s);
    let name = match content::get().and_then(|c| c.of(s)).or_else(|| item_looks::of(s)) {
        Some(own) => own.id.as_str(),
        None => super::recipes::bedrock_name(net)?,
    };
    let mut c = Compound::new();
    c.insert("Name", Tag::String(name.into()));
    c.insert("Count", Tag::Byte(s.count as i8));
    c.insert("Damage", Tag::Short(meta as i16));
    c.insert("WasPickedUp", Tag::Byte(0));
    if let Some(t) = user_nbt(s) {
        c.insert("tag", Tag::Compound(t));
    }
    Some(c)
}

/// `ItemInstance`: a stack in an inventory, with its stack network id (0 for none).
pub fn write_instance(b: &mut Vec<u8>, s: &ItemStack, net_id: i32) {
    write_instance_bundle(b, s, net_id, None)
}

/// `write_instance` for a bundle in a slot of the player's own view: `bundle` is the id of
/// the dynamic container its contents are sent as.
pub fn write_instance_bundle(b: &mut Vec<u8>, s: &ItemStack, net_id: i32, bundle: Option<u32>) {
    if s.is_empty() {
        b.i16_le(0);
        b.u16_le(0);
        b.uvar(0);
        b.bool(false);
        b.uvar(0);
        b.uvar(0);
        return;
    }
    let (id, meta, block) = ids(s);
    b.i16_le(id);
    b.u16_le(s.count as u16);
    b.uvar(meta as u32);
    b.bool(net_id != 0);
    if net_id != 0 {
        b.zz32(net_id);
    }
    b.uvar(block);
    write_user_data(b, s, id, bundle);
}

/// `Item` (no stack id), as the creative inventory lists items.
pub fn write_item(b: &mut Vec<u8>, s: &ItemStack) {
    write_item_as(b, s, None)
}

/// `write_item` with another meta than the item's own.
fn write_item_as(b: &mut Vec<u8>, s: &ItemStack, meta: Option<u16>) {
    if s.is_empty() {
        b.zz32(0);
        b.u16_le(0);
        b.uvar(0);
        b.zz32(0);
        b.uvar(0);
        return;
    }
    let id = write_item_head(b, s, meta);
    write_user_data(b, s, id, None);
}

/// An item up to its user data; returns its Bedrock id.
fn write_item_head(b: &mut Vec<u8>, s: &ItemStack, meta: Option<u16>) -> i16 {
    let (id, own_meta, block) = ids(s);
    b.zz32(id as i32);
    b.u16_le(s.count as u16);
    b.uvar(meta.unwrap_or(own_meta) as u32);
    b.zz32(block as i32);
    id
}

/// Read an `ItemInstance`: the Java stack it maps to and its stack network id.
pub fn read_instance(r: &mut Reader) -> DResult<(ItemStack, i32)> {
    let id = r.i16_le()?;
    let count = r.u16_le()?;
    let meta = r.uvar()?;
    let net = if r.bool()? { r.zz32()? } else { 0 };
    let _block = r.uvar()?;
    let n = r.uvar()? as usize;
    let data = r.take(n)?;
    if id == 0 {
        return Ok((ItemStack::EMPTY, net));
    }
    if let Some((c, it)) = content::get().and_then(|c| Some((c, c.by_bedrock_id(id)?))) {
        return Ok((c.stack(it, count.clamp(1, 99) as u8), net));
    }
    let Some(item) = items::item_from_bedrock(id, meta as u16) else { return Ok((ItemStack::EMPTY, net)) };
    let mut s = ItemStack::new(item, count.clamp(1, 99) as u8);
    let mut d = Reader::new(data);
    if d.i16_le().ok() == Some(-1) && d.u8().ok() == Some(1) {
        if let Ok(c) = le::read_root(&mut d) {
            take_user_nbt(&mut s, &c);
        }
    }
    Ok((s, net))
}

/// The wear and the enchantments that Bedrock's data of an item says.
fn take_user_nbt(s: &mut ItemStack, c: &Compound) {
    if let Some(dmg) = c.int("Damage").filter(|&v| v > 0) {
        s.set_damage(dmg.clamp(0, 65535) as u16);
    }
    if let Some(list) = c.list("ench") {
        let mut e = Compound::new();
        for en in list.iter().filter_map(Tag::as_compound) {
            if let Some(name) = en.int("id").and_then(|i| ENCHANTMENTS.get(i as usize)) {
                e.insert(format!("minecraft:{name}"), Tag::Int(en.int("lvl").unwrap_or(1).clamp(1, 255) as i32));
            }
        }
        if !e.0.is_empty() {
            let key = if s.info().name == "enchanted_book" { "stored_enchantments" } else { "enchantments" };
            s.set_component(key, Tag::Compound(e));
        }
    }
}

/// The other way of [`disk_nbt`]: the stack that Bedrock saved, with its name, its wear and its
/// enchantments. Empty for what Java does not have.
pub fn from_disk(c: &Compound) -> ItemStack {
    let (name, count) = (c.str("Name").unwrap_or(""), c.int("Count").unwrap_or(1).clamp(0, 99) as u8);
    let mut s = match content::get().and_then(|own| Some(own.stack(own.item(name)?, count))) {
        Some(own) => own,
        None => {
            let id = super::recipes::bedrock_id(name).and_then(|id| items::item_from_bedrock(id, c.int("Damage").unwrap_or(0) as u16));
            let Some(id) = id.or_else(|| items::item_id(strip(name))).filter(|_| count > 0) else { return ItemStack::EMPTY };
            ItemStack::new(id, count)
        }
    };
    saved::numbered(&mut s, name, c.int("Damage").unwrap_or(0));
    if let Some(tag) = c.compound("tag") {
        take_user_nbt(&mut s, tag);
        saved::take(&mut s, tag);
    }
    s
}

/// [`disk_nbt`] with what is in the stack: a shulker box's items, a bundle's.
pub fn saved_nbt(s: &ItemStack) -> Option<Compound> {
    let mut c = disk_nbt(s)?;
    let one = |s: &ItemStack, slot: usize| {
        let mut c = saved_nbt(s)?;
        c.insert("Slot", Tag::Byte(slot as i8));
        Some(Tag::Compound(c))
    };
    let mut put = |key: &str, all: Vec<Tag>| {
        if all.is_empty() {
            return;
        }
        let mut tag = c.compound("tag").cloned().unwrap_or_default();
        tag.insert(key, Tag::List(10, all));
        c.insert("tag", Tag::Compound(tag));
    };
    let held = crate::game::container::items_from_component(s.component("container"), 64);
    put("Items", held.iter().enumerate().filter_map(|(i, s)| one(s, i)).collect());
    let held: Vec<ItemStack> = s.component("bundle_contents").and_then(Tag::as_list).unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(ItemStack::from_nbt).collect();
    put("storage_item_component_content", held.iter().enumerate().filter_map(|(i, s)| one(s, i)).collect());
    Some(c)
}

// ---------- plugin items ----------

/// The body of the ItemRegistry packet: vanilla's items as Bedrock Dedicated Server sends
/// them, then the plugins' own, called as in a language (`de_de`).
pub fn registry_body(language: &str) -> Vec<u8> {
    let vanilla = crate::data::BEDROCK_ITEM_REGISTRY;
    let Some(c) = content::get() else { return vanilla.to_vec() };
    let mut r = Reader::new(vanilla);
    let count = r.uvar().unwrap_or(0);
    let looks = c.item_looks.iter().flat_map(|l| l.items(language));
    let own = c.items.iter().map(|it| (it, c.item_name(it, language))).chain(looks).collect::<Vec<_>>();
    let blocks = c.block_looks.iter().flat_map(|l| &l.blocks).enumerate();
    let mut b = Vec::with_capacity(vanilla.len() + own.len() * 512);
    b.uvar(count + own.len() as u32 + blocks.clone().count() as u32);
    b.bytes(r.rest());
    for (it, name) in own {
        registry_entry(&mut b, it, &name);
    }
    // (Nobody ever has one, but the game leaves if a block has no item.)
    for (n, (id, _)) in blocks {
        block_entry(&mut b, id, content::block_item_id(c.blocks.len() + n));
    }
    b
}

/// The entry of a block's item that the game makes from the block.
fn block_entry(b: &mut Vec<u8>, id: &str, number: i16) {
    b.str(id);
    b.i16_le(number);
    b.bool(false); // not made of components
    b.zz32(2); // entry version: none
    crate::nbt::write_bedrock_network(&Compound::new(), b);
}

/// One plugin item's registry entry: a component-based item laid out as the server's own
/// data-driven items are (compare `minecraft:breeze_rod` in the vanilla registry). A
/// plugin block's item is listed as vanilla's block items are (`minecraft:stone`): by
/// name and id only, since the game makes it from the block.
/// (A plant's or a door's item is a flat picture, and one of its own: see `placer`. So is that of
/// a block that burns or goes into a composter, which looks like its block all the same, as
/// `minecraft:shelf_mushroom` does.)
fn registry_entry(b: &mut Vec<u8>, it: &content::Item, name: &str) {
    if it.is_of_block() {
        return block_entry(b, &it.id, it.bedrock_id);
    }
    let flag = |v: bool| Tag::Byte(v as i8);
    let value = |v: Tag| {
        let mut c = Compound::new();
        c.insert("value", v);
        Tag::Compound(c)
    };
    let mut props = Compound::new();
    if !it.icon.is_empty() {
        let mut textures = Compound::new();
        textures.insert("default", Tag::String(it.icon.clone()));
        let mut icon = Compound::new();
        icon.insert("textures", Tag::Compound(textures));
        props.insert("minecraft:icon", Tag::Compound(icon));
    }
    props.insert("allow_off_hand", flag(true));
    props.insert("can_destroy_in_creative", flag(true));
    props.insert("creative_category", Tag::Int(it.tab() as i32));
    props.insert("creative_group", Tag::String(String::new()));
    props.insert("damage", Tag::Int(0));
    props.insert("enchantable_slot", Tag::String("none".into()));
    props.insert("enchantable_value", Tag::Int(0));
    props.insert("foil", flag(it.glint));
    props.insert("frame_count", Tag::Int(1));
    props.insert("hand_equipped", flag(it.handheld));
    props.insert("hidden_in_commands", flag(false));
    props.insert("liquid_clipped", flag(false));
    props.insert("max_stack_size", Tag::Int(it.max_stack as i32));
    props.insert("mining_speed", Tag::Float(1.0));
    props.insert("should_despawn", flag(true));
    props.insert("stacked_by_data", flag(false));
    props.insert("use_animation", Tag::Int(0));
    props.insert("use_duration", Tag::Int(0));
    let mut comps = Compound::new();
    // Food, tools and armour (plugin::item_uses).
    let mut tags = Vec::new();
    if let Some(u) = &it.uses {
        crate::plugin::item_uses::bedrock(&it.id, u, &mut comps, &mut props, &mut tags);
        let mut list = Compound::new();
        list.insert("tags", Tag::List(8, tags.iter().cloned().map(Tag::String).collect()));
        comps.insert("minecraft:tags", Tag::Compound(list));
    }
    if it.block.is_some() {
        placer(&mut comps, &it.id);
    }
    comps.insert("minecraft:cooldown", crate::plugin::item_uses::bedrock_cooldown(&it.id));
    comps.insert("item_properties", Tag::Compound(props));
    comps.insert("item_tags", Tag::List(8, tags.into_iter().map(Tag::String).collect()));
    // The name itself rather than a translation key, so it also reads right for a
    // player who skipped the resource pack.
    comps.insert("minecraft:display_name", value(Tag::String(name.to_string())));
    if it.handheld {
        comps.insert("minecraft:hand_equipped", value(flag(true)));
    }
    if it.glint {
        comps.insert("minecraft:glint", value(flag(true)));
    }
    if it.max_stack != 64 {
        comps.insert("minecraft:max_stack_size", value(Tag::Byte(it.max_stack as i8)));
    }
    let mut root = Compound::new();
    root.insert("components", Tag::Compound(comps));
    b.str(&it.id);
    b.i16_le(it.bedrock_id);
    b.bool(true); // made of components
    b.zz32(1); // entry version: data-driven
    crate::nbt::write_bedrock_network(&root, b);
}

/// What makes a component-based item place a block and stand for it, as Mojang's server writes
/// it for the red shrub's and for those of add-ons.
fn placer(comps: &mut Compound, block: &str) {
    let mut c = Compound::new();
    c.insert("alignedPlacement", Tag::Byte(0));
    c.insert("block", Tag::String(block.into()));
    c.insert("canUseBlockAsIcon", Tag::Byte(1));
    c.insert("replaceBlockItem", Tag::Byte(1));
    c.insert("use_on", Tag::List(0, Vec::new()));
    comps.insert("minecraft:block_placer", Tag::Compound(c));
    let mut c = Compound::new();
    c.insert("autoSucceedOnClient", Tag::Byte(0));
    comps.insert("minecraft:publisher_on_use_on", Tag::Compound(c));
}

// ---------- creative inventory ----------

static CREATIVE_RAW: &[u8] = include_bytes!("../../assets/bedrock_creative.bin");

pub struct Creative {
    /// Category, localised name and icon of each group.
    pub groups: Vec<(u8, String, ItemStack)>,
    /// Items in creative-id order (creative id = index + 1) with their group.
    pub items: Vec<(ItemStack, u16)>,
    /// Items listed with another meta than theirs, by index: Bedrock's map without players and
    /// the stews that are the same in Java.
    metas: BTreeMap<usize, u16>,
}

pub fn creative() -> &'static Creative {
    static C: OnceLock<Creative> = OnceLock::new();
    C.get_or_init(|| {
        let mut r = Reader::new(CREATIVE_RAW);
        let s8 = |r: &mut Reader| -> String {
            let n = r.u8().unwrap() as usize;
            String::from_utf8_lossy(r.take(n).unwrap()).into_owned()
        };
        let ng = r.u16_le().unwrap();
        let mut groups = Vec::with_capacity(ng as usize);
        for _ in 0..ng {
            let cat = r.u8().unwrap();
            let name = s8(&mut r);
            let icon = r.u16_le().unwrap();
            let mut icon = if icon == u16::MAX { ItemStack::EMPTY } else { ItemStack::new(icon, 1) };
            if !icon.is_empty() && icon.info().name == "enchanted_book" {
                // Mojang's is a book of Protection.
                let mut c = Compound::new();
                c.insert("minecraft:protection", Tag::Int(1));
                icon.set_component("stored_enchantments", Tag::Compound(c));
            }
            groups.push((cat, name, icon));
        }
        let ni = r.u16_le().unwrap();
        let mut list = Vec::with_capacity(ni as usize);
        let mut metas = BTreeMap::new();
        for _ in 0..ni {
            let id = r.u16_le().unwrap();
            let group = r.u16_le().unwrap();
            let kind = r.u8().unwrap();
            let mut s = ItemStack::new(id, 1);
            match kind {
                1 => {
                    let e = s8(&mut r);
                    let lvl = r.u8().unwrap();
                    let mut c = Compound::new();
                    c.insert(format!("minecraft:{e}"), Tag::Int(lvl as i32));
                    s.set_component("stored_enchantments", Tag::Compound(c));
                }
                2 => {
                    s.set_component("potion_contents", potion_contents(&s8(&mut r)));
                }
                3 => {
                    let i = s8(&mut r);
                    s.set_component("instrument", Tag::String(format!("minecraft:{i}")));
                }
                4 => {
                    let a = r.u8().unwrap();
                    s.set_component("ominous_bottle_amplifier", Tag::Int(a as i32));
                }
                5 => {
                    if let Some(star) = one_color_star(r.u8().unwrap()) {
                        let mut c = Compound::new();
                        c.insert("flight_duration", Tag::Byte(1));
                        c.insert("explosions", Tag::List(10, vec![star]));
                        s.set_component("fireworks", Tag::Compound(c));
                    }
                }
                6 => {
                    if let Some(star) = one_color_star(r.u8().unwrap()) {
                        s.set_component("firework_explosion", star);
                    }
                }
                7 => {
                    let meta = r.u8().unwrap() as usize;
                    let (effect, ticks) = STEWS[meta];
                    if STEWS[..meta].iter().any(|(e, _)| *e == effect) {
                        // Another flower's stew that does the same: in Java they are one.
                        metas.insert(list.len(), meta as u16);
                    }
                    let mut c = Compound::new();
                    c.insert("id", Tag::String(format!("minecraft:{effect}")));
                    c.insert("duration", Tag::Int(ticks));
                    s.set_component("suspicious_stew_effects", Tag::List(10, vec![Tag::Compound(c)]));
                }
                8 => s = crate::game::mob::kinds::raider::ominous_banner(),
                9 => {
                    metas.insert(list.len(), r.u16_le().unwrap());
                }
                _ => {}
            }
            list.push((s, group));
        }
        // Every plugin has a category with its name in each tab it has something in, after all of
        // vanilla's: blocks under Construction, plants under Nature, the rest under Items.
        if let Some(c) = content::get() {
            for own in &c.categories {
                let group = groups.len() as u16;
                let stacks = || own.items.iter().map(|&i| c.stack(&c.items[i], 1));
                groups.push((own.tab as u8, own.key.clone(), stacks().next().unwrap_or(ItemStack::EMPTY)));
                list.extend(stacks().map(|s| (s, group)));
            }
        }
        Creative { groups, items: list, metas }
    })
}

/// A `firework_explosion` of one dye (by Java's number), as a star of just that dye makes.
pub fn one_color_star(dye: u8) -> Option<Tag> {
    let color = *crate::game::recipe::FIREWORK_TINT.get(dye as usize)?;
    let mut c = Compound::new();
    c.insert("shape", Tag::String("small_ball".into()));
    c.insert("colors", Tag::IntArray(vec![color as i32]));
    c.insert("fade_colors", Tag::IntArray(Vec::new()));
    c.insert("has_trail", Tag::Byte(0));
    c.insert("has_twinkle", Tag::Byte(0));
    Some(Tag::Compound(c))
}

/// The CreativeContent packet body.
pub fn creative_content() -> Vec<u8> {
    let c = creative();
    let mut b = Vec::with_capacity(64 * 1024);
    b.uvar(c.groups.len() as u32);
    for (cat, name, icon) in &c.groups {
        b.u8(*cat);
        b.str(name);
        if icon.components.is_some() || icon.is_empty() {
            write_item(&mut b, icon);
        } else {
            // The bare item, without what `plain_nbt` adds.
            write_item_head(&mut b, icon, None);
            b.uvar(10);
            b.bytes(&[0; 10]); // no data, no blocks to place it on or break with it
        }
    }
    b.uvar(c.items.len() as u32);
    for (i, (s, group)) in c.items.iter().enumerate() {
        b.uvar(i as u32 + 1);
        write_item_as(&mut b, s, c.metas.get(&i).copied());
        b.uvar(*group as u32);
    }
    b
}

/// Whether what a creative pick gives is another item to the client than the one it picked.
pub fn creative_differs(id: u32) -> bool {
    (id as usize).checked_sub(1).is_some_and(|i| creative().metas.contains_key(&i))
}

/// A full stack of a creative item, by creative id.
pub fn creative_item(id: u32) -> Option<ItemStack> {
    let (s, _) = creative().items.get((id as usize).checked_sub(1)?)?;
    Some(s.with_count(s.max_stack()))
}

/// Little-endian NBT (Bedrock's item data and files): u16 string lengths, i32 list lengths.
pub mod le {
    use super::*;

    pub fn write_root(c: &Compound, out: &mut Vec<u8>) {
        out.push(10);
        put_str(out, "");
        put_compound(out, c);
    }

    fn put_str(out: &mut Vec<u8>, s: &str) {
        let b = &s.as_bytes()[..s.len().min(u16::MAX as usize)];
        out.extend_from_slice(&(b.len() as u16).to_le_bytes());
        out.extend_from_slice(b);
    }

    fn put_compound(out: &mut Vec<u8>, c: &Compound) {
        for (k, v) in &c.0 {
            out.push(v.id());
            put_str(out, k);
            put(out, v);
        }
        out.push(0);
    }

    fn put(out: &mut Vec<u8>, t: &Tag) {
        match t {
            Tag::Byte(v) => out.push(*v as u8),
            Tag::Short(v) => out.extend_from_slice(&v.to_le_bytes()),
            Tag::Int(v) => out.extend_from_slice(&v.to_le_bytes()),
            Tag::Long(v) => out.extend_from_slice(&v.to_le_bytes()),
            Tag::Float(v) => out.extend_from_slice(&v.to_le_bytes()),
            Tag::Double(v) => out.extend_from_slice(&v.to_le_bytes()),
            Tag::ByteArray(v) => {
                out.extend_from_slice(&(v.len() as i32).to_le_bytes());
                out.extend_from_slice(v);
            }
            Tag::String(s) => put_str(out, s),
            Tag::List(_, v) => {
                let (ty, v) = crate::nbt::list_as_written(v);
                out.push(ty);
                out.extend_from_slice(&(v.len() as i32).to_le_bytes());
                v.iter().for_each(|e| put(out, e));
            }
            Tag::Compound(c) => put_compound(out, c),
            Tag::IntArray(v) => {
                out.extend_from_slice(&(v.len() as i32).to_le_bytes());
                v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
            }
            Tag::LongArray(v) => {
                out.extend_from_slice(&(v.len() as i32).to_le_bytes());
                v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
            }
        }
    }

    pub fn read_root(r: &mut Reader) -> DResult<Compound> {
        if r.u8()? != 10 {
            return Err(DecodeError("item nbt is not a compound"));
        }
        str(r)?;
        match payload(r, 10, 0)? {
            Tag::Compound(c) => Ok(c),
            _ => unreachable!(),
        }
    }

    fn str(r: &mut Reader) -> DResult<String> {
        let n = r.u16_le()? as usize;
        Ok(String::from_utf8_lossy(r.take(n)?).into_owned())
    }

    fn len(r: &mut Reader, each: usize) -> DResult<usize> {
        let n = r.i32_le()?;
        if n < 0 || (n as usize).saturating_mul(each.max(1)) > r.remaining() {
            return Err(DecodeError("bad nbt length"));
        }
        Ok(n as usize)
    }

    fn payload(r: &mut Reader, t: u8, depth: u32) -> DResult<Tag> {
        if depth > 32 {
            return Err(DecodeError("item nbt too deep"));
        }
        crate::nbt::takes(2 * crate::nbt::TAG_BYTES)?;
        Ok(match t {
            1 => Tag::Byte(r.u8()? as i8),
            2 => Tag::Short(r.i16_le()?),
            3 => Tag::Int(r.i32_le()?),
            4 => Tag::Long(i64::from_le_bytes(r.take(8)?.try_into().unwrap())),
            5 => Tag::Float(r.f32_le()?),
            6 => Tag::Double(f64::from_le_bytes(r.take(8)?.try_into().unwrap())),
            7 => {
                let n = len(r, 1)?;
                Tag::ByteArray(r.take(n)?.to_vec())
            }
            8 => Tag::String(str(r)?),
            9 => {
                let et = r.u8()?;
                let n = len(r, 1)?;
                let mut v = Vec::with_capacity(n.min(256));
                for _ in 0..n {
                    v.push(payload(r, et, depth + 1)?);
                }
                Tag::List(et, v)
            }
            10 => {
                let mut c = Compound::new();
                loop {
                    let et = r.u8()?;
                    if et == 0 {
                        break;
                    }
                    let k = str(r)?;
                    c.0.push((k, payload(r, et, depth + 1)?));
                }
                Tag::Compound(c)
            }
            11 => {
                let n = len(r, 4)?;
                Tag::IntArray((0..n).map(|_| r.i32_le()).collect::<DResult<_>>()?)
            }
            12 => {
                let n = len(r, 8)?;
                Tag::LongArray((0..n).map(|_| Ok(i64::from_le_bytes(r.take(8)?.try_into().unwrap()))).collect::<DResult<_>>()?)
            }
            _ => return Err(DecodeError("bad nbt tag")),
        })
    }
}

/// What a stack is trimmed with, if Bedrock's game has it: material and pattern.
fn games_trim(s: &ItemStack) -> Option<(&'static str, &'static str)> {
    let trim = s.component("trim")?.as_compound()?;
    let of = |what: &str| trim.str(what).map(strip);
    let (material, pattern) = (of("material")?, of("pattern")?);
    Some((MATERIALS.iter().find(|(id, ..)| *id == material)?.0, PATTERNS.iter().find(|id| **id == pattern)?))
}

/// Every armour trim pattern and material, as Mojang's Bedrock server 1.26.71 lists them (a material with its text colour).
const PATTERNS: [&str; 18] =
    ["bolt", "flow", "host", "shaper", "raiser", "wayfinder", "tide", "rib", "eye", "coast", "wild", "snout", "spire", "vex", "sentry", "dune", "silence", "ward"];
const MATERIALS: [(&str, &str, &str); 11] = [
    ("quartz", "h", "quartz"),
    ("iron", "i", "iron_ingot"),
    ("netherite", "j", "netherite_ingot"),
    ("redstone", "m", "redstone"),
    ("copper", "n", "copper_ingot"),
    ("gold", "p", "gold_ingot"),
    ("emerald", "q", "emerald"),
    ("diamond", "s", "diamond"),
    ("lapis", "t", "lapis_lazuli"),
    ("amethyst", "u", "amethyst_shard"),
    ("resin", "v", "resin_brick"),
];

/// The body of TrimData.
pub fn trim_data(b: &mut Vec<u8>) {
    b.uvar(PATTERNS.len() as u32);
    for p in PATTERNS {
        b.str(&format!("minecraft:{p}_armor_trim_smithing_template"));
        b.str(p);
    }
    b.uvar(MATERIALS.len() as u32);
    for (id, colour, item) in MATERIALS {
        b.str(id);
        b.str(&format!("\u{a7}{colour}"));
        b.str(&format!("minecraft:{item}"));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Names and lore keep their colours; names of the game itself are translated.
    #[test]
    fn plugins_lines_are_told_of_a_plain_stack() {
        use crate::plugin::item_lines;
        // (No other test has to do with this item's lines.)
        let fish = ItemStack::new(items::item_id("pufferfish").unwrap(), 2);
        assert!(user_nbt(&fish).is_none());
        let before = item_lines::state();
        item_lines::set("lines", "minecraft:pufferfish", vec!["Poisonous".into()]).unwrap();
        assert_ne!(item_lines::state(), before);
        let nbt = user_nbt(&fish).unwrap();
        assert_eq!(nbt.compound("display").and_then(|d| d.list("Lore")).map(|l| l[0].as_str()), Some(Some("§r§7Poisonous")));
        item_lines::set("lines", "minecraft:pufferfish", Vec::new()).unwrap();
        assert!(user_nbt(&fish).is_none());
    }

    #[test]
    fn names_and_lore_in_bedrocks_codes() {
        let show = |parts: &[(&str, &str)]| {
            let mut s = ItemStack::new(items::item_id("diamond_sword").unwrap(), 1);
            parts.iter().for_each(|(k, v)| s.set_component(k, crate::command::snbt::parse_str(v).ok().unwrap()));
            let c = user_nbt(&s).unwrap();
            let d = c.compound("display").unwrap().clone();
            (d.str("Name").unwrap_or("").to_string(), d.list("Lore").map(|l| l.iter().map(|t| t.as_str().unwrap().to_string()).collect::<Vec<_>>()).unwrap_or_default())
        };
        assert_eq!(show(&[("custom_name", "'Bob'")]).0, "Bob");
        assert_eq!(show(&[("custom_name", "{text:Blade,color:gold,italic:0b}")]).0, "§r§6Blade");
        assert_eq!(show(&[("item_name", "{translate:'filled_map.bamboo_camp_map'}")]).0, "§rBamboo Camp Map");
        assert_eq!(show(&[("lore", "['Old',{text:x,color:'#ff5050'}]")]).1, ["Old", "§r§c§ox"]);
    }

    /// The kind of tag at each place in the component-based items of a list.
    fn kinds(list: &[u8]) -> std::collections::BTreeMap<String, u8> {
        let mut r = Reader::new(list);
        let mut out = Default::default();
        for _ in 0..r.uvar().unwrap() {
            r.str(256).unwrap();
            let (_, by_components, _) = (r.i16_le().unwrap(), r.bool().unwrap(), r.zz32().unwrap());
            assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""), "a compound without a name");
            // (The game's older items are written another way: what a food leaves behind is a
            // name there, and an item in the apple, which is made of components as ours are.)
            let (mut older, into) = (Default::default(), &mut out);
            crate::bedrock::custom_blocks::tests::kinds_in(&mut r, 10, "", if by_components { into } else { &mut older });
        }
        out
    }

    /// Every field of the plugins' items is of the kind the server's own list has it in (see
    /// `custom_blocks::tests::fields_are_of_the_kind_the_servers_own_are`). Returns what the
    /// server's list has none of, with the kinds.
    pub(crate) fn plugin_items_are_written_as_vanillas() -> Vec<(String, u8)> {
        let (ours, vanilla) = (kinds(&registry_body("en_us")), kinds(crate::data::BEDROCK_ITEM_REGISTRY));
        // (Ours holds vanilla's as well, so a field of two kinds has stopped it already.)
        ours.into_iter().filter(|(path, _)| !vanilla.contains_key(path)).collect()
    }

    #[test]
    fn creative_items_go_by_the_meta_they_are_listed_with() {
        let c = creative();
        assert!(c.items.len() >= 2015, "{}", c.items.len());
        let of = |name: &'static str| c.items.iter().enumerate().filter(move |(_, (s, _))| s.info().name == name);
        // Every potion has a meta of its own, decay and freezing included.
        for bottle in ["potion", "splash_potion", "lingering_potion"] {
            let mut metas: Vec<u16> = of(bottle).map(|(_, (s, _))| ids(s).1).collect();
            metas.sort_unstable();
            assert_eq!(metas, (0..POTIONS.len() as u16).collect::<Vec<_>>(), "{bottle}");
        }
        // Stars by their dye, stews by their flower (three of them are the same in Java).
        let mut stars: Vec<u16> = of("firework_star").map(|(_, (s, _))| ids(s).1).collect();
        stars.sort_unstable();
        assert_eq!(stars, (0..16).collect::<Vec<_>>());
        let shown = |i: usize, s: &ItemStack| c.metas.get(&i).copied().unwrap_or(ids(s).1);
        let stews: Vec<u16> = of("suspicious_stew").map(|(i, (s, _))| shown(i, s)).collect();
        assert_eq!(stews, (0..13).collect::<Vec<_>>());
        // Java's one map is listed twice; what is not itself is said again when taken.
        let maps: Vec<(u16, bool)> = of("map").map(|(i, (s, _))| (shown(i, s), creative_differs(i as u32 + 1))).collect();
        assert_eq!(maps, [(0, true), (2, false)]);
        // Seventeen white banners' worth: each colour plain, and the ominous one.
        let white: Vec<Option<Tag>> = of("white_banner").map(|(_, (s, _))| user_nbt(s).unwrap().get("Type").cloned()).collect();
        assert_eq!(white, [Some(Tag::Int(0)), Some(Tag::Int(1))]);
    }

    #[test]
    fn round_trip_and_creative() {
        let sword = items::item_id("diamond_sword").unwrap();
        let mut s = ItemStack::new(sword, 1);
        s.set_damage(17);
        let mut e = Compound::new();
        e.insert("minecraft:sharpness", Tag::Int(4));
        s.set_component("enchantments", Tag::Compound(e));
        let mut b = Vec::new();
        write_instance(&mut b, &s, 7);
        let (back, net) = read_instance(&mut Reader::new(&b)).unwrap();
        assert_eq!(net, 7);
        assert_eq!(back.id, sword);
        assert_eq!(back.damage(), 17);
        assert_eq!(back.enchantment("sharpness"), 4);

        // Flattened blocks use meta 0 now (Geyser still lists the pre-flattening meta).
        let planks = ItemStack::new(items::item_id("spruce_planks").unwrap(), 3);
        let (_, meta, block) = ids(&planks);
        assert_eq!(meta, 0);
        assert_ne!(block, 0);

        // Block items carry the block id Mojang's server gives the item, or the game
        // hides their recipes (the chest's went missing on a real console): the chest
        // facing north, the furnace facing south, the barrel facing down. Doors are
        // plain items on Bedrock and carry none.
        let block_of = |name: &str| ids(&ItemStack::new(items::item_id(name).unwrap(), 1)).2;
        assert_eq!(block_of("chest"), 3162850062);
        assert_eq!(block_of("furnace"), 3463497305);
        assert_eq!(block_of("barrel"), 198111737);
        assert_eq!(block_of("oak_door"), 0);
        assert_eq!(block_of("crafting_table"), data::bedrock_block_hash("minecraft:crafting_table"));
        // A block that is in no creative tab and no recipe keeps its default state's id.
        assert_eq!(block_of("barrier"), data::bedrock_block_hash("minecraft:barrier"));

        let c = creative();
        assert!(c.items.len() > 1500, "{}", c.items.len());
        let potions = c.items.iter().filter(|(s, _)| s.info().name == "potion").count();
        assert!(potions >= 40);
        let healing = c.items.iter().find(|(s, _)| s.info().name == "potion" && ids(s).1 == 21).unwrap();
        assert_eq!(potion_of(&healing.0), Some(21));
        assert_eq!(creative_item(1).unwrap().count, 64);
        assert!(creative_content().len() > 10_000);
    }

    /// Network NBT read the way a Bedrock client reads it, as `path=value` lines.
    fn walk(r: &mut Reader, tag: u8, path: &str, out: &mut Vec<String>) {
        match tag {
            1 => out.push(format!("{path}={}", r.u8().unwrap())),
            3 => out.push(format!("{path}={}", r.zz32().unwrap())),
            5 => out.push(format!("{path}={}", r.f32_le().unwrap())),
            8 => out.push(format!("{path}={}", r.str(32767).unwrap())),
            9 => {
                let (of, n) = (r.u8().unwrap(), r.zz32().unwrap());
                out.push(format!("{path}=[{n}]"));
                (0..n).for_each(|i| walk(r, of, &format!("{path}/{i}"), out));
            }
            10 => loop {
                let t = r.u8().unwrap();
                if t == 0 {
                    break;
                }
                let name = r.str(32767).unwrap().to_string();
                walk(r, t, &format!("{path}/{name}"), out);
            },
            other => panic!("unexpected tag {other} at {path}"),
        }
    }

    /// What lies in a frame, on a campfire or in a list of offers goes by its own name.
    #[test]
    fn a_plugin_item_in_a_block_or_an_offer_has_its_own_name() {
        let _content = content::tests::with_test_blocks();
        let c = content::get().unwrap();
        for it in &c.items {
            let shown = disk_nbt(&c.stack(it, 3)).unwrap();
            assert_eq!((shown.str("Name"), shown.get("Count")), (Some(it.id.as_str()), Some(&Tag::Byte(3))));
        }
        assert_eq!(disk_nbt(&ItemStack::new(crate::data::items::item_id("emerald").unwrap(), 1)).unwrap().str("Name"), Some("minecraft:emerald"));
    }

    /// The game's names of things on an item are the server's to say (a map to a buried treasure).
    #[test]
    fn names_from_the_game_are_in_the_players_language() {
        crate::vanilla::languages::put("xx_it", &[("item.minecraft.buried_treasure_map", "Schatzkarte"), ("block.minecraft.stone", "Stein")]);
        let mut map = ItemStack::new(crate::data::items::item_id("filled_map").unwrap(), 1);
        map.set_component("item_name", Text::key("item.minecraft.buried_treasure_map").0);
        let name = |s: &ItemStack| disk_nbt(s).and_then(|n| Some(n.compound("tag")?.compound("display")?.str("Name")?.to_string()));
        assert_eq!(name(&map).as_deref(), Some("§rBuried Treasure Map"));
        let _reader = crate::text::read_by(Some(&"xx_it".into()));
        assert_eq!(name(&map).as_deref(), Some("§rSchatzkarte"));
        let mut bucket = ItemStack::new(crate::data::items::item_id("sulfur_cube_bucket").unwrap(), 1);
        bucket.set_component("sulfur_cube_content", crate::command::snbt::parse_str(r#"{id:"minecraft:stone",count:1}"#).ok().unwrap());
        assert_eq!(disk_nbt(&bucket).unwrap().compound("tag").unwrap().str("ColorID"), Some("Stein"));
    }

    #[test]
    fn a_plugin_item_is_a_component_item_in_the_registry() {
        let wand = content::Item { id: "gems:wand".into(), song: None, disc: Default::default(), display: "Magic Wand".into(), max_stack: 1, handheld: true, plant: false, bucket: false, glint: true, bedrock_id: 890, icon: "flint_gems_wand".into(), block: None, uses: None, java: Vec::new(), behaviour: String::new() };
        let mut b = Vec::new();
        registry_entry(&mut b, &wand, &wand.display);
        let mut r = Reader::new(&b);
        assert_eq!(r.str(64).unwrap(), "gems:wand");
        assert_eq!(r.i16_le().unwrap(), 890);
        assert!(r.bool().unwrap(), "made of components");
        assert_eq!(r.zz32().unwrap(), 1, "a data-driven entry");
        assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""), "a compound without a name");
        let mut got = Vec::new();
        walk(&mut r, 10, "", &mut got);
        assert_eq!(r.remaining(), 0, "nothing after the entry");
        for want in [
            "/components/item_properties/minecraft:icon/textures/default=flint_gems_wand",
            "/components/item_properties/max_stack_size=1",
            "/components/item_properties/hand_equipped=1",
            "/components/item_properties/foil=1",
            "/components/item_properties/creative_category=4",
            "/components/minecraft:display_name/value=Magic Wand",
            "/components/minecraft:hand_equipped/value=1",
            "/components/minecraft:glint/value=1",
            "/components/minecraft:max_stack_size/value=1",
            "/components/minecraft:cooldown/category=gems:wand",
            "/components/minecraft:cooldown/type=use",
        ] {
            assert!(got.iter().any(|g| g == want), "{want} is missing from {got:#?}");
        }

        // A plain item says nothing about the hand, the glint or its stack size.
        let ruby = content::Item { id: "gems:ruby".into(), song: None, disc: Default::default(), display: "Ruby".into(), max_stack: 64, handheld: false, plant: false, bucket: false, glint: false, bedrock_id: 889, icon: "flint_gems_ruby".into(), block: None, uses: None, java: Vec::new(), behaviour: String::new() };
        let (mut b, mut got) = (Vec::new(), Vec::new());
        registry_entry(&mut b, &ruby, &ruby.display);
        let mut r = Reader::new(&b);
        (r.str(64).unwrap(), r.i16_le().unwrap(), r.bool().unwrap(), r.zz32().unwrap(), r.u8().unwrap(), r.str(8).unwrap());
        walk(&mut r, 10, "", &mut got);
        assert!(got.iter().any(|g| g == "/components/item_properties/max_stack_size=64"), "{got:#?}");
        assert!(!got.iter().any(|g| g.contains("minecraft:glint") || g.contains("minecraft:hand_equipped") || g.contains("minecraft:max_stack_size")), "{got:#?}");

        // The item of a block that burns places the block and looks like it, with no picture of
        // its own (compare `minecraft:shelf_mushroom` in the vanilla registry).
        let burns = crate::plugin::ItemTraits {
            description: Vec::new(),
            rarity: crate::plugin::Rarity::Common,
            burns: 300,
            composts: 0.0,
            leaves: crate::plugin::Leftover::Nothing,
            leaves_eaten: None,
            fireproof: false,
        };
        let uses = Some(crate::plugin::item_uses::build_of_block(&burns, 1));
        let planks = content::Item { id: "gems:planks".into(), song: None, disc: Default::default(), display: "Planks".into(), max_stack: 64, handheld: false, plant: false, bucket: false, glint: false, bedrock_id: 901, icon: String::new(), block: Some(0), uses, java: Vec::new(), behaviour: String::new() };
        let (mut b, mut got) = (Vec::new(), Vec::new());
        registry_entry(&mut b, &planks, &planks.display);
        let mut r = Reader::new(&b);
        (r.str(64).unwrap(), r.i16_le().unwrap(), r.bool().unwrap(), r.zz32().unwrap(), r.u8().unwrap(), r.str(8).unwrap());
        walk(&mut r, 10, "", &mut got);
        for want in ["/components/minecraft:fuel/duration=15", "/components/minecraft:block_placer/block=gems:planks", "/components/minecraft:block_placer/canUseBlockAsIcon=1"] {
            assert!(got.iter().any(|g| g == want), "{want} is missing from {got:#?}");
        }
        assert!(!got.iter().any(|g| g.contains("minecraft:icon")), "{got:#?}");

        // Without plugin items the registry is the vanilla one, byte for byte.
        if content::get().is_none() {
            assert_eq!(registry_body("en_us"), crate::data::BEDROCK_ITEM_REGISTRY);
        }
    }
}
