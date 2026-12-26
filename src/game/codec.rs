//! Reading NBT the way vanilla's codecs do (Mojang's DataFixerUpper and `ExtraCodecs`): what
//! a value has to look like is a tree of `C`s, and `read` gives the value as vanilla would
//! store it, with vanilla's words for what is wrong with it.
//!
//! The words matter: players see them ("Malformed 'minecraft:max_stack_size' component:
//! 'Value must be within range [1;99]: 500'"). So does what is left of a value that is wrong
//! in one place (a partial result): vanilla goes on with it, and only sometimes has a second
//! complaint about that.

use super::predicate::{element_exists, show, tag_members};
use crate::command::snbt::java_float;
use crate::nbt::{Compound, Tag};
use std::borrow::Cow;
use std::cell::Cell;

thread_local! {
    static JSON: Cell<bool> = const { Cell::new(false) };
    static ANY_TAG: Cell<bool> = const { Cell::new(false) };
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Read something that is most likely right: what the messages show of the values is left out
/// (`predicate::show`). To write it takes long for a value of many parts, and most messages are only of
/// what else a value could have been.
pub fn quietly<R>(f: impl FnOnce() -> R) -> R {
    let before = QUIET.replace(true);
    let out = f();
    QUIET.set(before);
    out
}

pub fn is_quiet() -> bool {
    QUIET.get()
}

/// Read something of vanilla's own that is kept while the server runs: whether the data packs
/// have the tags it names just now is not asked.
pub fn of_vanilla<R>(f: impl FnOnce() -> R) -> R {
    let before = ANY_TAG.replace(true);
    let out = f();
    ANY_TAG.set(before);
    out
}

/// Read something that comes from a JSON file (`predicate::json_tag` of it): what is wrong is
/// told as vanilla does for those, and numbers do not pass for booleans.
pub fn of_json<R>(f: impl FnOnce() -> R) -> R {
    reading(true, f)
}

/// Read something that is no JSON (any more), in the middle of a file too.
pub fn of_nbt<R>(f: impl FnOnce() -> R) -> R {
    reading(false, f)
}

fn reading<R>(json: bool, f: impl FnOnce() -> R) -> R {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            JSON.set(self.0);
        }
    }
    let _before = Before(JSON.replace(json));
    f()
}

/// The registries `/reload` reads as a whole (`RegistryDataLoader.RELOADABLE_REGISTRIES`).
const RELOADED: [&str; 8] = ["advancement", "context_float_provider", "context_int_provider", "item_modifier", "loot_table", "predicate", "recipe", "slot_source"];

/// What files name of the registries they are read into: the registry, whether it is a tag, its id.
pub type Named = std::collections::BTreeSet<(&'static str, bool, String)>;

thread_local! {
    static NAMED: std::cell::RefCell<Option<(&'static [&'static str], Named)>> = const { std::cell::RefCell::new(None) };
    /// What `partly` left out.
    static LEFT_OUT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The first exception (`throw`).
    static THROWN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// An exception in vanilla, as few of its constructors have one: it costs the whole file (`caught`), also where what
/// cannot be read is passed over or something else is tried.
pub fn throw<T>(what: impl Into<String>) -> Read<T> {
    let what = what.into();
    THROWN.with_borrow_mut(|t| {
        t.get_or_insert_with(|| what.clone());
    });
    Read::fail(what)
}

/// Read a file: nothing comes of it after an exception, which is all that is told then.
pub fn caught<T>(f: impl FnOnce() -> Read<T>) -> Read<T> {
    let before = THROWN.take();
    let r = f();
    match THROWN.replace(before) {
        Some(e) => Read::fail(e),
        None => r,
    }
}

/// Read files that are loaded together: one can name another that is not there yet, so those
/// names are no mistakes of the file. They are added to `names`, for `unbound` afterwards.
pub fn loading<R>(names: &mut Named, f: impl FnOnce() -> R) -> R {
    loading_of(&RELOADED, names, f)
}

/// The same for the files of these registries.
pub fn loading_of<R>(regs: &'static [&'static str], names: &mut Named, f: impl FnOnce() -> R) -> R {
    let before = NAMED.replace(Some((regs, std::mem::take(names))));
    let out = f();
    *names = NAMED.replace(before).map(|n| n.1).unwrap_or_default();
    out
}

/// What the world is made of is read before anything `/reload` reads: such a file cannot name one of those.
fn out_of_reach(reg: &str) -> bool {
    RELOADED.contains(&reg) && NAMED.with_borrow(|n| n.as_ref().is_some_and(|(regs, _)| !regs.contains(&reg)))
}

/// Whether what a file names is looked for later (`loading`).
fn later(reg: &str, tag: bool, id: &str) -> bool {
    NAMED.with_borrow_mut(|n| {
        let Some((regs, names)) = n else { return false };
        let Some(reg) = regs.iter().find(|r| **r == reg) else { return false };
        names.insert((reg, tag, id.to_string()));
        true
    })
}

/// `promotePartial`: what is wrong with some parts of a value is kept for `left_out` (when the
/// files are loaded), and the rest is taken, if there is any.
pub fn partly(what: &str, r: Read) -> Read {
    if let Some(e) = r.err.as_ref().filter(|_| NAMED.with_borrow(|n| n.is_some())) {
        LEFT_OUT.with_borrow_mut(|l| l.push(format!("{what}{e}")));
    }
    Read { err: r.err.filter(|_| r.val.is_none()), val: r.val }
}

