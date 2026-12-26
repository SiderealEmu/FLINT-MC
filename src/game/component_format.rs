//! What the values of item components, item stacks and texts have to look like: vanilla's
//! codecs of `DataComponents`, `ItemStackTemplate`, `ComponentSerialization` and what they are
//! made of, as tables for `codec::read`.
//!
//! What comes out is a value as vanilla stores it: ids in full, numbers of the right kind,
//! nothing that says what is the case anyway.

use super::codec::{C, C::*, D, F, F::*, Read, either, floats, identifier, ints, list_of, map, read, read_fields, string};
use super::predicate::show;
use crate::command::args;
use crate::command::reader::{CmdError, Reader};
use crate::command::{selector, snbt};
use crate::data::items::COMPONENT_TYPES;
use crate::nbt::{Compound, Tag};

const DYE: C = Enum(&super::banner::DYES);
pub(super) const TEXT: C = C::Own(text);
pub(super) const TEMPLATE: C = C::Own(template);
pub(super) const PATCH: C = C::Own(patch);
const TEXTS: C = List(&TEXT);
/// `CustomData.COMPOUND_TAG_CODEC`: an object, or one written in a string.
const DATA: C = C::Own(data);
const ENTITY: C = C::Own(|t| typed_data(t, "entity_type"));
pub(super) const RGB: C = C::Own(rgb);
pub(super) const WHOLE_ARGB: C = C::Own(argb);
pub(super) const SOUND: C = Holder("sound_event", &Rec(&[Must("sound_id", Id), Lenient("range", Float)]));
const DAMAGE: C = Set("damage_type");
const PLAYER_NAME: C = Then(&StrOf(0, 16), |t| {
    let bad = t.as_str().is_some_and(|s| s.chars().any(|c| c as u32 <= 32 || c as u32 >= 127));
    if bad { Read::fail(format!("Player name contained disallowed characters: '{}'", t.as_str().unwrap_or_default())) } else { Read::ok(t) }
});
pub(super) const UUID: C = C::Own(|t| ints(t, 4));
/// `BeehiveBlockEntity.Occupant.LIST_CODEC`.
pub(super) const BEES: C = C::List(&C::Rec(&[Must("entity_data", ENTITY), Must("ticks_in_hive", C::Int), Must("min_ticks_in_hive", C::Int)]));
pub(super) const POS: C = C::Own(|t| ints(t, 3));

pub(super) const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];
pub(super) const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];
pub(super) const SLOTS: [&str; 11] = ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];
pub(super) const EXPLOSION: C = Rec(&[
    Must("shape", Enum(&SHAPES)),
    Or("colors", List(&Int), D::Nothing),
    Or("fade_colors", List(&Int), D::Nothing),
    Or("has_trail", Bool, D::Bool(false)),
    Or("has_twinkle", Bool, D::Bool(false)),
]);
const EFFECT_DETAILS: &[F] = &[
    Or("amplifier", UnsignedByte, D::Byte(0)),
    Or("duration", Int, D::Int(0)),
    Or("ambient", Bool, D::Bool(false)),
    Or("show_particles", Bool, D::Bool(true)),
    May("show_icon", Bool),
    May("hidden_effect", C::Own(hidden_effect)),
];
const EFFECT: C = Rec(&[Must("id", Named("mob_effect")), F::Own(effect_details)]);
/// (Potions copy their effects, and copies have no hidden ones.)
const PLAIN_EFFECT: C = Then(&EFFECT, |t| match t {
    Tag::Compound(mut c) => {
        c.remove("hidden_effect");
        Read::ok(Tag::Compound(c))
    }
    t => Read::ok(t),
});
const CONSUME_EFFECTS: C = List(&By("type", &Named("consume_effect_type"), |kind| match kind {
    "apply_effects" => &[Must("effects", List(&EFFECT)), Or("probability", FloatOf(0.0, 1.0), D::Float(1.0))],
    "remove_effects" => &[Must("effects", Set("mob_effect"))],
    "teleport_randomly" => &[Or("diameter", PositiveF, D::Float(16.0)), Or("directional_particles", Bool, D::Bool(true))],
    "play_sound" => &[Must("sound", SOUND)],
    _ => &[],
}));
const SWING: C = Rec(&[Or("type", Enum(&["none", "whack", "stab"]), D::Str("whack")), Or("duration", NotNegative, D::Int(6))]);
const SPEEDS: C = Rec(&[Must("max_duration_ticks", NotNegative), Or("min_speed", Float, D::Float(0.0)), Or("min_relative_speed", Float, D::Float(0.0))]);
const INT_NUMBER: C = C::Either(&Int, &Id);
const FLOAT_NUMBER: C = C::Either(&Float, &Id);
/// `Filterable`: a text with what a chat filter made of it, or only the text.
fn raw(t: Tag) -> Read {
    let mut c = Compound::new();
    c.insert("raw", t);
    Read::ok(Tag::Compound(c))
}
const PAGE: C = StrOf(0, 1024);
const TITLE: C = StrOf(0, 32);
pub(super) const TITLES: C = C::Either(&Rec(&[Must("raw", TITLE), May("filtered", TITLE)]), &Then(&TITLE, raw));
pub(super) const WRITABLE_PAGES: C = ListOf(&C::Either(&Rec(&[Must("raw", PAGE), May("filtered", PAGE)]), &Then(&PAGE, raw)), 0, 100);
pub(super) const WRITTEN_PAGES: C = List(&C::Either(&Rec(&[Must("raw", WRITTEN), May("filtered", WRITTEN)]), &Then(&WRITTEN, raw)));
const WRITTEN: C = Then(&TEXT, |t| {
    if crate::world::dimgen::to_json(&t).to_string().encode_utf16().count() > 32767 { Read::fail("Component was too large: greater than max size 32767") } else { Read::ok(t) }
});
const SIGN: C = Then(
    &Rec(&[
        Must("messages", ListOf(&TEXT, 4, 4)),
        Lenient("filtered_messages", ListOf(&TEXT, 4, 4)),
        Always("color", DYE, D::Str("black")),
        Always("has_glowing_text", Bool, D::Bool(false)),
    ]),
    |t| match t {
        // (Filtered lines like the raw ones are not kept.)
        Tag::Compound(mut c) => {
            if c.get("filtered_messages") == c.get("messages") {
                c.remove("filtered_messages");
            }
            Read::ok(Tag::Compound(c))
        }
        t => Read::ok(t),
    },
);
pub(super) const BOUNDS: C = Then(&C::Either(&Rec(&[May("min", Int), May("max", Int)]), &Int), |t| {
    let Tag::Compound(c) = &t else { return Read::ok(t) };
    match (c.int("min"), c.int("max")) {
        (Some(a), Some(b)) if a > b => Read::fail(format!("Swapped bounds in range: Optional[{a}] is higher than Optional[{b}]")),
        (Some(a), Some(b)) if a == b => Read::ok(Tag::Int(a as i32)),
        _ => Read::ok(t),
    }
});
pub(super) const DOUBLE_BOUNDS: C = Then(&C::Either(&Rec(&[May("min", Double), May("max", Double)]), &Double), |t| {
    let Tag::Compound(c) = &t else { return Read::ok(t) };
    match (c.float("min"), c.float("max")) {
        (Some(a), Some(b)) if a > b => {
            Read::fail(format!("Swapped bounds in range: Optional[{}] is higher than Optional[{}]", snbt::java_float(a, false), snbt::java_float(b, false)))
        }
        (Some(a), Some(b)) if a == b => Read::ok(Tag::Double(a)),
        _ => Read::ok(t),
    }
});
/// `NbtPredicate`: a string with an object in it, which an object is made into.
pub(super) const NBT_LIKE: C = Then(&C::Either(&C::Own(flattened), &C::Own(compound)), |t| Read::ok(Tag::String(crate::command::snbt::to_snbt(&t))));
const MATCHERS: &[F] = &[Or("components", C::Own(exact), D::Empty), Or("predicates", C::Own(predicates), D::Empty)];
pub(super) const STATE: C = Map(&Str, &C::Either(&Str, &Rec(&[May("min", Str), May("max", Str)])));
pub(super) const BLOCK_FIELDS: &[F] = &[May("blocks", Set("block")), May("state", STATE), May("nbt", NBT_LIKE), All(MATCHERS)];
const BLOCK_LIKE: C = Rec(BLOCK_FIELDS);
const BLOCKS: C = Compact(&NonEmpty(&List(&BLOCK_LIKE)), &BLOCK_LIKE);
const ITEM_LIKE: C = Rec(&[May("items", Set("item")), Or("count", BOUNDS, D::Empty), All(MATCHERS)]);
const PROPERTY: C = Rec(&[Must("name", StrOf(0, 64)), Must("value", StrOf(0, 32767)), May("signature", StrOf(0, 1024))]);
const PROPERTIES: C = Then(
    &C::Either(
        &Then(&Map(&Str, &List(&Str)), |t| {
            let n = t.as_compound().map_or(0, |c| c.0.len());
            if n > 16 { Read::fail(format!("Cannot have more than 16 properties, but was {n}")) } else { Read::ok(t) }
        }),
        &ListOf(&PROPERTY, 0, 16),
    ),
    |t| {
        let Tag::Compound(c) = t else { return Read::ok(t) };
        let mut out = Vec::new();
        for (name, values) in c.0 {
            for v in values.as_list().unwrap_or_default() {
                let mut p = Compound::new();
                p.insert("name", Tag::String(name.clone()));
                p.insert("value", v.clone());
                out.push(Tag::Compound(p));
            }
        }
        Read::ok(list_of(out))
    },
);
const SKIN: &[F] = &[May("texture", Id), May("cape", Id), May("elytra", Id), May("model", Enum(&["slim", "wide"]))];
const PROFILE: C = C::Either(
    &Rec(&[F::Own(who), All(SKIN)]),
    &Then(&PLAYER_NAME, |t| {
        let mut c = Compound::new();
        c.insert("name", t);
        Read::ok(Tag::Compound(c))
    }),
);

