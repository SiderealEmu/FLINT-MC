//! What a recipe file has to look like: vanilla's codecs of every kind of recipe
//! (`Recipe.DIRECT_CODEC`), as tables for `codec::read`.

use super::codec::{C, C::*, D, F, F::*, Read, also, elements, field_with, read};
use super::component_format::{BOUNDS, ITEM, PATCH, SHAPES, TEMPLATE, TRIM_PATTERN, kept, test};
use super::predicate;
use crate::nbt::{Compound, Tag};

/// Kinds of recipes of 26.4.1 (registry `minecraft:recipe_serializer`).
pub const KINDS: [&str; 22] = [
    "blasting", "brewing", "campfire_cooking", "crafting_decorated_pot", "crafting_dye", "crafting_imbue", "crafting_shaped", "crafting_shapeless",
    "crafting_special_bannerduplicate", "crafting_special_bookcloning", "crafting_special_firework_rocket", "crafting_special_firework_star",
    "crafting_special_firework_star_fade", "crafting_special_mapextending", "crafting_special_repairitem", "crafting_special_shielddecoration", "crafting_transmute",
    "smelting", "smithing_transform", "smithing_trim", "smoking", "stonecutting",
];

/// `Ingredient.CODEC`: items or a tag of them, which may be empty, a list not.
const INGREDIENT: C = Then(&SetOf("item", &ITEM), |t| match elements(&t) {
    Some(l) if l.is_empty() => Read::fail("List must have contents"),
    _ => Read::ok(t),
});
/// `TransmuteResult`: an item, or what is changed of the one that goes in.
const CHANGED: C = Either(&Rec(&[May("id", ITEM), Or("count", IntIn(1, 99), D::Int(1)), Or("components", C::Own(|t| kept(read(&PATCH, t))), D::Empty)]), &ITEM);
/// `PotionIngredient`.
const POTION: C = Rec(&[Must("item", INGREDIENT), May("potion_contents", C::Own(|t| test("potion_contents", t)))]);

const COMMON: F = Or("show_notification", Bool, D::Bool(true));
const GROUP: F = Or("group", Str, D::Str(""));
const CRAFTING: F = All(&[COMMON, Or("category", Enum(&["building", "redstone", "equipment", "misc"]), D::Str("misc")), GROUP]);
/// An item with its data, which goes on as JSON.
pub(super) const ITEM_MADE: C = Then(&TEMPLATE, |mut t| {
    if let Tag::Compound(c) = &mut t {
        if let Some(own) = c.get("components").map(predicate::typed) {
            c.insert("components", own);
        }
    }
    Read::ok(t)
});
const RESULT: F = Must("result", ITEM_MADE);
const COOKING: &[F] = &[
    COMMON,
    Or("category", Enum(&["food", "blocks", "misc"]), D::Str("misc")),
    GROUP,
    Must("ingredient", INGREDIENT),
    RESULT,
    Or("experience", Float, D::Float(0.0)),
    Must("cookingtime", Int),
];

pub(super) const RECIPE: C = By("type", &Named("recipe_serializer"), |kind| match kind {
    "crafting_shaped" => &[CRAFTING, F::Own(pattern), RESULT],
    "crafting_shapeless" => &[CRAFTING, RESULT, Must("ingredients", ListOf(&INGREDIENT, 1, 9))],
    "crafting_dye" => &[CRAFTING, Must("target", INGREDIENT), Must("dye", INGREDIENT), RESULT],
    "crafting_imbue" => &[CRAFTING, Must("source", INGREDIENT), Must("material", INGREDIENT), RESULT],
    "crafting_transmute" => &[
        CRAFTING,
        Must("input", INGREDIENT),
        Must("material", INGREDIENT),
        May("material_count", Then(&BOUNDS, |t| within(t, 1, 8))),
        Must("result", CHANGED),
        Or("add_material_count_to_result", Bool, D::Bool(false)),
    ],
    "crafting_decorated_pot" => &[Must("back", INGREDIENT), Must("left", INGREDIENT), Must("right", INGREDIENT), Must("front", INGREDIENT), RESULT],
    "crafting_special_bookcloning" => {
        &[Must("source", INGREDIENT), Must("material", INGREDIENT), May("allowed_generations", Then(&BOUNDS, |t| within(t, 0, 2))), RESULT]
    }
    "crafting_special_mapextending" => &[Must("map", INGREDIENT), Must("material", INGREDIENT), Must("result", CHANGED)],
    "crafting_special_firework_rocket" => &[Must("shell", INGREDIENT), Must("fuel", INGREDIENT), Must("star", INGREDIENT), RESULT],
    "crafting_special_firework_star" => &[
        Must("shapes", Map(&Enum(&SHAPES), &INGREDIENT)),
        Must("trail", INGREDIENT),
        Must("twinkle", INGREDIENT),
        Must("fuel", INGREDIENT),
        Must("dye", INGREDIENT),
        RESULT,
    ],
    "crafting_special_firework_star_fade" => &[Must("target", INGREDIENT), Must("dye", INGREDIENT), RESULT],
    "crafting_special_bannerduplicate" => &[Must("banner", INGREDIENT), RESULT],
    "crafting_special_shielddecoration" => &[Must("banner", INGREDIENT), Must("target", INGREDIENT), RESULT],
    "smelting" | "blasting" | "smoking" | "campfire_cooking" => COOKING,
    "stonecutting" => &[COMMON, Must("ingredient", INGREDIENT), RESULT],
    "smithing_transform" => &[COMMON, May("template", INGREDIENT), Must("base", INGREDIENT), May("addition", INGREDIENT), RESULT],
    "smithing_trim" => &[COMMON, Must("template", INGREDIENT), Must("base", INGREDIENT), Must("addition", INGREDIENT), Must("pattern", TRIM_PATTERN)],
    "brewing" => &[Must("input", POTION), Must("reagent", POTION), Must("output", ITEM_MADE)],
    // (`crafting_special_repairitem` has nothing to say.)
    _ => &[],
});

