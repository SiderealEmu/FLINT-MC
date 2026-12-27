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
    /// A machine rests beside it that hears of its next change (`sim::containers`).
    pub watched: bool,
    /// The version last written to the world.
    pub saved: u32,
    /// The version when it was last looked at for whether to write it (`Sim::store_containers`).
    pub looked: u32,
    /// The tick a hopper or something like it last reached into it. 0: nobody has since it is here, or
    /// it is not let go for that (`Sim::store_containers`).
    pub used: u64,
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
        BlockInv { items, ty, version: 0, watched: false, saved: 0, looked: 0, used: 0, rest, machine, machine_dirty: false }
    }

    /// The block entity as saved (without id and position, which the world adds).
    pub fn to_nbt(&self) -> Compound {
        self.to_nbt_with(self.machine.as_ref())
    }

    /// The same with its machine in another state.
    pub fn to_nbt_with(&self, machine: Option<&Machine>) -> Compound {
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
        if let Some(m) = machine {
            m.save(&mut c);
        }
        c
    }

    /// Whether the world's copy is out of date.
    pub fn unsaved(&self) -> bool {
        let counts = match &self.machine {
            Some(Machine::Furnace(f)) => f.asleep.is_some(),
            Some(Machine::Campfire(f)) => f.asleep.is_some(),
            Some(Machine::Hopper(h)) => h.asleep && h.cooldown > 0,
            _ => false,
        };
        self.version != self.saved || self.machine_dirty || counts
    }

    /// The custom name given with a named item (an anvil-renamed chest), if any.
    pub fn custom_name(&self) -> Option<&Tag> {
        self.rest.get("CustomName")
    }
}

/// The components of an item somebody typed as data, the way they are after vanilla has read
/// them: in full, without what the item has anyway, and without what cannot be read.
pub fn settle_item(t: &mut Tag) {
    let Tag::Compound(c) = t else { return };
    let Some(given) = c.get("components") else { return };
    let id = c.str("id").and_then(|id| crate::data::items::item_id(id.strip_prefix("minecraft:").unwrap_or(id)));
    let read = super::component_format::patch(given).val.and_then(|t| if let Tag::Compound(c) = t { Some(c) } else { None });
    let kept = id.and_then(|id| ItemStack::with_patch(id, 1, read).components).map(|c| *c).unwrap_or_default();
    c.insert("components", Tag::Compound(kept));
}

/// `ItemCost`: components a paid item has to have, those that every such item has as well.
fn settle_cost(t: &mut Tag) {
    let Tag::Compound(c) = t else { return };
    let Some(given) = c.get("components") else { return };
    let read = super::component_format::exact(given).val;
    c.insert("components", read.unwrap_or_else(|| Tag::Compound(Compound::new())));
}

/// Data somebody typed, the way vanilla writes it once it has read it as the component `name`;
/// none if it cannot be read.
fn settle_as(name: &str, key: &str, c: &mut Compound) {
    if let Some(given) = c.get(key) {
        match super::component_format::component(name, given).val {
            Some(t) => c.insert(key, t),
            None => {
                c.remove(key);
            }
        }
    }
}

/// The items and names in an entity's data as somebody typed them, and in that of its passengers;
/// those of a player from an older version too.
pub fn settle_entity(c: &mut Compound) {
    settle_as("custom_name", "CustomName", c);
    settle_as("can_break", "can_break", c);
    settle_as("suspicious_stew_effects", "stew_effects", c);
    settle_as("potion_contents", "potion_contents", c);
    // (Texts that stand for themselves in data are no components, but read like a name.)
    let text = c.str("id").and_then(|id| match id.trim_start_matches("minecraft:") {
        "command_block_minecart" => Some("LastOutput"),
        "text_display" => Some("text"),
        _ => None,
    });
    if let Some(key) = text {
        settle_as("custom_name", key, c);
    }
    for (k, v) in &mut c.0 {
        match (k.as_str(), v) {
            ("Item" | "item" | "weapon" | "FireworksItem", v) => settle_item(v),
            ("Items" | "Inventory" | "EnderItems", Tag::List(_, l)) => l.iter_mut().for_each(settle_item),
            ("equipment", Tag::Compound(e)) => e.0.iter_mut().for_each(|(_, v)| settle_item(v)),
            ("Offers", Tag::Compound(offers)) => {
                for (_, v) in offers.0.iter_mut().filter(|(k, _)| k == "Recipes") {
                    let Tag::List(_, trades) = v else { continue };
                    for (k, v) in trades.iter_mut().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }).flat_map(|c| &mut c.0) {
                        match k.as_str() {
                            "sell" => settle_item(v),
                            "buy" | "buyB" => settle_cost(v),
                            _ => {}
                        }
                    }
                }
            }
            ("RootVehicle", Tag::Compound(r)) => r.0.iter_mut().filter(|(k, _)| k == "Entity").for_each(|(_, e)| {
                if let Tag::Compound(e) = e {
                    settle_entity(e);
                }
            }),
            ("Passengers" | "ender_pearls", Tag::List(_, l)) => {
                for p in l {
                    if let Tag::Compound(p) = p {
                        settle_entity(p);
                    }
                }
            }
            _ => {}
        }
    }
}

