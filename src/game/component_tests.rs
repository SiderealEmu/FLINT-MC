//! What item predicates ask of an item's components (`DataComponentPredicates`): damage,
//! enchantments, potions, contents, books, trims and the like. The values asked for are in
//! the form `component_format` reads them into.

use super::effect::{self, Effect};
use super::item::ItemStack;
use super::predicate::{self, Bounds, ItemPred, tag_members};
use crate::nbt::{Compound, Tag};
use std::borrow::Cow;

/// Where components are looked up: a stack's, or a block entity's.
pub type Get<'a> = &'a dyn Fn(&str) -> Option<Cow<'a, Tag>>;

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// Whether a `HolderSet` (a tag, an id or a list of ids) has an entry.
fn in_set(set: &Tag, reg: &str, id: Option<&str>) -> bool {
    let Some(id) = id else { return false };
    match set {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => tag_members(reg, tag).is_some_and(|m| m.iter().any(|x| x == id)),
            None => s == id,
        },
        Tag::List(_, l) => l.iter().any(|x| x.as_str() == Some(id)),
        _ => false,
    }
}

fn bounds(c: &Compound, k: &str) -> Bounds {
    c.get(k).and_then(|t| predicate::bounds(t).ok()).unwrap_or_default()
}

/// A field the thing tested has to agree with, when it is asked for.
fn agrees(want: &Compound, k: &str, have: Option<&Tag>, default: Tag) -> bool {
    want.get(k).is_none_or(|w| w == have.unwrap_or(&default))
}

/// `CollectionPredicate`.
fn collection(want: Option<&Tag>, have: &[Tag], test: &dyn Fn(&Tag, &Tag) -> bool) -> bool {
    let Some(Tag::Compound(want)) = want else { return true };
    let contains = want.get("contains").and_then(|t| t.as_list()).unwrap_or_default();
    let counts = want.get("count").and_then(|t| t.as_list()).unwrap_or_default();
    contains.iter().all(|w| have.iter().any(|h| test(w, h)))
        && counts.iter().filter_map(|e| e.as_compound()).all(|e| {
            let Some(w) = e.get("test") else { return false };
            bounds(e, "count").matches(have.iter().filter(|h| test(w, h)).count() as f64)
        })
        && bounds(want, "size").matches(have.len() as f64)
}

fn enchantments(want: &Tag, have: &Tag) -> bool {
    let Some(have) = have.as_compound() else { return false };
    want.as_list().unwrap_or_default().iter().filter_map(|t| t.as_compound()).all(|w| {
        let levels = bounds(w, "levels");
        let mut some = have.0.iter().filter(|(k, _)| w.get("enchantments").is_none_or(|set| in_set(set, "enchantment", Some(k.as_str()))));
        some.any(|(_, l)| l.as_i64().is_some_and(|l| levels.matches(l as f64)))
    })
}

fn effect(want: &Tag, have: &Effect) -> bool {
    let Some(want) = want.as_compound() else { return false };
    want.0.iter().any(|(k, w)| {
        let Some(w) = w.as_compound() else { return false };
        effect::by_name(short(k)) == Some(have.id)
            && bounds(w, "amplifier").matches(have.amplifier as f64)
            && bounds(w, "duration").matches(have.duration as f64)
            && agrees(w, "ambient", Some(&Tag::Byte(have.ambient as i8)), Tag::Byte(0))
            && agrees(w, "visible", Some(&Tag::Byte(have.particles as i8)), Tag::Byte(1))
    })
}

fn explosion(want: &Tag, have: &Tag) -> bool {
    let (Some(w), Some(h)) = (want.as_compound(), have.as_compound()) else { return false };
    let no = Tag::Byte(0);
    w.get("shape").is_none_or(|s| h.get("shape") == Some(s)) && agrees(w, "has_twinkle", h.get("has_twinkle"), no.clone()) && agrees(w, "has_trail", h.get("has_trail"), no)
}

/// A page's text is the one asked for.
fn page(want: &Tag, have: &Tag) -> bool {
    have.as_compound().and_then(|c| c.get("raw")).is_some_and(|raw| raw == want)
}

