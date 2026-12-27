//! What a plugin's own item does: food, tools and weapons, armour, things held in use
//! (`item-behaviour` in the plugin API).
//!
//! The server side is one `ItemInfo` per item, made like the vanilla item it is closest
//! to (the iron pickaxe for an iron-tier pickaxe) with the plugin's numbers in it.
//! `ItemStack::info` hands it out for the item's stacks, so eating, digging, fighting,
//! wearing armour and wearing items down work through the same code as vanilla's items.
//! Its name, class and Bedrock ids stay the carrier's: a plugin item is never mistaken
//! for the vanilla item its numbers came from (in a save, a recipe or in the eyes of a mob
//! that picks things up). Where vanilla goes by what an item is, though, a tool or armour
//! piece counts as that vanilla one (`ItemStack::acts_as`): an axe strips logs and disables
//! shields, a sword sweeps, leather keeps the cold out. Which enchantments it takes has an
//! answer of its own (`ItemStack::enchants_as`), as a plugin can say that for any item.
//!
//! Clients learn what the item does as part of the item:
//!
//! - **Java**: the components vanilla's own items carry for the same thing (`food` and
//!   `consumable`, `tool` and `weapon`, `equippable`, `attribute_modifiers`,
//!   `max_damage`, `enchantable`, `repairable`, `block_transformer`, `use_effects`), added to
//!   every stack Flint sends. They are made once, from the item, and are not saved with the
//!   stack, so a stack always does what the plugin says now.
//! - **Bedrock**: components in the item's entry in the item registry, laid out as
//!   Mojang's server lays out its own data-driven items (`minecraft:apple` for food), and
//!   for armour an attachable in the resource pack that draws it with the vanilla
//!   armour's model and picture.
//!
//! Armour may have a worn look of its own (`worn-look`): on Java an equipment asset named
//! after the item, on Bedrock a picture for its attachable. Both packs then carry the
//! pictures (`plugin::content`).
//!
//! An item that is held in use (a bow, a charged wand) is to a Java client something it
//! takes an hour to eat, in a bow's pose: that is how vanilla lets an item without code of
//! its own be held. To the server it is never food: `Sim::hold_item` starts the use, and it
//! ends when the player lets go or after `lasts`.
//!
//! Shields are in `plugin::shields`, what an item is good for besides (fuel, compost, a
//! description) in `plugin::traits`.

use super::{ArmMotion, ArmMotionKind, ArmourLook, ArmourPiece, ArmourSpec, CustomItem, FoodSpec, HeldPose, HeldSpec, HeldStage, ItemBehaviour, ItemTraits, ShieldSpec, ToolKind, ToolSpec, ToolTier, WornLook, content, shields, traits};
use super::item_looks::Ways;
use crate::data::items::{self, Food, ItemInfo};
use crate::game::attribute;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use std::sync::OnceLock;

/// The most effects one food may give.
const MAX_EFFECTS: usize = 16;
/// The most pictures an item may go through while it is held in use.
const MAX_STAGES: usize = 8;
/// The longest an item is held in use, as vanilla's bow (an hour).
const MAX_HELD: u32 = 72000;
/// The most items and tags that repair one item.
const MAX_REPAIRS: usize = 32;
/// The widest picture a helmet's wearer looks through.
const MAX_VIEW: u32 = 1280;

/// What a plugin item does, made once at start-up.
pub struct Uses {
    pub kind: Kind,
    /// What the server knows about the item, for `ItemStack::info`.
    pub info: &'static ItemInfo,
    /// How the arm moves for a blow with it, for one that says so.
    swing: Option<(u8, u8)>,
    java: OnceLock<Vec<(u16, Vec<u8>)>>,
    /// Armour with a worn look of its own rather than a vanilla one: the look's name, which is
    /// the item's.
    pub own_look: Option<String>,
    /// The picture the wearer of a helmet looks through, if it has one (`plugin::helmet_view`), as
    /// Java's `camera_overlay` names it.
    pub view: Option<String>,
    /// Whether it keeps the sun off an undead mob that wears it on its head.
    pub shades: bool,
    /// Whether its wearer glides with it.
    pub glides: bool,
    /// Something with wings on the back: its name, as with `own_look`.
    pub wings: Option<String>,
    /// Those are all that is seen of it.
    pub only_wings: bool,
    /// The vanilla tool, armour piece or shield it works like (0: it is none).
    pub acts_as: u16,
    /// The vanilla item whose enchantments it takes (0: it takes none).
    pub enchants_as: u16,
    /// What it is good for besides, and what its tooltip says.
    pub traits: traits::Traits,
}

impl std::fmt::Debug for Uses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Uses({:?})", self.kind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Nothing by itself, but it takes enchantments, burns or is described.
    Plain,
    Food { drink: bool },
    Tool(ToolKind, ToolTier),
    Armour(ArmourPiece, ArmourLook),
    Held(Held),
    Shield(shields::Shield),
}

/// An item held in use for as long as the use button is down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub pose: HeldPose,
    /// The ticks after which it ends by itself.
    pub lasts: Option<u32>,
    /// The walking speed meanwhile, as a share of the usual one.
    pub speed: f32,
}

/// How a stack is held in use, if it is a plugin's item that is.
pub fn held(s: &crate::game::ItemStack) -> Option<Held> {
    match content::get()?.of(s)?.uses.as_ref()?.kind {
        Kind::Held(h) => Some(h),
        _ => None,
    }
}

/// How the arm moves for a blow with a stack, if it is a plugin's item that says so: the
/// movement (`sim::arm::Motion`) and its ticks.
pub fn swing(s: &crate::game::ItemStack) -> Option<(u8, u8)> {
    content::get()?.of(s)?.uses.as_ref()?.swing
}

/// As the game counts it: 0 nothing, 1 from above, 2 straight ahead.
fn motion(m: &ArmMotion) -> (u8, u8) {
    let kind = match m.kind {
        ArmMotionKind::Still => 0,
        ArmMotionKind::Whack => 1,
        ArmMotionKind::Stab => 2,
    };
    (kind, m.ticks)
}

/// What is wrong with an item's behaviour, if anything.
pub fn problem(b: &ItemBehaviour) -> Option<String> {
    let bad = |v: f32, lo: f32, hi: f32| !v.is_finite() || v < lo || v > hi;
    match b {
        ItemBehaviour::Plain => None,
        ItemBehaviour::Food(f) => {
            if f.nutrition > 20 {
                Some("its nutrition must be 0 to 20".into())
            } else if bad(f.saturation, 0.0, 20.0) {
                Some("its saturation must be 0 to 20".into())
            } else if !(1..=1200).contains(&f.eat_ticks) {
                Some("its eating time must be 1 to 1200 ticks".into())
            } else if f.effects.len() > MAX_EFFECTS {
                Some(format!("it gives more than {MAX_EFFECTS} effects"))
            } else if let Some((e, _)) = f.effects.iter().find(|(e, _)| crate::game::effect::by_name(&e.id).is_none()) {
                Some(format!("\"{}\" is not an effect (they are minecraft:<name>)", e.id))
            } else if f.effects.iter().any(|(e, p)| bad(*p, 0.0, 1.0) || e.duration == 0 || e.duration < -1) {
                Some("each effect needs a chance from 0.0 to 1.0 and a duration of 1 tick or more (-1: for ever)".into())
            } else {
                None
            }
        }
        ItemBehaviour::Tool(t) => {
            if t.durability == Some(0) {
                Some("its durability must be 1 to 65535".into())
            } else if t.attack_damage.is_some_and(|d| bad(d, 0.0, 2048.0)) {
                Some("its attack damage must be 0 to 2048".into())
            } else if t.attack_speed.is_some_and(|s| bad(s, 0.1, 20.0)) {
                Some("its attack speed must be 0.1 to 20 hits a second".into())
            } else if t.swing.is_some_and(|s| !(1..=100).contains(&s.ticks)) {
                Some("a blow with it must take 1 to 100 ticks".into())
            } else {
                None
            }
        }
        ItemBehaviour::Armour(a) => {
            if a.durability == Some(0) {
                Some("its durability must be 1 to 65535".into())
            } else if a.protection.is_some_and(|p| p > 30) {
                Some("its protection must be 0 to 30".into())
            } else if a.toughness.is_some_and(|t| bad(t, 0.0, 20.0)) {
                Some("its toughness must be 0 to 20".into())
            } else if a.knockback_resistance.is_some_and(|k| bad(k, 0.0, 1.0)) {
                Some("its knockback resistance must be 0.0 to 1.0".into())
            } else {
                worn_problem(a).or_else(|| view_problem(a))
            }
        }
        ItemBehaviour::Held(h) => {
            if h.durability == Some(0) {
                Some("its durability must be 1 to 65535".into())
            } else if h.lasts.is_some_and(|t| !(1..=MAX_HELD).contains(&t)) {
                Some(format!("it can be held for 1 to {MAX_HELD} ticks"))
            } else if bad(h.speed, 0.0, 1.0) {
                Some("the walking speed while it is held must be 0.0 to 1.0".into())
            } else if h.stages.len() > MAX_STAGES {
                Some(format!("it has more than {MAX_STAGES} pictures while it is held"))
            } else if h.stages.iter().any(|s| s.after > MAX_HELD) || h.stages.windows(2).any(|w| w[0].after >= w[1].after) {
                Some(format!("its pictures while it is held must come one after another, within {MAX_HELD} ticks"))
            } else {
                h.stages.iter().find_map(|s| content::texture_problem(&format!("picture after {} ticks", s.after), &s.texture))
            }
        }
        ItemBehaviour::Shield(s) => shields::problem(s),
    }
}