/// A side of a sign nobody has written on.
pub fn blank_side() -> Tag {
    let mut c = Compound::new();
    c.insert("messages", Tag::List(8, vec![Tag::String(String::new()); 4]));
    c.insert("color", Tag::String("black".into()));
    c.insert("has_glowing_text", Tag::Byte(0));
    Tag::Compound(c)
}

/// A sign's data as vanilla writes it once it has read it: both sides and the wax, always,
/// and nothing it does not know.
fn settle_sign(c: &mut Compound) {
    for side in ["front_text", "back_text"] {
        let read = c.get(side).and_then(|t| super::component_format::component("sign_text_front", t).val);
        c.insert(side, read.unwrap_or_else(blank_side));
    }
    for flag in ["is_waxed", "allow_op_features"] {
        let on = c.flag(flag);
        c.insert(flag, Tag::Byte(on as i8));
        if flag == "allow_op_features" && !on {
            c.remove(flag);
        }
    }
    c.0.retain(|(k, _)| matches!(k.as_str(), "front_text" | "back_text" | "is_waxed" | "allow_op_features" | "components" | "id" | "x" | "y" | "z"));
}

/// What a block entity reads of its data (`loadAdditional`); None: not looked at here.
fn known_keys(ty: &str) -> Option<&'static [&'static [&'static str]]> {
    const HOLDS: &[&str] = &["Items", "CustomName", "lock"];
    const LOOT: &[&str] = &["LootTable", "LootTableSeed"];
    Some(match ty {
        "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" => &[HOLDS, LOOT],
        "crafter" => &[HOLDS, LOOT, &["disabled_slots", "crafting_ticks_remaining", "triggered"]],
        "hopper" => &[HOLDS, LOOT, &["TransferCooldown"]],
        "furnace" | "blast_furnace" | "smoker" => &[HOLDS, &["cooking_time_spent", "cooking_total_time", "lit_time_remaining", "lit_total_time", "speed_multiplier", "RecipesUsed"]],
        "brewing_stand" => &[HOLDS, &["BrewTime", "Fuel", "total_brew_time", "total_fuel", "speed_multiplier"]],
        "campfire" => &[&["Items", "CookingTimes", "CookingTotalTimes"]],
        "shelf" => &[&["Items", "align_items_to_bottom"]],
        "chiseled_bookshelf" => &[&["Items", "last_interacted_slot"]],
        "banner" => &[&["CustomName", "patterns"]],
        "beacon" => &[&["CustomName", "lock", "Levels", "primary_effect", "secondary_effect"]],
        "beehive" => &[&["bees", "flower_pos"]],
        "brushable_block" => &[LOOT, &["item"]],
        "command_block" => &[&["Command", "SuccessCount", "CustomName", "TrackOutput", "LastOutput", "UpdateLastExecution", "LastExecution", "auto", "conditionMet", "powered"]],
        "comparator" => &[&["OutputSignal"]],
        "creaking_heart" => &[&["creaking"]],
        "decorated_pot" => &[LOOT, &["item", "sherds"]],
        "enchanting_table" => &[&["CustomName"]],
        "jigsaw" => &[&["name", "target", "pool", "final_state", "joint", "placement_priority", "selection_priority"]],
        "jukebox" => &[&["RecordItem", "ticks_since_song_started", "playlist_position"]],
        "lectern" => &[&["Book", "Page"]],
        "potent_sulfur" => &[&["countdown"]],
        "sculk_sensor" | "calibrated_sculk_sensor" => &[&["last_vibration_frequency", "listener"]],
        "sculk_shrieker" => &[&["warning_level", "listener"]],
        "skull" => &[&["custom_name", "note_block_sound", "profile"]],
        "mob_spawner" => &[&["Delay", "MinSpawnDelay", "MaxSpawnDelay", "SpawnCount", "MaxNearbyEntities", "RequiredPlayerRange", "SpawnRange", "SpawnData", "SpawnPotentials"]],
        "trial_spawner" => &[&["registered_players", "current_mobs", "cooldown_ends_at", "next_mob_spawns_at", "total_mobs_spawned", "spawn_data", "ejecting_loot_table"], &["normal_config", "ominous_config", "target_cooldown_length", "required_player_range"]],
        "vault" => &[&["config", "shared_data", "server_data"]],
        "end_gateway" => &[&["Age", "exit_portal", "ExactTeleport"]],
        "structure_block" => &[
            &["name", "author", "metadata", "posX", "posY", "posZ", "sizeX", "sizeY", "sizeZ", "rotation", "mirror", "mode"],
            &["ignoreEntities", "strict", "powered", "showair", "showboundingbox", "integrity", "seed"],
        ],
        "conduit" => &[&["Target"]],
        "sculk_catalyst" => &[&["cursors"]],
        "test_block" => &[&["mode", "message", "powered"]],
        "test_instance_block" => &[&["data", "errors"]],
        "bed" | "bell" | "copper_golem_statue" | "daylight_detector" | "end_portal" | "ender_chest" => &[],
        _ => return None,
    })
}

