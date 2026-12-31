//! Java network form of the item components that have a fixed layout: foods, tools,
//! fireworks, player heads, shulker box contents, mob variants and so on.
//!
//! Components keep vanilla's save format in the stack. Each layout here says how the saved
//! value becomes the bytes of the component's `STREAM_CODEC` in vanilla 26.4.1 and back, so
//! one table serves both directions.

use super::ItemStack;
use crate::data::{self, items};
use crate::java::older::{self, Tables};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

pub(crate) mod earlier;

/// Whose numbers and layouts: today's (None), or those of an older version.
type To = Option<&'static Tables>;

/// The layout of one value.
enum W {
    Bool,
    Var,
    Int,
    Float,
    Double,
    Str,
    /// An identifier: `minecraft:` where the save leaves the namespace out.
    Id,
    /// Any value, as network NBT.
    Nbt,
    /// A compound that is saved as text (`TagParser.LENIENT_CODEC`), as network NBT.
    NbtText,
    /// One of these names, as its number.
    Enum(&'static [&'static str]),
    /// The same with numbers of their own.
    Named(&'static [(&'static str, i32)]),
    /// `ByteBufCodecs.holderRegistry`: an entry's number.
    Reg(&'static str),
    /// `ByteBufCodecs.holder`: the number + 1, or 0 and an entry written out in full (`in_full`).
    Holder(&'static str),
    Sound,
    /// `ByteBufCodecs.holderSet`: `"#tag"`, an id or a list of ids.
    Set(&'static str),
    /// `ItemStackTemplate`.
    Item,
    List(&'static W),
    /// A list that saves as its element while there is only one.
    OneOrMore(&'static W),
    /// A map of strings.
    Strings,
    Rec(&'static [Field]),
    /// A record whose `type` says which fields it has, each type by its number.
    Typed(&'static [(&'static str, &'static [Field])]),
    /// `ResolvableInt` (false) or `ResolvableFloat` (true): a number, or the id of a provider.
    Number(bool),
    /// `MobEffectInstance`.
    Effect,
    /// `TypedEntityData`: a compound whose `id` names its type in this registry.
    Entity(&'static str),
    /// `ItemContainerContents`: slots with their item, sent as every slot up to the last.
    Slots,
    Profile,
    /// A block position (an int array).
    Pos,
    /// `StatePropertiesPredicate`: properties with a value or a range.
    States,
    /// `DataComponentExactPredicate`.
    Exact,
    /// A text, as network NBT.
    Text,
    /// What no other layout says: how it is written, and how it is read.
    By(fn(&Tag, &mut Vec<u8>, To) -> Option<()>, fn(&mut Reader, To) -> DResult<Tag>),
    /// `DataComponentPredicate.STREAM_CODEC`: a test's kind and what it says, or a component that has to be there.
    Predicates,
}

/// A field of a record: its name, layout, and what a save without it means.
type Field = (&'static str, W, D);

enum D {
    /// Always there.
    Must,
    /// May be missing: sent as a flag, then the value.
    May,
    Bool(bool),
    Int(i32),
    Float(f32),
    Name(&'static str),
    Empty,
    Tag(fn() -> Tag),
}

use D::{Empty, May, Must};
use W::*;

const DAMAGE: W = Set("damage_type");
const DYE: W = Enum(&super::banner::DYES);
const EXPLOSION: W = Rec(&[
    ("shape", Enum(&["small_ball", "large_ball", "star", "creeper", "burst"]), Must),
    ("colors", List(&Int), Empty),
    ("fade_colors", List(&Int), Empty),
    ("has_trail", Bool, D::Bool(false)),
    ("has_twinkle", Bool, D::Bool(false)),
]);
const EFFECTS: W = List(&Typed(&[
    ("minecraft:apply_effects", &[("effects", List(&Effect), Must), ("probability", Float, D::Float(1.0))]),
    ("minecraft:remove_effects", &[("effects", Set("mob_effect"), Must)]),
    ("minecraft:clear_all_effects", &[]),
    ("minecraft:teleport_randomly", &[("diameter", Float, D::Float(16.0)), ("directional_particles", Bool, D::Bool(true))]),
    ("minecraft:play_sound", &[("sound", Sound, Must)]),
]));
const SWING: W = Rec(&[("type", Enum(&["none", "whack", "stab"]), D::Name("whack")), ("duration", Var, D::Int(6))]);
const SPEEDS: W = Rec(&[("max_duration_ticks", Var, Must), ("min_speed", Float, D::Float(0.0)), ("min_relative_speed", Float, D::Float(0.0))]);
const BLOCKS: W = OneOrMore(&Rec(&[("blocks", Set("block"), May), ("state", States, May), ("nbt", NbtText, May), ("components", Exact, Empty), ("predicates", Predicates, Empty)]));

fn floats(l: &[(&str, f32)]) -> Tag {
    let mut c = Compound::new();
    for (k, v) in l {
        c.insert(*k, Tag::Float(*v));
    }
    Tag::Compound(c)
}

/// `BlocksAttacks.CODEC`'s own reductions: all damage from the front.
fn all_from_the_front() -> Tag {
    Tag::List(10, vec![floats(&[("base", 0.0), ("factor", 1.0)])])
}

/// `BlocksAttacks.ItemDamageFunction.DEFAULT`.
fn one_for_one() -> Tag {
    floats(&[("threshold", 1.0), ("base", 0.0), ("factor", 1.0)])
}

/// What a registry's entry looks like where one is written out instead of named
/// (`DIRECT_STREAM_CODEC`).
fn in_full(reg: &str) -> Option<&'static W> {
    Some(match reg {
        "trim_material" => &Rec(&[("palette_id", Id, Must), ("description", Text, Must)]),
        "trim_pattern" => &Rec(&[("asset_id", Id, Must), ("description", Text, Must), ("decal", Bool, D::Bool(false))]),
        "banner_pattern" => &Rec(&[("asset_id", Id, Must), ("translation_key", Str, Must)]),
        "instrument" => &Rec(&[("sound_event", Sound, Must), ("use_duration", Float, Must), ("range", Float, Must), ("durability_damage", Var, D::Int(0)), ("description", Text, Must)]),
        _ => return None,
    })
}

/// One entry of a registry, by its number or in full. None when it cannot be written.
pub fn holder(reg: &str, v: &Tag, b: &mut Vec<u8>) -> Option<()> {
    holder_to(reg, v, b, None)
}

fn holder_to(reg: &str, v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    match v {
        Tag::Compound(_) => {
            b.var(0);
            write(to.and_then(|t| earlier::in_full(t.protocol, reg)).or_else(|| in_full(reg))?, v, b, to)?;
        }
        _ => b.var(number(reg, v.as_str()?, to)? + 1),
    }
    Some(())
}

fn layout(name: &str) -> Option<&'static W> {
    Some(match name {
        "use_effects" => &Rec(&[("can_sprint", Bool, D::Bool(false)), ("interact_vibrations", Bool, D::Bool(true)), ("speed_multiplier", Float, D::Float(0.2))]),
        "minimum_attack_charge" => &Float,
        "damage_type" => &Reg("damage_type"),
        "can_place_on" | "can_break" => &BLOCKS,
        "attribute_modifiers" => &List(&Rec(&[
            ("type", Reg("attribute"), Must),
            ("id", Id, Must),
            ("amount", Double, Must),
            ("operation", Enum(&["add_value", "add_multiplied_base", "add_multiplied_total"]), Must),
            ("slot", Enum(&["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"]), D::Name("any")),
            ("display", Typed(&[("default", &[]), ("hidden", &[]), ("override", &[("value", Text, Must)])]), D::Tag(|| typed("default"))),
        ])),
        "custom_model_data" => &Rec(&[("floats", List(&Float), Empty), ("flags", List(&Bool), Empty), ("strings", List(&Str), Empty), ("colors", List(&Int), Empty)]),
        "food" => &Rec(&[("nutrition", Var, Must), ("saturation", Float, Must), ("can_always_eat", Bool, D::Bool(false))]),
        "consumable" => &Rec(&[
            ("consume_seconds", Float, D::Float(1.6)),
            ("animation", Enum(&["none", "eat", "drink", "block", "bow", "trident", "crossbow", "spyglass", "toot_horn", "brush", "bundle", "spear"]), D::Name("eat")),
            ("sound", Sound, May),
            ("has_consume_particles", Bool, D::Bool(true)),
            ("on_consume_effects", EFFECTS, Empty),
        ]),
        "use_remainder" | "sulfur_cube_content" => &Item,
        "use_cooldown" => &Rec(&[("seconds", Float, Must), ("cooldown_group", Id, May)]),
        "damage_resistant" => &Rec(&[("types", DAMAGE, Must)]),
        "tool" => &Rec(&[
            ("rules", List(&Rec(&[("blocks", Set("block"), Must), ("speed", Float, May), ("correct_for_drops", Bool, May)])), Must),
            ("default_mining_speed", Float, D::Float(1.0)),
            ("damage_per_block", Var, D::Int(1)),
            ("can_destroy_blocks_in_creative", Bool, D::Bool(true)),
        ]),
        "weapon" => &Rec(&[("item_damage_per_attack", Var, D::Int(1)), ("disable_blocking_for_seconds", Float, D::Float(0.0))]),
        "attack_range" => &Rec(&[
            ("min_reach", Float, D::Float(0.0)),
            ("max_reach", Float, D::Float(3.0)),
            ("min_creative_reach", Float, D::Float(0.0)),
            ("max_creative_reach", Float, D::Float(5.0)),
            ("hitbox_margin", Float, D::Float(0.3)),
            ("mob_factor", Float, D::Float(1.0)),
        ]),
        "enchantable" => &Rec(&[("value", Var, Must)]),
        "equippable" => &Rec(&[
            ("slot", Named(&[("mainhand", 0), ("offhand", 5), ("feet", 1), ("legs", 2), ("chest", 3), ("head", 4), ("body", 6), ("saddle", 7)]), Must),
            ("equip_sound", Sound, May),
            ("asset_id", Id, May),
            ("camera_overlay", Id, May),
            ("allowed_entities", Set("entity_type"), May),
            ("dispensable", Bool, D::Bool(true)),
            ("swappable", Bool, D::Bool(true)),
            ("damage_on_hurt", Bool, D::Bool(true)),
            ("equip_on_interact", Bool, D::Bool(false)),
            ("can_be_sheared", Bool, D::Bool(false)),
            ("shearing_sound", Sound, May),
        ]),
        "repairable" => &Rec(&[("items", Set("item"), Must)]),
        "tooltip_style" | "note_block_sound" => &Id,
        "death_protection" => &Rec(&[("death_effects", EFFECTS, Empty)]),
        "blocks_attacks" => &Rec(&[
            ("block_delay_seconds", Float, D::Float(0.0)),
            ("disable_cooldown_scale", Float, D::Float(1.0)),
            (
                "damage_reductions",
                List(&Rec(&[("horizontal_blocking_angle", Float, D::Float(90.0)), ("type", DAMAGE, May), ("base", Float, Must), ("factor", Float, Must)])),
                D::Tag(all_from_the_front),
            ),
            ("item_damage", Rec(&[("threshold", Float, Must), ("base", Float, Must), ("factor", Float, Must)]), D::Tag(one_for_one)),
            ("bypassed_by", DAMAGE, May),
            ("block_sound", Sound, May),
            ("disabled_sound", Sound, May),
        ]),
        "piercing_weapon" => &Rec(&[("deals_knockback", Bool, D::Bool(true)), ("dismounts", Bool, D::Bool(false)), ("sound", Sound, May), ("hit_sound", Sound, May)]),
        "kinetic_weapon" => &Rec(&[
            ("contact_cooldown_ticks", Var, D::Int(10)),
            ("delay_ticks", Var, D::Int(0)),
            ("dismount_conditions", SPEEDS, May),
            ("knockback_conditions", SPEEDS, May),
            ("damage_conditions", SPEEDS, May),
            ("forward_movement", Float, D::Float(0.0)),
            ("damage_multiplier", Float, D::Float(1.0)),
            ("sound", Sound, May),
            ("hit_sound", Sound, May),
        ]),
        "attack_animation" | "interact_animation" => &SWING,
        "additional_trade_cost" => &Var,
        "block_transformer" => &Reg("block_transformer"),
        "villager_food" => &Rec(&[("nutrition", Var, Must)]),
        "map_decorations" | "debug_stick_state" | "recipes" | "bucket_entity_data" | "lock" | "container_loot" | "dispense_behavior" => &Nbt,
        "entity_data" => &Entity("entity_type"),
        "block_entity_data" => &Entity("block_entity_type"),
        "provides_trim_material" => &Holder("trim_material"),
        "trim" => &Rec(&[("material", Holder("trim_material"), Must), ("pattern", Holder("trim_pattern"), Must)]),
        "instrument" => &Holder("instrument"),
        "provides_banner_patterns" => &Set("banner_pattern"),
        "banner_patterns" => &List(&Rec(&[("pattern", Holder("banner_pattern"), Must), ("color", DYE, Must)])),
        "provides_pottery_pattern" => &Reg("decorated_pot_pattern"),
        "lodestone_tracker" => &Rec(&[("target", Rec(&[("dimension", Id, Must), ("pos", Pos, Must)]), May), ("tracked", Bool, D::Bool(true))]),
        "firework_explosion" => &EXPLOSION,
        "fireworks" => &Rec(&[("flight_duration", Var, D::Int(0)), ("explosions", List(&EXPLOSION), Empty)]),
        "profile" => &Profile,
        "container" => &Slots,
        "block_state" => &Strings,
        "bees" => &List(&Rec(&[("entity_data", Entity("entity_type"), Must), ("ticks_in_hive", Var, Must), ("min_ticks_in_hive", Var, Must)])),
        "break_sound" => &Sound,
        "compostable" => &Rec(&[("layers", Number(false), Must)]),
        "cooking_fuel" => &Rec(&[("burn_time", Number(false), Must), ("speed_multiplier", Number(true), Must)]),
        "brewing_fuel" => &Rec(&[("uses", Number(false), Must), ("speed_multiplier", Number(true), Must)]),
        "mob_visibility" => &Rec(&[("targeting_entity_types", Set("entity_type"), Must), ("visibility", Float, Must)]),
        "dye" | "wolf/collar" | "cat/collar" | "sheep/color" | "shulker/color" | "cushion/color" | "tropical_fish/base_color" | "tropical_fish/pattern_color" => &DYE,
        "fox/variant" => &Enum(&["red", "snow"]),
        "salmon/size" => &Enum(&["small", "medium", "large"]),
        "parrot/variant" => &Enum(&["red_blue", "blue", "green", "yellow_blue", "gray"]),
        "tropical_fish/pattern" => &Named(&[
            ("kob", 0),
            ("sunstreak", 0x100),
            ("snooper", 0x200),
            ("dasher", 0x300),
            ("brinely", 0x400),
            ("spotty", 0x500),
            ("flopper", 1),
            ("stripey", 0x101),
            ("glitter", 0x201),
            ("blockfish", 0x301),
            ("betty", 0x401),
            ("clayfish", 0x501),
        ]),
        "mooshroom/variant" => &Enum(&["red", "brown"]),
        "rabbit/variant" => &Named(&[("brown", 0), ("white", 1), ("black", 2), ("white_splotched", 3), ("gold", 4), ("salt", 5), ("evil", 99)]),
        "horse/variant" => &Enum(&["white", "creamy", "chestnut", "brown", "black", "gray", "dark_brown"]),
        "llama/variant" => &Enum(&["creamy", "white", "brown", "gray"]),
        "axolotl/variant" => &Enum(&["lucy", "wild", "gold", "cyan", "blue"]),
        "painting/variant" => &Holder("painting_variant"),
        "villager/variant" => &Reg("villager_type"),
        "wolf/variant" => &Reg("wolf_variant"),
        "wolf/sound_variant" => &Reg("wolf_sound_variant"),
        "pig/variant" => &Reg("pig_variant"),
        "pig/sound_variant" => &Reg("pig_sound_variant"),
        "cow/variant" => &Reg("cow_variant"),
        "cow/sound_variant" => &Reg("cow_sound_variant"),
        "chicken/variant" => &Reg("chicken_variant"),
        "chicken/sound_variant" => &Reg("chicken_sound_variant"),
        "cat/variant" => &Reg("cat_variant"),
        "cat/sound_variant" => &Reg("cat_sound_variant"),
        "frog/variant" => &Reg("frog_variant"),
        "zombie_nautilus/variant" => &Reg("zombie_nautilus_variant"),
        _ => return None,
    })
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

fn full(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn typed(name: &str) -> Tag {
    let mut c = Compound::new();
    c.insert("type", Tag::String(name.into()));
    Tag::Compound(c)
}

/// The names of Java's sound events, by registry id (`src/assets/java_sounds.z`, from the
/// `registries.json` of vanilla's `--reports`).
fn sounds() -> &'static (Vec<&'static str>, HashMap<&'static str, i32>) {
    static T: OnceLock<(Vec<&'static str>, HashMap<&'static str, i32>)> = OnceLock::new();
    T.get_or_init(|| {
        let mut s = String::new();
        flate2::read::ZlibDecoder::new(&include_bytes!("../assets/java_sounds.z")[..]).read_to_string(&mut s).expect("java_sounds.z");
        let names: Vec<&'static str> = s.leak().lines().collect();
        let ids = names.iter().enumerate().map(|(i, &n)| (n, i as i32)).collect();
        (names, ids)
    })
}

pub fn sound_names() -> &'static [&'static str] {
    &sounds().0
}

/// A sound event's registry id, by its name without `minecraft:`.
pub fn sound_id(name: &str) -> Option<i32> {
    sounds().1.get(name).copied()
}

/// The number of a registry's entry, as Java clients count them.
fn number(reg: &str, name: &str, to: To) -> Option<i32> {
    let n = number_now(reg, name);
    match to {
        None => n,
        Some(t) => t.number(reg, n?),
    }
}

fn number_now(reg: &str, name: &str) -> Option<i32> {
    let n = strip(name);
    let at = match reg {
        "item" => items::item_id(n)? as usize,
        "block" => {
            let r = data::blocks::registry();
            r.network_id(r.block_index(r.block(n)?.default)) as usize
        }
        "entity_type" => items::ENTITY_TYPES.iter().position(|&e| e == n)?,
        "block_entity_type" => data::generated::BLOCK_ENTITY_TYPES.iter().position(|&e| e == n)?,
        "mob_effect" => items::MOB_EFFECTS.iter().position(|&e| e == n)?,
        "attribute" => super::attribute::NAMES.iter().position(|&e| e == n)?,
        "villager_type" => super::mob::kinds::villager::TYPES.iter().position(|&e| e == n)?,
        "data_component_predicate_type" => super::codec::COMPONENT_TESTS.iter().position(|&e| e == n)?,
        _ => data::java_registry(reg).iter().position(|&e| strip(e) == n)?,
    };
    Some(at as i32)
}

/// Whether a registry has an entry.
pub(super) fn has_entry(reg: &str, name: &str) -> bool {
    match reg {
        "sound_event" => sounds().1.contains_key(strip(name)),
        "map_decoration_type" => super::map::DECORATIONS.iter().any(|d| d.0 == strip(name)),
        _ => number_now(reg, name).is_some(),
    }
}

fn entry(reg: &str, n: i32, to: To) -> DResult<Tag> {
    let n = match to {
        None => n,
        Some(t) => t.our_number(reg, n).ok_or(DecodeError("bad registry entry"))?,
    };
    let i = usize::try_from(n).map_err(|_| DecodeError("bad registry entry"))?;
    let name = match reg {
        "item" => items::ITEMS.get(i).map(|x| x.name),
        "block" => {
            let r = data::blocks::registry();
            (0..r.vanilla_blocks).find(|&b| r.network_id(b as u16) as usize == i).map(|b| r.blocks[b].name)
        }
        "entity_type" => items::ENTITY_TYPES.get(i).copied(),
        "block_entity_type" => data::generated::BLOCK_ENTITY_TYPES.get(i).copied(),
        "mob_effect" => items::MOB_EFFECTS.get(i).copied(),
        "attribute" => super::attribute::NAMES.get(i).copied(),
        "villager_type" => super::mob::kinds::villager::TYPES.get(i).copied(),
        "data_component_predicate_type" => super::codec::COMPONENT_TESTS.get(i).copied(),
        _ => data::java_registry(reg).get(i).copied(),
    };
    Ok(Tag::String(full(name.ok_or(DecodeError("bad registry entry"))?)))
}

/// The elements of a list, an int array or a byte array.
fn elements(t: &Tag) -> Option<Vec<Tag>> {
    Some(match t {
        Tag::List(_, l) => l.clone(),
        Tag::IntArray(v) => v.iter().map(|&i| Tag::Int(i)).collect(),
        Tag::ByteArray(v) => v.iter().map(|&i| Tag::Byte(i as i8)).collect(),
        _ => return None,
    })
}

fn is_empty(t: &Tag) -> bool {
    match t {
        Tag::Compound(c) => c.0.is_empty(),
        _ => elements(t).is_some_and(|l| l.is_empty()),
    }
}

/// Write a component's value; None when it has no layout here or does not fit it (the
/// component then stays off the wire).
pub fn encode(name: &str, v: &Tag, b: &mut Vec<u8>) -> bool {
    let start = b.len();
    let ok = layout(name).is_some_and(|w| write(w, v, b, None).is_some());
    if !ok {
        b.truncate(start);
    }
    ok
}

/// Whether the component's layout is here.
pub fn knows(name: &str) -> bool {
    layout(name).is_some()
}

/// Read a component's value from the wire.
pub fn decode(name: &str, r: &mut Reader) -> DResult<Tag> {
    read(layout(name).ok_or(DecodeError("unknown component"))?, r, 0, None)
}

fn write(w: &W, v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    match w {
        Bool => b.bool(v.as_i64()? != 0),
        Var => b.var(v.as_i64()? as i32),
        Int => b.i32_be(v.as_i64()? as i32),
        Float => b.f32_be(v.as_f64()? as f32),
        Double => b.f64_be(v.as_f64()?),
        Str => b.str(v.as_str()?),
        Id => b.str(&full(v.as_str()?)),
        Nbt => crate::nbt::write_network(v, b),
        NbtText => match v {
            Tag::String(s) => crate::nbt::write_network(&crate::command::snbt::parse_str(s).ok().filter(|t| t.as_compound().is_some())?, b),
            _ => crate::nbt::write_network(v, b),
        },
        Text => match to {
            Some(t) => older::text::put(t, v, b),
            None => crate::nbt::write_network(v, b),
        },
        By(put, _) => put(v, b, to)?,
        Enum(names) => b.var(names.iter().position(|&n| Some(n) == v.as_str())? as i32),
        Named(names) => b.var(names.iter().find(|n| Some(n.0) == v.as_str())?.1),
        Reg(reg) => b.var(number(reg, v.as_str()?, to)?),
        Holder(reg) => holder_to(reg, v, b, to)?,
        // `ByteBufCodecs.holder`: a registered sound by its number, others in full.
        Sound => {
            let (id, range) = match v {
                Tag::Compound(c) => (c.str("sound_id")?, c.float("range")),
                t => (t.as_str()?, None),
            };
            let known = sounds().1.get(strip(id));
            if let Some(&n) = known.filter(|_| v.as_str().is_some()) {
                match to {
                    None => b.var(n + 1),
                    Some(t) => older::sound(t, n, b),
                }
                return Some(());
            }
            b.var(0);
            b.str(&full(id));
            b.bool(range.is_some());
            if let Some(r) = range {
                b.f32_be(r as f32);
            }
        }
        Set(reg) => match v {
            Tag::String(t) if t.starts_with('#') => {
                b.var(0);
                b.str(&full(&t[1..]));
            }
            Tag::String(one) => {
                // (One a version does not have is the set without it.)
                if to.is_some() && number(reg, one, to).is_none() {
                    number_now(reg, one)?;
                    b.var(1);
                    return Some(());
                }
                b.var(2);
                b.var(number(reg, one, to)?);
            }
            _ => {
                let mut l = elements(v)?;
                if to.is_some() {
                    l.retain(|e| e.as_str().is_some_and(|n| number(reg, n, to).is_some()));
                }
                b.var(l.len() as i32 + 1);
                for e in &l {
                    b.var(number(reg, e.as_str()?, to)?);
                }
            }
        },
        Item => {
            let s = super::item::template_stack(v);
            if s.is_empty() {
                return None;
            }
            template(&s, b, to);
        }
        List(of) => {
            let l = elements(v)?;
            b.var(l.len() as i32);
            for e in &l {
                write(of, e, b, to)?;
            }
        }
        OneOrMore(of) => match elements(v) {
            Some(l) => {
                b.var(l.len() as i32);
                for e in &l {
                    write(of, e, b, to)?;
                }
            }
            None => {
                b.var(1);
                write(of, v, b, to)?;
            }
        },
        Strings => {
            let c = v.as_compound()?;
            b.var(c.0.len() as i32);
            for (k, v) in &c.0 {
                b.str(k);
                b.str(v.as_str()?);
            }
        }
        Rec(fields) => write_fields(fields, v.as_compound()?, b, to)?,
        Typed(types) => {
            let c = v.as_compound()?;
            let i = types.iter().position(|t| Some(strip(t.0)) == c.str("type").map(strip))?;
            b.var(i as i32);
            write_fields(types[i].1, c, b, to)?;
        }
        Number(float) => match v {
            Tag::String(id) => {
                b.bool(false);
                b.str(&full(id));
            }
            _ => {
                b.bool(true);
                if *float { b.f32_be(v.as_f64()? as f32) } else { b.i32_be(v.as_i64()? as i32) }
            }
        },
        Effect => {
            let c = v.as_compound()?;
            b.var(number("mob_effect", c.str("id")?, to)?);
            super::item::write_effect_details(b, c, 0);
        }
        Entity(reg) => {
            let mut c = v.as_compound()?.clone();
            let id = c.remove("id")?;
            b.var(number(reg, id.as_str()?, to)?);
            crate::nbt::write_network(&Tag::Compound(c), b);
        }
        Slots => {
            let mut slots: Vec<Option<ItemStack>> = Vec::new();
            for e in elements(v)? {
                let c = e.as_compound()?;
                let i = c.int("slot").filter(|i| (0..256).contains(i))? as usize;
                let s = super::item::template_stack(c.get("item")?);
                if slots.len() <= i {
                    slots.resize(i + 1, None);
                }
                slots[i] = Some(s).filter(|s| !s.is_empty());
            }
            b.var(slots.len() as i32);
            for s in &slots {
                // (An empty slot was an empty stack before 26.1: a 0 as well.)
                if s.is_none() || to.is_none_or(|t| t.protocol >= older::V26_1) {
                    b.bool(s.is_some());
                }
                if let Some(s) = s {
                    template(s, b, to);
                }
            }
        }
        Profile => write_profile(v, b)?,
        Pos => {
            let Tag::IntArray(p) = v else { return None };
            let [x, y, z] = p[..] else { return None };
            b.i64_be((x as i64 & 0x3ff_ffff) << 38 | (z as i64 & 0x3ff_ffff) << 12 | (y as i64 & 0xfff));
        }
        States => {
            let c = v.as_compound()?;
            b.var(c.0.len() as i32);
            for (k, v) in &c.0 {
                b.str(k);
                match v {
                    Tag::Compound(range) => {
                        b.bool(false);
                        write_fields(RANGE, range, b, to)?;
                    }
                    _ => {
                        b.bool(true);
                        b.str(v.as_str()?);
                    }
                }
            }
        }
        Exact => {
            let c = v.as_compound()?;
            if let Some(t) = to {
                older::items::exact(t, c, b);
                return Some(());
            }
            b.var(c.0.len() as i32);
            for (k, v) in &c.0 {
                b.var(super::item::component_id(strip(k))? as i32);
                super::item::encode_component(strip(k), v, b).then_some(())?;
            }
        }
        Predicates => {
            // (Older games know other kinds of tests.)
            if to.is_some() && !is_empty(v) {
                return None;
            }
            let c = v.as_compound().map_or(&[][..], |c| &c.0);
            b.var(c.len() as i32);
            for (k, v) in c {
                let test = number_now("data_component_predicate_type", k);
                b.bool(test.is_some());
                b.var(test.or_else(|| super::item::component_id(strip(k)).map(i32::from))?);
                crate::nbt::write_network(v, b);
            }
        }
    }
    Some(())
}

fn template(s: &ItemStack, b: &mut Vec<u8>, to: To) {
    match to {
        None => s.write_java_template(b),
        Some(t) => older::items::template(t, s, b),
    }
}

const RANGE: &[Field] = &[("min", Str, May), ("max", Str, May)];

impl D {
    /// The value a missing field stands for; None for the kinds that have none.
    fn value(&self, w: &W) -> Option<Tag> {
        Some(match self {
            Must | May => return None,
            D::Bool(v) => Tag::Byte(*v as i8),
            D::Int(v) => Tag::Int(*v),
            D::Float(v) => Tag::Float(*v),
            D::Name(v) => Tag::String(v.to_string()),
            Empty if matches!(w, Exact | Predicates) => Tag::Compound(Compound::new()),
            Empty => Tag::List(0, Vec::new()),
            D::Tag(f) => f(),
        })
    }
}

fn write_fields(fields: &[Field], c: &Compound, b: &mut Vec<u8>, to: To) -> Option<()> {
    for (name, w, d) in fields {
        let v = c.get(name);
        if matches!(d, May) {
            b.bool(v.is_some());
            if let Some(v) = v {
                write(w, v, b, to)?;
            }
            continue;
        }
        match v {
            Some(v) => write(w, v, b, to)?,
            None => write(w, &d.value(w)?, b, to)?,
        }
    }
    Some(())
}

fn count(r: &mut Reader) -> DResult<usize> {
    let n = r.var()?;
    // Every element takes a byte or more.
    usize::try_from(n).ok().filter(|&n| n <= r.remaining()).ok_or(DecodeError("bad list length"))
}

/// The same of named things. No item has more than a few, and each is looked for among the others.
fn few(r: &mut Reader) -> DResult<usize> {
    count(r).ok().filter(|&n| n <= 1024).ok_or(DecodeError("too many entries"))
}

/// A list as vanilla saves it: numbers as an array, a list of mixed kinds wrapped.
fn list(of: &W, l: Vec<Tag>) -> Tag {
    match of {
        Int | Var => Tag::IntArray(l.iter().map(|t| t.as_i64().unwrap_or(0) as i32).collect()),
        Bool => Tag::ByteArray(l.iter().map(|t| t.as_i64().unwrap_or(0) as u8).collect()),
        _ => Tag::List(l.first().map_or(0, Tag::id), l),
    }
}

fn read(w: &W, r: &mut Reader, depth: u8, to: To) -> DResult<Tag> {
    if depth > 16 {
        return Err(DecodeError("component nests too deep"));
    }
    crate::nbt::takes(crate::nbt::TAG_BYTES)?;
    let bad = DecodeError("bad enum value");
    Ok(match w {
        Bool => Tag::Byte(r.bool()? as i8),
        Var => Tag::Int(r.var()?),
        Int => Tag::Int(r.i32_be()?),
        Float => Tag::Float(r.f32_be()?),
        Double => Tag::Double(r.f64_be()?),
        Str | Id => Tag::String(r.str(32767)?.to_string()),
        Nbt => super::item::read_nbt(r)?,
        NbtText => Tag::String(crate::command::snbt::to_snbt(&super::item::read_nbt(r)?)),
        Text => match to {
            Some(t) => older::text::take(t, r)?,
            None => super::item::read_nbt(r)?,
        },
        By(_, take) => take(r, to)?,
        Enum(names) => Tag::String(names.get(r.var()? as usize).ok_or(bad)?.to_string()),
        Named(names) => {
            let n = r.var()?;
            Tag::String(names.iter().find(|x| x.1 == n).ok_or(bad)?.0.to_string())
        }
        Reg(reg) => entry(reg, r.var()?, to)?,
        Holder(reg) => match r.var()? {
            0 => read(to.and_then(|t| earlier::in_full(t.protocol, reg)).or_else(|| in_full(reg)).ok_or(DecodeError("an entry in full"))?, r, depth + 1, to)?,
            n => entry(reg, n - 1, to)?,
        },
        Sound => match r.var()? {
            0 => {
                let id = Tag::String(r.str(32767)?.to_string());
                if !r.bool()? {
                    return Ok(id);
                }
                let mut c = Compound::new();
                c.insert("sound_id", id);
                c.insert("range", Tag::Float(r.f32_be()?));
                Tag::Compound(c)
            }
            n => Tag::String(full(sounds().0.get(to.map_or(Some(n - 1), |t| t.our_number("sound_event", n - 1)).unwrap_or(-1) as usize).copied().ok_or(DecodeError("bad sound"))?)),
        },
        Set(reg) => match r.var()? {
            0 => Tag::String(format!("#{}", r.str(32767)?)),
            2 => entry(reg, r.var()?, to)?,
            n => {
                let n = usize::try_from(n - 1).ok().filter(|&n| n <= r.remaining()).ok_or(DecodeError("bad set"))?;
                crate::nbt::takes(n * 2 * crate::nbt::TAG_BYTES)?;
                Tag::List(8, (0..n).map(|_| entry(reg, r.var()?, to)).collect::<DResult<_>>()?)
            }
        },
        Item => read_template(r, to)?,
        List(of) => {
            let n = count(r)?;
            let l = (0..n).map(|_| read(of, r, depth + 1, to)).collect::<DResult<_>>()?;
            list(of, l)
        }
        OneOrMore(of) => {
            let n = count(r)?;
            let mut l = (0..n).map(|_| read(of, r, depth + 1, to)).collect::<DResult<Vec<_>>>()?;
            if l.len() == 1 { l.remove(0) } else { list(of, l) }
        }
        Strings => {
            let mut c = Compound::new();
            for _ in 0..few(r)? {
                let k = r.str(32767)?.to_string();
                c.insert(k, Tag::String(r.str(32767)?.to_string()));
            }
            Tag::Compound(c)
        }
        Rec(fields) => {
            let mut c = Compound::new();
            read_fields(fields, r, &mut c, depth, to)?;
            Tag::Compound(c)
        }
        Typed(types) => {
            let t = types.get(r.var()? as usize).ok_or(bad)?;
            let mut c = Compound::new();
            c.insert("type", Tag::String(t.0.into()));
            read_fields(t.1, r, &mut c, depth, to)?;
            Tag::Compound(c)
        }
        Number(float) => match r.bool()? {
            true if *float => Tag::Float(r.f32_be()?),
            true => Tag::Int(r.i32_be()?),
            false => Tag::String(r.str(32767)?.to_string()),
        },
        Effect => {
            let mut c = Compound::new();
            c.insert("id", entry("mob_effect", r.var()?, to)?);
            super::item::read_effect_details(r, &mut c, 0)?;
            Tag::Compound(c)
        }
        Entity(reg) => {
            let id = entry(reg, r.var()?, to)?;
            let Tag::Compound(mut c) = super::item::read_nbt(r)? else { return Err(DecodeError("entity data is no compound")) };
            c.0.insert(0, ("id".into(), id));
            Tag::Compound(c)
        }
        Slots => {
            let n = count(r)?.min(256);
            let mut l = Vec::new();
            let then = to.is_some_and(|t| t.protocol < older::V26_1);
            for i in 0..n {
                if if then { r.peek_rest().first() != Some(&0) || r.bool()? } else { r.bool()? } {
                    let mut c = Compound::new();
                    c.insert("slot", Tag::Int(i as i32));
                    c.insert("item", read_template(r, to)?);
                    l.push(Tag::Compound(c));
                }
            }
            Tag::List(10, l)
        }
        Profile => read_profile(r)?,
        Pos => {
            let v = r.i64_be()?;
            Tag::IntArray(vec![(v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32])
        }
        States => {
            let mut c = Compound::new();
            for _ in 0..few(r)? {
                let k = r.str(32767)?.to_string();
                let v = if r.bool()? { Tag::String(r.str(32767)?.to_string()) } else { read(&Rec(RANGE), r, depth + 1, to)? };
                c.insert(k, v);
            }
            Tag::Compound(c)
        }
        Exact => {
            if let Some(t) = to {
                return older::items::read_exact(t, r).map(Tag::Compound);
            }
            let _in = crate::nbt::in_stack()?;
            let mut c = Compound::new();
            for _ in 0..count(r)?.min(128) {
                let name = super::item::component_name(r.var()?).ok_or(DecodeError("bad component type"))?;
                c.insert(format!("minecraft:{name}"), super::item::decode_component(name, r)?);
            }
            Tag::Compound(c)
        }
        Predicates => {
            let mut c = Compound::new();
            let n = r.var()?;
            if !(0..=64).contains(&n) || to.is_some() && n > 0 {
                return Err(DecodeError("component predicates"));
            }
            for _ in 0..n {
                let test = r.bool()?;
                let i = r.var()?;
                let k = if test { entry("data_component_predicate_type", i, None)?.as_str().map(String::from) } else { super::item::component_name(i).map(full) };
                c.insert(k.ok_or(DecodeError("bad component type"))?, super::item::read_nbt(r)?);
            }
            Tag::Compound(c)
        }
    })
}

fn read_fields(fields: &[Field], r: &mut Reader, c: &mut Compound, depth: u8, to: To) -> DResult<()> {
    for (name, w, d) in fields {
        if matches!(d, May) && !r.bool()? {
            continue;
        }
        let v = read(w, r, depth + 1, to)?;
        // What a save leaves out: the field's default.
        let default = match d {
            Empty => is_empty(&v),
            _ => d.value(w).is_some_and(|t| t == v),
        };
        if !default {
            c.insert(*name, v);
        }
    }
    Ok(())
}

fn read_template(r: &mut Reader, to: To) -> DResult<Tag> {
    match to {
        None => super::item::read_template(r),
        Some(t) => older::items::read_template(t, r),
    }
}

/// `UUIDUtil.CODEC`: four ints.
fn write_uuid(v: &Tag, b: &mut Vec<u8>) -> Option<()> {
    let Tag::IntArray(p) = v else { return None };
    if p.len() != 4 {
        return None;
    }
    p.iter().for_each(|&i| b.i32_be(i));
    Some(())
}

/// The `properties` of a saved profile (name, value, signature): a list, or the older map
/// of value lists.
fn write_properties(v: Option<&Tag>, b: &mut Vec<u8>) -> Option<()> {
    let mut l: Vec<(&str, &str, Option<&str>)> = Vec::new();
    match v {
        Some(Tag::List(_, p)) => {
            for c in p.iter().filter_map(Tag::as_compound) {
                l.push((c.str("name")?, c.str("value")?, c.str("signature")));
            }
        }
        Some(Tag::Compound(m)) => {
            for (k, v) in &m.0 {
                l.extend(v.as_list()?.iter().filter_map(Tag::as_str).map(|v| (k.as_str(), v, None)));
            }
        }
        _ => {}
    }
    b.var(l.len().min(16) as i32);
    for (name, value, signature) in l.into_iter().take(16) {
        b.str(name);
        b.str(value);
        b.bool(signature.is_some());
        if let Some(s) = signature {
            b.str(s);
        }
    }
    Some(())
}

/// The skin a profile may bring itself (`PlayerSkin.Patch`), after its texture ids.
const SKIN: &[Field] = &[("texture", Id, May), ("cape", Id, May), ("elytra", Id, May)];

/// `ResolvableProfile`: a full profile (id and name known), or what there is of one.
fn write_profile(v: &Tag, b: &mut Vec<u8>) -> Option<()> {
    let named;
    let c = match v {
        Tag::String(name) => {
            let mut c = Compound::new();
            c.insert("name", Tag::String(name.clone()));
            named = c;
            &named
        }
        t => t.as_compound()?,
    };
    match (c.get("id"), c.str("name")) {
        (Some(id), Some(name)) => {
            b.bool(true);
            write_uuid(id, b)?;
            b.str(name);
        }
        (id, name) => {
            b.bool(false);
            b.bool(name.is_some());
            if let Some(n) = name {
                b.str(n);
            }
            b.bool(id.is_some());
            if let Some(id) = id {
                write_uuid(id, b)?;
            }
        }
    }
    write_properties(c.get("properties"), b)?;
    write_fields(SKIN, c, b, None)?;
    let model = c.str("model");
    b.bool(model.is_some());
    if let Some(m) = model {
        b.bool(m == "slim");
    }
    Some(())
}

fn read_profile(r: &mut Reader) -> DResult<Tag> {
    let mut c = Compound::new();
    let uuid = |r: &mut Reader| -> DResult<Tag> { Ok(Tag::IntArray((0..4).map(|_| r.i32_be()).collect::<DResult<_>>()?)) };
    if r.bool()? {
        c.insert("id", uuid(r)?);
        c.insert("name", Tag::String(r.str(16)?.to_string()));
    } else {
        if r.bool()? {
            c.insert("name", Tag::String(r.str(16)?.to_string()));
        }
        if r.bool()? {
            c.insert("id", uuid(r)?);
        }
    }
    let mut props = Vec::new();
    for _ in 0..count(r)?.min(16) {
        let mut p = Compound::new();
        p.insert("name", Tag::String(r.str(64)?.to_string()));
        p.insert("value", Tag::String(r.str(32767)?.to_string()));
        if r.bool()? {
            p.insert("signature", Tag::String(r.str(1024)?.to_string()));
        }
        props.push(Tag::Compound(p));
    }
    if !props.is_empty() {
        c.insert("properties", Tag::List(10, props));
    }
    read_fields(SKIN, r, &mut c, 0, None)?;
    if r.bool()? {
        c.insert("model", Tag::String(if r.bool()? { "slim" } else { "wide" }.into()));
    }
    Ok(Tag::Compound(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saved values as vanilla writes them, and their bytes as vanilla 26.4.1 sent them
    /// (tools/item_bot.py compares many more on two running servers).
    const CASES: &[(&str, &str, &str)] = &[
        ("can_break", r##"{blocks:"minecraft:oak_stairs",state:{half:{min:"bottom"},facing:"north"}}"##, "010102f40101020468616c66000106626f74746f6d0006666163696e6701056e6f727468000000"),
        ("consumable", r##"{consume_seconds:2.0f,animation:"drink",sound:"minecraft:block.note_block.harp",has_consume_particles:0b,on_consume_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:speed",amplifier:1b,duration:100,show_icon:1b}],probability:0.5f},{type:"minecraft:remove_effects",effects:"minecraft:poison"},{type:"minecraft:clear_all_effects"},{type:"minecraft:teleport_randomly"},{type:"minecraft:teleport_randomly",diameter:4.0f,directional_particles:0b},{type:"minecraft:play_sound",sound:"minecraft:block.note_block.harp"}]}"##, "400000000201980600060001000164000101003f00000001021202034180000001034080000000049806"),
        ("equippable", r##"{slot:"chest",equip_sound:"minecraft:block.note_block.harp",asset_id:"flint:a",camera_overlay:"flint:o",allowed_entities:["minecraft:zombie","minecraft:player"],dispensable:0b,swappable:0b,damage_on_hurt:0b,equip_on_interact:1b,can_be_sheared:1b,shearing_sound:"minecraft:block.note_block.harp"}"##, "030198060107666c696e743a610107666c696e743a6f01039c01a1010000000101019806"),
        ("blocks_attacks", r##"{block_delay_seconds:0.25f,disable_cooldown_scale:2.0f,damage_reductions:[{horizontal_blocking_angle:45.0f,type:"#minecraft:is_fire",base:1.0f,factor:0.5f}],item_damage:{threshold:3.0f,base:1.0f,factor:2.0f},bypassed_by:"#minecraft:bypasses_shield",block_sound:"minecraft:block.note_block.harp",disabled_sound:"minecraft:block.note_block.harp"}"##, "3e8000004000000001423400000100116d696e6563726166743a69735f666972653f8000003f000000404000003f800000400000000100196d696e6563726166743a62797061737365735f736869656c64019806019806"),
        ("kinetic_weapon", r##"{contact_cooldown_ticks:3,delay_ticks:4,dismount_conditions:{max_duration_ticks:5,min_speed:1.5f},knockback_conditions:{max_duration_ticks:5,min_speed:1.5f},damage_conditions:{max_duration_ticks:9,min_relative_speed:2.0f},forward_movement:0.4f,damage_multiplier:1.5f,sound:"minecraft:block.note_block.harp"}"##, "030401053fc000000000000001053fc0000000000000010900000000400000003ecccccd3fc0000001980600"),
        ("fireworks", r##"{flight_duration:3,explosions:[{shape:"star",colors:[I;255]},{shape:"large_ball"}]}"##, "03020201000000ff0000000100000000"),
        ("profile", r##"{id:[I;1,2,3,-4],name:"Flint",properties:[{name:"textures",value:"abc",signature:"def"},{name:"x",value:"y"}]}"##, "01000000010000000200000003fffffffc05466c696e7402087465787475726573036162630103646566017801790000000000"),
        ("container", r##"[{slot:2,item:{id:"minecraft:stone",count:5}},{slot:5,item:{id:"minecraft:diamond_sword",components:{"minecraft:damage":7}}}]"##, "0600000101050000000001b1080101000307"),
        ("lodestone_tracker", r##"{target:{dimension:"minecraft:overworld",pos:[I;-100,64,3000]},tracked:0b}"##, "01136d696e6563726166743a6f766572776f726c64ffffe70000bb804000"),
        ("bees", r##"[{entity_data:{id:"minecraft:bee",Age:1},ticks_in_hive:10,min_ticks_in_hive:600}]"##, "010b0a03000341676500000001000ad804"),
        ("attribute_modifiers", r##"[{type:"minecraft:max_health",id:"flint:b",amount:0.5d,operation:"add_multiplied_total",slot:"offhand",display:{type:"hidden"}},{type:"minecraft:waypoint_receive_range",id:"flint:c",amount:1.0d,operation:"add_multiplied_base",slot:"saddle",display:{type:"override",value:"hi"}}]"##, "021707666c696e743a623fe00000000000000202012707666c696e743a633ff0000000000000010a020800026869"),
        ("custom_model_data", r##"{floats:[1.5f,2.0f],flags:[B;1b,0b],strings:["a","b"],colors:[I;255,16711680]}"##, "023fc0000040000000020100020161016202000000ff00ff0000"),
        ("cooking_fuel", r##"{burn_time:200,speed_multiplier:1.5f}"##, "01000000c8013fc00000"),
        ("tool", r##"{rules:[{blocks:"#minecraft:mineable/axe",speed:3.0f,correct_for_drops:1b},{blocks:["minecraft:stone","minecraft:dirt"]},{blocks:"minecraft:water"}],default_mining_speed:2.0f,damage_per_block:3,can_destroy_blocks_in_creative:0b}"##, "0300166d696e6563726166743a6d696e6561626c652f61786501404000000101030109000002250000400000000300"),
        ("entity_data", r##"{id:"minecraft:cow",Age:5}"##, "1e0a0300034167650000000500"),
        ("tropical_fish/pattern", r##""glitter""##, "8104"),
        ("block_state", r##"{half:"top"}"##, "010468616c6603746f70"),
        ("firework_explosion", r##"{shape:"burst",colors:[I;1,2],fade_colors:[I;3],has_trail:1b,has_twinkle:1b}"##, "0402000000010000000201000000030101"),
        ("repairable", r##"{items:"minecraft:stone"}"##, "0201"),
        ("can_place_on", r##"{blocks:["minecraft:stone","minecraft:dirt"],nbt:"{a:1}"}"##, "010103010900010a0300016100000001000000"),
        ("can_break", r##"{predicates:{"minecraft:damage":{damage:3}}}"##, "01000000000101000a03000664616d6167650000000300"),
        ("banner_patterns", r##"[{pattern:{asset_id:"a:b",translation_key:"k"},color:"red"},{pattern:"minecraft:skull",color:"blue"}]"##, "020003613a62016b0e190b"),
        ("mob_visibility", r##"{targeting_entity_types:"minecraft:zombie",visibility:0.5f}"##, "029c013f000000"),
    ];

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn components_are_written_as_vanilla_writes_them_and_read_back() {
        for (name, saved, hex) in CASES {
            let v = crate::command::snbt::parse_tag(&mut crate::command::reader::Reader::new(saved)).unwrap_or_else(|_| panic!("{saved}"));
            let mut b = Vec::new();
            assert!(super::super::item::encode_component(name, &v, &mut b), "{name}={saved}");
            assert_eq!(b, bytes(hex), "{name}={saved}");
            let mut r = Reader::new(&b);
            assert_eq!(super::super::item::decode_component(name, &mut r).unwrap(), v, "{name}={saved}");
            assert_eq!(r.remaining(), 0, "{name}={saved}");
        }
    }

    #[test]
    fn every_component_clients_know_has_a_wire_form() {
        // Read as one byte 0 after another: any answer but "unknown component" will do.
        let zeros = [0u8; 64];
        for id in 0.. {
            let Some(name) = super::super::item::component_name(id) else { break };
            if let Err(e) = super::super::item::decode_component(name, &mut Reader::new(&zeros)) {
                assert!(!e.0.contains("unknown component"), "{name}");
            }
        }
    }

    #[test]
    fn registries_match_the_ids_of_clients() {
        for (reg, name, id) in [("block", "dirt", 9), ("block", "oak_stairs", 244), ("entity_type", "acacia_boat", 0), ("attribute", "waypoint_receive_range", 39)] {
            assert_eq!(number(reg, name, None), Some(id), "{reg} {name}");
            assert_eq!(entry(reg, id, None).unwrap(), Tag::String(format!("minecraft:{name}")));
        }
        assert_eq!(sounds().0.len(), 2049);
    }
}