/// What is wrong with how an item is repaired and enchanted, if anything.
pub fn care_problem(it: &CustomItem) -> Option<String> {
    if let Some(l) = &it.repaired_by {
        if !l.is_empty() && !wears(&it.behaviour) {
            return Some("it says what repairs it, but it does not wear down".into());
        }
        if l.len() > MAX_REPAIRS {
            return Some(format!("it names more than {MAX_REPAIRS} things that repair it"));
        }
        if let Some(bad) = l.iter().find(|n| !names_an_item(n)) {
            return Some(format!("\"{bad}\", which repairs it, is no item (minecraft:diamond, gems:ruby) or item tag (#minecraft:planks)"));
        }
    }
    let like = &it.enchanting.as_ref()?.like;
    vanilla_item(like).is_none().then(|| format!("\"{like}\", whose enchantments it takes, is no item of vanilla's (minecraft:bow)"))
}

/// Whether this can be the name of an item or an item tag. (Whether a plugin has an item of
/// that name, or a data pack such a tag, is not known this early.)
pub(super) fn names_an_item(name: &str) -> bool {
    let part = |s: &str, more: &[u8]| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b) || more.contains(&b));
    let (tag, id) = name.strip_prefix('#').map_or((false, name), |id| (true, id));
    let Some((space, path)) = id.split_once(':') else { return false };
    part(space, b"") && part(path, b"/") && (tag || space != "minecraft" || vanilla_item(id).is_some())
}

/// The vanilla item of an id.
fn vanilla_item(id: &str) -> Option<u16> {
    items::item_id(id.strip_prefix("minecraft:")?).filter(|&i| i != 0)
}

/// What is wrong with how a piece looks when it is worn, or with its wings, if anything.
fn worn_problem(a: &ArmourSpec) -> Option<String> {
    let winged = a.glides || a.wings.is_some();
    if winged && a.piece != ArmourPiece::Chestplate {
        return Some(format!("{}, but it is no chestplate", if a.glides { "it glides" } else { "it has wings" }));
    }
    let shape = |what: &str, png: &[u8], wide: u32| {
        if png.len() > content::MAX_TEXTURE_BYTES {
            return Some(format!("its {what} is larger than {} KiB", content::MAX_TEXTURE_BYTES / 1024));
        }
        match content::png_size(png) {
            None => Some(format!("its {what} is not a PNG file")),
            Some((w, h)) if !matches!(w, 64 | 128 | 256 | 512) || w != h * wide => {
                Some(format!("its {what} is {w}x{h}: it must be 64x{} (or two, four or eight times that)", 64 / wide))
            }
            Some(_) => None,
        }
    };
    let worn = |w: &WornLook| {
        // (Without a picture, only its wings are seen.)
        let itself = (!winged || !w.texture.is_empty()).then(|| shape("worn picture", &w.texture, 2)).flatten();
        itself.or_else(|| w.baby.as_deref().and_then(|b| shape("worn picture for babies", b, 1)))
    };
    a.worn.as_ref().and_then(worn).or_else(|| a.wings.as_deref().and_then(|w| shape("picture of its wings", w, 2)))
}

/// What is wrong with what a helmet looks like from inside, if anything.
fn view_problem(a: &ArmourSpec) -> Option<String> {
    let png = a.view.as_deref()?;
    if a.piece != ArmourPiece::Helmet {
        return Some("it has a picture to look through, but it is no helmet".into());
    }
    if png.len() > content::MAX_TEXTURE_BYTES {
        return Some(format!("the picture its wearer looks through is larger than {} KiB", content::MAX_TEXTURE_BYTES / 1024));
    }
    match content::png_size(png) {
        None => Some("the picture its wearer looks through is not a PNG file".into()),
        Some((w, h)) if w > MAX_VIEW || w * 9 != h * 16 => {
            Some(format!("the picture its wearer looks through is {w}x{h}: it must be 16 wide for 9 tall, and at most {MAX_VIEW} wide"))
        }
        Some(_) => None,
    }
}

/// What the item does as text, to see whether a reload changed it. The pictures are left out:
/// they are in the packs, which are compared too.
pub fn describe(it: &CustomItem) -> String {
    let song = it.song.as_ref().map_or(String::new(), |s| format!(", plays {s}"));
    format!("{}, repaired by {:?}, enchanted as {:?}, {}{song}", behaviour_text(&it.behaviour), it.repaired_by, it.enchanting, traits::describe(it.traits.as_ref()))
}

fn behaviour_text(b: &ItemBehaviour) -> String {
    match b {
        ItemBehaviour::Armour(a) if a.worn.is_some() || a.view.is_some() || a.wings.is_some() => {
            let own = [(a.worn.is_some(), ", a look of its own"), (a.view.is_some(), ", a view of its own"), (a.wings.is_some(), ", wings of its own")];
            let own: String = own.iter().filter(|o| o.0).map(|o| o.1).collect();
            format!("{:?}{own}", ArmourSpec { worn: None, view: None, wings: None, ..a.clone() })
        }
        ItemBehaviour::Held(h) => {
            let stages = h.stages.iter().map(|s| HeldStage { after: s.after, texture: Vec::new() }).collect();
            format!("{:?}", HeldSpec { stages, ..h.clone() })
        }
        ItemBehaviour::Shield(s) => format!("{:?}", ShieldSpec { texture: Vec::new(), ..s.clone() }),
        _ => format!("{b:?}"),
    }
}

/// Whether items with this behaviour wear down, and so stack one to a slot (vanilla
/// refuses an item that does both).
pub fn wears(b: &ItemBehaviour) -> bool {
    match b {
        ItemBehaviour::Plain | ItemBehaviour::Food(_) => false,
        ItemBehaviour::Tool(_) | ItemBehaviour::Armour(_) | ItemBehaviour::Shield(_) => true,
        ItemBehaviour::Held(h) => h.durability.is_some(),
    }
}

fn tier_prefix(t: ToolTier) -> &'static str {
    match t {
        ToolTier::Wood => "wooden",
        ToolTier::Stone => "stone",
        ToolTier::Copper => "copper",
        ToolTier::Iron => "iron",
        ToolTier::Gold => "golden",
        ToolTier::Diamond => "diamond",
        ToolTier::Netherite => "netherite",
    }
}

/// The block tag of what a tier gets no drops from (`#minecraft:incorrect_for_iron_tool`).
fn incorrect_tag(t: ToolTier) -> &'static str {
    match t {
        ToolTier::Wood => "minecraft:incorrect_for_wooden_tool",
        ToolTier::Stone => "minecraft:incorrect_for_stone_tool",
        ToolTier::Copper => "minecraft:incorrect_for_copper_tool",
        ToolTier::Iron => "minecraft:incorrect_for_iron_tool",
        ToolTier::Gold => "minecraft:incorrect_for_gold_tool",
        ToolTier::Diamond => "minecraft:incorrect_for_diamond_tool",
        ToolTier::Netherite => "minecraft:incorrect_for_netherite_tool",
    }
}

fn kind_name(k: ToolKind) -> &'static str {
    match k {
        ToolKind::Pickaxe => "pickaxe",
        ToolKind::Axe => "axe",
        ToolKind::Shovel => "shovel",
        ToolKind::Hoe => "hoe",
        ToolKind::Sword => "sword",
    }
}

fn look_prefix(l: ArmourLook) -> &'static str {
    match l {
        ArmourLook::Leather => "leather",
        ArmourLook::Chainmail => "chainmail",
        ArmourLook::Copper => "copper",
        ArmourLook::Iron => "iron",
        ArmourLook::Gold => "golden",
        ArmourLook::Diamond => "diamond",
        ArmourLook::Netherite => "netherite",
    }
}

fn piece_name(p: ArmourPiece) -> &'static str {
    match p {
        ArmourPiece::Helmet => "helmet",
        ArmourPiece::Chestplate => "chestplate",
        ArmourPiece::Leggings => "leggings",
        ArmourPiece::Boots => "boots",
    }
}

/// The vanilla item whose numbers a plugin item starts from.
fn template(b: &ItemBehaviour) -> Option<&'static str> {
    let name = match b {
        ItemBehaviour::Plain | ItemBehaviour::Food(_) | ItemBehaviour::Held(_) => return None,
        ItemBehaviour::Tool(t) => format!("{}_{}", tier_prefix(t.tier), kind_name(t.kind)),
        ItemBehaviour::Armour(a) => format!("{}_{}", look_prefix(a.look), piece_name(a.piece)),
        ItemBehaviour::Shield(_) => "shield".into(),
    };
    items::item_id(&name).map(|id| items::item(id).name)
}