/// `CollectionPredicate`: which things a list holds, how many of a kind and in all.
macro_rules! collection {
    ($of:expr) => {
        Rec(&[May("contains", List(&$of)), May("count", List(&Rec(&[Must("test", $of), Must("count", BOUNDS)]))), May("size", BOUNDS)])
    };
}
const ENCHANTED: C = List(&Rec(&[May("enchantments", Set("enchantment")), Or("levels", BOUNDS, D::Empty)]));
const EXPLODES: C = Rec(&[May("shape", Enum(&SHAPES)), May("has_twinkle", Bool), May("has_trail", Bool)]);
const EFFECT_LIKE: C = Map(
    &Named("mob_effect"),
    &Rec(&[Or("amplifier", BOUNDS, D::Empty), Or("duration", BOUNDS, D::Empty), May("ambient", Bool), May("visible", Bool)]),
);
const HOLDS: C = Rec(&[May("items", collection!(C::Own(item_like)))]);

/// The format of what is asked of a component (`DataComponentPredicates`); of the kinds
/// that have no test of their own nothing is asked but that they are there.
fn test_format(name: &str) -> &'static C {
    match name {
        "count" => &BOUNDS,
        "damage" => &Rec(&[Or("durability", BOUNDS, D::Empty), Or("damage", BOUNDS, D::Empty)]),
        "enchantments" | "stored_enchantments" => &ENCHANTED,
        "potion_contents" => &Rec(&[May("potions", Set("potion")), May("effects", collection!(EFFECT_LIKE))]),
        "custom_data" => &NBT_LIKE,
        "container" | "bundle_contents" => &HOLDS,
        "firework_explosion" => &EXPLODES,
        "fireworks" => &Rec(&[May("explosions", collection!(EXPLODES)), Or("flight_duration", BOUNDS, D::Empty)]),
        "writable_book_content" => &Rec(&[May("pages", collection!(Str))]),
        "written_book_content" => &Rec(&[
            May("pages", collection!(TEXT)),
            May("author", Str),
            May("title", Str),
            Or("generation", BOUNDS, D::Empty),
            May("resolved", Bool),
        ]),
        "attribute_modifiers" => &Rec(&[May(
            "modifiers",
            collection!(Rec(&[
                May("attribute", Set("attribute")),
                May("id", Id),
                Or("amount", DOUBLE_BOUNDS, D::Empty),
                May("operation", Enum(&OPERATIONS)),
                May("slot", Enum(&SLOTS)),
            ])),
        )]),
        "trim" => &Rec(&[May("material", Set("trim_material")), May("pattern", Set("trim_pattern"))]),
        "jukebox_playable" => &Rec(&[May("song", Set("jukebox_song"))]),
        "villager/variant" => &Set("villager_type"),
        _ => &Unit,
    }
}

/// Read what is asked of a component (`name~value` in an item predicate).
pub fn test(name: &str, v: &Tag) -> Read {
    read(test_format(name), v)
}

/// Read a whole `ItemPredicate`.
pub fn item_like(t: &Tag) -> Read {
    read(&ITEM_LIKE, t)
}