fn modifier(want: &Tag, have: &Tag) -> bool {
    let (Some(w), Some(h)) = (want.as_compound(), have.as_compound()) else { return false };
    w.get("attribute").is_none_or(|set| in_set(set, "attribute", h.str("type")))
        && w.get("id").is_none_or(|id| h.get("id") == Some(id))
        && bounds(w, "amount").matches(h.float("amount").unwrap_or(0.0))
        && w.get("operation").is_none_or(|o| h.get("operation") == Some(o))
        && agrees(w, "slot", h.get("slot"), Tag::String("any".into()))
}

/// The items in a container's or a bundle's component.
fn contents(have: &Tag) -> Vec<Tag> {
    let inner = |e: &Tag| e.as_compound().and_then(|c| c.get("item")).cloned();
    have.as_list().unwrap_or_default().iter().map(|e| inner(e).unwrap_or_else(|| e.clone())).collect()
}

fn item_like(want: &Tag, have: &Tag) -> bool {
    have.as_compound().map(ItemStack::from_nbt).is_some_and(|s| predicate::item_pred(want).is_ok_and(|p| item(&p, &s)))
}

/// A test as it was read, made ready to be asked often: data, which is kept as text to be sent
/// to clients, becomes data again.
pub fn ready(kind: &str, want: Tag) -> Tag {
    match &want {
        Tag::String(s) if kind == "custom_data" => crate::command::snbt::parse_str(s).unwrap_or(want),
        _ => want,
    }
}

/// Whether what is asked of a kind of component holds.
pub fn component(kind: &str, want: &Tag, get: Get) -> bool {
    let have = match get(kind) {
        Some(have) => have,
        // (Its test sees no data as empty data.)
        None if kind == "custom_data" => Cow::Owned(Tag::Compound(Compound::new())),
        None => return false,
    };
    let have = &*have;
    let nothing = Compound::new();
    let w = want.as_compound().unwrap_or(&nothing);
    let h = have.as_compound().unwrap_or(&nothing);
    match kind {
        "damage" => {
            let damage = have.as_i64().unwrap_or(0) as f64;
            let max = get("max_damage").and_then(|t| t.as_i64()).unwrap_or(0) as f64;
            bounds(w, "durability").matches(max - damage) && bounds(w, "damage").matches(damage)
        }
        "enchantments" | "stored_enchantments" => enchantments(want, have),
        "potion_contents" => {
            w.get("potions").is_none_or(|set| in_set(set, "potion", h.str("potion"))) && {
                // (Lists of tags: the effects stand for their places in the list.)
                let all = effect::potion_effects(Some(have), 1.0);
                let places: Vec<Tag> = (0..all.len() as i32).map(Tag::Int).collect();
                collection(w.get("effects"), &places, &|w, i| i.as_i64().and_then(|i| all.get(i as usize)).is_some_and(|e| effect(w, e)))
            }
        }
        "custom_data" => super::sim::nbt_matches(want, have),
        "container" | "bundle_contents" => collection(w.get("items"), &contents(have), &item_like),
        "firework_explosion" => explosion(want, have),
        "fireworks" => {
            collection(w.get("explosions"), h.list("explosions").unwrap_or_default(), &explosion) && bounds(w, "flight_duration").matches(h.int("flight_duration").unwrap_or(0) as u8 as f64)
        }
        "writable_book_content" => collection(w.get("pages"), h.list("pages").unwrap_or_default(), &page),
        "written_book_content" => {
            w.get("author").is_none_or(|a| h.get("author") == Some(a))
                && w.get("title").is_none_or(|t| h.compound("title").and_then(|c| c.get("raw")) == Some(t))
                && bounds(w, "generation").matches(h.int("generation").unwrap_or(0) as f64)
                && agrees(w, "resolved", h.get("resolved"), Tag::Byte(0))
                && collection(w.get("pages"), h.list("pages").unwrap_or_default(), &page)
        }
        "attribute_modifiers" => collection(w.get("modifiers"), have.as_list().unwrap_or_default(), &modifier),
        "trim" => {
            w.get("material").is_none_or(|set| in_set(set, "trim_material", h.str("material")))
                && w.get("pattern").is_none_or(|set| in_set(set, "trim_pattern", h.str("pattern")))
        }
        "jukebox_playable" => w.get("song").is_none_or(|set| in_set(set, "jukebox_song", have.as_str())),
        "villager/variant" => in_set(want, "villager_type", have.as_str()),
        // The others only have to be there.
        _ => true,
    }
}

