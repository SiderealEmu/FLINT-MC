//! What of an item a block entity keeps and gives back (vanilla
//! `BlockEntity.applyImplicitComponents`, `collectImplicitComponents` and
//! `removeComponentsFromTag`). A block entity has its own fields for some of the components of
//! the item it was placed from (a head its profile, a shulker box its contents); the others
//! it holds as they are under `components`.

use super::container::{items_from_component, items_to_component, read_items, size_of, write_items};
use crate::nbt::{Compound, Tag};

const CHEST: [(&str, &str); 4] = [("custom_name", "CustomName"), ("lock", "lock"), ("container", "Items"), ("container_loot", "LootTable")];

/// The components a block entity type has fields for, and where it saves them.
pub fn fields(ty: &str) -> &'static [(&'static str, &'static str)] {
    match ty {
        "chest" | "trapped_chest" | "barrel" | "dispenser" | "dropper" | "hopper" | "shulker_box" | "crafter" => {
            &CHEST
        }
        // A plugin's block that keeps items.
        _ if crate::data::block_entities::plugin_container(ty) => &CHEST,
        "furnace" | "blast_furnace" | "smoker" | "brewing_stand" => &[("custom_name", "CustomName"), ("lock", "lock"), ("container", "Items")],
        "beacon" => &[("custom_name", "CustomName"), ("lock", "lock")],
        "banner" => &[("banner_patterns", "patterns"), ("custom_name", "CustomName")],
        "beehive" => &[("bees", "bees")],
        "campfire" | "chiseled_bookshelf" | "shelf" => &[("container", "Items")],
        "command_block" | "enchanting_table" => &[("custom_name", "CustomName")],
        "decorated_pot" => &[("pot_decorations", "sherds"), ("container", "item")],
        "sign" | "hanging_sign" => &[("sign_text_front", "front_text"), ("sign_text_back", "back_text"), ("waxed", "is_waxed")],
        "skull" => &[("profile", "profile"), ("note_block_sound", "note_block_sound"), ("custom_name", "custom_name")],
        _ => &[],
    }
}

/// `BlockEntity.applyComponents`: a block entity takes what the item carries. The fields that
/// have a component of their own take only that, whatever raw data the item also had; signs
/// and pots do theirs where they are placed.
pub fn apply(ty: &str, be: &mut Compound, item: &Compound) {
    let fields = fields(ty);
    let of = |name: &str| item.get(&format!("minecraft:{name}"));
    if !matches!(ty, "sign" | "hanging_sign" | "decorated_pot") {
        for &(name, key) in fields {
            match (name, of(name)) {
                ("container", Some(t)) => be.insert(key, write_items(&items_from_component(Some(t), size_of(ty)))),
                ("container_loot", Some(Tag::Compound(l))) => {
                    for (from, to) in [("loot_table", "LootTable"), ("seed", "LootTableSeed")] {
                        if let Some(v) = l.get(from) {
                            be.insert(to, v.clone());
                        }
                    }
                }
                ("container_loot", _) => {}
                (_, Some(t)) => be.insert(key, t.clone()),
                (_, None) => {
                    be.remove(key);
                }
            }
        }
    }
    let mut rest = Compound::new();
    for (k, v) in &item.0 {
        let name = k.strip_prefix("minecraft:").unwrap_or(k);
        if !k.starts_with('!') && !matches!(name, "block_entity_data" | "block_state") && !fields.iter().any(|f| f.0 == name) {
            rest.insert(k.clone(), v.clone());
        }
    }
    if rest.0.is_empty() {
        be.remove("components");
    } else {
        be.insert("components", Tag::Compound(rest));
    }
}

/// One component a block entity gives to an item made from it, if it has it. A chest, sign or
/// hive says so too when it holds nothing; the item that is given it knows what it need not
/// remember ([`super::item::ItemStack::set_component`]).
pub fn component(ty: &str, be: &Compound, name: &str) -> Option<Tag> {
    let nothing = || Tag::List(10, vec![]);
    let Some(&(_, key)) = fields(ty).iter().find(|f| f.0 == name) else {
        return be.compound("components")?.get(&format!("minecraft:{name}")).cloned();
    };
    Some(match (ty, name) {
        ("decorated_pot", "pot_decorations") => {
            // (Each as an item, also where only its name was saved.)
            let mut sherds = be.compound("sherds").cloned().unwrap_or_default();
            for (_, t) in &mut sherds.0 {
                if let Tag::String(id) = t {
                    let mut c = Compound::new();
                    c.insert("id", Tag::String(std::mem::take(id)));
                    *t = Tag::Compound(c);
                }
            }
            Tag::Compound(sherds)
        }
        ("decorated_pot", "container") => be.compound("item").and_then(|c| items_to_component(&[super::item::ItemStack::from_nbt(c)])).unwrap_or_else(nothing),
        (_, "container") => items_to_component(&read_items(be.list(key), size_of(ty))).unwrap_or_else(nothing),
        (_, "container_loot") => {
            let mut c = Compound::new();
            c.insert("loot_table", be.get("LootTable")?.clone());
            if let Some(seed) = be.get("LootTableSeed") {
                c.insert("seed", seed.clone());
            }
            Tag::Compound(c)
        }
        (_, "sign_text_front" | "sign_text_back") => be.get(key).filter(|t| !blank_sign(t)).cloned().unwrap_or_else(super::container::blank_side),
        (_, "waxed") => (be.int(key)? != 0).then(|| Tag::Compound(Compound::new()))?,
        (_, "bees" | "banner_patterns") => be.get(key).cloned().unwrap_or_else(nothing),
        _ => be.get(key)?.clone(),
    })
}

/// Whether a sign's side is as a new sign's.
fn blank_sign(t: &Tag) -> bool {
    let Tag::Compound(c) = t else { return true };
    c.get("filtered_messages").is_none()
        && c.str("color").is_none_or(|c| c == "black")
        && c.int("has_glowing_text").unwrap_or(0) == 0
        && c.list("messages").is_none_or(|l| l.iter().all(|m| matches!(m, Tag::String(s) if s.is_empty())))
}

/// `collectComponents`: every component it gives, by full name.
pub fn collect(ty: &str, be: &Compound) -> Compound {
    let mut out = be.compound("components").cloned().unwrap_or_default();
    for (name, _) in fields(ty) {
        if let Some(t) = component(ty, be, name) {
            out.insert(format!("minecraft:{name}"), t);
        }
    }
    out
}

/// What is left of its data for the `block_entity_data` component (`saveCustomOnly` without
/// the fields the other components carry), if anything.
pub fn rest(ty: &str, be: &Compound) -> Option<Tag> {
    let mut out = be.clone();
    for k in ["id", "x", "y", "z", "keepPacked", "components"] {
        out.remove(k);
    }
    for (_, key) in fields(ty) {
        out.remove(key);
    }
    out.remove("LootTableSeed");
    if ty == "command_block" {
        out.remove("conditionMet");
        out.remove("powered");
    }
    if out.0.is_empty() {
        return None;
    }
    out.insert("id", Tag::String(format!("minecraft:{ty}")));
    Some(Tag::Compound(out))
}