/// The format of a component's value. None: one that is never stored.
fn format(name: &str) -> Option<&'static C> {
    Some(match name {
        "custom_data" | "bucket_entity_data" => &DATA,
        "max_stack_size" => &IntIn(1, 99),
        "max_damage" => &Positive,
        "damage" | "repair_cost" => &NotNegative,
        "unbreakable" | "intangible_projectile" | "glider" | "waxed" => &Unit,
        "use_effects" => {
            &Rec(&[Or("can_sprint", Bool, D::Bool(false)), Or("interact_vibrations", Bool, D::Bool(true)), Or("speed_multiplier", FloatOf(0.0, 1.0), D::Float(0.2))])
        }
        "custom_name" | "item_name" => &TEXT,
        "minimum_attack_charge" => &FloatIn(0.0, 1.0),
        "damage_type" => &Reg("damage_type"),
        "item_model" | "tooltip_style" | "note_block_sound" => &Id,
        "lore" => &ListOf(&TEXT, 0, 256),
        "rarity" => &Enum(&["common", "uncommon", "rare", "epic"]),
        "enchantments" | "stored_enchantments" => &Map(&Reg("enchantment"), &IntOf(1, 255)),
        "can_place_on" | "can_break" => &BLOCKS,
        "attribute_modifiers" => &List(&Rec(&[
            Must("type", Named("attribute")),
            Must("id", Id),
            Must("amount", Double),
            Must("operation", Enum(&OPERATIONS)),
            Or("slot", Enum(&SLOTS), D::Str("any")),
            Or(
                "display",
                By("type", &Enum(&["default", "hidden", "override"]), |kind| if kind == "override" { &[Must("value", TEXT)] } else { &[] }),
                D::Tag(|| {
                    let mut c = Compound::new();
                    c.insert("type", Tag::String("default".into()));
                    Tag::Compound(c)
                }),
            ),
        ])),
        "custom_model_data" => {
            &Rec(&[Or("floats", List(&Float), D::Nothing), Or("flags", List(&Bool), D::Nothing), Or("strings", List(&Str), D::Nothing), Or("colors", List(&RGB), D::Nothing)])
        }
        "tooltip_display" => &Rec(&[
            Or("split_lines", Bool, D::Bool(true)),
            Or("hide_tooltip", Bool, D::Bool(false)),
            Or("hidden_components", Then(&List(&Named("data_component_type")), |t| Read::ok(once(t))), D::Nothing),
        ]),
        "enchantment_glint_override" => &Bool,
        "food" => &Rec(&[Must("nutrition", NotNegative), Must("saturation", Float), Or("can_always_eat", Bool, D::Bool(false))]),
        "consumable" => &Rec(&[
            Or("consume_seconds", NotNegativeF, D::Float(1.6)),
            Or(
                "animation",
                Enum(&["none", "eat", "drink", "block", "bow", "trident", "crossbow", "spyglass", "toot_horn", "brush", "bundle", "spear"]),
                D::Str("eat"),
            ),
            May("sound", SOUND),
            Or("has_consume_particles", Bool, D::Bool(true)),
            Or("on_consume_effects", CONSUME_EFFECTS, D::Nothing),
        ]),
        "use_remainder" | "sulfur_cube_content" => &TEMPLATE,
        "use_cooldown" => &Rec(&[Must("seconds", PositiveF), May("cooldown_group", Id)]),
        "damage_resistant" => &Rec(&[Must("types", DAMAGE)]),
        "tool" => &Rec(&[
            Must("rules", List(&Rec(&[Must("blocks", Set("block")), May("speed", PositiveF), May("correct_for_drops", Bool)]))),
            Or("default_mining_speed", Float, D::Float(1.0)),
            Or("damage_per_block", NotNegative, D::Int(1)),
            Or("can_destroy_blocks_in_creative", Bool, D::Bool(true)),
        ]),
        "weapon" => &Rec(&[Or("item_damage_per_attack", NotNegative, D::Int(1)), Or("disable_blocking_for_seconds", NotNegativeF, D::Float(0.0))]),
        "attack_range" => &Rec(&[
            Or("min_reach", FloatIn(0.0, 64.0), D::Float(0.0)),
            Or("max_reach", FloatIn(0.0, 64.0), D::Float(3.0)),
            Or("min_creative_reach", FloatIn(0.0, 64.0), D::Float(0.0)),
            Or("max_creative_reach", FloatIn(0.0, 64.0), D::Float(5.0)),
            Or("hitbox_margin", FloatIn(0.0, 1.0), D::Float(0.3)),
            Or("mob_factor", FloatOf(0.0, 2.0), D::Float(1.0)),
        ]),
        "enchantable" => &Rec(&[Must("value", Positive)]),
        "equippable" => &Rec(&[
            Must("slot", Enum(&["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"])),
            May("equip_sound", SOUND),
            May("asset_id", Id),
            May("camera_overlay", Id),
            May("allowed_entities", Set("entity_type")),
            Or("dispensable", Bool, D::Bool(true)),
            Or("swappable", Bool, D::Bool(true)),
            Or("damage_on_hurt", Bool, D::Bool(true)),
            Or("equip_on_interact", Bool, D::Bool(false)),
            Or("can_be_sheared", Bool, D::Bool(false)),
            May("shearing_sound", SOUND),
        ]),
        "repairable" => &Rec(&[Must("items", Set("item"))]),
        "death_protection" => &Rec(&[Or("death_effects", CONSUME_EFFECTS, D::Nothing)]),
        "blocks_attacks" => &Rec(&[
            Or("block_delay_seconds", NotNegativeF, D::Float(0.0)),
            Or("disable_cooldown_scale", NotNegativeF, D::Float(1.0)),
            Or(
                "damage_reductions",
                List(&Rec(&[Or("horizontal_blocking_angle", PositiveF, D::Float(90.0)), May("type", DAMAGE), Must("base", Float), Must("factor", Float)])),
                D::Tag(|| list_of(vec![numbers(&[("base", 0.0), ("factor", 1.0)])])),
            ),
            Or(
                "item_damage",
                Rec(&[Must("threshold", NotNegativeF), Must("base", Float), Must("factor", Float)]),
                D::Tag(|| numbers(&[("threshold", 1.0), ("base", 0.0), ("factor", 1.0)])),
            ),
            May("bypassed_by", DAMAGE),
            May("block_sound", SOUND),
            May("disabled_sound", SOUND),
        ]),
        "piercing_weapon" => {
            &Rec(&[Or("deals_knockback", Bool, D::Bool(true)), Or("dismounts", Bool, D::Bool(false)), May("sound", SOUND), May("hit_sound", SOUND)])
        }
        "kinetic_weapon" => &Rec(&[
            Or("contact_cooldown_ticks", NotNegative, D::Int(10)),
            Or("delay_ticks", NotNegative, D::Int(0)),
            May("dismount_conditions", SPEEDS),
            May("knockback_conditions", SPEEDS),
            May("damage_conditions", SPEEDS),
            Or("forward_movement", Float, D::Float(0.0)),
            Or("damage_multiplier", Float, D::Float(1.0)),
            May("sound", SOUND),
            May("hit_sound", SOUND),
        ]),
        "attack_animation" | "interact_animation" => &SWING,
        "block_transformer" => &Reg("block_transformer"),
        "villager_food" => &Rec(&[Must("nutrition", Positive)]),
        "dispense_behavior" => &Holder("dispense_behavior", &DISPENSES),
        "dye" | "base_color" | "wolf/collar" | "cat/collar" | "sheep/color" | "shulker/color" | "cushion/color" | "tropical_fish/base_color" | "tropical_fish/pattern_color" => &DYE,
        "dyed_color" => &RGB,
        "map_id" => &Int,
        "map_decorations" => &Map(&Str, &Rec(&[Must("type", Named("map_decoration_type")), Must("x", Double), Must("z", Double), Must("rotation", Float)])),
        "charged_projectiles" => &ListOf(&TEMPLATE, 0, 1024),
        "bundle_contents" => &List(&TEMPLATE),
        "potion_contents" => &C::Either(
            &Rec(&[
                May("potion", Named("potion")),
                May("custom_color", Int),
                Or("custom_effects", List(&PLAIN_EFFECT), D::Nothing),
                May("custom_name", Str),
            ]),
            &Then(&Named("potion"), |t| {
                let mut c = Compound::new();
                c.insert("potion", t);
                Read::ok(Tag::Compound(c))
            }),
        ),
        "potion_duration_scale" => &NotNegativeF,
        "suspicious_stew_effects" => &List(&Rec(&[Must("id", Named("mob_effect")), LenientOr("duration", Int, D::Int(160))])),
        "writable_book_content" => {
            &Rec(&[Or("pages", WRITABLE_PAGES, D::Nothing)])
        }
        "written_book_content" => &Rec(&[
            Must("title", TITLES),
            Must("author", Str),
            Or("generation", IntIn(0, 3), D::Int(0)),
            Or("pages", WRITTEN_PAGES, D::Nothing),
            Or("resolved", Bool, D::Bool(false)),
        ]),
        "trim" => &Rec(&[
            Must("material", TRIM_MATERIAL),
            Must("pattern", TRIM_PATTERN),
        ]),
        "provides_trim_material" => &TRIM_MATERIAL,
        "debug_stick_state" => &C::Own(stick_state),
        "entity_data" => &ENTITY,
        "block_entity_data" => &C::Own(|t| typed_data(t, "block_entity_type")),
        "instrument" => &Holder("instrument", &INSTRUMENT),
        "ominous_bottle_amplifier" => &IntIn(0, 4),
        "jukebox_playable" => &Reg("jukebox_song"),
        "provides_banner_patterns" => &Set("banner_pattern"),
        "recipes" => &List(&Id),
        "lodestone_tracker" => &Rec(&[May("target", Rec(&[Must("dimension", Id), Must("pos", POS)])), Or("tracked", Bool, D::Bool(true))]),
        "firework_explosion" => &EXPLOSION,
        "fireworks" => &Rec(&[Or("flight_duration", UnsignedByte, D::Byte(0)), Or("explosions", ListOf(&EXPLOSION, 0, 256), D::Nothing)]),
        "profile" => &PROFILE,
        "banner_patterns" => &DYES_AND_PATTERNS,
        "pot_decorations" => &Rec(&[May("back", TEMPLATE), May("left", TEMPLATE), May("right", TEMPLATE), May("front", TEMPLATE)]),
        "container" => &Then(&ListOf(&Rec(&[Must("slot", IntOf(0, 255)), Must("item", TEMPLATE)]), 0, 256), |t| Read::ok(slots(t))),
        "block_state" => &Map(&Str, &Str),
        "bees" => &BEES,
        "lock" => &C::Own(item_like),
        "container_loot" => &Rec(&[Must("loot_table", Id), Or("seed", Long, D::Long(0))]),
        "break_sound" => &SOUND,
        "compostable" => &Rec(&[Must("layers", INT_NUMBER)]),
        "cooking_fuel" => &Rec(&[Must("burn_time", INT_NUMBER), Must("speed_multiplier", FLOAT_NUMBER)]),
        "brewing_fuel" => &Rec(&[Must("uses", INT_NUMBER), Must("speed_multiplier", FLOAT_NUMBER)]),
        "mob_visibility" => &Rec(&[Must("targeting_entity_types", Set("entity_type")), Must("visibility", FloatIn(0.0, 10.0))]),
        "villager/variant" => &Reg("villager_type"),
        "wolf/variant" => &Reg("wolf_variant"),
        "wolf/sound_variant" => &Reg("wolf_sound_variant"),
        "fox/variant" => &Enum(&["red", "snow"]),
        "salmon/size" => &Enum(&["small", "medium", "large"]),
        "parrot/variant" => &Enum(&["red_blue", "blue", "green", "yellow_blue", "gray"]),
        "tropical_fish/pattern" => {
            &Enum(&["kob", "sunstreak", "snooper", "dasher", "brinely", "spotty", "flopper", "stripey", "glitter", "blockfish", "betty", "clayfish"])
        }
        "mooshroom/variant" => &Enum(&["red", "brown"]),
        "rabbit/variant" => &Enum(&["brown", "white", "black", "white_splotched", "gold", "salt", "evil"]),
        "pig/variant" => &Reg("pig_variant"),
        "pig/sound_variant" => &Reg("pig_sound_variant"),
        "cow/variant" => &Reg("cow_variant"),
        "cow/sound_variant" => &Reg("cow_sound_variant"),
        "chicken/variant" => &Reg("chicken_variant"),
        "chicken/sound_variant" => &Reg("chicken_sound_variant"),
        "zombie_nautilus/variant" => &Reg("zombie_nautilus_variant"),
        "frog/variant" => &Reg("frog_variant"),
        "horse/variant" => &Enum(&["white", "creamy", "chestnut", "brown", "black", "gray", "dark_brown"]),
        "painting/variant" => &Reg("painting_variant"),
        "llama/variant" => &Enum(&["creamy", "white", "brown", "gray"]),
        "axolotl/variant" => &Enum(&["lucy", "wild", "gold", "cyan", "blue"]),
        "cat/variant" => &Reg("cat_variant"),
        "cat/sound_variant" => &Reg("cat_sound_variant"),
        "provides_pottery_pattern" => &Reg("decorated_pot_pattern"),
        "sign_text_front" | "sign_text_back" => &SIGN,
        _ => return None,
    })
}