/// The items in a block entity's data as somebody typed them (`/setblock`, `/data`), the
/// way they are after vanilla has read them: full ids, a count and a slot each, components
/// in full, and nothing that is no item or has no place.
pub fn settle_items(ty: &'static str, c: &mut Compound) {
    super::be_data::settle(ty, c);
    if matches!(ty, "sign" | "hanging_sign") {
        return settle_sign(c);
    }
    // What is a component on an item is read and written as one.
    for (name, key) in super::block_data::fields(ty) {
        if matches!(*name, "custom_name" | "lock" | "banner_patterns" | "pot_decorations" | "profile" | "note_block_sound") {
            settle_as(name, key, c);
        }
    }
    if ty == "command_block" {
        settle_as("custom_name", "LastOutput", c);
    }
    // (No pattern at all is written for neither.)
    for (block, key) in [("banner", "patterns"), ("decorated_pot", "sherds")] {
        let none = match c.get(key) {
            Some(Tag::List(_, l)) => l.is_empty(),
            Some(Tag::Compound(l)) => l.0.is_empty(),
            _ => false,
        };
        if ty == block && none {
            c.remove(key);
        }
    }
    // Spawners and vaults: nothing that is as it always is, ranges and names in full.
    let own = match ty {
        "mob_spawner" => Some(super::spawner::MobSpawner::load(Some(c)).save()),
        "trial_spawner" => Some(super::trial::TrialSpawner::load(Some(c)).save()),
        "vault" => Some(super::trial::Vault::load(Some(c)).save()),
        _ => None,
    };
    if let Some(own) = own {
        c.0.retain(|(k, _)| matches!(k.as_str(), "id" | "x" | "y" | "z" | "components"));
        for (k, v) in own.0 {
            c.insert(k, v);
        }
    }
    if let Some(known) = known_keys(ty) {
        c.0.retain(|(k, _)| matches!(k.as_str(), "id" | "x" | "y" | "z" | "components") || known.iter().any(|g| g.contains(&k.as_str())));
    }
    fn item(mut t: Tag) -> Option<Compound> {
        settle_item(&mut t);
        if let Tag::Compound(c) = t { Some(c) } else { None }
    }
    let one = match ty {
        "jukebox" => "RecordItem",
        "decorated_pot" | "brushable_block" => "item",
        "lectern" => "Book",
        _ => "Items",
    };
    if let Some(full) = c.str("LootTable").and_then(crate::command::reader::valid_id) {
        c.insert("LootTable", Tag::String(full));
        match c.long("LootTableSeed") {
            Some(seed) if seed != 0 => c.insert("LootTableSeed", Tag::Long(seed)),
            _ => _ = c.remove("LootTableSeed"),
        }
        c.remove(one);
        return;
    }
    c.remove("LootTable");
    c.remove("LootTableSeed"); // means nothing alone
    let page = c.whole("Page").filter(|_| one == "Book");
    if one == "Book" {
        c.remove("Page"); // written with a book only
    }
    if ty == "beacon" {
        c.remove("Levels"); // counted, never read
        // Only what a beacon can give is kept (`BeaconBlockEntity.loadEffect`).
        if let Some(mut m) = Machine::load(ty, c) {
            m.save(c);
        }
    }
    let given = c.remove(one);
    if one == "Items" {
        let given: Vec<Tag> = if let Some(Tag::List(_, l)) = given { l.into_iter().filter_map(item).map(Tag::Compound).collect() } else { Vec::new() };
        let items = read_items(Some(&given), size_of(ty));
        if items.iter().any(|s| !s.is_empty()) {
            c.insert("Items", write_items(&items));
        }
        // (Data without the totals is an old save's to a brewing stand.)
        if ty == "brewing_stand" && c.get("BrewTime").is_none() {
            c.insert("BrewTime", Tag::Int(0));
        }
        // A machine's timers, those that were left out too.
        if ty == "brewing_stand" {
            for (k, usual) in [("total_brew_time", 400), ("total_fuel", 20)] {
                if c.get(k).is_none() {
                    c.insert(k, Tag::Int(usual));
                }
            }
        }
        if matches!(ty, "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "hopper" | "crafter" | "campfire")
            && let Some(mut m) = Machine::load(ty, c)
        {
            m.loaded(&items);
            m.save(c);
        }
        return;
    }
    let stack = given.and_then(item).map(|c| ItemStack::from_nbt(&c)).unwrap_or_default();
    if one == "RecordItem" {
        // `setSongWithoutPlaying`: only a disc whose song is not over by then plays.
        let song = super::blockfx::tables::song_of(&stack).and_then(super::blockfx::tables::song);
        if !song.is_some_and(|s| c.long("ticks_since_song_started").is_some_and(|t| !s.finished(t))) {
            c.remove("ticks_since_song_started");
        }
    }
    if !stack.is_empty() {
        c.insert(one, Tag::Compound(stack.to_nbt()));
    }
    if one == "Book" {
        let pages = ["written_book_content", "writable_book_content"].iter().find_map(|k| stack.component(k)?.as_compound()?.list("pages").map(<[Tag]>::len)).unwrap_or(0);
        if !stack.is_empty() {
            c.insert("Page", Tag::Int(page.unwrap_or(0).clamp(0, pages.max(1) as i64 - 1) as i32));
        }
    }
}

/// Vanilla `ContainerHelper.loadAllItems`: a list of items with a `Slot` byte.
pub fn read_items(list: Option<&[Tag]>, size: usize) -> Vec<ItemStack> {
    let mut items = vec![ItemStack::EMPTY; size];
    for t in list.unwrap_or(&[]) {
        if let Tag::Compound(c) = t {
            // `ItemStackWithSlot`: without a slot it is the first one. One that is no item
            // is skipped and leaves the slot as it was.
            let slot = c.whole("Slot").unwrap_or(0) as u8 as usize;
            let item = ItemStack::from_nbt(c);
            if slot < size && !item.is_empty() {
                items[slot] = item;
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
            c.insert("item", Tag::Compound(s.to_template()));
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

    /// Items in short form, out of place or no items at all, as vanilla 26.4.1 answers
    /// `/data get block` after `/setblock` with them.
    #[test]
    fn typed_items_settle_like_vanilla() {
        use crate::command::{reader::Reader, snbt};
        let settle = |ty: &'static str, given: &str| {
            let mut c = snbt::parse_compound(&mut Reader::new(given)).unwrap_or_else(|_| panic!("{given}"));
            settle_items(ty, &mut c);
            fn sorted(t: &mut Tag) {
                match t {
                    Tag::Compound(c) => {
                        c.0.sort_by(|a, b| a.0.cmp(&b.0));
                        c.0.iter_mut().for_each(|(_, v)| sorted(v));
                    }
                    Tag::List(_, l) => l.iter_mut().for_each(sorted),
                    _ => {}
                }
            }
            let mut t = Tag::Compound(c);
            sorted(&mut t);
            snbt::to_snbt(&t)
        };
        for (ty, given, want) in [
            ("chest", r#"{Items:[{id:"dirt",count:2},{Slot:3b,id:"stone",count:5},{Slot:30b,id:"dirt"},{Slot:3b,id:"nope"},{Slot:-1b,id:"dirt"}]}"#, r#"{Items: [{Slot: 0b, count: 2, id: "minecraft:dirt"}, {Slot: 3b, count: 5, id: "minecraft:stone"}]}"#),
            ("barrel", r#"{LootTableSeed:5L,Items:[{id:"dirt"}]}"#, r#"{Items: [{Slot: 0b, count: 1, id: "minecraft:dirt"}]}"#),
            ("chest", r#"{Items:[{Slot:1.9d,id:"stone",count:4.9d},{Slot:258,id:"stone",count:100},{Slot:3b,id:"stone",count:0}]}"#, r#"{Items: [{Slot: 1b, count: 4, id: "minecraft:stone"}, {Slot: 2b, count: 1, id: "minecraft:stone"}, {Slot: 3b, count: 1, id: "minecraft:stone"}]}"#),
            ("chest", r#"{Items:"x"}"#, "{}"),
            ("chest", r#"{Items:[{id:"dirt"}],LootTable:"chests/igloo_chest"}"#, r#"{LootTable: "minecraft:chests/igloo_chest"}"#),
            ("hopper", r#"{Items:[{Slot:4b,id:"dirt"},{Slot:5b,id:"dirt"}],TransferCooldown:5b}"#, r#"{Items: [{Slot: 4b, count: 1, id: "minecraft:dirt"}], TransferCooldown: 5}"#),
            ("chest", r#"{Items:[{id:"iron_sword",components:{damage:3,"!lore":{},enchantments:{sharpness:2}}}]}"#, r#"{Items: [{Slot: 0b, components: {"!minecraft:lore": {}, "minecraft:damage": 3, "minecraft:enchantments": {"minecraft:sharpness": 2}}, count: 1, id: "minecraft:iron_sword"}]}"#),
            ("chest", r#"{Items:[{id:"iron_sword",components:{damage:3,max_stack_size:200}},{Slot:1b,id:"stone",components:{nope:1}}]}"#, r#"{Items: [{Slot: 0b, components: {"minecraft:damage": 3}, count: 1, id: "minecraft:iron_sword"}, {Slot: 1b, count: 1, id: "minecraft:stone"}]}"#),
            ("lectern", r#"{Book:{id:"written_book",components:{written_book_content:{title:t,author:x,pages:["a","b"]}}},Page:9}"#, r#"{Book: {components: {"minecraft:written_book_content": {author: "x", pages: [{raw: "a"}, {raw: "b"}], title: {raw: "t"}}}, count: 1, id: "minecraft:written_book"}, Page: 1}"#),
            ("chest", r#"{Items:[{id:"stone",components:{damage:3,enchantments:{sharpness:3,smite:300},lore:["a",{nope:1}],food:{nutrition:1}}}]}"#, r#"{Items: [{Slot: 0b, components: {"minecraft:damage": 3, "minecraft:enchantments": {"minecraft:sharpness": 3}, "minecraft:lore": ["a"]}, count: 1, id: "minecraft:stone"}]}"#),
            ("lectern", r#"{Book:{id:"nope"},Page:3}"#, "{}"),
            // What is as it always is goes, but for a config that is there; light limits are lists.
            ("vault", r#"{config:{activation_range:4d,loot_table:"blocks/dirt"},server_data:{total_ejections_needed:3}}"#, r#"{config: {loot_table: "minecraft:blocks/dirt"}, server_data: {}, shared_data: {}}"#),
            ("trial_spawner", r#"{required_player_range:14,registered_players:[],nope:1,normal_config:{spawn_range:4,total_mobs:2f},ominous_config:{total_mobs:2f}}"#, r#"{normal_config: {total_mobs: 2.0f}, ominous_config: {total_mobs: 2.0f}}"#),
            ("trial_spawner", r#"{spawn_data:{entity:{id:"pig"},custom_spawn_rules:{block_light_limit:{min_inclusive:0,max_inclusive:7}}}}"#, r#"{spawn_data: {custom_spawn_rules: {block_light_limit: [0, 7]}, entity: {id: "minecraft:pig"}}}"#),
            ("jukebox", r#"{RecordItem:{id:"music_disc_cat"}}"#, r#"{RecordItem: {count: 1, id: "minecraft:music_disc_cat"}}"#),
            ("decorated_pot", r#"{item:{id:"stone"}}"#, r#"{item: {count: 1, id: "minecraft:stone"}}"#),
        ] {
            assert_eq!(settle(ty, given), want.replace(": ", ":").replace(", ", ","), "{ty}{given}");
        }
    }
}