/// What the plugin item `id` does; None for a plain one. `carrier` is the vanilla item its
/// stacks are made of.
pub fn build(id: &str, it: &CustomItem, carrier: u16) -> Option<Uses> {
    let b = &it.behaviour;
    let base = items::item(carrier);
    let mut info = base.clone();
    let kind = match b {
        ItemBehaviour::Plain if it.enchanting.is_none() && it.traits.is_none() => return None,
        ItemBehaviour::Plain => Kind::Plain,
        ItemBehaviour::Food(f) => {
            food_info(&mut info, f);
            Kind::Food { drink: f.drink }
        }
        ItemBehaviour::Tool(t) => {
            let from = items::item(items::item_id(template(b)?)?);
            tool_info(&mut info, from, t);
            Kind::Tool(t.kind, t.tier)
        }
        ItemBehaviour::Armour(a) => {
            let from = items::item(items::item_id(template(b)?)?);
            armour_info(&mut info, from, a);
            Kind::Armour(a.piece, a.look)
        }
        ItemBehaviour::Held(h) => {
            info.max_damage = h.durability.unwrap_or(0);
            Kind::Held(Held { pose: h.pose, lasts: h.lasts, speed: h.speed })
        }
        ItemBehaviour::Shield(s) => {
            shields::info(&mut info, s);
            Kind::Shield(shields::Shield::of(s))
        }
    };
    if wears(b) {
        info.max_stack = 1;
    }
    let acts_as = template(b).and_then(items::item_id).unwrap_or(0);
    let enchants_as = match &it.enchanting {
        Some(e) => {
            info.enchantable = e.value;
            vanilla_item(&e.like).unwrap_or(0)
        }
        None if acts_as != 0 => acts_as,
        // It only wears down, as a brush does.
        None if info.max_damage > 0 => items::item_id("brush").unwrap_or(0),
        None => 0,
    };
    if let Some(l) = &it.repaired_by {
        info.repairable = Box::leak(l.join(" ").into_boxed_str());
    }
    let traits = traits::Traits::of(it.traits.as_ref(), &mut info);
    let info: &'static ItemInfo = Box::leak(Box::new(info));
    let (own_look, shades) = match b {
        ItemBehaviour::Armour(a) => (a.worn.is_some().then(|| id.to_string()), a.shades),
        _ => (None, true),
    };
    let (glides, wings, only_wings) = match b {
        ItemBehaviour::Armour(a) => {
            (a.glides, (a.glides || a.wings.is_some()).then(|| id.to_string()), a.worn.as_ref().is_some_and(|w| w.texture.is_empty()))
        }
        _ => (false, None, false),
    };
    let view = match b {
        ItemBehaviour::Armour(a) => a.view.is_some().then(|| super::helmet_view::java_name(id)),
        _ => None,
    };
    let swing = match b {
        ItemBehaviour::Tool(t) => t.swing.as_ref().map(motion),
        _ => None,
    };
    Some(Uses { kind, swing, info, java: OnceLock::new(), own_look, view, shades, glides, wings, only_wings, acts_as, enchants_as, traits })
}

/// The same for the item of a plugin's block, which does nothing but place it.
pub fn build_of_block(t: &ItemTraits, carrier: u16) -> Uses {
    let mut info = items::item(carrier).clone();
    let traits = traits::Traits::of(Some(t), &mut info);
    let info = Box::leak(Box::new(info));
    Uses { kind: Kind::Plain, swing: None, info, java: OnceLock::new(), own_look: None, view: None, shades: true, glides: false, wings: None, only_wings: false, acts_as: 0, enchants_as: 0, traits }
}

impl Uses {
    /// The components a Java client needs to know about it: (component id, encoded value). Made
    /// when the first is sent: some name things of registries that data packs add to, and those
    /// are read after the plugins.
    pub fn java(&self) -> &[(u16, Vec<u8>)] {
        self.java.get_or_init(|| {
            let own_look = self.own_look.as_deref().or(self.wings.as_deref());
            let mut out = java_components(self.kind, self.info, own_look, self.view.as_deref(), self.swing);
            if self.glides {
                out.extend(coded("glider", &Tag::Compound(Compound::new())).map(|b| (component("glider"), b)));
            }
            out.extend(self.traits.java(self.info).into_iter().filter_map(|(name, v)| Some((component(name), coded(name, &v)?))));
            out
        })
    }
}

fn food_info(info: &mut ItemInfo, f: &FoodSpec) {
    info.food = Some(Food { nutrition: f.nutrition, saturation: f.saturation, always: f.always_edible });
    info.consume_ticks = f.eat_ticks;
    info.use_anim = if f.drink { 2 } else { 1 };
    info.on_consume = if f.effects.is_empty() { "" } else { Box::leak(effects_json(f).into_boxed_str()) };
    info.remainder = "";
}

/// A food's effects as vanilla's `on_consume_effects` JSON: one `apply_effects` per
/// effect, since each has a chance of its own.
fn effects_json(f: &FoodSpec) -> String {
    let list: Vec<serde_json::Value> = f
        .effects
        .iter()
        .map(|(e, chance)| {
            serde_json::json!({
                "type": "minecraft:apply_effects",
                "effects": [{ "id": e.id, "amplifier": e.amplifier, "duration": e.duration, "show_particles": e.particles }],
                "probability": chance,
            })
        })
        .collect();
    serde_json::Value::Array(list).to_string()
}

fn tool_info(info: &mut ItemInfo, from: &ItemInfo, t: &ToolSpec) {
    info.max_damage = t.durability.unwrap_or(from.max_damage);
    info.repairable = from.repairable;
    info.tool = from.tool;
    info.weapon_damage = from.weapon_damage;
    info.enchantable = from.enchantable;
    info.fire_resistant = from.fire_resistant;
    // The player's own base is 1 damage and 4 hits a second; items add to it.
    info.attack_damage = t.attack_damage.map_or(from.attack_damage, |d| d - 1.0);
    info.attack_speed = t.attack_speed.map_or(from.attack_speed, |s| s - 4.0);
}

fn armour_info(info: &mut ItemInfo, from: &ItemInfo, a: &ArmourSpec) {
    info.max_damage = a.durability.unwrap_or(from.max_damage);
    info.repairable = from.repairable;
    info.armor = a.protection.map_or(from.armor, f32::from);
    info.toughness = a.toughness.unwrap_or(from.toughness);
    info.knockback_resistance = a.knockback_resistance.unwrap_or(from.knockback_resistance);
    info.equip_slot = from.equip_slot;
    info.enchantable = from.enchantable;
    info.fire_resistant = from.fire_resistant;
}

// ---------- Java ----------

pub(super) fn component(name: &str) -> u16 {
    crate::game::item::component_id(name).unwrap_or(0)
}

/// A sound event by name, written in full (`Optional<Holder<SoundEvent>>`, present and
/// direct), so no registry id is needed.
fn put_sound(b: &mut Vec<u8>, name: &str) {
    b.bool(true);
    b.var(0);
    b.str(name);
    b.bool(false); // no fixed range
}

/// A block tag as a `HolderSet<Block>`.
fn put_tag(b: &mut Vec<u8>, tag: &str) {
    b.var(0);
    b.str(tag);
}

fn put_opt_f32(b: &mut Vec<u8>, v: Option<f32>) {
    b.bool(v.is_some());
    if let Some(v) = v {
        b.f32_be(v);
    }
}

fn put_opt_bool(b: &mut Vec<u8>, v: Option<bool>) {
    b.bool(v.is_some());
    if let Some(v) = v {
        b.bool(v);
    }
}

/// One `attribute_modifiers` entry: attribute, modifier id, amount, `add_value`, slot
/// group, default display.
fn put_modifier(b: &mut Vec<u8>, attr: u8, id: &str, amount: f64, group: i32) {
    b.var(attr as i32);
    b.str(id);
    b.f64_be(amount);
    b.var(0);
    b.var(group);
    b.var(0);
}

/// `EquipmentSlotGroup` ids on the wire.
const GROUP_MAINHAND: i32 = 1;
const GROUP_FEET: i32 = 4;