/// The layers of a banner.
pub(super) const DYES_AND_PATTERNS: C =
    List(&Rec(&[Must("pattern", Holder("banner_pattern", &BANNER_PATTERN)), Must("color", DYE)]));
pub(super) const BANNER_PATTERN: C = Rec(&[Must("asset_id", Id), Must("translation_key", Str)]);
pub(super) const TRIM_PATTERN: C = Holder("trim_pattern", &A_TRIM_PATTERN);
pub(super) const A_TRIM_PATTERN: C = Rec(&[Must("asset_id", Id), Must("description", TEXT), Always("decal", Bool, D::Bool(false))]);
const TRIM_MATERIAL: C = Holder("trim_material", &A_TRIM_MATERIAL);
pub(super) const A_TRIM_MATERIAL: C = Rec(&[Must("palette_id", Id), Must("description", TEXT)]);

/// Whether items can be given a component (the others are only sent, `isTransient`).
pub fn is_stored(name: &str) -> bool {
    format(name).is_some()
}

/// Read a component's value (its name without `minecraft:`).
pub fn component(name: &str, v: &Tag) -> Read {
    match format(name) {
        Some(c) => read(c, v),
        None => Read::fail(format!("'minecraft:{name}' is not a persistent component")),
    }
}

/// `DataComponentPatch`: the components set, and with a `!` the ones taken away.
pub fn patch(t: &Tag) -> Read {
    let key = |k: &str| {
        let (no, name) = k.strip_prefix('!').map_or(("", k), |n| ("!", n));
        let id = identifier(name).ok();
        match id.as_deref().and_then(|i| i.strip_prefix("minecraft:")).filter(|n| COMPONENT_TYPES.contains(n)) {
            None => Read::fail(format!("No component with type: '{}'", id.as_deref().unwrap_or("null"))),
            Some(n) if !is_stored(n) => Read::fail(format!("'minecraft:{n}' is not a persistent component")),
            Some(n) => Read::ok(format!("{no}minecraft:{n}")),
        }
    };
    map(
        t,
        key,
        |k, v| match k.strip_prefix('!') {
            Some(_) => read(&Unit, v),
            None => component(k.trim_start_matches("minecraft:"), v),
        },
        true,
        |k| format!("PatchKey[type={}, removed={}]", k.trim_start_matches('!'), k.starts_with('!')),
    )
    .map(|t| {
        // One that is both given and taken away: the later counts.
        let Tag::Compound(mut c) = t else { return t };
        let other = |k: &str| k.strip_prefix('!').map_or_else(|| format!("!{k}"), str::to_string);
        for i in (0..c.0.len()).rev() {
            if c.0[i + 1..].iter().any(|(k, _)| *k == other(&c.0[i].0)) {
                c.0.remove(i);
            }
        }
        Tag::Compound(c)
    })
}

