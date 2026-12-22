//! Block inventories: chests, barrels, shulker boxes, dispensers, droppers, hoppers,
//! furnaces and brewing stands (and beacons, which keep no items but work on their own).
//!
//! A block's items live in its block entity (vanilla's `Items` list). While a screen is open
//! on the block, or while the block works on its own (a lit furnace, a hopper), the
//! simulation keeps a live copy here; changes are written back to the world every second
//! and when the copy is let go.

use super::item::ItemStack;
use super::machine::Machine;
use crate::nbt::{Compound, Tag};

/// Slots of a block entity type's inventory.
pub fn size_of(ty: &str) -> usize {
    match ty {
        "dispenser" | "dropper" | "crafter" => 9,
        "hopper" | "brewing_stand" => 5,
        "furnace" | "blast_furnace" | "smoker" => 3,
        "campfire" => 4,
        "chiseled_bookshelf" => 6,
        "shelf" => 3,
        "decorated_pot" | "jukebox" | "lectern" => 1,
        "beacon" => 0,
        _ => crate::data::blocks::holds(ty).map_or(27, |(_, h)| h.slots as usize),
    }
}

/// Block entity types that work every tick while their chunk is near a player.
pub fn ticks(ty: &str) -> bool {
    matches!(ty, "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "hopper" | "campfire" | "beacon" | "piston" | "crafter" | "daylight_detector" | "end_gateway" | "jukebox" | "sculk_sensor" | "calibrated_sculk_sensor" | "sculk_shrieker" | "sculk_catalyst" | "mob_spawner" | "trial_spawner" | "vault" | "conduit" | "creaking_heart" | "potent_sulfur" | "beehive")
}

pub struct BlockInv {
    pub items: Vec<ItemStack>,
    /// Block entity type ("chest", "barrel"...).
    pub ty: &'static str,
    /// Bumped on every change; screens compare it to skip unchanged containers.
    pub version: u32,
    /// The version last written to the world.
    pub saved: u32,
    /// The block entity's other saved fields (CustomName, Lock, LootTable...), kept as is.
    pub rest: Compound,
    /// A furnace's or brewing stand's working state.
    pub machine: Option<Machine>,
    /// The machine state changed since it was last written to the world.
    pub machine_dirty: bool,
}

/// Whether what a block kept stays when it turns into another block
/// (`shouldChangedStateKeepBlockEntity`): the same block in another state, and copper chests
/// and golem statues that rust or are waxed or scraped.
pub fn keeps_block_entity(old: &str, new: &str) -> bool {
    old == new || ["copper_chest", "copper_golem_statue"].iter().any(|k| old.ends_with(k) && new.ends_with(k))
}

impl BlockInv {
    /// From a block entity's saved data (None: a new, empty container).
    pub fn load(be: Option<Compound>, ty: &'static str) -> BlockInv {
        let mut rest = be.unwrap_or_default();
        let items = match ty {
            // A jukebox and a decorated pot save their one item on its own.
            "jukebox" => vec![rest.compound("RecordItem").map(ItemStack::from_nbt).unwrap_or_default()],
            "decorated_pot" => vec![rest.compound("item").map(ItemStack::from_nbt).unwrap_or_default()],
            // A lectern's book; the page it is turned to stays in `rest`.
            "lectern" => vec![rest.compound("Book").map(ItemStack::from_nbt).unwrap_or_default()],
            _ => read_items(rest.list("Items"), size_of(ty)),
        };
        for k in ["Items", "RecordItem", "id", "x", "y", "z", "keepPacked"] {
            rest.remove(k);
        }
        if ty == "decorated_pot" {
            rest.remove("item");
        }
        if ty == "lectern" {
            rest.remove("Book");
        }
        let mut machine = Machine::load(ty, &mut rest);
        if let Some(m) = &mut machine {
            m.loaded(&items);
        }
        BlockInv { items, ty, version: 0, saved: 0, rest, machine, machine_dirty: false }
    }

    /// The block entity as saved (without id and position, which the world adds).
    pub fn to_nbt(&self) -> Compound {
        let mut c = self.rest.clone();
        if self.ty == "jukebox" || self.ty == "decorated_pot" {
            if let Some(item) = self.items.first().filter(|s| !s.is_empty()) {
                c.insert(if self.ty == "jukebox" { "RecordItem" } else { "item" }, Tag::Compound(item.to_nbt()));
            }
        } else if self.ty == "lectern" {
            // `LecternBlockEntity.saveAdditional`: the book and its page, or neither.
            match self.items.first().filter(|s| !s.is_empty()) {
                Some(book) => {
                    c.insert("Book", Tag::Compound(book.to_nbt()));
                    if c.get("Page").is_none() {
                        c.insert("Page", Tag::Int(0));
                    }
                }
                None => {
                    c.remove("Page");
                }
            }
        } else if self.items.iter().any(|s| !s.is_empty()) {
            c.insert("Items", write_items(&self.items));
        }
        if let Some(m) = &self.machine {
            m.save(&mut c);
        }
        c
    }

    /// Whether the world's copy is out of date.
    pub fn unsaved(&self) -> bool {
        self.version != self.saved || self.machine_dirty
    }

    /// The custom name given with a named item (an anvil-renamed chest), if any.
    pub fn custom_name(&self) -> Option<&Tag> {
        self.rest.get("CustomName")
    }
}

/// Vanilla `ContainerHelper.loadAllItems`: a list of items with a `Slot` byte.
pub fn read_items(list: Option<&[Tag]>, size: usize) -> Vec<ItemStack> {
    let mut items = vec![ItemStack::EMPTY; size];
    for t in list.unwrap_or(&[]) {
        if let Tag::Compound(c) = t {
            let slot = c.int("Slot").unwrap_or(-1) as u8 as usize;
            if slot < size {
                items[slot] = ItemStack::from_nbt(c);
            }
        }
    }
    items
}

/// Vanilla `ContainerHelper.saveAllItems`: non-empty slots with their `Slot` byte.
pub fn write_items(items: &[ItemStack]) -> Tag {
    let list = items
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, s)| {
            let mut c = s.to_nbt();
            c.insert("Slot", Tag::Byte(i as i8));
            Tag::Compound(c)
        })
        .collect();
    Tag::List(10, list)
}