/// `own_look`: the equipment asset of armour with a worn look of its own, `view`: the picture its
/// wearer looks through.
fn java_components(
    kind: Kind,
    info: &ItemInfo,
    own_look: Option<&str>,
    view: Option<&str>,
    swing: Option<(u8, u8)>,
) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    if info.enchantable > 0 {
        out.push((component("enchantable"), var_body(info.enchantable as i32)));
    }
    if let Some(b) = java_repairable(info.repairable) {
        out.push((component("repairable"), b));
    }
    if let Some((kind, ticks)) = swing {
        let mut c = Compound::new();
        c.insert(
            "type",
            Tag::String(["none", "whack", "stab"][kind as usize].into()),
        );
        c.insert("duration", Tag::Int(ticks as i32));
        out.extend(
            coded("attack_animation", &Tag::Compound(c))
                .map(|b| (component("attack_animation"), b)),
        );
    }
    match kind {
        Kind::Plain => {}
        Kind::Food { drink } => {
            let f = info.food.as_ref().expect("food has food");
            let mut b = Vec::new();
            b.var(f.nutrition as i32);
            b.f32_be(f.saturation);
            b.bool(f.always);
            out.push((component("food"), b));
            let mut b = Vec::new();
            b.f32_be(info.consume_ticks as f32 / 20.0);
            b.var(if drink { 2 } else { 1 }); // ItemUseAnimation: eat, drink
            put_sound(&mut b, if drink { "minecraft:entity.generic.drink" } else { "minecraft:entity.generic.eat" });
            b.bool(!drink); // crumbs
            b.var(0); // the effects happen on the server
            out.push((component("consumable"), b));
        }
        Kind::Tool(k, tier) => {
            out.push((component("max_damage"), var_body(info.max_damage as i32)));
            out.push((component("tool"), tool_body(k, tier, info)));
            let mut b = Vec::new();
            b.var(info.weapon_damage as i32);
            b.f32_be(if k == ToolKind::Axe { 5.0 } else { 0.0 }); // axes disable shields
            out.push((component("weapon"), b));
            let mut b = Vec::new();
            b.var(2);
            put_modifier(&mut b, attribute::ATTACK_DAMAGE, "minecraft:base_attack_damage", info.attack_damage as f64, GROUP_MAINHAND);
            put_modifier(&mut b, attribute::ATTACK_SPEED, "minecraft:base_attack_speed", info.attack_speed as f64, GROUP_MAINHAND);
            out.push((component("attribute_modifiers"), b));
            if let Some(b) = transformer(k).and_then(|t| coded("block_transformer", &Tag::String(format!("minecraft:{t}")))) {
                out.push((component("block_transformer"), b));
            }
        }
        Kind::Armour(piece, look) => {
            out.push((component("max_damage"), var_body(info.max_damage as i32)));
            let (wire_slot, group) = match piece {
                ArmourPiece::Boots => (1, GROUP_FEET),
                ArmourPiece::Leggings => (2, GROUP_FEET + 1),
                ArmourPiece::Chestplate => (3, GROUP_FEET + 2),
                ArmourPiece::Helmet => (4, GROUP_FEET + 3),
            };
            let id = format!("minecraft:armor.{}", piece_name(piece));
            let mut b = Vec::new();
            let kb = info.knockback_resistance > 0.0;
            b.var(2 + kb as i32);
            put_modifier(&mut b, attribute::ARMOR, &id, info.armor as f64, group);
            put_modifier(&mut b, attribute::ARMOR_TOUGHNESS, &id, info.toughness as f64, group);
            if kb {
                put_modifier(&mut b, attribute::KNOCKBACK_RESISTANCE, &id, info.knockback_resistance as f64, group);
            }
            out.push((component("attribute_modifiers"), b));
            let (asset, sound) = armour_asset(look);
            let mut b = Vec::new();
            b.var(wire_slot);
            put_sound(&mut b, sound);
            b.bool(true);
            b.str(own_look.unwrap_or(asset));
            b.bool(view.is_some()); // camera overlay
            if let Some(v) = view {
                b.str(v);
            }
            b.bool(false); // allowed entities: any
            b.bool(true); // dispensable
            b.bool(true); // swappable
            b.bool(true); // damage on hurt
            b.bool(false); // equip on interact
            b.bool(false); // can be sheared
            put_sound(&mut b, "minecraft:item.shears.snip");
            out.push((component("equippable"), b));
        }
        Kind::Held(h) => {
            if info.max_damage > 0 {
                out.push((component("max_damage"), var_body(info.max_damage as i32)));
            }
            let mut b = Vec::new();
            b.f32_be(h.lasts.unwrap_or(MAX_HELD) as f32 / 20.0);
            b.var(java_pose(h.pose));
            put_sound(&mut b, "minecraft:intentionally_empty");
            b.bool(false); // no crumbs
            b.var(0);
            out.push((component("consumable"), b));
            let mut b = Vec::new();
            b.bool(h.speed >= 1.0); // may sprint
            b.bool(true); // sculk hears it
            b.f32_be(h.speed);
            out.push((component("use_effects"), b));
        }
        Kind::Shield(s) => {
            out.push((component("max_damage"), var_body(info.max_damage as i32)));
            out.extend(s.java().into_iter().filter_map(|(name, v)| Some((component(name), coded(name, &v)?))));
        }
    }
    out
}

/// A component as Flint's own codec writes it.
pub(super) fn coded(name: &str, v: &Tag) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    crate::game::item::encode_component(name, v, &mut b).then_some(b)
}

/// What a tool does to the blocks it is used on (`block_transformer`): an axe strips and
/// scrapes, a shovel makes paths, a hoe tills.
fn transformer(k: ToolKind) -> Option<&'static str> {
    matches!(k, ToolKind::Axe | ToolKind::Shovel | ToolKind::Hoe).then(|| kind_name(k))
}

/// The vanilla items among those an item is repaired with, of the items and tags it names.
fn materials(repairable: &str) -> impl Iterator<Item = u16> + '_ {
    repairable.split(' ').filter(|x| !x.is_empty()).flat_map(|x| match x.strip_prefix('#') {
        Some(t) => {
            let tag = items::tags().item(t);
            (1..items::ITEMS.len() as u16).filter(|&i| tag.is_some_and(|t| t.contains(i))).collect()
        }
        None => vanilla_item(x).into_iter().collect::<Vec<u16>>(),
    })
}

/// `repairable`, by which a Java client works out what an anvil makes of two items, before the
/// server says so: a tag, or vanilla's items of a list. (Plugins' own are left out: they are one
/// item to it, and which of them it is only the server can say.)
fn java_repairable(repairable: &str) -> Option<Vec<u8>> {
    let set = if repairable.starts_with('#') && !repairable.contains(' ') {
        Tag::String(repairable.into())
    } else {
        let list: Vec<Tag> = materials(repairable).map(|i| Tag::String(format!("minecraft:{}", items::item(i).name))).collect();
        if list.is_empty() {
            return None;
        }
        Tag::List(8, list)
    };
    let mut c = Compound::new();
    c.insert("items", set);
    coded("repairable", &Tag::Compound(c))
}

/// `ItemUseAnimation` ids.
fn java_pose(p: HeldPose) -> i32 {
    match p {
        HeldPose::Still => 0,
        HeldPose::Block => 3,
        HeldPose::Bow => 4,
        HeldPose::Spear => 5, // "trident"
        HeldPose::Crossbow => 6,
        HeldPose::Brush => 9,
    }
}

/// The `use_cooldown` every plugin item carries: a cooldown group of its own, or the client
/// would grey every plugin item out at once (they are one item to it). The time is what the
/// client counts by itself when it uses the item up, which none of them does.
pub fn java_cooldown(id: &str) -> (u16, Vec<u8>) {
    let mut b = Vec::new();
    b.f32_be(0.05);
    b.bool(true);
    b.str(id);
    (component("use_cooldown"), b)
}

fn var_body(v: i32) -> Vec<u8> {
    let mut b = Vec::new();
    b.var(v);
    b
}

/// Which piece of armour a plugin's item is, and the equipment asset that is its look.
pub fn worn_as(stack: &crate::game::ItemStack) -> Option<(ArmourPiece, String)> {
    let uses = super::content::get()?.of(stack)?.uses.as_ref()?;
    let Kind::Armour(piece, look) = uses.kind else { return None };
    Some((piece, uses.own_look.clone().unwrap_or_else(|| armour_asset(look).0.to_string())))
}

/// The equipment asset (worn look) and equip sound of an armour look.
pub fn armour_asset(l: ArmourLook) -> (&'static str, &'static str) {
    match l {
        ArmourLook::Leather => ("minecraft:leather", "minecraft:item.armor.equip_leather"),
        ArmourLook::Chainmail => ("minecraft:chainmail", "minecraft:item.armor.equip_chain"),
        ArmourLook::Copper => ("minecraft:copper", "minecraft:item.armor.equip_copper"),
        ArmourLook::Iron => ("minecraft:iron", "minecraft:item.armor.equip_iron"),
        ArmourLook::Gold => ("minecraft:gold", "minecraft:item.armor.equip_gold"),
        ArmourLook::Diamond => ("minecraft:diamond", "minecraft:item.armor.equip_diamond"),
        ArmourLook::Netherite => ("minecraft:netherite", "minecraft:item.armor.equip_netherite"),
    }
}