/// `DataComponentExactPredicate`: components to be just so.
pub fn exact(t: &Tag) -> Read {
    let key = |k: &str| {
        read(&Named("data_component_type"), &Tag::String(k.into())).then(|t| {
            let id = t.as_str().unwrap_or_default().to_string();
            if is_stored(id.trim_start_matches("minecraft:")) { Read::ok(id) } else { Read::fail(format!("Encountered transient component {id}")) }
        })
    };
    map(t, key, |k, v| component(k.trim_start_matches("minecraft:"), v), true, str::to_string)
}

/// The tests of components (`DataComponentPredicate`), and components that only have to be there.
pub fn predicates(t: &Tag) -> Read {
    let key = |k: &str| {
        let k = Tag::String(k.into());
        let r = either(read(&Named("data_component_predicate_type"), &k), || read(&Named("data_component_type"), &k));
        r.map(|t| t.as_str().unwrap_or_default().to_string())
    };
    map(t, key, |k, v| test(k.trim_start_matches("minecraft:"), v), true, str::to_string)
}

/// `ItemStackTemplate`'s fields.
const STACK: &[F] = &[Must("id", ITEM), Or("count", IntIn(1, 99), D::Int(1)), Or("components", C::Own(patch), D::Empty)];
pub(super) const ITEM: C = Then(&Named("item"), |t| if t.as_str() == Some("minecraft:air") { Read::fail("Item must not be minecraft:air") } else { Read::ok(t) });

/// `ItemStackTemplate`: an item with its count and components, or only its id.
pub fn template(t: &Tag) -> Read {
    either(read(&Rec(STACK), t), || {
        read(&ITEM, t).map(|id| {
            let mut c = Compound::new();
            c.insert("id", id);
            Tag::Compound(c)
        })
    })
}

fn numbers(l: &[(&str, f32)]) -> Tag {
    let mut c = Compound::new();
    for (k, v) in l {
        c.insert(*k, Tag::Float(*v));
    }
    Tag::Compound(c)
}