/// The `container` item component (a shulker box's contents as an item): a list of
/// `{slot, item}` entries.
pub fn items_to_component(items: &[ItemStack]) -> Option<Tag> {
    let list: Vec<Tag> = items
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, s)| {
            let mut c = Compound::new();
            c.insert("slot", Tag::Int(i as i32));
            // `ItemStackTemplate` leaves out a count of one.
            let mut item = s.to_nbt();
            if s.count == 1 {
                item.remove("count");
            }
            c.insert("item", Tag::Compound(item));
            Tag::Compound(c)
        })
        .collect();
    (!list.is_empty()).then_some(Tag::List(10, list))
}

/// Items from a `container` item component.
pub fn items_from_component(t: Option<&Tag>, size: usize) -> Vec<ItemStack> {
    let mut items = vec![ItemStack::EMPTY; size];
    if let Some(Tag::List(_, list)) = t {
        for e in list {
            if let Tag::Compound(c) = e {
                let slot = c.int("slot").unwrap_or(-1);
                if let (true, Some(item)) = ((0..size as i64).contains(&slot), c.compound("item")) {
                    items[slot as usize] = ItemStack::from_nbt(item);
                }
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_round_trip() {
        let mut items = vec![ItemStack::EMPTY; 27];
        items[0] = ItemStack::new(1, 64);
        items[26] = ItemStack::new(2, 3);
        let mut be = Compound::new();
        be.insert("Items", write_items(&items));
        be.insert("CustomName", Tag::String("Loot".into()));
        let inv = BlockInv::load(Some(be), "chest");
        assert_eq!(inv.items, items);
        assert!(inv.custom_name().is_some());
        let back = inv.to_nbt();
        assert_eq!(back.list("Items").map(|l| l.len()), Some(2));
        let c = items_to_component(&items);
        assert_eq!(items_from_component(c.as_ref(), 27), items);
    }
}