/// A recipe, as the game reads it: with full ids, and what it does not know left out.
pub fn recipe(t: &Tag) -> Read {
    read(&RECIPE, t)
}

/// `MinMaxBounds.validateContainedInRange`.
fn within(t: Tag, low: i64, high: i64) -> Read {
    let (min, max) = match &t {
        Tag::Compound(c) => (c.int("min"), c.int("max")),
        t => (t.as_i64(), t.as_i64()),
    };
    if min.is_some_and(|m| m >= low) && max.is_some_and(|m| m <= high) {
        return Read::ok(t);
    }
    let from = min.map_or("(-∞".into(), |m| format!("[{m}"));
    let to = max.map_or("+∞)".into(), |m| format!("{m}]"));
    Read::fail(format!("Range must be within [{low}..{high}], but was {from}..{to}"))
}

/// `ShapedRecipePattern`: the rows, and what their letters stand for.
fn pattern(c: &Compound) -> Read<Compound> {
    let key = field_with("key", c, letters);
    let rows = field_with("pattern", c, |t| read(&List(&Str), t).then(rows));
    let mut err = key.err;
    also(&mut err, rows.err);
    // (Rows that are no text are left out, and the others looked at.)
    let (Some(Tag::Compound(key)), Some(rows)) = (key.val, rows.val) else { return Read { val: None, err } };
    Read { val: Some((key, rows)), err }.then(|(key, rows)| {
        if let Err(e) = fits(&key, &rows) {
            return Read::fail(e);
        }
        let mut out = Compound::new();
        out.insert("key", Tag::Compound(key));
        out.insert("pattern", rows);
        Read::ok(out)
    })
}

/// `StrictUnboundedMapCodec` of letters: the first mistake is the only one told.
fn letters(t: &Tag) -> Read {
    let Tag::Compound(c) = t else { return read(&Map(&Str, &INGREDIENT), t) };
    let mut out = Compound::new();
    for (name, v) in &c.0 {
        let mut err = match name.encode_utf16().count() {
            1 if name == " " => Some("Invalid key entry: ' ' is a reserved symbol.".to_string()),
            1 => None,
            _ => Some(format!("Invalid key entry: '{name}' is an invalid symbol (must be 1 character only).")),
        };
        let letter = err.is_none();
        let v = read(&INGREDIENT, v);
        also(&mut err, v.err);
        match (v.val, err) {
            (_, Some(e)) => return Read::fail(if letter { format!("Map entry '{name}' : {e}") } else { e }),
            (Some(v), None) => out.insert(name, v),
            (None, None) => {}
        }
    }
    Read::ok(Tag::Compound(out))
}

fn rows(t: Tag) -> Read {
    let rows = texts(&t);
    let wide = |s: &String| s.encode_utf16().count();
    let wrong = match rows.first() {
        _ if rows.len() > 3 => "too many rows, 3 is maximum",
        None => "empty pattern not allowed",
        // (Row by row: which of the two is told goes by the first row that is wrong.)
        Some(first) => match rows.iter().find_map(|s| if wide(s) > 3 { Some("too many columns, 3 is maximum") } else { (wide(s) != wide(first)).then_some("each row must be the same width") }) {
            Some(e) => e,
            None => return Read::ok(t),
        },
    };
    Read::fail(format!("Invalid pattern: {wrong}"))
}

fn texts(t: &Tag) -> Vec<String> {
    elements(t).unwrap_or_default().iter().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// `unpack`: every letter stands for something, and everything is used.
fn fits(key: &Compound, rows: &Tag) -> Result<(), String> {
    let mut unused: Vec<&str> = key.0.iter().map(|(k, _)| k.as_str()).collect();
    let mut any = false;
    for letter in texts(rows).iter().flat_map(|s| s.chars()).filter(|c| *c != ' ') {
        any = true;
        if key.get(&letter.to_string()).is_none() {
            return Err(format!("Pattern references symbol '{letter}' but it's not defined in the key"));
        }
        unused.retain(|k| !k.starts_with(letter));
    }
    if !any {
        return Err("Index 0 out of bounds for length 0".into());
    }
    if unused.is_empty() { Ok(()) } else { Err(format!("Key defines symbols that aren't used in pattern: {{{}}}", unused.join(", "))) }
}