/// Say something about a file that is no mistake of it (`left_out`).
pub fn remark(what: &str) {
    partly("", Read::fail(what));
}

/// What was wrong with the parts of values that were left out since this was last asked.
pub fn left_out() -> Vec<String> {
    LEFT_OUT.take()
}

/// What is missing of the names in files loaded together, per registry (`MappedRegistry.freeze`);
/// `broken` says which files could not be read.
pub fn unbound(names: &Named, broken: impl Fn(&str, &str) -> bool) -> Vec<(&'static str, String)> {
    let regs: std::collections::BTreeSet<&'static str> = names.iter().map(|n| n.0).collect();
    let mut out = Vec::new();
    for reg in regs {
        // (Vanilla looks at the tags of a registry only if the rest is there.)
        for tags in [false, true] {
            let there = |id: &str| if tags { tag_members(reg, id).is_some() } else { known(reg, id) && !broken(reg, id) };
            let mut gone: Vec<&str> = names.iter().filter(|(r, t, id)| *r == reg && *t == tags && !there(id)).map(|(_, _, id)| id.as_str()).collect();
            if gone.is_empty() {
                continue;
            }
            gone.sort_by_key(|id| id.split_once(':').map(|(ns, path)| (path, ns)));
            out.push((reg, format!("Unbound {} in registry ResourceKey[minecraft:root / minecraft:{reg}]: [{}]", if tags { "tags" } else { "values" }, gone.join(", "))));
            break;
        }
    }
    out
}

/// JSON's `null` as a tag. (JSON has nothing else that is a list of bytes.) A record does not have a
/// field with it, everywhere else it is a mistake.
pub const NULL: Tag = Tag::ByteArray(Vec::new());

pub fn is_null(t: &Tag) -> bool {
    matches!(t, Tag::ByteArray(v) if v.is_empty())
}

/// A field of a record, if it is there.
pub fn at<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(k).filter(|t| !(is_null(t) && is_json()))
}

/// A record from JSON without the fields that are `null` (`JsonOps.getMap`), for who looks at them by itself.
pub fn without_nulls(c: &Compound) -> Cow<'_, Compound> {
    if is_json() && c.0.iter().any(|(_, v)| is_null(v)) {
        return Cow::Owned(Compound::of(c.0.iter().filter(|(_, v)| !is_null(v)).cloned().collect()));
    }
    Cow::Borrowed(c)
}

pub fn is_json() -> bool {
    JSON.get()
}

/// A value of another kind than it should be (`DynamicOps`): "a number", "a string", "a map"
/// or "a list".
pub fn not<T>(what: &str, t: &Tag) -> Read<T> {
    Read::fail(match (is_json(), what) {
        (true, "a map") => format!("Not a JSON object: {}", show(t)),
        (true, "a list") => format!("Not a json array: {}", show(t)),
        (true, _) | (_, "a map" | "a list") => format!("Not {what}: {}", show(t)),
        _ => format!("Not {what}"),
    })
}

/// Whether a value is no number: in JSON true and false are none.
fn no_number(t: &Tag) -> bool {
    is_json() && matches!(t, Tag::Byte(_))
}

/// What reading gives (`DataResult`): the value, what is wrong, or both.
#[derive(Clone, Debug, PartialEq)]
pub struct Read<T = Tag> {
    pub val: Option<T>,
    pub err: Option<String>,
}

impl<T> Read<T> {
    pub fn ok(v: T) -> Self {
        Read { val: Some(v), err: None }
    }

    pub fn fail(e: impl Into<String>) -> Self {
        Read { val: None, err: Some(e.into()) }
    }

