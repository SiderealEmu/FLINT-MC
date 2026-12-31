//! The components every item has from the start (`Item.components`): a stack only stores how
//! it differs from them.
//!
//! They come from vanilla's own report, packed into `src/assets/item_components.z` by
//! tools/gen_item_components.py: a line for each value of each component, with the items
//! that have it.

use super::component_format;
use super::item::ItemStack;
use crate::data::items;
use crate::nbt::{Compound, Tag};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;

struct Known {
    values: Vec<Tag>,
    /// Which value each item has, counted from 1; 0: it does not have the component.
    of: Vec<u8>,
}

fn table() -> &'static BTreeMap<&'static str, Known> {
    static T: OnceLock<BTreeMap<&'static str, Known>> = OnceLock::new();
    T.get_or_init(|| {
        let mut s = String::new();
        flate2::read::ZlibDecoder::new(&include_bytes!("../assets/item_components.z")[..]).read_to_string(&mut s).expect("item_components.z");
        let mut all: BTreeMap<&'static str, Known> = BTreeMap::new();
        for line in s.leak().lines() {
            let mut parts = line.split('\t');
            let (Some(name), Some(value), Some(who)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let known = all.entry(name).or_insert_with(|| Known { values: Vec::new(), of: vec![0; items::ITEMS.len()] });
            let value = super::predicate::json_tag(&serde_json::from_str(value).expect("item_components.z"));
            // Reading it as a component gives the numbers their kinds.
            known.values.push(super::codec::of_vanilla(|| component_format::component(name, &value)).val.unwrap_or(value));
            let n = known.values.len() as u8;
            if who == "*" {
                known.of.iter_mut().filter(|v| **v == 0).for_each(|v| *v = n);
            } else {
                who.split(',').filter_map(items::item_id).for_each(|id| known.of[id as usize] = n);
            }
        }
        all
    })
}

/// A component an item has from the start.
pub fn get(item: u16, name: &str) -> Option<Cow<'static, Tag>> {
    if item == 0 {
        return None;
    }
    match name {
        "item_model" => return Some(Cow::Owned(Tag::String(format!("minecraft:{}", items::item(item).name)))),
        "item_name" => {
            let mut c = Compound::new();
            c.insert("translate", Tag::String(super::sim::item_key(item)));
            return Some(Cow::Owned(Tag::Compound(c)));
        }
        _ => {}
    }
    let known = table().get(name)?;
    let n = *known.of.get(item as usize)?;
    known.values.get((n as usize).checked_sub(1)?).map(Cow::Borrowed)
}

/// The first item, as they are counted, that has a component's value (its place in `values`).
fn first(known: &Known, value: usize) -> usize {
    known.of.iter().position(|&v| v as usize == value + 1).unwrap_or(usize::MAX)
}

/// The first of the entries the items' own components name that is not there: (registry, id).
pub fn missing_entry() -> Option<(&'static str, &'static str)> {
    const OF: [(&str, &str); 8] = [
        ("dispense_behavior", "dispense_behavior"),
        ("jukebox_playable", "jukebox_song"),
        ("provides_pottery_pattern", "decorated_pot_pattern"),
        ("block_transformer", "block_transformer"),
        ("damage_type", "damage_type"),
        ("provides_trim_material", "trim_material"),
        ("instrument", "instrument"),
        ("chicken/variant", "chicken_variant"),
    ];
    let named = OF.iter().filter_map(|(component, reg)| Some((*reg, table().get(component)?)));
    let named = named.flat_map(|(reg, known)| known.values.iter().enumerate().filter_map(move |(n, v)| Some((first(known, n), reg, v.as_str()?))));
    named.filter(|(_, reg, id)| !super::codec::known(reg, id)).min_by_key(|(first, ..)| *first).map(|(_, reg, id)| (reg, id))
}

