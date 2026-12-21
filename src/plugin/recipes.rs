//! Recipes of plugins' own (`custom-recipe` in the plugin API): crafting, cooking, the
//! stonecutter, the smithing table and the brewing stand.
//!
//! A plugin recipe becomes a recipe like vanilla's: `vanilla_form` writes each one the way
//! vanilla's own recipe files are written, and `game::recipe` reads them after vanilla's,
//! so crafting, furnaces, campfires and the stonecutter treat them alike. An ingredient
//! may be a plugin item, which `recipe::Ing` tells apart from the carrier item all plugin
//! items share.
//!
//! What each edition needs beyond that:
//!
//! - **Java** clients leave crafting and cooking results to the server. The stonecutter
//!   screen lists its choices itself from the `update_recipes` packet, so plugin
//!   stonecutter recipes are added there (`java_update_recipes`), with vanilla items as
//!   their input only: the client knows an item by its vanilla item. The smithing table's
//!   and the brewing stand's slots take only items in the packet's item property sets, so
//!   the items of plugin smithing and brewing recipes are added to those (a plugin item as
//!   the item all plugin items are made of). Plugin recipes are not in Java's recipe book.
//! - **Bedrock** clients work out crafting results themselves from the recipes they were
//!   sent, so plugin recipes go into `CraftingData` with their plugin items under their
//!   own Bedrock ids (`bedrock::recipes`).
//!
//! Recipes are fixed while the server runs, like the rest of what plugins add: collected
//! once at start-up, before anything asks for the recipe list.

use super::{BrewingInput, CookingStation, CustomRecipe, RecipeInput, SmithingInput};
use crate::data::items;
use crate::game::ItemStack;
use crate::game::recipe::{Recipe, Station};
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use std::sync::OnceLock;

/// Most recipes all plugins together may add.
const MAX_RECIPES: usize = 4096;

/// What goes into a checked recipe.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// Rows of the pattern (as wide as each other) and the key.
    Shaped {
        pattern: Vec<String>,
        key: Vec<(char, String)>,
    },
    Shapeless(Vec<String>),
    Cooking {
        ingredient: String,
        stations: Vec<Station>,
        ticks: u16,
        xp: f32,
    },
    Stonecutting(String),
    Smithing {
        template: Option<String>,
        base: String,
        addition: Option<String>,
    },
    Brewing {
        /// A vanilla item.
        bottle: String,
        potion: Option<String>,
        reagent: String,
        makes_potion: Option<String>,
    },
}

/// A plugin recipe that passed the checks.
#[derive(Clone, Debug, PartialEq)]
pub struct Def {
    /// `gems:ruby_block`.
    pub id: String,
    pub input: Input,
    /// A vanilla item (`minecraft:...`) or a plugin item.
    pub result: String,
    pub count: u8,
}

static RECIPES: OnceLock<Vec<Def>> = OnceLock::new();

#[cfg(test)]
thread_local! {
    static IN_TEST: std::cell::Cell<Option<&'static [Def]>> = const { std::cell::Cell::new(None) };
}

/// The plugins' recipes (none before start-up has collected them).
pub fn get() -> &'static [Def] {
    #[cfg(test)]
    if let Some(r) = IN_TEST.with(|t| t.get()) {
        return r;
    }
    RECIPES.get().map_or(&[], |v| v.as_slice())
}

/// Make these the server's plugin recipes (once, at start-up, before the recipe list is
/// first used). False when there were some already.
pub fn install(defs: Vec<Def>) -> bool {
    RECIPES.set(defs).is_ok()
}