/// Exact values and tests together (`DataComponentMatchers`).
pub fn matchers(exact: Option<&Compound>, tests: &[predicate::CompPred], get: Get) -> bool {
    exact.is_none_or(|c| c.0.iter().all(|(k, v)| get(short(k)).is_some_and(|have| *have == *v))) && tests.iter().all(|t| component(short(&t.ty), &t.value, get))
}

/// `ItemPredicate.matches`.
pub fn item(p: &ItemPred, s: &ItemStack) -> bool {
    let (name, count) = if s.is_empty() { ("air", 0) } else { (crate::plugin::content::item_id_of(s).unwrap_or(s.info().name), s.count) };
    p.items.as_ref().is_none_or(|h| h.has(name)) && p.count.matches(count as f64) && matchers(p.components.as_ref(), &p.partial, &|k| s.whole(k))
}

#[test]
fn items_pass_vanillas_tests() {
    use crate::command::snbt::parse_str;
    use crate::data::items::item_id;
    let stack = |id: &str, patch: &str| {
        let c = super::component_format::patch(&parse_str(patch).unwrap()).result().unwrap();
        ItemStack::with_patch(item_id(id).unwrap(), 1, c.as_compound().cloned())
    };
    let test = |s: &ItemStack, p: &str| item(&predicate::item_pred(&parse_str(p).unwrap()).unwrap(), s);
    let apple = stack("apple", "{}");
    // What an item has from the start counts.
    assert!(test(&apple, "{predicates:{food:{}}}") && !test(&apple, "{predicates:{tool:{}}}"));
    assert!(test(&apple, "{components:{max_stack_size:64}}") && !test(&stack("apple", "{'!food':{}}"), "{predicates:{food:{}}}"));
    let sword = stack("diamond_sword", "{damage:61,enchantments:{sharpness:3}}");
    assert!(test(&sword, "{items:'#swords',predicates:{damage:{durability:1500,damage:{min:61}}}}"));
    assert!(test(&sword, "{predicates:{enchantments:[{enchantments:[smite,sharpness],levels:{min:3}}]}}"));
    assert!(!test(&sword, "{predicates:{enchantments:[{levels:4}]}}"));
    assert!(test(&sword, "{predicates:{attribute_modifiers:{modifiers:{contains:[{attribute:attack_damage,amount:6,slot:mainhand}],size:2}}}}"));
    let potion = stack("potion", "{potion_contents:{potion:swiftness,custom_effects:[{id:luck,duration:5}]}}");
    assert!(test(&potion, "{predicates:{potion_contents:{potions:[swiftness,healing],effects:{contains:[{speed:{duration:3600}},{luck:{}}],size:2}}}}"));
    assert!(!test(&potion, "{predicates:{potion_contents:{potions:healing}}}"));
    let bundle = stack("bundle", "{bundle_contents:[{id:stone,count:3},{id:dirt}]}");
    assert!(test(&bundle, "{predicates:{bundle_contents:{items:{contains:[{items:stone,count:{min:2}}],count:[{test:{},count:2}]}}}}"));
    assert!(!test(&bundle, "{predicates:{bundle_contents:{items:{contains:[{items:stone,count:1}]}}}}"));
    let book = stack("written_book", "{written_book_content:{title:t,author:a,generation:1,pages:[{text:hi}]}}");
    assert!(test(&book, "{predicates:{written_book_content:{title:t,generation:{max:1},pages:{contains:[hi]}}}}"));
    assert!(!test(&book, "{predicates:{written_book_content:{resolved:1b}}}"));
    // Loot tables ask the same questions.
    let loot = |s: &ItemStack, p: serde_json::Value| super::loot::item_matches(s, &p);
    assert!(loot(&sword, serde_json::json!({ "items": "#minecraft:swords", "predicates": { "minecraft:damage": { "damage": { "min": 61 } } } })));
    assert!(!loot(&sword, serde_json::json!({ "items": "#minecraft:swords", "predicates": { "minecraft:damage": { "damage": { "min": 62 } } } })));
    assert!(loot(&apple, serde_json::json!({ "components": { "minecraft:max_stack_size": 64 }, "count": 1 })));
}