    pub fn partial(v: Option<T>, e: impl Into<String>) -> Self {
        Read { val: v, err: Some(e.into()) }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Read<U> {
        Read { val: self.val.map(f), err: self.err }
    }

    /// `flatMap`: go on with what there is; a second error follows the first.
    pub fn then<U>(self, f: impl FnOnce(T) -> Read<U>) -> Read<U> {
        let Some(v) = self.val else { return Read { val: None, err: self.err } };
        let next = f(v);
        let err = match (self.err, next.err) {
            (Some(a), Some(b)) => Some(format!("{a}; {b}")),
            (a, b) => a.or(b),
        };
        Read { val: next.val, err }
    }

    pub fn result(self) -> Result<T, String> {
        match (self.val, self.err) {
            (Some(v), None) => Ok(v),
            (_, e) => Err(e.unwrap_or_default()),
        }
    }
}

/// `apply2`: the errors of things read side by side come last first.
pub(super) fn also(errors: &mut Option<String>, more: Option<String>) {
    if let Some(e) = more {
        *errors = Some(match errors.take() {
            Some(have) => format!("{e}; {have}"),
            None => e,
        });
    }
}

/// What a value has to be.
pub enum C {
    Bool,
    Int,
    Long,
    Float,
    Double,
    Str,
    /// `ExtraCodecs.intRange` and `floatRange`.
    IntIn(i32, i32),
    FloatIn(f32, f32),
    /// `Codec.intRange` and `floatRange`, which have other words for the same.
    IntOf(i32, i32),
    FloatOf(f32, f32),
    /// `NON_NEGATIVE_…` and `POSITIVE_…`.
    NotNegative,
    Positive,
    NotNegativeF,
    PositiveF,
    UnsignedByte,
    /// A string that long.
    StrOf(usize, usize),
    /// `Identifier`, `ResourceKey`.
    Id,
    Enum(&'static [&'static str]),
    /// An entry of a registry: `RegistryFixedCodec`, and `byNameCodec` with its other words.
    Reg(&'static str),
    Named(&'static str),
    /// Such an entry, or one written out (`RegistryFileCodec`).
    Holder(&'static str, &'static C),
    /// `HolderSet`: a tag, an entry or a list of them.
    Set(&'static str),
    SetOf(&'static str, &'static C),
    /// The same where one entry alone will not do: a tag or a list.
    ListedSet(&'static str, &'static C),
    List(&'static C),
    ListOf(&'static C, usize, usize),
    /// `compactListCodec`: a list, or what it would hold one of.
    Compact(&'static C, &'static C),
    NonEmpty(&'static C),
    Map(&'static C, &'static C),
    Rec(&'static [F]),
    /// Records told apart by the value of a field: which (of the names a `C` allows), and the
    /// fields of each.
    By(&'static str, &'static C, fn(&str) -> &'static [F]),
    /// The first that fits. (`Codec.either`, `withAlternative`.)
    Either(&'static C, &'static C),
    /// Something else is made of a value, or it is looked at again (`flatXmap`).
    Then(&'static C, fn(Tag) -> Read),
    Own(fn(&Tag) -> Read),
    /// `Unit`: an object, of which nothing is kept.
    Unit,
}

/// A field of a record.
pub enum F {
    Must(&'static str, C),
    /// May be missing.
    May(&'static str, C),
    /// A value that need not be there; what stands for it is not stored.
    Or(&'static str, C, D),
    /// The same, but always stored.
    Always(&'static str, C, D),
    /// Missing if it cannot be read (`lenientOptionalFieldOf`).
    Lenient(&'static str, C),
    LenientOr(&'static str, C, D),
    /// Fields of another record that stand in this one, and ones with rules of their own.
    All(&'static [F]),
    Own(fn(&Compound) -> Read<Compound>),
}

/// What stands for a missing field.
pub enum D {
    Bool(bool),
    Byte(i8),
    Int(i32),
    Long(i64),
    Float(f32),
    Str(&'static str),
    /// An empty list.
    Nothing,
    /// An empty object.
    Empty,
    Tag(fn() -> Tag),
}

impl D {
    pub fn tag(&self) -> Tag {
        match self {
            D::Bool(b) => Tag::Byte(*b as i8),
            D::Byte(v) => Tag::Byte(*v),
            D::Int(v) => Tag::Int(*v),
            D::Long(v) => Tag::Long(*v),
            D::Float(v) => Tag::Float(*v),
            D::Str(s) => Tag::String((*s).into()),
            D::Nothing => Tag::List(0, Vec::new()),
            D::Empty => Tag::Compound(Compound::new()),
            D::Tag(f) => f(),
        }
    }
}

fn number(t: &Tag) -> Read<f64> {
    t.as_f64().filter(|_| !no_number(t)).map_or_else(|| not("a number", t), Read::ok)
}

/// Java's `Number.intValue` of any number (fractions are cut, floats held to the range).
pub fn int(t: &Tag) -> Read<i32> {
    match t {
        Tag::Float(v) => Read::ok(*v as i32),
        Tag::Double(v) => Read::ok(*v as i32),
        _ => t.as_i64().filter(|_| !no_number(t)).map_or_else(|| not("a number", t), |v| Read::ok(v as i32)),
    }
}

fn long(t: &Tag) -> Read<i64> {
    match t {
        Tag::Float(v) => Read::ok(*v as i64),
        Tag::Double(v) => Read::ok(*v as i64),
        _ => t.as_i64().filter(|_| !no_number(t)).map_or_else(|| not("a number", t), Read::ok),
    }
}

fn float(t: &Tag) -> Read<f32> {
    match t {
        Tag::Float(v) => Read::ok(*v + 0.0),
        Tag::Double(v) => Read::ok(*v as f32 + 0.0),
        _ => t.as_i64().filter(|_| !no_number(t)).map_or_else(|| not("a number", t), |v| Read::ok(v as f32)),
    }
}

pub fn string(t: &Tag) -> Read<String> {
    t.as_str().map_or_else(|| not("a string", t), |s| Read::ok(s.to_string()))
}

/// Java's `Float.toString`.
fn jf(v: f32) -> String {
    java_float(v as f64, true)
}

fn int_if(t: &Tag, fits: impl Fn(i32) -> bool, wrong: impl Fn(i32) -> String) -> Read {
    int(t).then(|v| if fits(v) { Read::ok(Tag::Int(v)) } else { Read::fail(wrong(v)) })
}

/// (Java's `compareTo` puts -0 below 0 and NaN above all.)
fn float_if(t: &Tag, fits: impl Fn(f32) -> bool, wrong: impl Fn(String) -> String) -> Read {
    float(t).then(|v| if fits(v) { Read::ok(Tag::Float(v)) } else { Read::fail(wrong(jf(v))) })
}

fn within(v: f32, lo: f32, hi: f32) -> bool {
    v.total_cmp(&lo).is_ge() && v.total_cmp(&hi).is_le()
}

/// `Identifier.read`.
pub fn identifier(s: &str) -> Result<String, String> {
    let (ns, path) = match s.split_once(':') {
        Some((n, p)) if !n.is_empty() => (n, p),
        Some((_, p)) => ("minecraft", p),
        None => ("minecraft", s),
    };
    let plain = |c: char| c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | '.' | '-');
    if ns == ".." || !ns.chars().all(plain) {
        return Err(format!("Not a valid resource location: {s} Non [a-z0-9_.-] character in namespace of identifier: {}", java_escape(&format!("{ns}:{path}"))));
    }
    if !path.chars().all(|c| plain(c) || c == '/') {
        return Err(format!("Not a valid resource location: {s} Non [a-z0-9/._-] character in path of location: {}", java_escape(&format!("{ns}:{path}"))));
    }
    Ok(format!("{ns}:{path}"))
}

/// `StringEscapeUtils.escapeJava`, as `IdentifierException` does to its text.
pub fn java_escape(s: &str) -> String {
    let mut out = String::new();
    for u in s.encode_utf16() {
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0a => out.push_str("\\n"),
            0x09 => out.push_str("\\t"),
            0x0c => out.push_str("\\f"),
            0x0d => out.push_str("\\r"),
            0x20..=0x7f => out.push(u as u8 as char),
            _ => out.push_str(&format!("\\u{u:04X}")),
        }
    }
    out
}

pub fn id(t: &Tag) -> Read<String> {
    string(t).then(|s| identifier(&s).map_or_else(Read::fail, Read::ok))
}

/// Whether a file may name something so (`Identifier.read`).
pub fn is_id(s: &str) -> bool {
    identifier(s).is_ok()
}

const DIALOG_ACTIONS: [&str; 9] = [
    "change_page",
    "copy_to_clipboard",
    "custom",
    "dynamic/custom",
    "dynamic/run_command",
    "open_url",
    "run_command",
    "show_dialog",
    "suggest_command",
];
/// The registry of tests for components, by number.
pub(super) const COMPONENT_TESTS: [&str; 15] = [
    "damage",
    "enchantments",
    "stored_enchantments",
    "potion_contents",
    "custom_data",
    "container",
    "bundle_contents",
    "firework_explosion",
    "fireworks",
    "writable_book_content",
    "written_book_content",
    "attribute_modifiers",
    "trim",
    "jukebox_playable",
    "villager/variant",
];
const DISPENSE_KINDS: [&str; 24] = [
    "brush_armadillo",
    "charge_respawn_anchor",
    "convert_to_mud",
    "drop_item",
    "empty_bucket",
    "equip",
    "equip_chest",
    "equip_sulfur_cube",
    "fill_bottle",
    "fill_bucket",
    "grow_plant",
    "ignite",
    "insert_into_container",
    "place_armor_stand",
    "place_block",
    "place_boat",
    "place_minecart",
    "shear",
    "shoot_projectile",
    "spawn_golem_from_carved_pumpkin",
    "spawn_mob",
    "spawn_tnt",
    "spawn_wither_from_wither_skeleton_skull",
    "transform_block",
];

const MODIFIERS: [&str; 42] = [
    "apply_bonus",
    "copy_components",
    "copy_custom_data",
    "copy_name",
    "copy_state",
    "discard",
    "enchant_randomly",
    "enchant_with_levels",
    "enchanted_count_increase",
    "exploration_map",
    "explosion_decay",
    "fill_player_head",
    "filtered",
    "furnace_smelt",
    "limit_count",
    "modify_contents",
    "sequence",
    "set_attributes",
    "set_banner_pattern",
    "set_book_cover",
    "set_components",
    "set_contents",
    "set_count",
    "set_custom_data",
    "set_custom_model_data",
    "set_damage",
    "set_enchantments",
    "set_firework_explosion",
    "set_fireworks",
    "set_instrument",
    "set_item",
    "set_loot_table",
    "set_lore",
    "set_name",
    "set_ominous_bottle_amplifier",
    "set_potion",
    "set_random_dyes",
    "set_random_potion",
    "set_stew_effect",
    "set_writable_book_pages",
    "set_written_book_pages",
    "toggle_tooltips",
];

/// Whether a registry has an entry.
pub fn known(reg: &str, id: &str) -> bool {
    let short = id.strip_prefix("minecraft:");
    match (reg, short) {
        ("data_component_type", s) => s.is_some_and(|s| crate::data::items::COMPONENT_TYPES.contains(&s)),
        ("data_component_predicate_type", s) => s.is_some_and(|s| COMPONENT_TESTS.contains(&s)),
        ("consume_effect_type", s) => s.is_some_and(|s| ["apply_effects", "clear_all_effects", "play_sound", "remove_effects", "teleport_randomly"].contains(&s)),
        ("dialog_type", s) => s.is_some_and(|s| ["confirmation", "dialog_list", "multi_action", "notice", "server_links"].contains(&s)),
        ("dialog_body_type", s) => matches!(s, Some("item" | "plain_message")),
        ("input_control_type", s) => matches!(s, Some("boolean" | "number_range" | "single_option" | "text")),
        ("dialog_action_type", s) => s.is_some_and(|s| DIALOG_ACTIONS.contains(&s)),
        ("float_provider_type", s) => matches!(s, Some("constant" | "uniform" | "clamped_normal" | "trapezoid")),
        ("dispense_behavior_type", s) => s.is_some_and(|s| DISPENSE_KINDS.contains(&s)),
        ("loot_function_type", s) => s.is_some_and(|s| MODIFIERS.contains(&s)),
        ("stat_type", s) => s.is_some_and(|s| super::stats::TYPES.contains(&s)),
        ("custom_stat", s) => s.is_some_and(|s| super::stats::CUSTOM_NAMES.contains(&s)),
        ("entity_sub_predicate_type", s) => s.is_some_and(|s| super::predicate::SUB_PREDICATES.contains(&s)),
        ("loot_condition_type", s) => s.is_some_and(|s| super::predicate::CONDITION_TYPES.contains(&s)),
        ("context_int_provider_type", s) => s.is_some_and(|s| super::predicate::INT_TYPES.contains(&s)),
        ("context_float_provider_type", s) => s.is_some_and(|s| super::predicate::FLOAT_TYPES.contains(&s)),
        ("loot_pool_entry_type", s) => s.is_some_and(|s| ["alternatives", "dynamic", "empty", "group", "item", "loot_table", "sequence", "slots", "tag"].contains(&s)),
        ("slot_source_type", s) => s.is_some_and(|s| ["contents", "empty", "filtered", "group", "limit_slots", "slot_range"].contains(&s)),
        ("loot_nbt_provider_type", s) => matches!(s, Some("context" | "storage")),
        ("loot_score_provider_type", s) => matches!(s, Some("context" | "fixed")),
        ("enchantment_level_based_value_type", s) => s.is_some_and(|s| ["clamped", "exponent", "fraction", "levels_squared", "linear", "lookup"].contains(&s)),
        ("enchantment_effect_component_type", s) => s.is_some_and(|s| super::enchant_format::KINDS.contains(&s)),
        ("enchantment_value_effect_type", s) => matches!(s, Some("add" | "all_of" | "exponential" | "multiply" | "remove_binomial" | "set")),
        ("enchantment_entity_effect_type", s) => s.is_some_and(|s| super::enchant_format::ACTS.contains(&s)),
        ("enchantment_location_based_effect_type", s) => s.is_some_and(|s| s == "attribute" || super::enchant_format::ACTS.contains(&s)),
        ("loot_table" | "item_modifier" | "slot_source", _) => super::loot::exists(reg, id),
        ("recipe", _) => super::recipe::recipes().by_name(id).is_some(),
        ("recipe_serializer", s) => s.is_some_and(|s| super::recipe_format::KINDS.contains(&s)),
        ("trigger_type", s) => s.is_some_and(|s| super::advancement_format::TRIGGERS.contains(&s)),
        ("potion", s) => s.is_some_and(|s| crate::data::items::POTION_TYPES.contains(&s)),
        ("activity", s) => s.is_some_and(super::env_format::is_activity),
        ("particle_type", _) => super::particle::by_name(id).is_some(),
        ("position_source_type", s) => matches!(s, Some("block" | "entity")),
        ("worldgen/feature_type", _) => crate::world::worldgen::feature::has_type(id),
        ("enchantment_provider_type", s) => matches!(s, Some("by_cost" | "by_cost_with_difficulty" | "single")),
        ("spawn_condition_type", s) => matches!(s, Some("biome" | "moon_brightness" | "structure")),
        ("test_instance_type", s) => matches!(s, Some("block_based" | "function")),
        ("test_environment_definition_type", s) => {
            s.is_some_and(|s| ["all_of", "clock_time", "difficulty", "function", "game_rules", "timeline_attributes", "weather"].contains(&s))
        }
        ("int_provider_type", s) => {
            s.is_some_and(|s| ["constant", "uniform", "biased_to_bottom", "very_biased_to_bottom", "clamped", "weighted_list", "clamped_normal", "trapezoid"].contains(&s))
        }
        _ => short.is_some_and(|s| super::land_format::kinds(reg).contains(&s)) || super::wire::has_entry(reg, id) || element_exists(reg, id),
    }
}

fn no_element(reg: &str, id: &str) -> String {
    format!("Failed to get element {id} from registry minecraft:{reg}")
}

pub fn elements(t: &Tag) -> Option<Cow<'_, [Tag]>> {
    Some(match t {
        Tag::List(_, l) => Cow::Borrowed(l.as_slice()),
        Tag::IntArray(v) => Cow::Owned(v.iter().map(|&i| Tag::Int(i)).collect()),
        Tag::LongArray(v) => Cow::Owned(v.iter().map(|&i| Tag::Long(i)).collect()),
        t if is_json() && is_null(t) => return None,
        Tag::ByteArray(v) => Cow::Owned(v.iter().map(|&i| Tag::Byte(i as i8)).collect()),
        _ => return None,
    })
}

/// A list of values, of whatever kinds they are.
pub fn list_of(items: Vec<Tag>) -> Tag {
    let ty = match items.first() {
        None => 0,
        Some(f) if items.iter().all(|t| t.id() == f.id()) => f.id(),
        // (The NBT writer wraps the others.)
        Some(_) => 10,
    };
    Tag::List(ty, items)
}

/// `ListCodec`.
fn list(of: &C, t: &Tag, min: usize, max: usize) -> Read {
    let Some(items) = elements(t) else { return not("a list", t) };
    let (mut out, mut err) = (Vec::new(), None);
    for e in items.iter() {
        if out.len() >= max {
            continue;
        }
        let r = read(of, e);
        also(&mut err, r.err);
        out.extend(r.val);
    }
    if out.len() < min {
        return Read::fail(format!("List is too short: {}, expected range [{min}-{max}]", out.len()));
    }
    if items.len() > max {
        err = Some(format!("List is too long: {}, expected range [{min}-{max}]", items.len()));
    }
    Read { val: Some(list_of(out)), err }
}

/// The ints of a list or an int array (`Codec.INT_STREAM`), so many of them.
pub fn ints(t: &Tag, n: usize) -> Read {
    let Some(items) = elements(t) else { return if is_json() { not("a list", t) } else { Read::fail("Not a list") } };
    let Some(v) = items.iter().map(|e| int(e).val).collect::<Option<Vec<i32>>>() else {
        return Read::fail(format!("Some elements are not ints: {}", show(t)));
    };
    match v.len().cmp(&n) {
        std::cmp::Ordering::Equal => Read::ok(Tag::IntArray(v)),
        std::cmp::Ordering::Less => Read::fail(format!("Input is not a list of {n} ints")),
        std::cmp::Ordering::Greater => Read::partial(Some(Tag::IntArray(v[..n].to_vec())), format!("Input is not a list of {n} ints")),
    }
}

/// So many floats (`VECTOR3F` and the like).
pub fn floats(t: &Tag, n: usize) -> Read<Vec<f32>> {
    so_many(&C::Float, t, n, |t| float(t).val)
}

/// So many doubles (`Vec3.CODEC`).
pub fn doubles(t: &Tag, n: usize) -> Read<Vec<f64>> {
    so_many(&C::Double, t, n, Tag::as_f64)
}

fn so_many<T: Clone>(of: &C, t: &Tag, n: usize, value: impl Fn(&Tag) -> Option<T>) -> Read<Vec<T>> {
    list(of, t, 0, usize::MAX).then(|l| {
        let v: Vec<T> = l.as_list().unwrap_or_default().iter().filter_map(value).collect();
        match v.len().cmp(&n) {
            std::cmp::Ordering::Equal => Read::ok(v),
            std::cmp::Ordering::Less => Read::fail(format!("Input is not a list of {n} elements")),
            std::cmp::Ordering::Greater => Read::partial(Some(v[..n].to_vec()), format!("Input is not a list of {n} elements")),
        }
    })
}

/// The entries of an object in the order vanilla's `HashMap` has them. (JSON files keep theirs.)
fn entries(c: &Compound) -> Vec<(String, Tag)> {
    if is_json() {
        return c.0.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    }
    let mut t = Tag::Compound(Compound::of(c.0.iter().map(|(k, v)| (k.clone(), v.clone())).collect()));
    crate::nbt::java_map_order(&mut t);
    match t {
        Tag::Compound(c) => c.0.into_iter().collect(),
        _ => Vec::new(),
    }
}

/// `unboundedMap` and, when what a value has to be depends on the key, `dispatchedMap`: each
/// entry's key (as it is stored) and value. `same` prints a key that is there twice.
pub fn map(t: &Tag, key: impl Fn(&str) -> Read<String>, value: impl Fn(&str, &Tag) -> Read, dispatched: bool, same: impl Fn(&str) -> String) -> Read {
    let Tag::Compound(c) = t else { return not("a map", t) };
    let (mut out, mut failed, mut err) = (Compound::new(), Compound::new(), None);
    for (k, v) in entries(c) {
        let key = key(&k);
        let val = match &key.val {
            Some(name) => value(name, &v),
            // (Without its key a dispatched value has no format, and the same goes for it.)
            None if dispatched => Read { val: None, err: key.err.clone() },
            None => value("", &v),
        };
        let mut wrong = key.err;
        also(&mut wrong, val.err);
        let bad = wrong.is_some();
        if let (Some(name), Some(val)) = (key.val, val.val) {
            if out.get(&name).is_some() {
                failed.insert(k, v);
                also(&mut err, Some(format!("Duplicate entry for key: '{}'", same(&name))));
                continue;
            }
            out.insert(name, val);
        }
        if bad {
            failed.insert(k, v);
        }
        also(&mut err, wrong);
    }
    Read { val: Some(Tag::Compound(out)), err: err.map(|e| format!("{e} missed input: {}", show(&Tag::Compound(failed)))) }
}

/// `HolderSetCodec`; `alone`: one entry stands for a list of one.
fn set(reg: &str, t: &Tag, of: &C, alone: bool) -> Read {
    let tag = string(t).then(|s| match s.strip_prefix('#') {
        Some(name) => identifier(name).map_or_else(Read::fail, Read::ok),
        None => Read::fail("Not a tag id"),
    });
    if let (Some(id), None) = (&tag.val, &tag.err) {
        if out_of_reach(reg) {
            return Read::fail(format!("Registry minecraft:{reg} is not available in this context"));
        }
        return if later(reg, true, id) || ANY_TAG.get() || tag_members(reg, id).is_some() { Read::ok(Tag::String(format!("#{id}"))) } else { Read::fail(format!("Missing tag: '{id}' in 'minecraft:{reg}'")) };
    }
    let one = |t: &Tag| read(of, t);
    let many = match elements(t) {
        None => not("a list", t),
        Some(items) => {
            let (mut out, mut err) = (Vec::new(), None);
            for e in items.iter() {
                let r = one(e);
                also(&mut err, r.err);
                out.extend(r.val);
            }
            Read { val: Some(list_of(out)), err }
        }
    };
    either(tag.map(Tag::String), || if alone { either(many, || one(t)).map(compact) } else { many })
}

/// A list of one is stored as the one.
fn compact(t: Tag) -> Tag {
    match t {
        Tag::List(_, mut l) if l.len() == 1 => l.remove(0),
        t => t,
    }
}

/// `EitherCodec`.
pub fn either(first: Read, second: impl FnOnce() -> Read) -> Read {
    if first.err.is_none() {
        return first;
    }
    let second = second();
    if second.err.is_none() {
        return second;
    }
    if first.val.is_some() {
        return first;
    }
    if second.val.is_some() {
        return second;
    }
    Read::fail(format!("Failed to parse either. First: {}; Second: {}", first.err.unwrap_or_default(), second.err.unwrap_or_default()))
}

/// Read a value.
pub fn read(c: &C, t: &Tag) -> Read {
    match c {
        C::Bool if is_json() => if no_number(t) { Read::ok(t.clone()) } else { not("a boolean", t) },
        C::Bool => number(t).map(|v| Tag::Byte((v != 0.0) as i8)),
        C::Int => int(t).map(Tag::Int),
        C::Long => long(t).map(Tag::Long),
        C::Float => float(t).map(Tag::Float),
        C::Double => number(t).map(Tag::Double),
        C::Str => string(t).map(Tag::String),
        C::IntIn(lo, hi) => int_if(t, |v| (*lo..=*hi).contains(&v), |v| format!("Value must be within range [{lo};{hi}]: {v}")),
        C::IntOf(lo, hi) => int_if(t, |v| (*lo..=*hi).contains(&v), |v| format!("Value {v} outside of range [{lo}:{hi}]")),
        C::NotNegative => int_if(t, |v| v >= 0, |v| format!("Value must be non-negative: {v}")),
        C::Positive => int_if(t, |v| v > 0, |v| format!("Value must be positive: {v}")),
        C::FloatIn(lo, hi) => float_if(t, |v| within(v, *lo, *hi), |v| format!("Value must be within range [{};{}]: {v}", jf(*lo), jf(*hi))),
        C::FloatOf(lo, hi) => float_if(t, |v| within(v, *lo, *hi), |v| format!("Value {v} outside of range [{}:{}]", jf(*lo), jf(*hi))),
        C::NotNegativeF => float_if(t, |v| within(v, 0.0, f32::MAX), |v| format!("Value must be non-negative: {v}")),
        C::PositiveF => float_if(t, |v| v > 0.0 && v <= f32::MAX, |v| format!("Value must be positive: {v}")),
        C::UnsignedByte => int(t).map(|v| Tag::Byte(v as i8)),
        C::StrOf(min, max) => string(t).then(|s| {
            let n = s.encode_utf16().count();
            if n < *min {
                Read::fail(format!("String \"{s}\" is too short: {n}, expected range [{min}-{max}]"))
            } else if n > *max {
                Read::fail(format!("String \"{s}\" is too long: {n}, expected range [{min}-{max}]"))
            } else {
                Read::ok(Tag::String(s))
            }
        }),
        C::Id => id(t).map(Tag::String),
        C::Enum(names) => string(t).then(|s| if names.contains(&s.as_str()) { Read::ok(Tag::String(s)) } else { Read::fail(format!("Unknown element name: {s}")) }),
        C::Reg(reg) if out_of_reach(reg) => id(t).then(|_| Read::fail(format!("Registry does not exist: minecraft:{reg}"))),
        C::Reg(reg) => id(t).then(|id| if later(reg, false, &id) || known(reg, &id) { Read::ok(Tag::String(id)) } else { Read::fail(no_element(reg, &id)) }),
        C::Named(reg) => id(t).then(|id| {
            if known(reg, &id) { Read::ok(Tag::String(id)) } else { Read::fail(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:{reg}]: {id}")) }
        }),
        C::Holder(reg, direct) => match id(t) {
            Read { val: Some(_), err: None } => read(&C::Reg(reg), t),
            _ => read(direct, t),
        },
        C::Set(reg) => set(reg, t, &C::Reg(reg), true),
        C::SetOf(reg, of) => set(reg, t, of, true),
        C::ListedSet(reg, of) => set(reg, t, of, false),
        C::List(of) => list(of, t, 0, i32::MAX as usize),
        C::ListOf(of, min, max) => list(of, t, *min, *max),
        C::Compact(l, one) => either(read(l, t), || read(one, t)).map(compact),
        C::NonEmpty(l) => read(l, t).then(|v| if v.as_list().is_some_and(|l| l.is_empty()) { Read::fail("List must have contents") } else { Read::ok(v) }),
        C::Map(k, v) => {
            let key = |name: &str| read(k, &Tag::String(name.into())).map(|t| t.as_str().unwrap_or_default().to_string());
            map(t, key, |_, t| read(v, t), false, |name| holder_text(k, name))
        }
        C::Rec(fields) => match t {
            Tag::Compound(c) => read_fields(fields, c).map(Tag::Compound),
            _ => not("a map", t),
        },
        C::By(key, kinds, fields) => match t {
            Tag::Compound(c) => by(key, kinds, *fields, c).map(Tag::Compound),
            _ => not("a map", t),
        },
        C::Either(a, b) => either(read(a, t), || read(b, t)),
        C::Then(of, f) => read(of, t).then(f),
        C::Own(f) => match t {
            Tag::Compound(c) => match without_nulls(c) {
                Cow::Owned(c) => f(&Tag::Compound(c)),
                Cow::Borrowed(_) => f(t),
            },
            _ => f(t),
        },
        C::Unit => match t {
            Tag::Compound(_) => Read::ok(Tag::Compound(Compound::new())),
            _ => not("a map", t),
        },
    }
}

/// How vanilla prints the key of a map that is there twice.
fn holder_text(k: &C, name: &str) -> String {
    let C::Reg(reg) = k else { return name.to_string() };
    // (Only enchantments are the keys of a map.)
    let title = super::predicate::registry_entry(reg, name).and_then(|t| Some(crate::text::Text(t.as_compound()?.get("description")?.clone()).to_plain()));
    format!("Reference{{ResourceKey[minecraft:{reg} / {name}]=Enchantment {}}}", title.unwrap_or_default())
}

/// `KeyDispatchCodec`.
pub fn by(key: &'static str, kinds: &C, fields: impl Fn(&str) -> &'static [F], c: &Compound) -> Read<Compound> {
    field(key, kinds, c).then(|kind| {
        let name = kind.as_str().unwrap_or_default().to_string();
        read_fields(fields(name.strip_prefix("minecraft:").unwrap_or(&name)), c).map(|mut out| {
            out.insert(key, kind);
            out
        })
    })
}

pub fn no_key(k: &str, c: &Compound) -> String {
    if is_quiet() {
        return String::new();
    }
    format!("No key {k} in MapLike[{}]", show(&Tag::Compound(c.clone())))
}

/// A field that has to be there.
pub fn field(k: &str, of: &C, c: &Compound) -> Read {
    at(c, k).map_or_else(|| Read::fail(no_key(k, c)), |v| read(of, v))
}

/// The same with a reader of its own.
pub fn field_with<T>(k: &str, c: &Compound, of: impl FnOnce(&Tag) -> Read<T>) -> Read<T> {
    at(c, k).map_or_else(|| Read::fail(no_key(k, c)), of)
}

/// `Codec.mapPair`: the second is only looked at if the first is of any use.
pub fn in_turn(first: &'static [F; 1], both: &'static [F; 2], t: &Tag) -> Read {
    let all = read(&C::Rec(both), t);
    if all.err.is_none() {
        return all;
    }
    let first = read(&C::Rec(first), t);
    if first.val.is_none() { first } else { all }
}

/// Read a record's fields.
pub fn read_fields(fields: &[F], c: &Compound) -> Read<Compound> {
    let mut out = Compound::new();
    let (mut whole, mut err) = (true, None);
    for f in fields {
        match f {
            F::Must(k, of) => {
                let r = field(k, of, c);
                also(&mut err, r.err);
                match r.val {
                    Some(v) => out.insert(*k, v),
                    None => whole = false,
                }
            }
            F::May(k, of) | F::Or(k, of, _) | F::Always(k, of, _) => {
                let got = at(c, k).and_then(|v| {
                    let r = read(of, v);
                    also(&mut err, r.err);
                    r.val
                });
                put(&mut out, f, k, got);
            }
            F::Lenient(k, of) | F::LenientOr(k, of, _) => {
                let got = at(c, k).map(|v| read(of, v)).filter(|r| r.err.is_none()).and_then(|r| r.val);
                put(&mut out, f, k, got);
            }
            F::All(more) => {
                let r = read_fields(more, c);
                also(&mut err, r.err);
                match r.val {
                    Some(v) => out.0.extend(v.0),
                    None => whole = false,
                }
            }
            F::Own(read) => {
                let r = read(&without_nulls(c));
                also(&mut err, r.err);
                match r.val {
                    Some(v) => out.0.extend(v.0),
                    None => whole = false,
                }
            }
        }
    }
    Read { val: whole.then_some(out), err }
}

/// Store a field, or what stands for it.
fn put(out: &mut Compound, f: &F, k: &str, got: Option<Tag>) {
    match f {
        F::Or(_, _, d) | F::LenientOr(_, _, d) => {
            if let Some(v) = got.filter(|v| *v != d.tag() && !matches!((v, d), (Tag::List(_, l), D::Nothing) if l.is_empty())) {
                out.insert(k, v);
            }
        }
        F::Always(_, _, d) => out.insert(k, got.unwrap_or_else(|| d.tag())),
        _ => {
            if let Some(v) = got {
                out.insert(k, v);
            }
        }
    }
}