/// The `tool` component of vanilla's tool of this kind and tier, with the speeds the
/// server digs with.
fn tool_body(k: ToolKind, tier: ToolTier, info: &ItemInfo) -> Vec<u8> {
    let t = info.tool.expect("a tool has a tool");
    let mut b = Vec::new();
    if k == ToolKind::Sword {
        let reg = crate::data::blocks::registry();
        let cobweb = reg.block("cobweb").map_or(0, |d| reg.network_id(reg.block_index(d.default)));
        b.var(3);
        b.var(2); // a list of one block
        b.var(cobweb as i32);
        put_opt_f32(&mut b, Some(15.0));
        put_opt_bool(&mut b, Some(true));
        put_tag(&mut b, "minecraft:sword_instantly_mines");
        put_opt_f32(&mut b, Some(f32::MAX));
        put_opt_bool(&mut b, None);
        put_tag(&mut b, "minecraft:sword_efficient");
        put_opt_f32(&mut b, Some(1.5));
        put_opt_bool(&mut b, None);
        b.f32_be(t.default_speed);
        b.var(t.damage_per_block as i32);
        b.bool(false); // breaks no block in creative mode
        return b;
    }
    let speed = t.rules.iter().find(|r| r.speed >= 0.0).map_or(1.0, |r| r.speed);
    b.var(2);
    put_tag(&mut b, incorrect_tag(tier));
    put_opt_f32(&mut b, None);
    put_opt_bool(&mut b, Some(false));
    put_tag(&mut b, &format!("minecraft:mineable/{}", kind_name(k)));
    put_opt_f32(&mut b, Some(speed));
    put_opt_bool(&mut b, Some(true));
    b.f32_be(t.default_speed);
    b.var(t.damage_per_block as i32);
    b.bool(true);
    b
}

// ---------- the game's own with another look ----------

/// Those of the game's own items that Bedrock's game only knows as themselves: what they do is done there, by the item's name.
pub fn is_the_games_alone(name: &str) -> bool {
    const ENDS: [&str; 3] = ["bundle", "_spear", "_map"];
    const NAMES: [&str; 8] = ["shield", "crossbow", "trident", "spyglass", "elytra", "brush", "written_book", "writable_book"];
    NAMES.contains(&name) || ENDS.iter().any(|end| name.ends_with(end))
}

fn kind_of(name: &str) -> Kind {
    use ArmourLook as L;
    use ToolTier as T;
    const TIERS: [ToolTier; 7] = [T::Wood, T::Stone, T::Copper, T::Iron, T::Gold, T::Diamond, T::Netherite];
    const KINDS: [ToolKind; 5] = [ToolKind::Pickaxe, ToolKind::Axe, ToolKind::Shovel, ToolKind::Hoe, ToolKind::Sword];
    const LOOKS: [ArmourLook; 7] = [L::Leather, L::Chainmail, L::Copper, L::Iron, L::Gold, L::Diamond, L::Netherite];
    if name == "bow" {
        return Kind::Held(Held { pose: HeldPose::Bow, lasts: None, speed: 0.2 });
    }
    let Some((of, what)) = name.rsplit_once('_') else { return Kind::Plain };
    let tool = || Some(Kind::Tool(*KINDS.iter().find(|k| kind_name(**k) == what)?, *TIERS.iter().find(|t| tier_prefix(**t) == of)?));
    let armour = || Some(Kind::Armour(*PIECES.iter().find(|p| piece_name(**p) == what)?, *LOOKS.iter().find(|l| look_prefix(**l) == of)?));
    tool().or_else(armour).unwrap_or(Kind::Plain)
}

const PIECES: [ArmourPiece; 4] = [ArmourPiece::Helmet, ArmourPiece::Chestplate, ArmourPiece::Leggings, ArmourPiece::Boots];

/// Whether one of the game's own is nothing that Bedrock's game would have to know of when it is another item to it.
pub fn does_nothing(name: &str) -> bool {
    !is_the_games_alone(name) && kind_of(name) == Kind::Plain
}

/// The armour that is worn in a slot.
pub fn piece_of(slot: u8) -> Option<ArmourPiece> {
    PIECES.into_iter().find(|p| equip_slot_of(*p) == slot)
}

/// What Bedrock's players are told that one of the game's own items does whose look a pack changes (`plugin::item_looks`),
/// since it is an item of its own to them. None for one that they only know as itself.
pub(super) fn of_the_games(w: &Ways) -> Option<Uses> {
    let base = items::item(w.base);
    // (Elytra that look otherwise still glide: `bedrock::item::wings`.)
    if is_the_games_alone(base.name) && base.name != "elytra" {
        return None;
    }
    let mut info = ItemInfo { max_stack: w.most, max_damage: w.wear, equip_slot: w.worn, food: None, consume_ticks: 0, ..base.clone() };
    let kind = match (kind_of(base.name), &w.food) {
        (Kind::Armour(piece, _), _) if equip_slot_of(piece) != w.worn => Kind::Plain,
        // (The game slows them down as those who eat.)
        (Kind::Plain, Some(f)) if let Some(pose) = f.held() => Kind::Held(Held { pose, lasts: Some(u32::from(f.ticks)), speed: 0.2 }),
        (Kind::Plain, Some(f)) => {
            info.food = Some(Food { nutrition: f.nutrition, saturation: f32::from_bits(f.saturation), always: f.always });
            info.consume_ticks = f.ticks;
            Kind::Food { drink: f.drink }
        }
        (kind, _) => kind,
    };
    let enchants_as = if base.enchantable > 0 || w.wear > 0 { w.base } else { 0 };
    let info: &'static ItemInfo = Box::leak(Box::new(info));
    Some(Uses { kind, info, swing: None, java: OnceLock::new(), own_look: None, view: None, shades: true, glides: false, wings: None, only_wings: false, acts_as: 0, enchants_as, traits: traits::Traits::default() })
}

// ---------- Bedrock ----------

/// The item registry components and item properties that make a Bedrock client treat
/// the item as this food, tool or armour piece.
pub fn bedrock(id: &str, u: &Uses, comps: &mut Compound, props: &mut Compound, tags: &mut Vec<String>) {
    let flag = |v: bool| Tag::Byte(v as i8);
    let value = |v: Tag| {
        let mut c = Compound::new();
        c.insert("value", v);
        Tag::Compound(c)
    };
    let info = u.info;
    if u.enchants_as != 0 {
        enchantable(comps, props, bedrock_slot(items::item(u.enchants_as).name), info.enchantable);
    }
    if info.max_damage > 0 {
        durability(comps, info.max_damage);
        comps.insert("minecraft:repairable", bedrock_repairable(id, info.repairable));
    }
    match u.kind {
        Kind::Plain => {}
        Kind::Food { drink } => {
            let f = info.food.as_ref().expect("food has food");
            let mut food = Compound::new();
            food.insert("can_always_eat", flag(f.always));
            food.insert("nutrition", Tag::Int(f.nutrition as i32));
            // Bedrock's saturation is a factor of the nutrition (saturation = nutrition x factor x 2).
            let factor = if f.nutrition == 0 { 0.0 } else { f.saturation / (2.0 * f.nutrition as f32) };
            food.insert("saturation_modifier", Tag::Float(factor));
            food.insert("using_converts_to", Tag::Compound(Compound::new()));
            comps.insert("minecraft:food", Tag::Compound(food));
            comps.insert("minecraft:use_animation", value(Tag::String(if drink { "drink" } else { "eat" }.into())));
            let mut using = Compound::new();
            using.insert("emit_vibrations", flag(true));
            using.insert("movement_modifier", Tag::Float(0.35));
            using.insert("start_using", Tag::String("always".into()));
            using.insert("use_duration", Tag::Float(info.consume_ticks as f32 / 20.0));
            comps.insert("minecraft:use_modifiers", Tag::Compound(using));
            props.insert("use_animation", Tag::Int(if drink { 2 } else { 1 }));
            props.insert("use_duration", Tag::Int(info.consume_ticks as i32));
            tags.push("minecraft:is_food".into());
        }
        Kind::Tool(k, tier) => {
            // (A short, as in Mojang's own spears.)
            let damage = (info.attack_damage + 1.0).round().max(0.0) as i16;
            comps.insert("minecraft:damage", value(Tag::Short(damage)));
            props.insert("damage", Tag::Int(damage as i32));
            comps.insert("minecraft:hand_equipped", value(flag(true)));
            props.insert("hand_equipped", flag(true));
            let speed = info.tool.and_then(|t| t.rules.iter().find(|r| r.speed >= 0.0)).map_or(1.0, |r| r.speed);
            let mut digger = Compound::new();
            let block = |tags: &str, speed: i32| {
                let mut block = Compound::new();
                block.insert("name", Tag::String(String::new()));
                block.insert("states", Tag::Compound(Compound::new()));
                block.insert("tags", Tag::String(tags.into()));
                let mut c = Compound::new();
                c.insert("block", Tag::Compound(block));
                c.insert("speed", Tag::Int(speed));
                Tag::Compound(c)
            };
            let speeds = if k == ToolKind::Sword {
                vec![block("query.any_tag('minecraft:is_sword_item_destructible')", 15)]
            } else {
                vec![block(&format!("query.any_tag('minecraft:is_{}_item_destructible')", kind_name(k)), speed.round() as i32)]
            };
            digger.insert("destroy_speeds", Tag::List(10, speeds));
            digger.insert("use_efficiency", flag(true));
            comps.insert("minecraft:digger", Tag::Compound(digger));
            if k == ToolKind::Sword {
                props.insert("can_destroy_in_creative", flag(false));
            } else {
                tags.push("minecraft:digger".into());
            }
            tags.push(format!("minecraft:is_{}", kind_name(k)));
            tags.push("minecraft:is_tool".into());
            tags.push(format!("minecraft:{}_tier", tier_prefix(tier)));
        }
        Kind::Armour(piece, look) => {
            comps.insert("minecraft:wearable", wearable(piece, info.armor.round() as i32));
            tags.push("minecraft:is_armor".into());
            tags.push("minecraft:trimmable_armors".into());
            let tier = match look {
                ArmourLook::Leather => "leather",
                ArmourLook::Chainmail => "chainmail",
                l => look_prefix(l),
            };
            tags.push(format!("minecraft:{tier}_tier"));
        }
        Kind::Held(h) => {
            let ticks = h.lasts.unwrap_or(MAX_HELD);
            // The animation's name and number in Mojang's own registry.
            let (name, number) = match h.pose {
                HeldPose::Still => ("none", 0),
                HeldPose::Block => ("block", 3),
                HeldPose::Bow => ("bow", 4),
                HeldPose::Spear => ("spear", 6),
                HeldPose::Crossbow => ("crossbow", 9),
                HeldPose::Brush => ("brush", 12),
            };
            comps.insert("minecraft:use_animation", value(Tag::String(name.into())));
            let mut using = Compound::new();
            using.insert("emit_vibrations", flag(true));
            using.insert("movement_modifier", Tag::Float(h.speed));
            using.insert("start_using", Tag::String("always".into()));
            using.insert("use_duration", Tag::Float(ticks as f32 / 20.0));
            comps.insert("minecraft:use_modifiers", Tag::Compound(using));
            props.insert("use_animation", Tag::Int(number));
            props.insert("use_duration", Tag::Int(ticks as i32));
        }
        Kind::Shield(_) => {}
    }
    // (Something else that is worn: a carved pumpkin.)
    if !matches!(u.kind, Kind::Armour(..))
        && let Some(piece) = piece_of(info.equip_slot)
    {
        comps.insert("minecraft:wearable", wearable(piece, info.armor.round() as i32));
    }
    u.traits.bedrock(info, comps);
}