/// A list's elements, each once.
fn once(t: Tag) -> Tag {
    let Tag::List(ty, l) = t else { return t };
    let mut out: Vec<Tag> = Vec::new();
    for e in l {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Tag::List(ty, out)
}

/// A container's slots in order; what is put into one last is in it.
fn slots(t: Tag) -> Tag {
    let Tag::List(ty, l) = t else { return t };
    let at = |t: &Tag| t.as_compound().and_then(|c| c.int("slot")).unwrap_or(0);
    let mut out: Vec<Tag> = Vec::new();
    for e in l {
        match out.binary_search_by_key(&at(&e), at) {
            Ok(i) => out[i] = e,
            Err(i) => out.insert(i, e),
        }
    }
    Tag::List(ty, out)
}

pub(super) fn compound(t: &Tag) -> Read {
    match t {
        Tag::Compound(_) if super::codec::is_json() => Read::ok(smallest(t)),
        Tag::Compound(_) => Read::ok(t.clone()),
        _ => Read::fail(format!("Not a compound tag: {}", crate::command::snbt::to_snbt(&if super::codec::is_json() { smallest(t) } else { t.clone() }))),
    }
}

/// Data as it comes out of a JSON file, where a number does not say what kind it is: each is of
/// the smallest kind that holds it (`JsonOps.convertTo`).
pub(crate) fn smallest(t: &Tag) -> Tag {
    let whole = |n: i64| match (i8::try_from(n), i16::try_from(n), i32::try_from(n)) {
        (Ok(n), ..) => Tag::Byte(n),
        (_, Ok(n), _) => Tag::Short(n),
        (_, _, Ok(n)) => Tag::Int(n),
        _ => Tag::Long(n),
    };
    match t {
        Tag::Int(n) => whole(*n as i64),
        Tag::Long(n) => whole(*n),
        Tag::Double(d) if d.fract() == 0.0 && (-(2f64.powi(63))..2f64.powi(63)).contains(d) => whole(*d as i64),
        Tag::Double(d) if *d as f32 as f64 == *d => Tag::Float(*d as f32),
        Tag::List(_, l) => super::codec::list_of(l.iter().map(smallest).collect()),
        Tag::Compound(c) => Tag::Compound(Compound::of(c.0.iter().map(|(k, v)| (k.clone(), smallest(v))).collect())),
        t => t.clone(),
    }
}

/// An object written in a string (`TagParser.FLATTENED_CODEC`).
fn flattened(t: &Tag) -> Read {
    string(t).then(|s| match snbt::parse_str(&s) {
        Ok(t @ Tag::Compound(_)) => Read::ok(t),
        Ok(t) => Read::fail(format!("Expected compound tag, got {}", crate::command::snbt::to_snbt(&t))),
        Err(e) => Read::fail(syntax_message(&e)),
    })
}

/// A value of item data as a string that `predicate::json_tag` makes the same value of: what a
/// file says goes on as JSON, which has only one kind of number.
pub(super) fn kept(r: Read) -> Read {
    r.map(|t| super::predicate::typed(&t))
}

/// `TagParser.LENIENT_CODEC`: the same the other way round, which shows in what is said.
pub(super) fn nbt_like(t: &Tag) -> Read {
    either(flattened(t), || compound(t))
}

fn data(t: &Tag) -> Read {
    either(compound(t), || flattened(t))
}

/// `TypedEntityData`: an object that says what it is the data of.
fn typed_data(t: &Tag, reg: &'static str) -> Read {
    data(t).then(|t2| {
        let Tag::Compound(mut c) = t2 else { return Read::fail("") };
        let Some(id) = c.get("id") else { return Read::fail(format!("Expected 'id' field in {}", show(t))) };
        read(&Named(reg), id).map(|id| {
            c.insert("id", id);
            Tag::Compound(c)
        })
    })
}

/// `CommandSyntaxException.getMessage`.
pub fn syntax_message(e: &CmdError) -> String {
    let mut s = e.msg().to_plain();
    if let Some(input) = &e.input {
        let at = e.cursor.min(input.len());
        let near: String = input[at.saturating_sub(10)..at].iter().collect();
        s.push_str(&format!(" at position {}: {}{near}<--[HERE]", e.cursor, if at > 10 { "..." } else { "" }));
    }
    s
}

/// A string that is read as part of a command would be (`CompilableString`).
fn compiled<T>(t: &Tag, what: &str, parse: impl FnOnce(&mut Reader) -> Result<T, CmdError>) -> Read {
    string(t).then(|s| {
        let mut r = Reader::new(&s);
        let got = parse(&mut r).and_then(|_| {
            if !r.can_read() {
                return Ok(());
            }
            Err(CmdError::tr("command.trailing_data", vec![crate::command::reader::t(format!("{}[{}]", r.slice(0, r.pos), r.remaining()))]))
        });
        match got {
            Ok(()) => Read::ok(Tag::String(s)),
            Err(e) => Read::fail(format!("Invalid {what}: {s}: {}", syntax_message(&e))),
        }
    })
}

/// `RGB_COLOR_CODEC`: a number, or red, green and blue from 0 to 1.
fn rgb(t: &Tag) -> Read {
    either(read(&Int, t), || floats(t, 3).map(|v| Tag::Int(colour(1.0, v[0], v[1], v[2]))))
}

/// `Waypoint.Icon.CODEC`, as an entity keeps it (`locator_bar_icon`): a colour that is none is left
/// out, and there is nothing to keep of a mark without a style, or that is the usual one.
pub fn waypoint_icon(c: &Compound) -> Option<Compound> {
    let style = super::codec::id(c.get("style")?).val?;
    let color = c.get("color").and_then(|t| rgb(t).val);
    if color.is_none() && style == "minecraft:default" {
        return None;
    }
    Some(Compound::of([Some(("style".into(), Tag::String(style))), color.map(|v| ("color".into(), v))].into_iter().flatten().collect()))
}

fn argb(t: &Tag) -> Read {
    either(read(&Int, t), || floats(t, 4).map(|v| Tag::Int(colour(v[3], v[0], v[1], v[2]))))
}

/// `ARGB.colorFromFloat`.
fn colour(a: f32, r: f32, g: f32, b: f32) -> i32 {
    let c = |v: f32| (v * 255.0).floor() as i32 & 0xff;
    c(a) << 24 | c(r) << 16 | c(g) << 8 | c(b)
}

fn effect_details(c: &Compound) -> Read<Compound> {
    read_fields(EFFECT_DETAILS, c).map(|mut c| {
        // The icon is shown when the particles are, unless it says otherwise, and that is stored.
        if c.get("show_icon").is_none() {
            let on = c.get("show_particles").is_none();
            c.insert("show_icon", Tag::Byte(on as i8));
        }
        c
    })
}

fn hidden_effect(t: &Tag) -> Read {
    match t {
        Tag::Compound(c) => effect_details(c).map(Tag::Compound),
        _ => super::codec::not("a map", t),
    }
}

/// `DebugStickState`: the property a debug stick has chosen for a block.
fn stick_state(t: &Tag) -> Read {
    let key = |k: &str| read(&Named("block"), &Tag::String(k.into())).map(|t| t.as_str().unwrap_or_default().to_string());
    let value = |block: &str, v: &Tag| {
        string(v).then(|name| {
            let r = crate::data::blocks::registry();
            let has = r.block(block.trim_start_matches("minecraft:")).is_some_and(|b| b.props.iter().any(|p| p.name == name));
            if has { Read::ok(Tag::String(name)) } else { Read::fail(format!("No property on {block} with name: {name}")) }
        })
    };
    map(t, key, value, true, |k| format!("Reference{{ResourceKey[minecraft:block / {k}]=Block{{{k}}}}}"))
}

pub(super) const INSTRUMENT: C = Rec(&[
    Must("sound_event", SOUND),
    Must("use_duration", NotNegativeF),
    Must("range", PositiveF),
    Or("durability_damage", NotNegative, D::Int(0)),
    Must("description", TEXT),
]);

/// A dispenser's ways with an item, written out.
pub(super) const DISPENSES: C = List(&DISPENSE);
const DISPENSE: C = By("type", &Named("dispense_behavior_type"), |kind| match kind {
    "shoot_projectile" => &[
        Must("offset", C::Own(|t| {
            read(&List(&Double), t).then(|v| if v.as_list().is_some_and(|l| l.len() == 3) { Read::ok(v) } else { Read::fail("Input is not a list of 3 elements") })
        })),
        Must("scale", Double),
        Must("uncertainty", FloatIn(0.0, 128.0)),
        Must("power", FloatIn(0.0, 128.0)),
        May("sound", Rec(&[Must("sound", SOUND), Must("volume", FLOATS), Must("pitch", FLOATS)])),
    ],
    "transform_block" => &[Must("transformer", Reg("block_transformer"))],
    _ => &[],
});

/// `FloatProviders.CODEC`: a number, or a way to draw one.
pub(super) const FLOATS: C = Either(&Float, &Then(
    &By("type", &Named("float_provider_type"), |kind| match kind {
        "constant" => &[Must("value", Float)],
        "uniform" => &[Must("min_inclusive", Float), Must("max_exclusive", Float)],
        "clamped_normal" => &[Must("mean", Float), Must("deviation", Float), Must("min", Float), Must("max", Float)],
        _ => &[Must("min", Float), Must("max", Float), Must("plateau", Float)],
    }),
    float_provider,
));

fn float_provider(t: Tag) -> Read {
    let Tag::Compound(c) = &t else { return Read::ok(t) };
    let n = |k: &str| c.float(k).unwrap_or(0.0) as f32;
    let shown = |k: &str| snbt::java_float(n(k) as f64, true);
    let span = || format!("[{}, {}]", shown("min"), shown("max"));
    let wrong = match c.str("type").unwrap_or_default() {
        // One that always gives the same is written as the number.
        "minecraft:constant" => return Read::ok(c.get("value").cloned().unwrap_or(Tag::Float(0.0))),
        "minecraft:uniform" if n("max_exclusive") <= n("min_inclusive") => format!("Max must be larger than min, min: {}, max: {}", shown("min_inclusive"), shown("max_exclusive")),
        "minecraft:clamped_normal" | "minecraft:trapezoid" if n("max") < n("min") => format!("Max must be larger than min: {}", span()),
        "minecraft:trapezoid" if n("plateau") > n("max") - n("min") => format!("Plateau can at most be the full span: {}", span()),
        _ => return Read::ok(t),
    };
    Read::fail(wrong)
}

/// Whose head it is: a player with id and name, or what there is of one.
fn who(c: &Compound) -> Read<Compound> {
    let full = read_fields(&[Must("id", UUID), Must("name", PLAYER_NAME), Or("properties", PROPERTIES, D::Nothing)], c);
    if full.err.is_none() {
        return full;
    }
    let part = read_fields(&[May("name", PLAYER_NAME), May("id", UUID), Or("properties", PROPERTIES, D::Nothing)], c);
    if part.err.is_none() {
        return part;
    }
    let val = if full.val.is_some() { part.val } else { None };
    Read { val, err: Some(format!("{}; {}", part.err.unwrap_or_default(), full.err.unwrap_or_default())) }
}

// ---------------------------------------------------------------------------------------
// Texts.

const STYLE: &[F] = &[
    May("color", C::Own(text_color)),
    May("shadow_color", C::Own(argb)),
    May("bold", Bool),
    May("italic", Bool),
    May("underlined", Bool),
    May("strikethrough", Bool),
    May("obfuscated", Bool),
    May("click_event", CLICK),
    May("hover_event", HOVER),
    May("insertion", Str),
    May("font", Id),
];
const CHAT: C = Then(&Str, |t| match t.as_str().and_then(|s| s.chars().find(|&c| c == '\u{a7}' || c < ' ' || c == '\u{7f}')) {
    Some(c) => Read::fail(format!("Disallowed chat character: '{c}'")),
    None => Read::ok(t),
});
const CLICK_KIND: C = Then(&Enum(&["open_url", "open_file", "run_command", "suggest_command", "show_dialog", "change_page", "copy_to_clipboard", "custom"]), |t| {
    if t.as_str() == Some("open_file") { Read::fail("Click event type not allowed: OPEN_FILE") } else { Read::ok(t) }
});
const CLICK: C = By("action", &CLICK_KIND, CLICK_FIELDS);
pub(super) const CLICK_FIELDS: fn(&str) -> &'static [F] = |kind| match kind {
    "open_url" => &[Must("url", C::Own(url))],
    "run_command" | "suggest_command" => &[Must("command", CHAT)],
    "show_dialog" => &[Must("dialog", Holder("dialog", &C::Own(super::dialog_format::dialog)))],
    "change_page" => &[Must("page", Positive)],
    "copy_to_clipboard" => &[Must("value", Str)],
    _ => &[Must("id", Id), May("payload", C::Own(|t| Read::ok(t.clone())))],
};
const HOVER: C = By("action", &Enum(&["show_text", "show_item", "show_entity"]), |kind| match kind {
    "show_text" => &[Must("value", TEXT)],
    "show_item" => STACK,
    _ => &[Must("id", Named("entity_type")), Must("uuid", C::Own(uuid)), May("name", TEXT)],
});
const SELECTOR: C = C::Own(|t| compiled(t, "selector component", |r| selector::parse(r, true)));