/// The tags the items' own components name, in the items' order: (component, tag).
pub fn tags() -> &'static [(&'static str, String)] {
    static T: OnceLock<Vec<(&'static str, String)>> = OnceLock::new();
    fn find(t: &Tag, out: &mut Vec<String>) {
        match t {
            Tag::String(s) => out.extend(s.strip_prefix("#minecraft:").map(str::to_string)),
            Tag::List(_, l) => l.iter().for_each(|t| find(t, out)),
            Tag::Compound(c) => c.0.iter().for_each(|(_, t)| find(t, out)),
            _ => {}
        }
    }
    T.get_or_init(|| {
        let mut out: Vec<(usize, &'static str, String)> = Vec::new();
        for name in ["repairable", "tool", "damage_resistant", "blocks_attacks", "equippable", "provides_banner_patterns"] {
            let Some(known) = table().get(name) else { continue };
            for (n, value) in known.values.iter().enumerate() {
                let mut tags = Vec::new();
                find(value, &mut tags);
                out.extend(tags.into_iter().map(|t| (first(known, n), name, t)));
            }
        }
        out.sort_by_key(|(first, _, _)| *first);
        out.into_iter().map(|(_, name, tag)| (name, tag)).collect()
    })
}

impl ItemStack {
    /// A stack with a component patch, of which only what differs from the item's own
    /// components is kept (`PatchedDataComponentMap.fromPatch`).
    pub fn with_patch(id: u16, count: u8, patch: Option<Compound>) -> ItemStack {
        if id == 0 || count == 0 {
            return ItemStack::EMPTY;
        }
        let mut c = patch.unwrap_or_default();
        c.0.retain(|(k, v)| match k.strip_prefix('!') {
            Some(gone) => get(id, gone.trim_start_matches("minecraft:")).is_some(),
            None => !get(id, k.trim_start_matches("minecraft:")).is_some_and(|own| *own == *v),
        });
        ItemStack { id, count, components: (!c.0.is_empty()).then(|| Box::new(c)) }
    }

    /// Change components by a patch from a file (`applyComponents`).
    pub fn apply_patch(&mut self, patch: Compound) {
        let mut c = self.components.take().map(|c| *c).unwrap_or_default();
        for (k, v) in patch.0 {
            let other = k.strip_prefix('!').map_or_else(|| format!("!{k}"), str::to_string);
            c.remove(&other);
            c.insert(k, v);
        }
        *self = ItemStack::with_patch(self.id, self.count, Some(c));
    }

    /// The value a component has: the stack's, or the one its item comes with.
    pub fn whole(&self, name: &str) -> Option<Cow<'_, Tag>> {
        if self.is_empty() {
            return None;
        }
        if let Some(v) = self.component(name) {
            return Some(Cow::Borrowed(v));
        }
        let gone = |(k, _): &(String, Tag)| k.strip_prefix("!minecraft:") == Some(name);
        if self.components.as_ref().is_some_and(|c| c.0.iter().any(gone)) {
            return None;
        }
        get(self.id, name)
    }

    fn whole_int(&self, name: &str) -> Option<i64> {
        self.whole(name)?.as_i64()
    }

    /// What is wrong with a stack that cannot be (`ItemStack.validateStrict`).
    pub fn wrong(&self) -> Option<String> {
        let max = self.whole_int("max_stack_size").unwrap_or(1);
        let worn_out = self.whole_int("max_damage");
        if worn_out.is_some() && max > 1 {
            return Some("Item cannot be both damageable and stackable".into());
        }
        for (name, key) in [("container", Some("item")), ("bundle_contents", None), ("charged_projectiles", None)] {
            let Some(l) = self.whole(name) else { continue };
            for e in l.as_list().unwrap_or_default() {
                let item = match key {
                    Some(k) => e.as_compound().and_then(|c| c.get(k)),
                    None => Some(e),
                };
                let Some(s) = item.and_then(|t| t.as_compound()).map(ItemStack::from_nbt) else { continue };
                let max = s.whole_int("max_stack_size").unwrap_or(1);
                if s.count as i64 > max {
                    return Some(format!("Item stack with count of {} was larger than maximum: {max}", s.count));
                }
            }
        }
        if self.count as i64 > max {
            return Some(format!("Item stack with stack size of {} was larger than maximum: {max}", self.count));
        }
        let (worn_out, damage) = (worn_out?, self.whole_int("damage")?);
        // (`isBroken`: only of what can be damaged.)
        (self.whole("unbreakable").is_none() && damage >= worn_out)
            .then(|| format!("Item stack damage {} was equal to or greater than maximum: {worn_out}", damage.clamp(0, worn_out)))
    }
}

#[test]
fn items_come_with_components() {
    let id = |n: &str| items::item_id(n).unwrap();
    assert_eq!(get(id("apple"), "food").unwrap().as_compound().unwrap().get("saturation"), Some(&Tag::Float(2.4)));
    assert_eq!(get(id("diamond_sword"), "max_damage").unwrap().as_i64(), Some(1561));
    assert_eq!(get(id("dirt"), "max_stack_size").unwrap().as_i64(), Some(64));
    assert!(get(id("dirt"), "food").is_none());
    // The formats read every value vanilla gives an item, and what they store reads the same.
    for (name, known) in table() {
        for v in &known.values {
            assert_eq!(component_format::component(name, v), super::codec::Read::ok(v.clone()), "{name}");
        }
    }
    // What says nothing new is not kept.
    let mut patch = Compound::new();
    patch.insert("minecraft:damage", Tag::Int(0));
    patch.insert("!minecraft:food", Tag::Compound(Compound::new()));
    patch.insert("!minecraft:tool", Tag::Compound(Compound::new()));
    let s = ItemStack::with_patch(id("diamond_sword"), 1, Some(patch));
    assert_eq!(s.components.as_ref().unwrap().0.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["!minecraft:tool"]);
    assert!(s.whole("tool").is_none() && s.whole("weapon").is_some());
}