fn wearable(piece: ArmourPiece, protection: i32) -> Tag {
    let slot = match piece {
        ArmourPiece::Helmet => "slot.armor.head",
        ArmourPiece::Chestplate => "slot.armor.chest",
        ArmourPiece::Leggings => "slot.armor.legs",
        ArmourPiece::Boots => "slot.armor.feet",
    };
    let mut c = Compound::new();
    c.insert("hides_player_location", Tag::Byte(0));
    c.insert("protection", Tag::Int(protection));
    c.insert("slot", Tag::String(slot.into()));
    Tag::Compound(c)
}

/// The cooldown a Bedrock item has: a category of its own, for `set-item-cooldown` to name.
pub fn bedrock_cooldown(id: &str) -> Tag {
    let mut c = Compound::new();
    c.insert("category", Tag::String(id.into()));
    c.insert("duration", Tag::Float(0.05));
    c.insert("type", Tag::String("use".into()));
    Tag::Compound(c)
}

fn durability(comps: &mut Compound, max: u16) {
    let mut chance = Compound::new();
    chance.insert("max", Tag::Int(100));
    chance.insert("min", Tag::Int(100));
    let mut d = Compound::new();
    d.insert("damage_chance", Tag::Compound(chance));
    d.insert("max_durability", Tag::Int(max as i32));
    comps.insert("minecraft:durability", Tag::Compound(d));
}

/// The slot by which a Bedrock client knows which enchantments an item takes, from the vanilla
/// item whose it takes. (Asked from Mojang's server, which has none for a mace or a brush: a
/// mace gets them all, and the server says no to those that do not fit.)
fn bedrock_slot(like: &str) -> &'static str {
    const BY_END: [(&str, &str); 11] = [
        ("_sword", "sword"),
        ("_pickaxe", "pickaxe"),
        ("_axe", "axe"),
        ("_shovel", "shovel"),
        ("_hoe", "hoe"),
        ("_spear", "melee_spear"),
        ("_helmet", "armor_head"),
        ("_chestplate", "armor_torso"),
        ("_leggings", "armor_legs"),
        ("_boots", "armor_feet"),
        ("_on_a_stick", "carrot_stick"),
    ];
    match like {
        "bow" => "bow",
        "crossbow" => "crossbow",
        "trident" => "spear",
        "fishing_rod" => "fishing_rod",
        "shears" => "shears",
        "flint_and_steel" => "flintsteel",
        "shield" => "shield",
        "elytra" => "elytra",
        // Unbreaking, Mending and the curse, like those.
        "brush" => "carrot_stick",
        _ => BY_END.iter().find(|(end, _)| like.ends_with(end)).map_or("all", |(_, slot)| slot),
    }
}

/// `minecraft:repairable`, as Mojang's server writes it for the spears: another one of the item
/// gives what is left of it, a material a quarter.
fn bedrock_repairable(id: &str, repairable: &str) -> Tag {
    let entry = |names: Vec<String>, amount: &str| {
        let names = names.into_iter().map(|n| {
            let mut c = Compound::new();
            c.insert("name", Tag::String(n));
            Tag::Compound(c)
        });
        let mut c = Compound::new();
        c.insert("items", Tag::List(10, names.collect()));
        c.insert("repair_amount", Tag::String(amount.into()));
        Tag::Compound(c)
    };
    let mut list = vec![entry(vec![id.to_string()], "context.other->query.remaining_durability")];
    let own = repairable.split(' ').filter(|x| !x.is_empty() && !x.starts_with('#') && !x.starts_with("minecraft:")).map(str::to_string);
    let mut names: Vec<String> = materials(repairable).filter_map(|i| crate::bedrock::item_name(i)).map(str::to_string).chain(own).collect();
    names.sort();
    names.dedup();
    if !names.is_empty() {
        list.push(entry(names, "query.max_durability * 0.25"));
    }
    let mut c = Compound::new();
    c.insert("repair_items", Tag::List(10, list));
    Tag::Compound(c)
}

fn enchantable(comps: &mut Compound, props: &mut Compound, slot: &str, value: u8) {
    let mut e = Compound::new();
    e.insert("slot", Tag::String(slot.into()));
    e.insert("value", Tag::Byte(value as i8));
    comps.insert("minecraft:enchantable", Tag::Compound(e));
    props.insert("enchantable_slot", Tag::String(slot.into()));
    props.insert("enchantable_value", Tag::Int(value as i32));
}

/// The picture of the vanilla armour a piece looks like, in Bedrock's own pack.
pub fn bedrock_picture(piece: ArmourPiece, look: ArmourLook) -> String {
    let name = match look {
        ArmourLook::Leather => "leather",
        ArmourLook::Chainmail => "chain",
        ArmourLook::Copper => "copper",
        ArmourLook::Iron => "iron",
        ArmourLook::Gold => "gold",
        ArmourLook::Diamond => "diamond",
        ArmourLook::Netherite => "netherite",
    };
    format!("textures/models/armor/{name}_{}", if matches!(piece, ArmourPiece::Leggings) { 2 } else { 1 })
}

/// Whether a stack on an undead mob's head keeps the sun off it: anything but a plugin
/// item that says it does not (a mask).
pub fn shades(s: &crate::game::ItemStack) -> bool {
    !super::content::get().and_then(|c| c.of(s)).and_then(|it| it.uses.as_ref()).is_some_and(|u| !u.shades)
}

/// Whether a stack is something of a plugin's that lets its wearer glide.
pub fn glides(s: &crate::game::ItemStack) -> bool {
    super::content::get().and_then(|c| c.of(s)).and_then(|it| it.uses.as_ref()).is_some_and(|u| u.glides)
}

/// Whether a stack is a plugin weapon, which breaks no block in creative mode (vanilla's
/// `can_destroy_blocks_in_creative`).
pub fn spares_blocks_in_creative(s: &crate::game::ItemStack) -> bool {
    super::content::get().and_then(|c| c.of(s)).and_then(|it| it.uses.as_ref()).is_some_and(|u| matches!(u.kind, Kind::Tool(ToolKind::Sword, _)))
}