/// `UUIDUtil.LENIENT_CODEC`: four ints, or the usual text.
fn uuid(t: &Tag) -> Read {
    either(ints(t, 4), || {
        string(t).then(|s| match snbt::java_uuid(&s) {
            Ok(u) => Read::ok(snbt::uuid_tag(&u)),
            Err(e) => Read::fail(format!("Invalid UUID {s}: {e}")),
        })
    })
}

const COLOURS: [&str; 16] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

/// `TextColor.parseColor`.
fn text_color(t: &Tag) -> Read {
    string(t).then(|s| match s.strip_prefix('#') {
        Some(hex) => match i32::from_str_radix(hex, 16) {
            Ok(v) if (0..=0xffffff).contains(&v) => Read::ok(Tag::String(format!("#{v:06X}"))),
            Ok(_) => Read::fail(format!("Color value out of range: {s}")),
            Err(_) => Read::fail(format!("Invalid color value: {s}")),
        },
        None if COLOURS.contains(&s.as_str()) => Read::ok(Tag::String(s)),
        None => Read::fail(format!("Invalid color name: {s}")),
    })
}

/// A link that players may be shown (`Util.parseAndValidateUntrustedUri`).
fn url(t: &Tag) -> Read {
    string(t).then(|s| match uri_scheme(&s) {
        Err((what, at)) => Read::fail(format!("{what} at index {}: {s}", s[..at].encode_utf16().count())),
        Ok(None) => Read::fail(format!("Missing protocol in URI: {s}: {s}")),
        Ok(Some(p)) if !["http", "https"].contains(&p.to_ascii_lowercase().as_str()) => Read::fail(format!("Unsupported protocol in URI: {s}: {s}")),
        Ok(Some(_)) => Read::ok(Tag::String(s)),
    })
}

/// Whether a text is a `java.net.URI`, and its scheme: else what is wrong and where.
fn uri_scheme(s: &str) -> Result<Option<&str>, (String, usize)> {
    const UNRESERVED: &str = "-_.!~*'()";
    // The first character from `from` on that is none of these (letters and digits always are).
    let check = |from: usize, to: usize, more: &str, escapes: bool, what: &str| {
        let mut at = from;
        while let Some(c) = s[at..to].chars().next() {
            let fits = match c {
                '%' if escapes => {
                    if s.as_bytes().get(at + 1..at + 3).is_none_or(|h| at + 3 > to || !h.iter().all(u8::is_ascii_hexdigit)) {
                        return Err(("Malformed escape pair".to_string(), at));
                    }
                    at += 2;
                    true
                }
                c if c.is_ascii() => c.is_ascii_alphanumeric() || more.contains(c),
                c => escapes && !c.is_whitespace() && !c.is_control(),
            };
            if !fits {
                return Err((format!("Illegal character in {what}"), at));
            }
            at += c.len_utf8();
        }
        Ok(())
    };
    let find = |from: usize, to: usize, any: &str| s[from..to].find(|c| any.contains(c)).map_or(to, |i| from + i);
    let uric = format!("{UNRESERVED};/?:@&=+$,[]");
    let n = s.len();
    let colon = find(0, n, "/?#:");
    let scheme = s[colon..].starts_with(':').then(|| &s[..colon]);
    let mut at = 0;
    if let Some(scheme) = scheme {
        match scheme.chars().next() {
            None => return Err(("Expected scheme name".into(), 0)),
            Some(c) if !c.is_ascii_alphabetic() => return Err(("Illegal character in scheme name".into(), 0)),
            _ => check(0, colon, "+-.", false, "scheme name")?,
        }
        at = colon + 1;
    }
    if scheme.is_some() && !s[at..].starts_with('/') {
        let end = find(at, n, "#");
        if end == at {
            return Err(("Expected scheme-specific part".into(), at));
        }
        check(at, end, &uric, true, "opaque part")?;
        at = end;
    } else {
        if s[at..].starts_with("//") {
            at += 2;
            let end = find(at, n, "/?#");
            if end == at && end == n {
                return Err(("Expected authority".into(), at));
            }
            // (Brackets are for IPv6 addresses.)
            let (user, host) = s[at..end].rsplit_once('@').unwrap_or(("", &s[at..end]));
            if let Some(v6) = host.strip_prefix('[') {
                let start = end - v6.len();
                let Some((v6, port)) = v6.split_once(']') else { return Err(("Expected closing bracket for IPv6 address".into(), end)) };
                if v6.split('%').next().unwrap_or_default().parse::<std::net::Ipv6Addr>().is_err() {
                    return Err(("Malformed IPv6 address".into(), start));
                }
                check(at, at + user.len(), "-_.!~*'();:&=+$,", true, "user info")?;
                let rest = end - port.len();
                if !port.is_empty() && !port.strip_prefix(':').is_some_and(|p| p.bytes().all(|b| b.is_ascii_digit())) {
                    return Err(("Expected port number".into(), rest));
                }
            } else {
                check(at, end, "-_.!~*'()$,;:@&=+", true, if host.contains(['[', ']']) { "hostname" } else { "authority" })?;
            }
            at = end;
        }
        let end = find(at, n, "?#");
        check(at, end, "-_.!~*'():@&=+$,;/", true, "path")?;
        at = end;
        if s[at..].starts_with('?') {
            let end = find(at + 1, n, "#");
            check(at + 1, end, &uric, true, "query")?;
            at = end;
        }
    }
    if at < n {
        check(at + 1, n, &uric, true, "fragment")?;
    }
    Ok(scheme)
}

