//! What Java players get to see of the recipes, made from each recipe's codec form the way
//! vanilla 26.4.1 makes it: `RecipeManager.finalizeRecipeLoading` (item property sets, the
//! stonecutter's list), `unpackRecipeInfo` (recipe book entries with their display ids,
//! groups, categories and placement ingredients) and each recipe class's `display()`.
//!
//! `assets/recipes.nbt.gz` carries vanilla's own encoding of all this for the vanilla recipes;
//! data pack recipes need it made here (the tests check this against vanilla's bytes).

use super::item::ItemStack;
use crate::data::items;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use std::collections::HashMap;

// `SlotDisplays.bootstrap` order.
const S_EMPTY: i32 = 0;
const S_ANY_FUEL: i32 = 1;
const S_WITH_ANY_POTION: i32 = 2;
const S_ONLY_WITH_COMPONENT: i32 = 3;
const S_ITEM: i32 = 4;
const S_ITEM_STACK: i32 = 5;
const S_TAG: i32 = 6;
const S_DYED: i32 = 7;
const S_SMITHING_TRIM: i32 = 8;
const S_COMPOSITE: i32 = 10;
// `RecipeDisplays.bootstrap` order.
const D_SHAPELESS: i32 = 0;
const D_SHAPED: i32 = 1;
const D_FURNACE: i32 = 2;
const D_STONECUTTER: i32 = 3;
const D_SMITHING: i32 = 4;

/// `RecipeBookCategories` registration order.
const CATEGORIES: [&str; 13] = [
    "crafting_building_blocks",
    "crafting_redstone",
    "crafting_equipment",
    "crafting_misc",
    "furnace_food",
    "furnace_blocks",
    "furnace_misc",
    "blast_furnace_blocks",
    "blast_furnace_misc",
    "smoker_food",
    "stonecutter",
    "smithing",
    "campfire",
];

/// The item property sets sent in update_recipes, in the order this sends them.
pub const PROPERTY_SETS: [&str; 9] = [
    "blast_furnace_input",
    "smoker_input",
    "brewing_reagent",
    "smithing_addition",
    "campfire_input",
    "furnace_input",
    "brewing_input",
    "smithing_template",
    "smithing_base",
];

/// One recipe book entry: its recipe, `RecipeDisplayEntry` and the `RecipeDisplay` alone.
pub struct NetDisplay {
    pub recipe: u16,
    pub entry: Vec<u8>,
    pub display: Vec<u8>,
}

/// Everything the network needs for a set of recipes.
pub struct Net {
    pub displays: Vec<NetDisplay>,
    pub update_recipes: Vec<u8>,
    /// Stonecutter recipes in screen order.
    pub stonecutter: Vec<u16>,
}

/// NBT lists of mixed types wrap each entry as {"": value}.
fn unwrap(t: &Tag) -> &Tag {
    match t {
        Tag::Compound(c) if c.0.len() == 1 => c.get("").unwrap_or(t),
        _ => t,
    }
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn item(name: &str) -> Option<i32> {
    items::item_id(name).map(i32::from)
}

/// `ByteBufCodecs.holderSet(ITEM)`: 0 and the tag's name, or the count + 1 and the items.
fn holder_set(b: &mut Vec<u8>, t: &Tag) -> Option<()> {
    match unwrap(t) {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => {
                b.var(0);
                b.str(&full(tag));
            }
            None => {
                b.var(2);
                b.var(item(s).or_else(|| plugin_item(t).map(|s| i32::from(s.id)))?);
            }
        },
        Tag::List(_, l) => {
            b.var(l.len() as i32 + 1);
            for e in l {
                b.var(item(unwrap(e).as_str()?)?);
            }
        }
        _ => return None,
    }
    Some(())
}

/// The items of an ingredient in the order vanilla's holder set has them.
fn ing_items(t: &Tag) -> Vec<u16> {
    match unwrap(t) {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => crate::game::predicate::tag_members("item", &full(tag)).unwrap_or_default().iter().filter_map(|n| items::item_id(n)).collect(),
            None => items::item_id(s).into_iter().collect(),
        },
        Tag::List(_, l) => l.iter().filter_map(|e| unwrap(e).as_str().and_then(items::item_id)).collect(),
        _ => Vec::new(),
    }
}