/// Check what the plugins declared. `items` are the plugin items that exist (with
/// their stack sizes). A recipe with something wrong is left out with an error in the
/// log. Touches no game table but vanilla's item list, so it can run before any is built.
pub fn check(declared: Vec<(String, CustomRecipe)>, plugin_items: &[(String, u8)]) -> Vec<Def> {
    let mut out: Vec<Def> = Vec::new();
    for (plugin, r) in declared {
        let id = format!("{plugin}:{}", r.name);
        match problem(&r, plugin_items) {
            Some(why) => log::error!("plugin {plugin}: recipe \"{}\" is left out: {why}", r.name),
            None if out.iter().any(|d| d.id == id) => log::error!("plugin {plugin}: recipe \"{}\" is declared twice; the first one counts", r.name),
            None if out.len() >= MAX_RECIPES => {
                log::error!("plugin {plugin}: recipe \"{}\" is left out: the server holds at most {MAX_RECIPES} plugin recipes", r.name)
            }
            None => out.push(Def { id, input: input(&r.input), result: r.output.clone(), count: r.count }),
        }
    }
    // By id, so that the order (Bedrock's recipe ids, Java's stonecutter list) does not
    // depend on the order plugins load in.
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn input(i: &RecipeInput) -> Input {
    match i {
        RecipeInput::Shaped(s) => Input::Shaped { pattern: s.pattern.clone(), key: s.key.clone() },
        RecipeInput::Shapeless(v) => Input::Shapeless(v.clone()),
        RecipeInput::Cooking(c) => {
            let mut stations: Vec<Station> = Vec::new();
            for s in &c.stations {
                let s = match s {
                    CookingStation::Furnace => Station::Furnace,
                    CookingStation::BlastFurnace => Station::Blast,
                    CookingStation::Smoker => Station::Smoker,
                    CookingStation::Campfire => Station::Campfire,
                };
                if !stations.contains(&s) {
                    stations.push(s);
                }
            }
            Input::Cooking { ingredient: c.ingredient.clone(), stations, ticks: c.cook_ticks.clamp(1, 32767) as u16, xp: c.experience }
        }
        RecipeInput::Stonecutting(s) => Input::Stonecutting(s.clone()),
        RecipeInput::Smithing(SmithingInput { template, base, addition }) => {
            Input::Smithing { template: template.clone(), base: base.clone(), addition: addition.clone() }
        }
        RecipeInput::Brewing(BrewingInput { bottle, potion, reagent, makes_potion }) => Input::Brewing {
            bottle: bottle.clone(),
            potion: potion.as_deref().map(full_id),
            reagent: reagent.clone(),
            makes_potion: makes_potion.as_deref().map(full_id),
        },
    }
}

/// `strength` and `minecraft:strength` are the same potion.
fn full_id(name: &str) -> String {
    if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") }
}

/// A vanilla potion (`minecraft:awkward`).
fn potion_problem(name: &str) -> Option<String> {
    let known = name.strip_prefix("minecraft:").unwrap_or(if name.contains(':') { "" } else { name });
    (!items::POTION_TYPES.contains(&known)).then(|| format!("\"{name}\" is not a potion (such as minecraft:awkward)"))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A vanilla item by its full id (`minecraft:stick`), not air.
fn vanilla_item(name: &str) -> Option<u16> {
    let n = name.strip_prefix("minecraft:")?;
    items::item_id(n).filter(|&id| id != 0 && n != "air")
}

/// What is wrong with an ingredient, if anything. Tags are looked up later, when the
/// recipe list is built (the tag tables need the block tables).
fn ingredient_problem(name: &str, plugin_items: &[(String, u8)], plugin_ok: bool) -> Option<String> {
    if let Some(tag) = name.strip_prefix('#') {
        let ok = tag.split_once(':').is_some_and(|(ns, path)| {
            !ns.is_empty() && !path.is_empty() && tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-./:".contains(&b))
        });
        return (!ok).then(|| format!("\"{name}\" is not an item tag (such as #minecraft:planks)"));
    }
    if vanilla_item(name).is_some() {
        return None;
    }
    if plugin_items.iter().any(|(id, _)| id == name) {
        return (!plugin_ok)
            .then(|| format!("\"{name}\" is a plugin item, which the stonecutter cannot take (Java tells items apart only by their vanilla item)"));
    }
    Some(format!("\"{name}\" is not an item (a vanilla item is minecraft:<name>, a plugin item <plugin>:<name>)"))
}

fn problem(r: &CustomRecipe, plugin_items: &[(String, u8)]) -> Option<String> {
    if !valid_name(&r.name) {
        return Some("its name must be lowercase letters, digits and _".into());
    }
    let ings: Vec<&String> = match &r.input {
        RecipeInput::Shaped(s) => {
            let width = s.pattern.first().map_or(0, |row| row.chars().count());
            if s.pattern.is_empty() || s.pattern.len() > 3 || width == 0 || width > 3 || s.pattern.iter().any(|row| row.chars().count() != width) {
                return Some("its pattern must be one to three rows of one to three characters, all as wide".into());
            }
            let used: Vec<char> = s.pattern.iter().flat_map(|row| row.chars()).filter(|&c| c != ' ').collect();
            if used.is_empty() {
                return Some("its pattern is empty".into());
            }
            if let Some(c) = used.iter().find(|c| !s.key.iter().any(|(k, _)| k == *c)) {
                return Some(format!("the pattern's '{c}' is not in the key"));
            }
            if let Some((c, _)) = s.key.iter().find(|(k, _)| *k == ' ' || !used.contains(k)) {
                return Some(format!("the key's '{c}' is not in the pattern"));
            }
            if s.key.iter().enumerate().any(|(i, (k, _))| s.key[..i].iter().any(|(o, _)| o == k)) {
                return Some("a character is in the key twice".into());
            }
            s.key.iter().map(|(_, ing)| ing).collect()
        }
        RecipeInput::Shapeless(v) => {
            if v.is_empty() || v.len() > 9 {
                return Some("it must take one to nine ingredients".into());
            }
            v.iter().collect()
        }
        RecipeInput::Cooking(c) => {
            if c.stations.is_empty() {
                return Some("it must name where it cooks".into());
            }
            if c.cook_ticks == 0 || c.cook_ticks > 32767 {
                return Some("it must cook for 1 to 32767 ticks".into());
            }
            if !c.experience.is_finite() || c.experience < 0.0 || c.experience > 1000.0 {
                return Some("its experience must be between 0 and 1000".into());
            }
            vec![&c.ingredient]
        }
        RecipeInput::Stonecutting(s) => {
            if let Some(why) = ingredient_problem(s, plugin_items, false) {
                return Some(why);
            }
            vec![]
        }
        RecipeInput::Smithing(m) => [m.template.as_ref(), Some(&m.base), m.addition.as_ref()].into_iter().flatten().collect(),
        RecipeInput::Brewing(b) => {
            if vanilla_item(&b.bottle).is_none() {
                return Some(format!("its bottle \"{}\" must be a vanilla item, such as minecraft:potion", b.bottle));
            }
            if let Some(why) = b.potion.as_deref().and_then(potion_problem) {
                return Some(why);
            }
            if r.count != 1 {
                return Some("a brewing recipe makes one item".into());
            }
            if let Some(p) = &b.makes_potion {
                if let Some(why) = potion_problem(p) {
                    return Some(why);
                }
                if vanilla_item(&r.output).is_none() {
                    return Some(format!("it makes a potion in \"{}\", which must be a vanilla item, such as minecraft:potion", r.output));
                }
            }
            vec![&b.reagent]
        }
    };
    if let Some(why) = ings.iter().find_map(|i| ingredient_problem(i, plugin_items, true)) {
        return Some(why);
    }
    let most = match (vanilla_item(&r.output), plugin_items.iter().find(|(id, _)| *id == r.output)) {
        (Some(id), _) => items::item(id).max_stack.max(1),
        (None, Some((_, stack))) => *stack,
        (None, None) => return Some(format!("it makes \"{}\", which is not an item (a vanilla item is minecraft:<name>)", r.output)),
    };
    if r.count == 0 || r.count > most {
        return Some(format!("it makes {} of {}, which stacks to {most}", r.count, r.output));
    }
    None
}

/// The plugins' recipes the way vanilla writes its own (the recipe codec's form), with
/// their keys: one for each station a cooking recipe names.
pub fn vanilla_form() -> Vec<(String, Compound)> {
    let defs = get();
    let mut out = Vec::with_capacity(defs.len());
    for d in defs {
        let Some(result) = result(d) else { continue };
        let s = |v: &str| Tag::String(v.to_string());
        let mut r = Compound::new();
        match &d.input {
            Input::Shaped { pattern, key } => {
                r.insert("type", s("minecraft:crafting_shaped"));
                r.insert("pattern", Tag::List(8, pattern.iter().map(|row| s(row)).collect()));
                let mut k = Compound::new();
                for (c, ing) in key {
                    k.insert(c.to_string(), s(ing));
                }
                r.insert("key", Tag::Compound(k));
            }
            Input::Shapeless(ings) => {
                r.insert("type", s("minecraft:crafting_shapeless"));
                r.insert("ingredients", Tag::List(8, ings.iter().map(|i| s(i)).collect()));
            }
            Input::Cooking { ingredient, stations, ticks, xp } => {
                for (n, station) in stations.iter().enumerate() {
                    let (ty, ticks, suffix) = match station {
                        Station::Furnace => ("smelting", *ticks, "smelting"),
                        Station::Blast => ("blasting", (*ticks / 2).max(1), "blasting"),
                        Station::Smoker => ("smoking", (*ticks / 2).max(1), "smoking"),
                        Station::Campfire => ("campfire_cooking", ticks.saturating_mul(3).min(32767), "campfire_cooking"),
                    };
                    let mut c = Compound::new();
                    c.insert("type", s(&format!("minecraft:{ty}")));
                    c.insert("ingredient", s(ingredient));
                    c.insert("cookingtime", Tag::Int(ticks as i32));
                    c.insert("experience", Tag::Float(*xp));
                    c.insert("result", Tag::Compound(result.clone()));
                    let key = if n == 0 { d.id.clone() } else { format!("{}_{suffix}", d.id) };
                    out.push((key, c));
                }
                continue;
            }
            Input::Stonecutting(ing) => {
                r.insert("type", s("minecraft:stonecutting"));
                r.insert("ingredient", s(ing));
            }
            Input::Smithing { template, base, addition } => {
                r.insert("type", s("minecraft:smithing_transform"));
                if let Some(t) = template {
                    r.insert("template", s(t));
                }
                r.insert("base", s(base));
                if let Some(a) = addition {
                    r.insert("addition", s(a));
                }
            }
            Input::Brewing { bottle, potion, reagent, makes_potion } => {
                r.insert("type", s("minecraft:brewing"));
                let mut input = Compound::new();
                input.insert("item", s(bottle));
                if let Some(p) = potion {
                    let mut c = Compound::new();
                    c.insert("potions", s(p));
                    input.insert("potion_contents", Tag::Compound(c));
                }
                r.insert("input", Tag::Compound(input));
                let mut re = Compound::new();
                re.insert("item", s(reagent));
                r.insert("reagent", Tag::Compound(re));
                let mut output = result;
                if let Some(p) = makes_potion {
                    let mut contents = Compound::new();
                    contents.insert("potion", s(p));
                    let mut components = output.compound("components").cloned().unwrap_or_default();
                    components.insert("minecraft:potion_contents", Tag::Compound(contents));
                    output.insert("components", Tag::Compound(components));
                }
                r.insert("output", Tag::Compound(output));
                out.push((d.id.clone(), r));
                continue;
            }
        }
        r.insert("result", Tag::Compound(result));
        out.push((d.id.clone(), r));
    }
    out
}

/// A recipe's result as vanilla writes an item stack.
fn result(d: &Def) -> Option<Compound> {
    let stack = match vanilla_item(&d.result) {
        Some(id) => ItemStack::new(id, d.count),
        None => {
            let reg = super::content::get()?;
            reg.stack(reg.item(&d.result)?, d.count)
        }
    };
    Some(stack.to_nbt())
}

/// The `update_recipes` packet body with the plugins' stonecutter recipes added after
/// vanilla's (`recipes` are the plugin recipes, in the order the server lists them), so
/// a Java client's stonecutter shows them, in the server's order. The body is vanilla's
/// item property sets followed by the stonecutter recipes: a count, then each one's
/// ingredient (a set of items) and what it shows (an item stack template).
pub fn java_update_recipes(vanilla: &[u8], recipes: &[Recipe]) -> Vec<u8> {
    use crate::game::recipe::Kind;
    // The items plugin smithing and brewing recipes take, by the property set that lists
    // them for the client's slots.
    let mut extra: Vec<(&str, Vec<u16>)> = Vec::new();
    let mut add = |set: &'static str, items: &[u16]| match extra.iter_mut().find(|(s, _)| *s == set) {
        Some((_, v)) => v.extend_from_slice(items),
        None => extra.push((set, items.to_vec())),
    };
    for r in recipes {
        match &r.kind {
            Kind::SmithingTransform { template, base, addition, .. } => {
                add("smithing_template", template.as_ref().map_or(&[][..], |i| i.items()));
                add("smithing_base", base.items());
                add("smithing_addition", addition.as_ref().map_or(&[][..], |i| i.items()));
            }
            Kind::Brewing { input, reagent, .. } => {
                add("brewing_input", &[*input]);
                add("brewing_reagent", reagent.items());
            }
            _ => {}
        }
    }
    let with_sets;
    let vanilla = if extra.is_empty() {
        vanilla
    } else {
        with_sets = add_to_sets(vanilla, &extra);
        &with_sets[..]
    };
    let cuts: Vec<(&[u16], &ItemStack)> = recipes
        .iter()
        .filter_map(|r| match &r.kind {
            Kind::Stonecutting { ing, result } if ing.plugin().is_none() => Some((ing.items(), result)),
            _ => None,
        })
        .collect();
    if cuts.is_empty() {
        return vanilla.to_vec();
    }
    let Some((at, count, end)) = stonecutter_count(vanilla) else {
        log::warn!("cannot add plugin stonecutter recipes to Java's recipe list");
        return vanilla.to_vec();
    };
    let mut out = Vec::with_capacity(vanilla.len() + cuts.len() * 16);
    out.extend_from_slice(&vanilla[..at]);
    out.var((count + cuts.len()) as i32);
    out.extend_from_slice(&vanilla[end..]);
    for (items, result) in cuts {
        // HolderSet<Item> as a list: its size + 1, then the items.
        out.var(items.len() as i32 + 1);
        for &it in items {
            out.var(it as i32);
        }
        out.var(SLOT_DISPLAY_ITEM_STACK);
        result.write_java_template(&mut out);
    }
    out
}

/// An `update_recipes` body with these items added to its item property sets (`smithing_base`
/// and the like, without `minecraft:`): after the set's own, those it lacks. The rest of the
/// body stays as it was.
fn add_to_sets(body: &[u8], extra: &[(&str, Vec<u16>)]) -> Vec<u8> {
    let mut r = crate::net::buf::Reader::new(body);
    let mut sets: Vec<(String, Vec<i32>)> = Vec::new();
    let read = (|| -> Option<()> {
        let n = r.var().ok()?;
        for _ in 0..n {
            let name = r.str(256).ok()?.to_string();
            let count = r.var().ok()?;
            let ids = (0..count).map(|_| r.var()).collect::<Result<Vec<i32>, _>>().ok()?;
            sets.push((name, ids));
        }
        Some(())
    })();
    if read.is_none() {
        log::warn!("cannot add plugin smithing and brewing items to Java's recipe list");
        return body.to_vec();
    }
    let rest = &body[body.len() - r.remaining()..];
    for (set, items) in extra {
        let name = format!("minecraft:{set}");
        let ids = match sets.iter_mut().find(|(n, _)| *n == name) {
            Some((_, ids)) => ids,
            None => {
                sets.push((name, Vec::new()));
                &mut sets.last_mut().unwrap().1
            }
        };
        for &it in items {
            if !ids.contains(&(it as i32)) {
                ids.push(it as i32);
            }
        }
    }
    let mut out = Vec::with_capacity(body.len() + 64);
    out.var(sets.len() as i32);
    for (name, ids) in &sets {
        out.str(name);
        out.var(ids.len() as i32);
        for &i in ids {
            out.var(i);
        }
    }
    out.extend_from_slice(rest);
    out
}

/// `SlotDisplay` type `minecraft:item_stack` (its place in the slot display registry),
/// what vanilla's stonecutter recipes show.
const SLOT_DISPLAY_ITEM_STACK: i32 = 5;

/// Where the stonecutter recipes' count starts and ends in an `update_recipes` body, and
/// the count.
fn stonecutter_count(b: &[u8]) -> Option<(usize, usize, usize)> {
    let mut r = crate::net::buf::Reader::new(b);
    let sets = r.var().ok()?;
    for _ in 0..sets {
        r.str(256).ok()?;
        let n = r.var().ok()?;
        for _ in 0..n {
            r.var().ok()?;
        }
    }
    let at = b.len() - r.remaining();
    let count = r.var().ok()? as usize;
    Some((at, count, b.len() - r.remaining()))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::game::recipe::{Kind, parse_recipe, recipes, set_of};
    use crate::plugin::{CookingInput, ShapedInput, content};

    fn shaped(name: &str, pattern: &[&str], key: &[(char, &str)], output: &str, count: u8) -> (String, CustomRecipe) {
        let input = RecipeInput::Shaped(ShapedInput {
            pattern: pattern.iter().map(|r| r.to_string()).collect(),
            key: key.iter().map(|(c, i)| (*c, i.to_string())).collect(),
        });
        ("flint_test".into(), CustomRecipe { name: name.into(), input, output: output.into(), count })
    }

    fn other(name: &str, input: RecipeInput, output: &str, count: u8) -> (String, CustomRecipe) {
        ("flint_test".into(), CustomRecipe { name: name.into(), input, output: output.into(), count })
    }

    fn stack(id: &str, count: u8) -> ItemStack {
        match vanilla_item(id) {
            Some(i) => ItemStack::new(i, count),
            None => {
                let reg = content::get().unwrap();
                reg.stack(reg.item(id).unwrap(), count)
            }
        }
    }

    #[test]
    fn plugin_recipes_are_checked_and_work_like_vanilla_ones() {
        // Vanilla's list first, before this thread has plugin recipes of its own.
        let vanilla_body = recipes().update_recipes.to_vec();
        let _content = content::tests::with_test_blocks();
        let items = vec![("flint_test:shard".to_string(), 16), ("flint_test:planks".to_string(), 64), ("flint_test:glow_stone".to_string(), 64)];
        let cook = |ing: &str, stations: Vec<CookingStation>| {
            RecipeInput::Cooking(CookingInput { ingredient: ing.into(), stations, cook_ticks: 200, experience: 0.5 })
        };
        let declared = vec![
            shaped("glow", &["#p", "p#"], &[('#', "flint_test:shard"), ('p', "#minecraft:planks")], "flint_test:glow_stone", 1),
            other("shards", RecipeInput::Shapeless(vec!["flint_test:planks".into(), "minecraft:stick".into()]), "flint_test:shard", 4),
            other("baked", cook("flint_test:shard", vec![CookingStation::Furnace, CookingStation::Campfire]), "minecraft:brick", 1),
            other("cut", RecipeInput::Stonecutting("minecraft:stone".into()), "flint_test:shard", 2),
            // Left out, each for its own reason.
            shaped("unused_key", &["#"], &[('#', "minecraft:stick"), ('x', "minecraft:stone")], "minecraft:torch", 1),
            shaped("too_tall", &["#", "#", "#", "#"], &[('#', "minecraft:stick")], "minecraft:torch", 1),
            shaped("ragged", &["##", "#"], &[('#', "minecraft:stick")], "minecraft:torch", 1),
            shaped("missing_key", &["#x"], &[('#', "minecraft:stick")], "minecraft:torch", 1),
            other("cut_plugin_item", RecipeInput::Stonecutting("flint_test:shard".into()), "minecraft:stone", 1),
            other("too_many", RecipeInput::Shapeless(vec!["minecraft:stick".into()]), "flint_test:shard", 17),
            other("no_such_item", RecipeInput::Shapeless(vec!["flint_test:nothing".into()]), "minecraft:stone", 1),
            other("makes_nothing", RecipeInput::Shapeless(vec!["minecraft:stick".into()]), "minecraft:air", 1),
            other("never_cooks", cook("minecraft:stick", Vec::new()), "minecraft:torch", 1),
            other("Bad Name", RecipeInput::Shapeless(vec!["minecraft:stick".into()]), "minecraft:torch", 1),
            other("glow", RecipeInput::Shapeless(vec!["minecraft:stick".into()]), "minecraft:torch", 1),
        ];
        let defs = check(declared, &items);
        let ids: Vec<&str> = defs.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["flint_test:baked", "flint_test:cut", "flint_test:glow", "flint_test:shards"]);
        assert_eq!(
            defs[0].input,
            Input::Cooking { ingredient: "flint_test:shard".into(), stations: vec![Station::Furnace, Station::Campfire], ticks: 200, xp: 0.5 }
        );

        // Written as vanilla writes recipes and read back by vanilla's recipe reader.
        let _recipes = with_recipes(defs);
        let list: Vec<Recipe> = vanilla_form()
            .into_iter()
            .map(|(key, c)| Recipe { kind: parse_recipe(&c).unwrap_or_else(|| panic!("{key}: {c:?}")), key, show_notification: false })
            .collect();
        let keys: Vec<&str> = list.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["flint_test:baked", "flint_test:baked_campfire_cooking", "flint_test:cut", "flint_test:glow", "flint_test:shards"]);
        let body = java_update_recipes(&vanilla_body, &list);
        let r = set_of(list, body.clone().into());

        // Crafting takes the plugin item and only it: not its carrier, not another plugin item.
        let e = ItemStack::EMPTY;
        let grid = |a: &str| vec![stack(a, 1), stack("minecraft:oak_planks", 1), stack("minecraft:birch_planks", 1), stack(a, 1)];
        let made = r.craft(&grid("flint_test:shard"), 2).map(|(i, s)| (r.get(i).key.as_str(), content::item_id_of(&s), s.count));
        assert_eq!(made, Some(("flint_test:glow", Some("flint_test:glow_stone"), 1)));
        let mirrored = vec![stack("minecraft:oak_planks", 1), stack("flint_test:shard", 1), stack("flint_test:shard", 1), stack("minecraft:oak_planks", 1)];
        assert!(r.craft(&mirrored, 2).is_some(), "a mirrored shape works too");
        assert!(r.craft(&grid("minecraft:recovery_compass"), 2).is_none(), "the carrier item is not the plugin item");
        assert!(r.craft(&grid("flint_test:planks"), 2).is_none(), "nor is another plugin item");
        let made = r.craft(&[e.clone(), stack("minecraft:stick", 1), stack("flint_test:planks", 1), e.clone()], 2).map(|(_, s)| s);
        assert_eq!(made.as_ref().and_then(content::item_id_of), Some("flint_test:shard"));
        assert_eq!(made.map(|s| s.count), Some(4));

        // Cooking: each station its own recipe, the campfire three times as slow.
        let shard = stack("flint_test:shard", 1);
        let furnace = r.cooking(Station::Furnace, &shard).map(|i| &r.get(i).kind);
        assert!(matches!(furnace, Some(Kind::Cooking { time: 200, result, .. }) if result.info().name == "brick"), "{furnace:?}");
        assert!(matches!(r.cooking(Station::Campfire, &shard).map(|i| &r.get(i).kind), Some(Kind::Cooking { time: 600, .. })));
        assert!(r.cooking(Station::Smoker, &shard).is_none());
        assert!(r.cooking(Station::Furnace, &stack("flint_test:planks", 1)).is_none());

        // The stonecutter, in the server's list and in Java's.
        let cuts = r.stonecutting(&stack("minecraft:stone", 1));
        assert_eq!(cuts.len(), 1);
        let (_, before, _) = stonecutter_count(&vanilla_body).unwrap();
        let (at, after, end) = stonecutter_count(&body).unwrap();
        assert_eq!(after, before + 1);
        assert_eq!(body[..at], vanilla_body[..at]);
        let mut tail = Vec::new();
        tail.var(2);
        tail.var(vanilla_item("minecraft:stone").unwrap() as i32);
        tail.var(SLOT_DISPLAY_ITEM_STACK);
        stack("flint_test:shard", 2).write_java_template(&mut tail);
        assert!(body.ends_with(&tail));
        assert_eq!(body.len(), vanilla_body.len() + tail.len() + (end - at) - (stonecutter_count(&vanilla_body).unwrap().2 - at));

        // Data packs change the recipe list while the server runs: the plugins' recipes stay.
        crate::game::recipe::install(Some(std::collections::BTreeMap::new()));
        let packed = recipes();
        let kept = ["flint_test:glow", "flint_test:shards", "flint_test:baked", "flint_test:baked_campfire_cooking", "flint_test:cut"];
        assert!(kept.iter().all(|k| packed.by_key.contains_key(*k)), "{:?}", packed.by_key.keys().filter(|k| k.starts_with("flint_test")).collect::<Vec<_>>());
        assert!(packed.stonecutting(&stack("minecraft:stone", 1)).iter().any(|&i| packed.get(i).key == "flint_test:cut"));
        assert!(packed.update_recipes.ends_with(&tail));
        crate::game::recipe::install(None);
    }

    #[test]
    fn plugin_smithing_and_brewing_recipes_work_like_vanilla_ones() {
        let vanilla_body = recipes().update_recipes.to_vec();
        let _content = content::tests::with_test_blocks();
        let items = vec![("flint_test:shard".to_string(), 16), ("flint_test:planks".to_string(), 64), ("flint_test:glow_stone".to_string(), 64)];
        let smith = |t: Option<&str>, b: &str, a: Option<&str>| {
            RecipeInput::Smithing(SmithingInput { template: t.map(Into::into), base: b.into(), addition: a.map(Into::into) })
        };
        let brew = |bottle: &str, potion: Option<&str>, reagent: &str, makes: Option<&str>| {
            RecipeInput::Brewing(BrewingInput {
                bottle: bottle.into(),
                potion: potion.map(Into::into),
                reagent: reagent.into(),
                makes_potion: makes.map(Into::into),
            })
        };
        let declared = vec![
            other("shard_pick", smith(Some("flint_test:shard"), "minecraft:diamond_pickaxe", Some("minecraft:stick")), "flint_test:glow_stone", 1),
            other("gilded", smith(None, "minecraft:iron_ingot", Some("flint_test:planks")), "minecraft:gold_ingot", 1),
            other("tonic", brew("minecraft:potion", Some("minecraft:awkward"), "flint_test:shard", None), "flint_test:planks", 1),
            other("lucky", brew("minecraft:potion", Some("thick"), "#minecraft:planks", Some("minecraft:luck")), "minecraft:potion", 1),
            // Left out, each for its own reason.
            other("plugin_bottle", brew("flint_test:shard", None, "minecraft:stick", None), "minecraft:stone", 1),
            other("no_potion", brew("minecraft:potion", Some("minecraft:fizzy"), "minecraft:stick", None), "minecraft:stone", 1),
            other("two", brew("minecraft:potion", None, "minecraft:stick", None), "minecraft:stone", 2),
            other("plugin_potion", brew("minecraft:potion", None, "minecraft:stick", Some("minecraft:luck")), "flint_test:shard", 1),
            other("bad_base", smith(None, "flint_test:nothing", None), "minecraft:stone", 1),
        ];
        let defs = check(declared, &items);
        let ids: Vec<&str> = defs.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["flint_test:gilded", "flint_test:lucky", "flint_test:shard_pick", "flint_test:tonic"]);
        let _recipes = with_recipes(defs);
        let list: Vec<Recipe> = vanilla_form()
            .into_iter()
            .map(|(key, c)| Recipe { kind: parse_recipe(&c).unwrap_or_else(|| panic!("{key}: {c:?}")), key, show_notification: false })
            .collect();

        // Smithing: the plugin item as the template, and only it; the result is the plugin item.
        let pick = list.iter().find(|r| r.key == "flint_test:shard_pick").unwrap();
        let Kind::SmithingTransform { template: Some(t), base, addition: Some(a), result } = &pick.kind else { panic!("{:?}", pick.kind) };
        assert!(t.test(&stack("flint_test:shard", 1)) && !t.test(&stack("minecraft:recovery_compass", 1)) && !t.test(&stack("flint_test:planks", 1)));
        assert!(base.test(&stack("minecraft:diamond_pickaxe", 1)) && a.test(&stack("minecraft:stick", 1)));
        assert_eq!(content::item_id_of(result), Some("flint_test:glow_stone"));
        let gilded = list.iter().find(|r| r.key == "flint_test:gilded").unwrap();
        assert!(matches!(&gilded.kind, Kind::SmithingTransform { template: None, addition: Some(a), .. } if a.plugin() == Some("flint_test:planks")));

        // Java's smithing and brewing slots take the items, the plugin items' carrier too;
        // the rest of the body is vanilla's.
        let body = java_update_recipes(&vanilla_body, &list);
        let sets = |b: &[u8]| {
            let mut r = crate::net::buf::Reader::new(b);
            let n = r.var().unwrap();
            (0..n).map(|_| (r.str(256).unwrap().to_string(), (0..r.var().unwrap()).map(|_| r.var().unwrap() as u16).collect::<Vec<u16>>())).collect::<Vec<_>>()
        };
        let carrier = content::carrier().unwrap();
        let has = |b: &[u8], set: &str, item: u16| sets(b).iter().any(|(n, v)| n == &format!("minecraft:{set}") && v.contains(&item));
        assert!(!has(&vanilla_body, "smithing_template", carrier) && !has(&vanilla_body, "brewing_reagent", carrier));
        assert!(has(&body, "smithing_template", carrier) && has(&body, "smithing_addition", carrier) && has(&body, "brewing_reagent", carrier));
        assert!(has(&body, "smithing_base", vanilla_item("minecraft:iron_ingot").unwrap()));
        assert_eq!(stonecutter_count(&body).map(|(_, n, _)| n), stonecutter_count(&vanilla_body).map(|(_, n, _)| n));
        assert!(body.ends_with(&vanilla_body[stonecutter_count(&vanilla_body).unwrap().0..]));
        assert_eq!(java_update_recipes(&vanilla_body, &[]), vanilla_body, "nothing to add, nothing changes");

        // Brewing, through the brewing stand's own lookup once the recipes are the server's.
        crate::game::recipe::install(Some(std::collections::BTreeMap::new()));
        let potion = |p: &str| {
            let mut s = stack("minecraft:potion", 1);
            let mut c = crate::nbt::Compound::new();
            c.insert("potion", Tag::String(p.into()));
            s.set_component("potion_contents", Tag::Compound(c));
            s
        };
        let output = |bottle: &ItemStack, reagent: &ItemStack| {
            crate::game::machine::brewing_recipe(bottle, reagent).map(|i| match &recipes().get(i).kind {
                Kind::Brewing { output, .. } => output.clone(),
                k => panic!("{k:?}"),
            })
        };
        let tonic = output(&potion("minecraft:awkward"), &stack("flint_test:shard", 1)).expect("awkward potion + shard brews");
        assert_eq!(content::item_id_of(&tonic), Some("flint_test:planks"));
        assert!(output(&potion("minecraft:thick"), &stack("flint_test:shard", 1)).is_none(), "only an awkward potion");
        assert!(output(&potion("minecraft:awkward"), &stack("minecraft:recovery_compass", 1)).is_none(), "the carrier is not the shard");
        let lucky = output(&potion("minecraft:thick"), &stack("minecraft:oak_planks", 1)).expect("thick potion + planks brews");
        assert_eq!(lucky.info().name, "potion");
        assert!(matches!(lucky.component("potion_contents"), Some(Tag::Compound(c)) if c.str("potion") == Some("minecraft:luck")), "{lucky:?}");
        assert!(crate::game::machine::is_reagent(&stack("flint_test:shard", 1)));
        // Vanilla's still work.
        assert!(output(&potion("minecraft:awkward"), &stack("minecraft:blaze_powder", 1)).is_some());
        crate::game::recipe::install(None);
    }

    /// Make these the plugin recipes of the test running on this thread.
    pub fn with_recipes(defs: Vec<Def>) -> InTest {
        IN_TEST.with(|t| t.set(Some(Box::leak(defs.into_boxed_slice()))));
        InTest
    }

    pub struct InTest;

    impl Drop for InTest {
        fn drop(&mut self) {
            IN_TEST.with(|t| t.set(None));
        }
    }
}