/// One of several kinds of content: the one a field names, or the first that fits
/// (`createLegacyComponentMatcher`).
fn one_of(c: &Compound, key: &str, kinds: &[(&str, fn(&Compound) -> Read<Compound>)]) -> Read<Compound> {
    match c.get(key) {
        Some(t) => string(t).then(|s| match kinds.iter().find(|(name, _)| *name == s) {
            Some((_, read)) => read(c),
            None => Read::fail(format!("Unknown element id: {s}")),
        }),
        // (What is wrong with those that do not fit is not told.)
        None => super::codec::quietly(|| kinds.iter().map(|(_, read)| read(c)).find(|r| r.err.is_none())).unwrap_or_else(|| Read::fail("No matching codec found")),
    }
}

/// What a text says, by its kind.
fn contents(c: &Compound) -> Read<Compound> {
    one_of(
        c,
        "type",
        &[
            ("text", |c| read_fields(&[Must("text", Str)], c)),
            ("translatable", |c| {
                read_fields(&[Must("translate", Str), Lenient("fallback", Str), Or("with", List(&C::Own(argument)), D::Nothing)], c)
            }),
            ("keybind", |c| read_fields(&[Must("keybind", Str)], c)),
            ("score", |c| read_fields(&[Must("score", Rec(&[Must("name", Str), Must("objective", Str)]))], c)),
            ("selector", |c| read_fields(&[Must("selector", SELECTOR), May("separator", TEXT)], c)),
            ("nbt", nbt_contents),
            ("object", |c| read_fields(&[F::Own(object), May("fallback", TEXT)], c)),
        ],
    )
}

/// An argument of a translated text: a number or a string as it is, or a text.
fn argument(t: &Tag) -> Read {
    match t {
        Tag::Compound(_) | Tag::List(..) | Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => {
            either(Read::fail("This value needs to be parsed as component"), || text(t))
        }
        _ => Read::ok(t.clone()),
    }
}

fn nbt_contents(c: &Compound) -> Read<Compound> {
    const PATH: C = C::Own(|t| compiled(t, "NBT path", args::stored_path));
    read_fields(
        &[
            Must("nbt", PATH),
            LenientOr("interpret", Bool, D::Bool(false)),
            LenientOr("plain", Bool, D::Bool(false)),
            Lenient("separator", TEXT),
            F::Own(|c| {
                one_of(
                    c,
                    "source",
                    &[
                        ("entity", |c| read_fields(&[Must("entity", SELECTOR)], c)),
                        ("block", |c| read_fields(&[Must("block", C::Own(|t| compiled(t, "coordinates path", |r| args::coords(r, false, true))))], c)),
                        ("storage", |c| read_fields(&[Must("storage", Id)], c)),
                    ],
                )
            }),
        ],
        c,
    )
    .then(|c| if c.get("interpret").is_some() && c.get("plain").is_some() { Read::fail("'interpret' and 'plain' flags can't be both on") } else { Read::ok(c) })
}

/// A picture in a text.
fn object(c: &Compound) -> Read<Compound> {
    one_of(
        c,
        "object",
        &[
            ("atlas", |c| read_fields(&[Or("atlas", Id, D::Str("minecraft:blocks")), Must("sprite", Id)], c)),
            ("player", |c| read_fields(&[Must("player", PROFILE), Or("hat", Bool, D::Bool(true))], c)),
        ],
    )
}

/// The text of a file as the game writes it once it has read it: `{"text":"a"}` is only `"a"`, an item to be hovered over has
/// its components' ids in full. (Not while the registries are being read: such an item may ask for them.)
pub fn file_text(v: &serde_json::Value) -> crate::text::Text {
    let as_file = super::predicate::json_tag(v);
    crate::text::Text(super::codec::of_json(|| text(&as_file)).val.unwrap_or(as_file))
}

/// `ComponentSerialization.CODEC`: a string, a list of texts (the first with the others after
/// it), or an object. A string with nothing else to it is stored as one.
pub fn text(t: &Tag) -> Read {
    let all = || {
        let first = either(read(&Str, t), || read(&NonEmpty(&TEXTS), t));
        let all = either(first, || {
            let Tag::Compound(c) = t else { return super::codec::not("a map", t) };
            read_fields(&[F::Own(contents), Or("extra", NonEmpty(&TEXTS), D::Nothing), All(STYLE)], c).map(Tag::Compound)
        });
        all.map(collapse)
    };
    // Nearly all are right, but the words for "neither a string nor a list" take longer to make
    // than all else: they are made for a text with a mistake in it only.
    let quiet = super::codec::quietly(all);
    if quiet.err.is_none() || super::codec::is_quiet() { quiet } else { all() }
}

/// A component patch in a file; what cannot be read of it is left out. (Files are checked
/// when they are loaded.)
pub fn patch_of(v: &serde_json::Value) -> Compound {
    match patch(&super::predicate::json_tag(v)).val {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    }
}

/// How a text looks (`Style.Serializer`).
pub fn style(t: &Tag) -> Read {
    read(&Rec(STYLE), t)
}

fn collapse(t: Tag) -> Tag {
    match t {
        Tag::Compound(mut c) if c.0.len() == 1 && c.str("text").is_some() => c.0.remove(0).1,
        Tag::List(_, l) => {
            let mut l = l.into_iter();
            let mut first = match l.next() {
                Some(Tag::Compound(c)) => c,
                Some(s) => {
                    let mut c = Compound::new();
                    c.insert("text", s);
                    c
                }
                None => Compound::new(),
            };
            let more: Vec<Tag> = l.collect();
            if !more.is_empty() {
                let mut all = match first.remove("extra") {
                    Some(Tag::List(_, l)) => l,
                    _ => Vec::new(),
                };
                all.extend(more);
                first.insert("extra", list_of(all));
            }
            collapse(Tag::Compound(first))
        }
        t => t,
    }
}