/// The plugin item an ingredient of a plugin's recipe names, if it names one.
fn plugin_item(t: &Tag) -> Option<ItemStack> {
    let name = unwrap(t).as_str().filter(|n| !n.starts_with('#') && item(n).is_none())?;
    let content = crate::plugin::content::get()?;
    Some(content.stack(content.item(name)?, 1))
}

/// `Ingredient.display()`: always a "tag" slot display over its holder set. A plugin item
/// is shown as itself: all of them are one item to the client.
fn ing_display(b: &mut Vec<u8>, t: &Tag) -> Option<()> {
    if let Some(s) = plugin_item(t) {
        stack_display(b, &s);
        return Some(());
    }
    b.var(S_TAG);
    holder_set(b, t)
}

fn opt_ing_display(b: &mut Vec<u8>, t: Option<&Tag>) -> Option<()> {
    match t {
        Some(t) => ing_display(b, t),
        None => {
            b.var(S_EMPTY);
            Some(())
        }
    }
}

fn item_display(b: &mut Vec<u8>, name: &str) {
    b.var(S_ITEM);
    b.var(item(name).unwrap_or(0));
}

/// An `ItemStackTemplate` from its codec form (a compound or a bare item name).
fn template(t: &Tag) -> Option<ItemStack> {
    let s = match unwrap(t) {
        Tag::Compound(c) => ItemStack::from_nbt(c),
        Tag::String(s) => ItemStack::new(items::item_id(s)?, 1),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

fn stack_display(b: &mut Vec<u8>, s: &ItemStack) {
    b.var(S_ITEM_STACK);
    s.write_java_template(b);
}

/// `TransmuteRecipe.material_count` as (min, max) for the display (`orElse(1)`, `orElse(8)`).
fn material_bounds(t: Option<&Tag>) -> (i32, i32) {
    match t.map(unwrap) {
        None => (1, 1),
        Some(Tag::Compound(c)) => (c.int("min").map_or(1, |n| n as i32), c.int("max").map_or(8, |n| n as i32)),
        Some(t) => t.as_i64().map_or((1, 1), |n| (n as i32, n as i32)),
    }
}

/// One recipe's book data: its displays, group, category and placement ingredients (none for
/// special recipes).
struct Info<'a> {
    displays: Vec<Vec<u8>>,
    group: &'a str,
    category: usize,
    placement: Option<Vec<&'a Tag>>,
}

fn category(name: &str) -> usize {
    CATEGORIES.iter().position(|&c| c == name).unwrap_or(3)
}

fn crafting_category(r: &Compound) -> usize {
    match r.str("category").unwrap_or("misc") {
        "building" => 0,
        "redstone" => 1,
        "equipment" => 2,
        _ => 3,
    }
}

fn shaped_cells(r: &Compound) -> Option<(usize, usize, Vec<Option<&Tag>>)> {
    let pattern: Vec<&str> = r.list("pattern")?.iter().filter_map(|t| unwrap(t).as_str()).collect();
    let key = r.compound("key")?;
    let width = pattern.iter().map(|l| l.chars().count()).max()?;
    let (mut left, mut right, mut top, mut bottom) = (width, 0usize, pattern.len(), 0usize);
    for (y, line) in pattern.iter().enumerate() {
        for (x, ch) in line.chars().enumerate() {
            if ch != ' ' {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    if top > bottom {
        return None;
    }
    let (w, h) = (right - left + 1, bottom - top + 1);
    let mut cells = Vec::with_capacity(w * h);
    for line in &pattern[top..=bottom] {
        let chars: Vec<char> = line.chars().collect();
        for x in left..=right {
            let ch = chars.get(x).copied().unwrap_or(' ');
            cells.push(if ch == ' ' { None } else { Some(key.get(&ch.to_string())?) });
        }
    }
    Some((w, h, cells))
}

fn shapeless_display(slots: &[&dyn Fn(&mut Vec<u8>) -> Option<()>], result: &dyn Fn(&mut Vec<u8>) -> Option<()>) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    b.var(D_SHAPELESS);
    b.var(slots.len() as i32);
    for s in slots {
        s(&mut b)?;
    }
    result(&mut b)?;
    item_display(&mut b, "crafting_table");
    Some(b)
}

fn info(r: &Compound) -> Option<Info<'_>> {
    let ty = r.str("type")?.strip_prefix("minecraft:").unwrap_or(r.str("type")?);
    let group = r.str("group").unwrap_or("");
    let mut displays = Vec::new();
    let none = || Some(Info { displays: Vec::new(), group: "", category: 3, placement: None });
    Some(match ty {
        "crafting_shaped" => {
            let (w, h, cells) = shaped_cells(r)?;
            let result = template(r.get("result")?)?;
            let mut b = Vec::new();
            b.var(D_SHAPED);
            b.var(w as i32);
            b.var(h as i32);
            b.var(cells.len() as i32);
            for c in &cells {
                opt_ing_display(&mut b, *c)?;
            }
            stack_display(&mut b, &result);
            item_display(&mut b, "crafting_table");
            displays.push(b);
            Info { displays, group, category: crafting_category(r), placement: Some(cells.into_iter().flatten().collect()) }
        }
        "crafting_shapeless" => {
            let ings: Vec<&Tag> = r.list("ingredients")?.iter().collect();
            let result = template(r.get("result")?)?;
            let mut b = Vec::new();
            b.var(D_SHAPELESS);
            b.var(ings.len() as i32);
            for i in &ings {
                ing_display(&mut b, i)?;
            }
            stack_display(&mut b, &result);
            item_display(&mut b, "crafting_table");
            displays.push(b);
            Info { displays, group, category: crafting_category(r), placement: Some(ings) }
        }
        "crafting_transmute" => {
            let (input, material) = (r.get("input")?, r.get("material")?);
            let (min, max) = material_bounds(r.get("material_count"));
            let add = r.int("add_material_count_to_result").unwrap_or(0) != 0;
            let res = r.get("result")?;
            let (res_item, res_count, res_components) = match unwrap(res) {
                Tag::Compound(c) => (c.str("id").and_then(items::item_id), c.int("count").unwrap_or(1) as i32, c.compound("components").cloned()),
                Tag::String(s) => (items::item_id(s), 1, None),
                _ => return None,
            };
            let make = |id: u16, count: i32| {
                let mut s = ItemStack::new(id, count.clamp(1, 255) as u8);
                if let Some(c) = &res_components {
                    if !c.0.is_empty() {
                        s.components = Some(Box::new(c.clone()));
                    }
                }
                s
            };
            for n in min..=max {
                let size = if add { n + res_count } else { res_count };
                let mut b = Vec::new();
                b.var(D_SHAPELESS);
                b.var(1 + n);
                ing_display(&mut b, input)?;
                for _ in 0..n {
                    ing_display(&mut b, material)?;
                }
                match res_item {
                    Some(id) => stack_display(&mut b, &make(id, size)),
                    None => {
                        let inputs = ing_items(input);
                        b.var(S_COMPOSITE);
                        b.var(inputs.len() as i32);
                        for id in inputs {
                            stack_display(&mut b, &make(id, size));
                        }
                    }
                }
                item_display(&mut b, "crafting_table");
                displays.push(b);
            }
            let mut placement = vec![input];
            placement.extend(std::iter::repeat_n(material, max.max(0) as usize));
            Info { displays, group, category: crafting_category(r), placement: Some(placement) }
        }
        "crafting_dye" => {
            let (target, dye) = (r.get("target")?, r.get("dye")?);
            let dye_id = super::item::component_id("dye")? as i32;
            let with_dye = |b: &mut Vec<u8>| {
                b.var(S_ONLY_WITH_COMPONENT);
                ing_display(b, dye)?;
                b.var(dye_id);
                Some(())
            };
            let target_display = |b: &mut Vec<u8>| ing_display(b, target);
            let result = |b: &mut Vec<u8>| {
                b.var(S_DYED);
                with_dye(b)?;
                ing_display(b, target)
            };
            displays.push(shapeless_display(&[&target_display, &with_dye], &result)?);
            Info { displays, group, category: crafting_category(r), placement: Some(vec![target, dye]) }
        }
        "crafting_imbue" => {
            let (source, material) = (r.get("source")?, r.get("material")?);
            let result = template(r.get("result")?)?;
            let mut b = Vec::new();
            b.var(D_SHAPED);
            b.var(3);
            b.var(3);
            b.var(9);
            for i in 0..9 {
                if i == 4 {
                    b.var(S_WITH_ANY_POTION);
                    ing_display(&mut b, source)?;
                } else {
                    ing_display(&mut b, material)?;
                }
            }
            b.var(S_WITH_ANY_POTION);
            stack_display(&mut b, &result);
            item_display(&mut b, "crafting_table");
            displays.push(b);
            let placement = (0..9).map(|i| if i == 4 { source } else { material }).collect();
            Info { displays, group, category: crafting_category(r), placement: Some(placement) }
        }
        "smelting" | "blasting" | "smoking" | "campfire_cooking" => {
            let ing = r.get("ingredient")?;
            let result = template(r.get("result")?)?;
            let cat = r.str("category").unwrap_or("misc");
            let (station, category) = match ty {
                "smelting" => ("furnace", match cat {
                    "food" => 4,
                    "blocks" => 5,
                    _ => 6,
                }),
                "blasting" => ("blast_furnace", if cat == "blocks" { 7 } else { 8 }),
                "smoking" => ("smoker", 9),
                _ => ("campfire", 12),
            };
            let mut b = Vec::new();
            b.var(D_FURNACE);
            ing_display(&mut b, ing)?;
            b.var(S_ANY_FUEL);
            stack_display(&mut b, &result);
            item_display(&mut b, station);
            b.var(r.int("cookingtime")? as i32);
            b.f32_be(r.float("experience").unwrap_or(0.0) as f32);
            displays.push(b);
            Info { displays, group, category, placement: Some(vec![ing]) }
        }
        "stonecutting" => {
            let ing = r.get("ingredient")?;
            let result = template(r.get("result")?)?;
            let mut b = Vec::new();
            b.var(D_STONECUTTER);
            ing_display(&mut b, ing)?;
            stack_display(&mut b, &result);
            item_display(&mut b, "stonecutter");
            displays.push(b);
            Info { displays, group: "", category: category("stonecutter"), placement: Some(vec![ing]) }
        }
        "smithing_transform" => {
            let result = template(r.get("result")?)?;
            let mut b = Vec::new();
            b.var(D_SMITHING);
            opt_ing_display(&mut b, r.get("template"))?;
            ing_display(&mut b, r.get("base")?)?;
            opt_ing_display(&mut b, r.get("addition"))?;
            stack_display(&mut b, &result);
            item_display(&mut b, "smithing_table");
            displays.push(b);
            let placement = [r.get("template"), r.get("base"), r.get("addition")].into_iter().flatten().collect();
            Info { displays, group: "", category: category("smithing"), placement: Some(placement) }
        }
        "smithing_trim" => {
            let (t, base, add) = (r.get("template")?, r.get("base")?, r.get("addition")?);
            let pattern = r.str("pattern")?;
            let short = pattern.strip_prefix("minecraft:").unwrap_or(pattern);
            let pid = crate::data::java_registry("trim_pattern").iter().position(|&n| n == short || n == pattern)?;
            let mut b = Vec::new();
            b.var(D_SMITHING);
            ing_display(&mut b, t)?;
            ing_display(&mut b, base)?;
            ing_display(&mut b, add)?;
            b.var(S_SMITHING_TRIM);
            ing_display(&mut b, base)?;
            ing_display(&mut b, add)?;
            b.var(pid as i32 + 1);
            item_display(&mut b, "smithing_table");
            displays.push(b);
            Info { displays, group: "", category: category("smithing"), placement: Some(vec![t, base, add]) }
        }
        // Special recipes (and brewing) have no book entries.
        _ => return none(),
    })
}

/// One recipe book entry (`RecipeDisplayEntry`): its number, what it shows, its group's
/// number, its category and what it takes.
fn book_entry(id: usize, display: &[u8], group: Option<i32>, info: &Info) -> Vec<u8> {
    let mut e = Vec::new();
    e.var(id as i32);
    e.extend_from_slice(display);
    e.var(group.map_or(0, |g| g + 1));
    e.var(info.category as i32);
    match &info.placement {
        Some(p) => {
            e.bool(true);
            e.var(p.len() as i32);
            for t in p {
                holder_set(&mut e, t);
            }
        }
        None => e.bool(false),
    }
    e
}

/// The recipe book entries of plugins' recipes (which have no groups), numbered on after
/// the `first` entries of the others.
pub fn plugin_entries(recipes: &[(u16, Compound)], first: usize) -> Vec<NetDisplay> {
    let mut out: Vec<NetDisplay> = Vec::new();
    for (recipe, r) in recipes {
        let Some(info) = info(r) else { continue };
        for display in &info.displays {
            let entry = book_entry(first + out.len(), display, None, &info);
            out.push(NetDisplay { recipe: *recipe, entry, display: display.clone() });
        }
    }
    out
}

/// Make the network data of recipes given in vanilla's order (by id): (index, codec form).
pub fn encode(recipes: &[(u16, &Compound)]) -> Net {
    let mut displays = Vec::new();
    let mut groups: HashMap<&str, i32> = HashMap::new();
    let mut sets: [Vec<u16>; 9] = Default::default();
    let mut stonecutter = Vec::new();
    let mut cutter = Vec::new();
    let mut cutter_count = 0;
    let set_of = |name: &str| PROPERTY_SETS.iter().position(|&s| s == name).unwrap();
    for &(idx, r) in recipes {
        let Some(info) = info(r) else { continue };
        let ty = r.str("type").unwrap_or("");
        let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
        // finalizeRecipeLoading: property sets and the stonecutter (a recipe that cannot be
        // placed is left out; special recipes always count).
        let placeable = info.placement.as_ref().is_none_or(|p| !p.is_empty());
        if placeable {
            let mut add = |set: &str, t: Option<&Tag>| {
                if let Some(t) = t {
                    sets[set_of(set)].extend(ing_items(t));
                }
            };
            match ty {
                "smithing_transform" | "smithing_trim" => {
                    add("smithing_addition", r.get("addition"));
                    add("smithing_base", r.get("base"));
                    add("smithing_template", r.get("template"));
                }
                "smelting" => add("furnace_input", r.get("ingredient")),
                "blasting" => add("blast_furnace_input", r.get("ingredient")),
                "smoking" => add("smoker_input", r.get("ingredient")),
                "campfire_cooking" => add("campfire_input", r.get("ingredient")),
                "brewing" => {
                    add("brewing_input", r.compound("input").and_then(|c| c.get("item")));
                    add("brewing_reagent", r.compound("reagent").and_then(|c| c.get("item")));
                }
                "stonecutting" => {
                    if let (Some(ing), Some(result)) = (r.get("ingredient"), r.get("result").and_then(template)) {
                        let mut e = Vec::new();
                        if holder_set(&mut e, ing).is_some() {
                            stack_display(&mut e, &result);
                            cutter.extend_from_slice(&e);
                            cutter_count += 1;
                            stonecutter.push(idx);
                        }
                    }
                }
                _ => {}
            }
        }
        // unpackRecipeInfo: book entries.
        let group = if info.group.is_empty() {
            None
        } else {
            let n = groups.len() as i32;
            Some(*groups.entry(info.group).or_insert(n))
        };
        for display in &info.displays {
            let entry = book_entry(displays.len(), display, group, &info);
            displays.push(NetDisplay { recipe: idx, entry, display: display.clone() });
        }
    }
    let mut update = Vec::new();
    update.var(PROPERTY_SETS.len() as i32);
    for (name, set) in PROPERTY_SETS.iter().zip(sets.iter_mut()) {
        set.sort_unstable();
        set.dedup();
        update.str(&format!("minecraft:{name}"));
        update.var(set.len() as i32);
        for &i in set.iter() {
            update.var(i as i32);
        }
    }
    let mut count = Vec::new();
    count.var(cutter_count);
    update.extend_from_slice(&count);
    update.extend_from_slice(&cutter);
    Net { displays, update_recipes: update, stonecutter }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::buf::Reader;

    /// The property sets and stonecutter list of an update_recipes body (set order and item
    /// order inside a set are hash orders in vanilla, so compare them sorted).
    fn decode_update(b: &[u8]) -> (Vec<(String, Vec<i32>)>, usize, Vec<u8>) {
        let mut r = Reader::new(b);
        let n = r.var().unwrap();
        let mut sets = Vec::new();
        for _ in 0..n {
            let k = r.str(256).unwrap().to_string();
            let c = r.var().unwrap();
            let mut ids: Vec<i32> = (0..c).map(|_| r.var().unwrap()).collect();
            ids.sort_unstable();
            sets.push((k, ids));
        }
        sets.sort();
        let count = r.var().unwrap() as usize;
        (sets, count, r.take(r.remaining()).unwrap().to_vec())
    }

    #[test]
    fn vanilla_recipes_encode_like_vanilla() {
        let root = super::super::recipe::vanilla_root();
        let entries: Vec<(String, Compound)> = super::super::recipe::codec_entries(&root);
        let r = super::super::recipe::recipes();
        let list: Vec<(u16, &Compound)> = entries.iter().map(|(k, c)| (r.by_key[k], c)).collect();
        let net = encode(&list);
        assert_eq!(net.displays.len(), r.displays.len(), "as many book entries as vanilla");
        let mut bad = Vec::new();
        for (mine, theirs) in net.displays.iter().zip(&r.displays) {
            if mine.recipe != theirs.recipe || *mine.entry != *theirs.entry || *mine.display != *theirs.display {
                bad.push(r.get(theirs.recipe).key.clone());
            }
        }
        assert!(bad.is_empty(), "{} entries differ, first: {:?}", bad.len(), &bad[..bad.len().min(10)]);
        assert_eq!(net.stonecutter, r.stonecutter);
        assert_eq!(decode_update(&net.update_recipes), decode_update(&r.update_recipes));
    }

    fn json(text: &str) -> Compound {
        match crate::game::predicate::json_tag(&serde_json::from_str(text).unwrap()) {
            Tag::Compound(c) => c,
            _ => panic!(),
        }
    }

    /// Data pack recipes join vanilla's: new ones craft, an override replaces vanilla's in
    /// place, vanilla recipes keep their numbers, and the book follows vanilla's order (path
    /// first, then namespace).
    #[test]
    fn pack_recipes_join_vanilla() {
        use super::super::recipe::{check, install, recipes};
        let vanilla_stick = recipes().by_key["minecraft:stick"];
        let mut pack = std::collections::BTreeMap::new();
        for (k, v) in [
            ("rp:diamond_from_dirt", r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:dirt","minecraft:dirt"],"result":{"id":"minecraft:diamond","count":3}}"#),
            ("minecraft:oak_planks", r##"{"type":"minecraft:crafting_shapeless","category":"building","group":"planks","ingredients":["#minecraft:oak_logs"],"result":{"id":"minecraft:oak_planks","count":2}}"##),
            ("rp:dirt_cutting", r#"{"type":"minecraft:stonecutting","ingredient":"minecraft:dirt","result":{"id":"minecraft:coarse_dirt","count":2}}"#),
        ] {
            let c = json(v);
            assert_eq!(check(&c), None, "{k}");
            pack.insert(k.to_string(), c);
        }
        assert!(check(&json(r#"{"type":"minecraft:smelting","ingredient":"minecraft:dirt","result":"minecraft:stone"}"#)).is_some(), "cookingtime is required");
        assert!(check(&json(r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:nope"],"result":"minecraft:stone"}"#)).is_some());
        install(Some(pack));
        let r = recipes();
        let dirt = ItemStack::new(items::item_id("dirt").unwrap(), 1);
        let grid = [dirt.clone(), dirt.clone(), ItemStack::EMPTY, ItemStack::EMPTY];
        let (_, out) = r.craft(&grid, 2).expect("two dirt craft");
        assert_eq!((out.id, out.count), (items::item_id("diamond").unwrap(), 3));
        let log = ItemStack::new(items::item_id("oak_log").unwrap(), 1);
        let (_, out) = r.craft(&[log], 1).expect("planks");
        assert_eq!(out.count, 2, "the pack's oak planks recipe replaced vanilla's");
        assert_eq!(r.by_key["minecraft:stick"], vanilla_stick, "vanilla recipes keep their numbers");
        let cut = r.by_key["rp:dirt_cutting"];
        assert!(r.stonecutting(&dirt).contains(&cut));
        // The book: rp:dirt_cutting sorts by its path, among vanilla's "d..." recipes.
        let first = r.displays_of[&cut][0] as usize;
        let before = r.get(r.displays[first - 1].recipe).key.clone();
        assert!(before.starts_with("minecraft:d") && before.as_str() < "minecraft:dirt_cutting", "{before}");
        install(None);
        assert!(recipes().by_key.get("rp:dirt_cutting").is_none());
    }
}