/// Flint's equipment slot of an armour piece.
fn equip_slot_of(p: ArmourPiece) -> u8 {
    use crate::data::items::slot;
    match p {
        ArmourPiece::Helmet => slot::HEAD,
        ArmourPiece::Chestplate => slot::CHEST,
        ArmourPiece::Leggings => slot::LEGS,
        ArmourPiece::Boots => slot::FEET,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{Effect, Enchanting};

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn java(u: &Uses, name: &str) -> String {
        hex(&u.java().iter().find(|(id, _)| *id == component(name)).unwrap().1)
    }

    fn custom(b: &ItemBehaviour) -> CustomItem {
        CustomItem {
            name: "thing".into(),
            display_name: "Thing".into(),
            texture: Vec::new(),
            max_stack: 64,
            handheld: false,
            glint: false,
            behaviour: b.clone(),
            repaired_by: None,
            enchanting: None,
            in_hand: None,
            traits: None,
            song: None,
        }
    }

    fn made(id: &str, b: &ItemBehaviour, carrier: u16) -> Option<Uses> {
        build(id, &custom(b), carrier)
    }

    /// The bytes vanilla's own codecs write for the same components (dumped from the 26.4.1
    /// server with `tools/validator/CompDump.java`), where Flint writes the same thing.
    #[test]
    fn plugin_items_carry_vanilla_components() {
        let carrier = items::item_id("recovery_compass").unwrap();
        let pick = made(
            "gems:thing",
            &ItemBehaviour::Tool(ToolSpec { kind: ToolKind::Pickaxe, tier: ToolTier::Iron, durability: None, attack_damage: None, attack_speed: None, swing: None }),
            carrier,
        )
        .unwrap();
        let iron = items::item(items::item_id("iron_pickaxe").unwrap());
        assert_eq!((pick.info.max_damage, pick.info.attack_damage, pick.info.attack_speed), (iron.max_damage, iron.attack_damage, iron.attack_speed));
        assert_eq!((pick.info.name, pick.info.max_stack), ("recovery_compass", 1));
        assert!(std::ptr::eq(pick.info.tool.unwrap(), iron.tool.unwrap()));
        assert_eq!(java(&pick, "max_damage"), "fa01");
        assert_eq!(java(&pick, "enchantable"), "0e");
        assert_eq!(java(&pick, "weapon"), "0200000000");
        assert_eq!(
            java(&pick, "tool"),
            "0200216d696e6563726166743a696e636f72726563745f666f725f69726f6e5f746f6f6c000100001a6d696e6563726166743a6d696e6561626c652f7069636b6178650140c0000001013f8000000101"
        );
        assert_eq!(
            java(&pick, "attribute_modifiers"),
            "02031c6d696e6563726166743a626173655f61747461636b5f64616d6167654008000000000000000100051b6d696e6563726166743a626173655f61747461636b5f7370656564c006666660000000000100"
        );
        let sword = made(
            "gems:thing",
            &ItemBehaviour::Tool(ToolSpec {
                kind: ToolKind::Sword,
                tier: ToolTier::Iron,
                durability: Some(9),
                attack_damage: Some(7.0),
                attack_speed: Some(2.0),
                swing: None,
            }),
            carrier,
        )
        .unwrap();
        assert_eq!((sword.info.max_damage, sword.info.attack_damage, sword.info.attack_speed), (9, 6.0, -2.0));
        assert_eq!(
            java(&sword, "tool"),
            "03028b0101417000000101001f6d696e6563726166743a73776f72645f696e7374616e746c795f6d696e6573017f7fffff0000196d696e6563726166743a73776f72645f656666696369656e74013fc00000003f8000000200"
        );
        assert_eq!(java(&sword, "weapon"), "0100000000");

        let helmet = made(
            "gems:thing",
            &ItemBehaviour::Armour(ArmourSpec {
                piece: ArmourPiece::Helmet,
                look: ArmourLook::Iron,
                protection: None,
                toughness: None,
                knockback_resistance: None,
                durability: None,
                worn: None,
                view: None,
                shades: true,
                glides: false,
                wings: None,
            }),
            carrier,
        )
        .unwrap();
        assert_eq!((helmet.info.equip_slot, helmet.info.armor, helmet.info.max_damage), (equip_slot_of(ArmourPiece::Helmet), 2.0, 165));
        assert_eq!(
            java(&helmet, "attribute_modifiers"),
            "0201166d696e6563726166743a61726d6f722e68656c6d6574400000000000000000070002166d696e6563726166743a61726d6f722e68656c6d65740000000000000000000700"
        );
        assert_eq!(java(&helmet, "enchantable"), "09");
        let boots = made(
            "gems:thing",
            &ItemBehaviour::Armour(ArmourSpec {
                piece: ArmourPiece::Boots,
                look: ArmourLook::Netherite,
                protection: None,
                toughness: None,
                knockback_resistance: None,
                durability: None,
                worn: None,
                view: None,
                shades: true,
                glides: false,
                wings: None,
            }),
            carrier,
        )
        .unwrap();
        assert_eq!(
            java(&boots, "attribute_modifiers"),
            "0301156d696e6563726166743a61726d6f722e626f6f7473400800000000000000040002156d696e6563726166743a61726d6f722e626f6f7473400800000000000000040014156d696e6563726166743a61726d6f722e626f6f74733fb99999a0000000000400"
        );
        assert!(boots.info.fire_resistant);

        let food = |drink| {
            made(
                "gems:thing",
                &ItemBehaviour::Food(FoodSpec {
                    nutrition: 5,
                    saturation: 6.0,
                    eat_ticks: 32,
                    always_edible: false,
                    drink,
                    effects: vec![(Effect { id: "minecraft:speed".into(), amplifier: 1, duration: 200, particles: true }, 0.5)],
                }),
                carrier,
            )
            .unwrap()
        };
        let bread = food(false);
        assert_eq!(java(&bread, "food"), "0540c0000000");
        // Vanilla writes the bread's sound by registry id; Flint names it.
        assert_eq!(java(&bread, "consumable"), "3fcccccd0101001c6d696e6563726166743a656e746974792e67656e657269632e656174000100");
        assert_eq!((bread.info.consume_ticks, bread.info.use_anim, bread.info.max_stack), (32, 1, 64));
        let effects = crate::game::effect::consume_from_json(bread.info.on_consume);
        assert!(matches!(&effects[..], [crate::game::effect::Consume::Apply { effects, probability }] if effects[0].amplifier == 1 && *probability == 0.5));
        assert_eq!(food(true).info.use_anim, 2);
    }

    fn held_as(pose: HeldPose) -> HeldSpec {
        HeldSpec { pose, lasts: None, speed: 0.2, stages: Vec::new(), durability: None }
    }

    /// What a held item tells clients, against Flint's own codec for the same components.
    #[test]
    fn a_held_item_is_used_like_a_bow() {
        let carrier = items::item_id("recovery_compass").unwrap();
        let coded = |name: &str, fields: &[(&str, Tag)]| {
            let mut c = Compound::new();
            fields.iter().for_each(|(k, v)| c.insert(*k, v.clone()));
            let mut b = Vec::new();
            assert!(crate::game::item::encode_component(name, &Tag::Compound(c), &mut b), "{name}");
            hex(&b)
        };
        let bow = made("gems:bow", &ItemBehaviour::Held(HeldSpec { durability: Some(384), ..held_as(HeldPose::Bow) }), carrier).unwrap();
        assert_eq!(java(&bow, "use_effects"), coded("use_effects", &[("can_sprint", Tag::Byte(0)), ("interact_vibrations", Tag::Byte(1)), ("speed_multiplier", Tag::Float(0.2))]));
        assert_eq!((java(&bow, "max_damage").as_str(), bow.info.max_damage, bow.info.max_stack), ("8003", 384, 1));
        assert_eq!((bow.info.consume_ticks, bow.info.food.is_none()), (0, true), "the server never has it eaten");
        // An hour, in a bow's pose, without a sound or crumbs. (The sound is named here.)
        let mut want = Vec::new();
        want.f32_be(3600.0);
        want.var(4);
        put_sound(&mut want, "minecraft:intentionally_empty");
        want.extend([0, 0]);
        assert_eq!(java(&bow, "consumable"), hex(&want));

        let wand = made("gems:wand", &ItemBehaviour::Held(HeldSpec { lasts: Some(50), speed: 1.0, ..held_as(HeldPose::Spear) }), carrier).unwrap();
        assert!(java(&wand, "consumable").starts_with("4020000005"), "2.5 seconds, as a trident");
        assert_eq!(java(&wand, "use_effects"), "01013f800000", "may run");
        assert!(wand.info.max_damage == 0 && !wand.java().iter().any(|(id, _)| *id == component("max_damage")));
        assert_eq!(hex(&java_cooldown("gems:wand").1), coded("use_cooldown", &[("seconds", Tag::Float(0.05)), ("cooldown_group", Tag::String("gems:wand".into()))]));

        let (mut comps, mut props, mut tags) = (Compound::new(), Compound::new(), Vec::new());
        bedrock("gems:bow", &bow, &mut comps, &mut props, &mut tags);
        assert_eq!((props.int("use_animation"), props.int("use_duration")), (Some(4), Some(72000)));
        let using = comps.compound("minecraft:use_modifiers").unwrap();
        assert_eq!((using.float("use_duration"), using.str("start_using")), (Some(3600.0), Some("always")));
        assert_eq!(comps.compound("minecraft:use_animation").unwrap().str("value"), Some("bow"));
        assert_eq!(comps.compound("minecraft:durability").unwrap().int("max_durability"), Some(384));
    }

    #[test]
    fn behaviours_are_checked() {
        let held = |f: &dyn Fn(&mut HeldSpec)| {
            let mut h = held_as(HeldPose::Bow);
            f(&mut h);
            problem(&ItemBehaviour::Held(h))
        };
        assert!(held(&|_| {}).is_none() && held(&|h| h.lasts = Some(72000)).is_none());
        assert!(held(&|h| h.lasts = Some(0)).is_some() && held(&|h| h.lasts = Some(72001)).is_some());
        assert!(held(&|h| h.speed = 1.1).is_some() && held(&|h| h.speed = f32::NAN).is_some());
        assert!(held(&|h| h.durability = Some(0)).is_some());
        assert!(held(&|h| h.stages = vec![HeldStage { after: 0, texture: b"no".to_vec() }]).unwrap().contains("PNG"));
        let tool = |d: Option<u16>, a: Option<f32>, s: Option<f32>| {
            problem(&ItemBehaviour::Tool(ToolSpec { kind: ToolKind::Axe, tier: ToolTier::Wood, durability: d, attack_damage: a, attack_speed: s, swing: None }))
        };
        assert!(tool(None, None, None).is_none());
        assert!(tool(Some(0), None, None).is_some());
        assert!(tool(None, Some(f32::NAN), None).is_some());
        assert!(tool(None, None, Some(0.0)).is_some());
        let food = |n: u8, t: u16, e: &str| {
            problem(&ItemBehaviour::Food(FoodSpec {
                nutrition: n,
                saturation: 1.0,
                eat_ticks: t,
                always_edible: false,
                drink: false,
                effects: vec![(Effect { id: e.into(), amplifier: 0, duration: 20, particles: true }, 1.0)],
            }))
        };
        assert!(food(4, 32, "minecraft:regeneration").is_none());
        assert!(food(21, 32, "minecraft:regeneration").is_some());
        assert!(food(4, 0, "minecraft:regeneration").is_some());
        assert!(food(4, 32, "minecraft:flying").is_some());
        // Every tier and look has its vanilla item.
        for tier in [ToolTier::Wood, ToolTier::Stone, ToolTier::Copper, ToolTier::Iron, ToolTier::Gold, ToolTier::Diamond, ToolTier::Netherite] {
            for kind in [ToolKind::Pickaxe, ToolKind::Axe, ToolKind::Shovel, ToolKind::Hoe, ToolKind::Sword] {
                let b = ItemBehaviour::Tool(ToolSpec { kind, tier, durability: None, attack_damage: None, attack_speed: None, swing: None });
                assert!(template(&b).is_some(), "{kind:?} {tier:?}");
            }
        }
        for look in
            [ArmourLook::Leather, ArmourLook::Chainmail, ArmourLook::Copper, ArmourLook::Iron, ArmourLook::Gold, ArmourLook::Diamond, ArmourLook::Netherite]
        {
            for piece in [ArmourPiece::Helmet, ArmourPiece::Chestplate, ArmourPiece::Leggings, ArmourPiece::Boots] {
                let b = ItemBehaviour::Armour(ArmourSpec { piece, look, protection: None, toughness: None, knockback_resistance: None, durability: None, worn: None, view: None, shades: true, glides: false, wings: None });
                assert!(template(&b).is_some(), "{piece:?} {look:?}");
            }
        }
    }

    fn tool(kind: ToolKind, tier: ToolTier) -> ItemBehaviour {
        ItemBehaviour::Tool(ToolSpec { kind, tier, durability: None, attack_damage: None, attack_speed: None, swing: None })
    }

    /// Repairing, enchanting and turning blocks: a Java client is told what vanilla's own item
    /// carries, unless the plugin says something else.
    #[test]
    fn tools_carry_what_vanillas_do() {
        let carrier = items::item_id("recovery_compass").unwrap();
        for (kind, tier, like) in [
            (ToolKind::Axe, ToolTier::Iron, "iron_axe"),
            (ToolKind::Shovel, ToolTier::Gold, "golden_shovel"),
            (ToolKind::Hoe, ToolTier::Wood, "wooden_hoe"),
            (ToolKind::Pickaxe, ToolTier::Netherite, "netherite_pickaxe"),
            (ToolKind::Sword, ToolTier::Copper, "copper_sword"),
        ] {
            let mine = made("gems:thing", &tool(kind, tier), carrier).unwrap();
            let id = items::item_id(like).unwrap();
            assert_eq!((mine.acts_as, mine.enchants_as), (id, id));
            for name in ["enchantable", "repairable", "block_transformer"] {
                let theirs = crate::game::item_defaults::get(id, name).map(|t| hex(&coded(name, &t).unwrap()));
                let have = mine.java().iter().find(|(c, _)| *c == component(name)).map(|(_, b)| hex(b));
                assert_eq!(have, theirs, "{like} {name}");
            }
        }
        // Named by the plugin: vanilla's of a list, without its own.
        let by = |l: &[&str]| {
            let it = CustomItem { repaired_by: Some(l.iter().map(|s| s.to_string()).collect()), ..custom(&tool(ToolKind::Axe, ToolTier::Iron)) };
            build("gems:thing", &it, carrier).unwrap()
        };
        let want = |set: Tag| {
            let mut c = Compound::new();
            c.insert("items", set);
            hex(&coded("repairable", &Tag::Compound(c)).unwrap())
        };
        assert_eq!(java(&by(&["minecraft:stick", "gems:ruby"]), "repairable"), want(Tag::List(8, vec![Tag::String("minecraft:stick".into())])));
        assert_eq!(java(&by(&["#minecraft:planks"]), "repairable"), want(Tag::String("#minecraft:planks".into())));
        for l in [&["gems:ruby"][..], &[]] {
            assert!(!by(l).java().iter().any(|(c, _)| *c == component("repairable")));
        }
    }

    /// The same for Bedrock clients, laid out as Mojang's server does it for its spears and for
    /// items of add-ons.
    #[test]
    fn bedrock_is_told_what_repairs_an_item() {
        let carrier = items::item_id("recovery_compass").unwrap();
        let told = |it: &CustomItem| {
            let (mut comps, mut props, mut tags) = (Compound::new(), Compound::new(), Vec::new());
            bedrock("gems:thing", &build("gems:thing", it, carrier).unwrap(), &mut comps, &mut props, &mut tags);
            (comps, props)
        };
        let repairs = |comps: &Compound| -> Vec<(Vec<String>, String)> {
            let Some(Tag::List(_, l)) = comps.compound("minecraft:repairable").and_then(|c| c.get("repair_items")) else { return Vec::new() };
            l.iter()
                .filter_map(|e| e.as_compound())
                .map(|e| {
                    let Some(Tag::List(_, names)) = e.get("items") else { panic!("no items") };
                    let names = names.iter().filter_map(|n| n.as_compound()?.str("name")).map(str::to_string).collect();
                    (names, e.str("repair_amount").unwrap().to_string())
                })
                .collect()
        };
        let another = (vec!["gems:thing".to_string()], "context.other->query.remaining_durability".to_string());
        let (comps, props) = told(&custom(&tool(ToolKind::Axe, ToolTier::Iron)));
        assert_eq!(repairs(&comps), [another.clone(), (vec!["minecraft:iron_ingot".into()], "query.max_durability * 0.25".into())]);
        assert_eq!((props.str("enchantable_slot"), props.int("enchantable_value")), (Some("axe"), Some(14)));
        let named = CustomItem { repaired_by: Some(vec!["minecraft:stick".into(), "gems:ruby".into()]), ..custom(&tool(ToolKind::Axe, ToolTier::Iron)) };
        assert_eq!(repairs(&told(&named).0)[1].0, ["gems:ruby", "minecraft:stick"]);
        // What wears down can always be put together; what does not says nothing.
        let wand = custom(&ItemBehaviour::Held(HeldSpec { durability: Some(9), ..held_as(HeldPose::Bow) }));
        let (comps, props) = told(&wand);
        assert_eq!((repairs(&comps), props.str("enchantable_slot")), (vec![another], Some("carrot_stick")));
        let charm = CustomItem { enchanting: Some(Enchanting { like: "minecraft:bow".into(), value: 3 }), ..custom(&ItemBehaviour::Plain) };
        let (comps, props) = told(&charm);
        assert_eq!((comps.get("minecraft:repairable"), props.str("enchantable_slot"), props.int("enchantable_value")), (None, Some("bow"), Some(3)));
        assert!(build("gems:thing", &custom(&ItemBehaviour::Plain), carrier).is_none());
    }

    #[test]
    fn repairs_and_enchantments_are_checked() {
        let axe = custom(&tool(ToolKind::Axe, ToolTier::Iron));
        let by = |l: &[&str]| care_problem(&CustomItem { repaired_by: Some(l.iter().map(|s| s.to_string()).collect()), ..axe.clone() });
        assert!(care_problem(&axe).is_none() && by(&[]).is_none() && by(&["minecraft:stick", "gems:ruby", "#minecraft:planks", "#my.pack:gems/red"]).is_none());
        for bad in ["stick", "minecraft:no_such_thing", "minecraft:air", "gems:Ruby", "", "#", "#planks", "a b:c", "gems:two words"] {
            assert!(by(&[bad]).is_some_and(|w| w.contains(bad)), "{bad:?}");
        }
        assert!(by(&["minecraft:stick"; 33]).is_some());
        let plain = custom(&ItemBehaviour::Plain);
        assert!(care_problem(&CustomItem { repaired_by: Some(vec!["minecraft:stick".into()]), ..plain.clone() }).unwrap().contains("wear"));
        let like = |id: &str| care_problem(&CustomItem { enchanting: Some(Enchanting { like: id.into(), value: 1 }), ..plain.clone() });
        assert!(like("minecraft:bow").is_none() && like("bow").is_some() && like("gems:bow").is_some());
    }
}
