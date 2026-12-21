//! What plugins add to the game: items and blocks of their own.
//!
//! A plugin says what an item or a block is once (`content` in the plugin API): a name,
//! pictures and a few traits. Flint turns that into what each kind of client needs, so
//! players still install nothing:
//!
//! - **Java** gets a resource pack, served over HTTP on the game port and offered while
//!   the player joins. An item is a vanilla carrier with components: `item_model` gives
//!   it its look, `item_name` its name, and `custom_data` says which plugin item it is.
//!   The carrier is the recovery compass: it does nothing when used and no recipe, trade
//!   or mob wants it, so nothing in the vanilla game mistakes a plugin item for something
//!   else. A block is shown as a spare note block state (`data::java_blocks`), which the
//!   pack gives the block's model. Worlds stay readable by vanilla as far as items go; a
//!   plugin block is saved under its own name, which only Flint with that plugin knows.
//! - **Bedrock** gets real items and blocks of their own (entries in the item registry
//!   and the block list the client is sent) and a resource pack with their pictures,
//!   downloaded over the game connection.
//!
//! In the server a plugin block is a block of its own (`data::blocks::Custom`): its own
//! state after vanilla's, a row in every block table. The item that places it is a plugin
//! item with the same id.
//!
//! Content is fixed while the server runs. It is collected once at start-up, before the
//! world opens and before anyone can connect, and never changes after that: the block
//! tables are built from it, and clients are told about items, blocks and packs as they
//! join and cannot be told again.

use super::zip::Zip;
use super::{BlockDrops, BlockMaterial, CustomBlock, CustomItem, ToolLevel};
use crate::data::blocks::{self, Custom};
use crate::data::{items, java_blocks};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// The key in an item's `custom_data` that names the plugin item it is.
pub const MARK: &str = "flint:item";
/// The vanilla item plugin items are made of (see the module documentation).
const CARRIER: &str = "recovery_compass";
/// The carrier's own stack limit: items that keep it need no `max_stack_size` component.
const CARRIER_STACK: u8 = 64;
/// Limits on what a plugin may add.
const MAX_ITEMS: usize = 4096;
const MAX_TEXTURE_BYTES: usize = 512 * 1024;
const MAX_TEXTURE_SIDE: u32 = 512;

/// One plugin item.
#[derive(Debug)]
pub struct Item {
    /// `gems:ruby`: the plugin's id and the item's name.
    pub id: String,
    /// The name players see.
    pub display: String,
    pub max_stack: u8,
    pub handheld: bool,
    pub glint: bool,
    /// The item's Bedrock network id (above every vanilla id).
    pub bedrock_id: i16,
    /// Its picture's name in Bedrock's item atlas ("" for a block's item, which looks
    /// like its block).
    pub icon: String,
    /// The plugin block this item places (an index into `Registry::blocks`).
    pub block: Option<usize>,
}

/// What a plugin block drops.
#[derive(Clone, Debug, PartialEq)]
pub enum Drops {
    Itself,
    Nothing,
    /// Between `min` and `max` of an item (a vanilla one or a plugin's own).
    Items {
        item: String,
        min: u8,
        max: u8,
    },
}

/// One plugin block.
#[derive(Debug)]
pub struct Block {
    /// `gems:ruby_block`: the plugin's id and the block's name. Its item has the same id.
    pub id: String,
    /// The name players see.
    pub display: String,
    pub material: BlockMaterial,
    pub hardness: f32,
    pub blast_resistance: f32,
    pub light: u8,
    pub needs: ToolLevel,
    pub drops: Drops,
    /// Its pictures' names in Bedrock's block atlas: sides, top, underside.
    pub textures: [String; 3],
    /// Its item (an index into `Registry::items`).
    pub item: usize,
}

/// The resource pack Java clients are offered.
pub struct JavaPack {
    pub zip: Vec<u8>,
    /// SHA-1 of the zip, as 40 hex digits: how the client knows a copy it already has.
    pub sha1: String,
    pub id: Uuid,
}

/// The resource pack Bedrock clients download.
pub struct BedrockPack {
    pub zip: Vec<u8>,
    pub sha256: [u8; 32],
    pub id: Uuid,
    pub version: &'static str,
}

/// Everything the plugins added, and the packs built from it.
pub struct Registry {
    /// By id; a block's item is among them.
    pub items: Vec<Item>,
    /// By id: the `k`th is the `k`th plugin block of the block registry.
    pub blocks: Vec<Block>,
    by_id: HashMap<String, usize>,
    block_by_id: HashMap<String, usize>,
    /// The blocks' loot tables in the data pack's form, by name (`gems:blocks/ruby_block`).
    loot: HashMap<String, Arc<serde_json::Value>>,
    carrier: u16,
    first_bedrock_id: i16,
    pub java: JavaPack,
    pub bedrock: BedrockPack,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

#[cfg(test)]
thread_local! {
    /// A test's own content, for the thread it runs on (see `tests::with_test_blocks`).
    static IN_TEST: std::cell::Cell<Option<&'static Registry>> = const { std::cell::Cell::new(None) };
}

/// What the plugins added, if anything. Set once at start-up and never changed.
#[inline]
pub fn get() -> Option<&'static Registry> {
    #[cfg(test)]
    if let Some(r) = IN_TEST.with(|t| t.get()) {
        return Some(r);
    }
    REGISTRY.get()
}

/// Make this the server's content (once, before the world opens). False when content
/// is already there.
pub fn install(r: Registry) -> bool {
    REGISTRY.set(r).is_ok()
}

/// The size of a PNG picture from its header.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 33 || png[..8] != *b"\x89PNG\r\n\x1a\n" || png[12..16] != *b"IHDR" {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]);
    Some((be(16), be(20)))
}

fn name_problem(name: &str) -> Option<String> {
    let ok = !name.is_empty() && name.len() <= 48 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    (!ok).then(|| "its name must be 1 to 48 lowercase letters, digits and _".into())
}

fn display_problem(shown: &str) -> Option<String> {
    let shown = shown.trim();
    let ok = !shown.is_empty() && shown.chars().count() <= 64 && !shown.chars().any(char::is_control);
    (!ok).then(|| "its display name must be 1 to 64 characters on one line".into())
}

fn texture_problem(what: &str, png: &[u8]) -> Option<String> {
    if png.len() > MAX_TEXTURE_BYTES {
        return Some(format!("its {what} is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
    }
    match png_size(png) {
        None => Some(format!("its {what} is not a PNG file")),
        Some((w, h)) if w != h || w == 0 || w > MAX_TEXTURE_SIDE => {
            Some(format!("its {what} is {w}x{h}: it must be square, at most {MAX_TEXTURE_SIDE}x{MAX_TEXTURE_SIDE}"))
        }
        Some(_) => None,
    }
}

/// What is wrong with an item a plugin declared, if anything.
fn problem(it: &CustomItem) -> Option<String> {
    name_problem(&it.name).or_else(|| display_problem(&it.display_name)).or_else(|| texture_problem("texture", &it.texture))
}

/// What is wrong with a block a plugin declared, if anything.
fn block_problem(b: &CustomBlock) -> Option<String> {
    name_problem(&b.name)
        .or_else(|| display_problem(&b.display_name))
        .or_else(|| texture_problem("texture", &b.texture))
        .or_else(|| b.top.as_deref().and_then(|t| texture_problem("top texture", t)))
        .or_else(|| b.bottom.as_deref().and_then(|t| texture_problem("bottom texture", t)))
        .or_else(|| (!b.hardness.is_finite() || b.hardness > 1.0e6).then(|| "its hardness is not a number the game can use".into()))
        .or_else(|| {
            (!b.blast_resistance.is_finite() || !(0.0..=3.6e6).contains(&b.blast_resistance)).then(|| "its blast resistance must be 0 to 3,600,000".into())
        })
        .or_else(|| (b.light > 15).then(|| "its light must be 0 to 15".into()))
}

/// What the plugins declared.
#[derive(Default)]
pub struct Declared {
    /// `(plugin id, item)`.
    pub items: Vec<(String, CustomItem)>,
    pub blocks: Vec<(String, CustomBlock)>,
}

/// What the plugins declared with everything wrong left out, in the order the server
/// keeps it. Checking touches no game table, so it can run before any is built.
pub struct Checked {
    items: Vec<(String, CustomItem)>,
    blocks: Vec<(String, CustomBlock)>,
}

/// Check what the plugins declared. Items and blocks with something wrong are left out
/// with an error in the log.
pub fn check(declared: Declared) -> Checked {
    let mut blocks: Vec<(String, CustomBlock)> = Vec::new();
    // Plugin blocks beyond the note block's spare states would have no look on Java.
    let most_blocks = blocks::MAX_CUSTOM.min(java_blocks::CAPACITY);
    for (plugin, b) in declared.blocks {
        let id = format!("{plugin}:{}", b.name);
        if let Some(why) = block_problem(&b) {
            log::error!("plugin {plugin}: block \"{}\" is left out: {why}", b.name);
        } else if blocks.iter().any(|(other, _)| *other == id) {
            log::error!("plugin {plugin}: block \"{}\" is declared twice; the first one counts", b.name);
        } else if blocks.len() >= most_blocks {
            log::error!("plugin {plugin}: block \"{}\" is left out: the server holds at most {most_blocks} plugin blocks", b.name);
        } else {
            blocks.push((id, b));
        }
    }
    let mut items: Vec<(String, CustomItem)> = Vec::new();
    for (plugin, it) in declared.items {
        let id = format!("{plugin}:{}", it.name);
        if let Some(why) = problem(&it) {
            log::error!("plugin {plugin}: item \"{}\" is left out: {why}", it.name);
        } else if items.iter().any(|(other, _)| *other == id) {
            log::error!("plugin {plugin}: item \"{}\" is declared twice; the first one counts", it.name);
        } else if blocks.iter().any(|(other, _)| *other == id) {
            log::error!("plugin {plugin}: item \"{}\" is left out: the block of that name has an item of its own", it.name);
        } else if items.len() + blocks.len() >= MAX_ITEMS {
            log::error!("plugin {plugin}: item \"{}\" is left out: the server holds at most {MAX_ITEMS} plugin items", it.name);
        } else {
            items.push((id, it));
        }
    }
    // By id, so that ids on the wire and in the block tables do not depend on the order
    // plugins load in.
    items.sort_by(|a, b| a.0.cmp(&b.0));
    blocks.sort_by(|a, b| a.0.cmp(&b.0));
    // A block that drops an item nobody knows drops itself.
    let known: Vec<String> = items.iter().map(|(id, _)| id.clone()).chain(blocks.iter().map(|(id, _)| id.clone())).collect();
    for (id, b) in &mut blocks {
        if let BlockDrops::Items(d) = &b.drops {
            let vanilla = d.item.strip_prefix("minecraft:").is_some_and(|n| items::item_id(n).is_some());
            if !vanilla && !known.contains(&d.item) {
                log::error!("block {id} drops \"{}\", which is not an item (a vanilla item is minecraft:<name>): it drops itself instead", d.item);
                b.drops = BlockDrops::Itself;
            } else if d.min > d.max || d.max == 0 || d.max > 64 {
                log::error!("block {id} drops {} to {} of \"{}\": it must be between 0 and 64, least first; it drops itself instead", d.min, d.max, d.item);
                b.drops = BlockDrops::Itself;
            }
        }
    }
    Checked { items, blocks }
}

/// The vanilla block a material's blocks copy, and the tool that digs them quickly.
fn material_facts(m: BlockMaterial) -> (&'static str, Option<&'static str>) {
    match m {
        BlockMaterial::Stone => ("stone", Some("pickaxe")),
        BlockMaterial::Wood => ("oak_planks", Some("axe")),
        BlockMaterial::Metal => ("iron_block", Some("pickaxe")),
        BlockMaterial::Dirt => ("dirt", Some("shovel")),
        BlockMaterial::Wool => ("white_wool", None),
    }
}

/// A block's loot table as the data pack would name it: `gems:blocks/ruby_block`.
fn loot_name(id: &str) -> String {
    let (ns, name) = split(id);
    format!("{ns}:blocks/{name}")
}

impl Checked {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.blocks.is_empty()
    }

    /// The blocks as the block registry takes them (`data::blocks::install_custom`), in
    /// the order of `Registry::blocks`. The names live as long as the server.
    pub fn customs(&self) -> Vec<Custom> {
        let keep = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        self.blocks
            .iter()
            .map(|(id, b)| {
                let (template, tool) = material_facts(b.material);
                // Without a tool of its own a block cannot ask for one.
                let level = if tool.is_some() { b.needs } else { ToolLevel::Hand };
                Custom {
                    name: keep(id.clone()),
                    template,
                    hardness: Some(b.hardness),
                    blast_resistance: Some(b.blast_resistance),
                    emission: Some(b.light),
                    tool,
                    tier: match level {
                        ToolLevel::Hand | ToolLevel::Wood => 0,
                        ToolLevel::Stone => 1,
                        ToolLevel::Iron => 2,
                        ToolLevel::Diamond => 3,
                    },
                    requires_tool: level != ToolLevel::Hand,
                    loot: if matches!(b.drops, BlockDrops::Nothing) { "" } else { keep(loot_name(id)) },
                }
            })
            .collect()
    }
}

/// Names for pictures in a Bedrock atlas, one for each id: letters, digits and `_` only,
/// and no two alike.
fn atlas_names<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, id) in ids.enumerate() {
        let mut name = format!("flint_{}", id.replace(':', "_"));
        if out.contains(&name) {
            name = format!("{name}_{i}");
        }
        out.push(name);
    }
    out
}

impl Registry {
    /// Build the server's content and its packs from what `check` let through. None when
    /// that is nothing. `first_bedrock_id` is the first Bedrock item id no vanilla item
    /// uses. The blocks have to be in the block registry already (`Checked::customs`)
    /// when this is the content the server runs with.
    pub fn build(checked: Checked, first_bedrock_id: i16) -> Option<Registry> {
        if checked.is_empty() {
            return None;
        }
        let Checked { items: plain, blocks: declared } = checked;
        // Items and the blocks' items in one list, by id.
        enum Src<'a> {
            Item(&'a CustomItem),
            Block(usize),
        }
        let mut all: Vec<(&str, Src)> = plain.iter().map(|(id, it)| (id.as_str(), Src::Item(it))).collect();
        all.extend(declared.iter().enumerate().map(|(k, (id, _))| (id.as_str(), Src::Block(k))));
        all.sort_by(|a, b| a.0.cmp(b.0));
        let icons = atlas_names(all.iter().map(|(id, _)| *id));
        let mut item_of_block = vec![0usize; declared.len()];
        let mut item_textures: Vec<Option<&[u8]>> = Vec::new();
        let items: Vec<Item> = all
            .iter()
            .enumerate()
            .map(|(i, (id, src))| {
                let bedrock_id = first_bedrock_id + i as i16;
                match src {
                    Src::Item(it) => {
                        item_textures.push(Some(it.texture.as_slice()));
                        Item {
                            id: id.to_string(),
                            display: it.display_name.trim().to_string(),
                            max_stack: it.max_stack.clamp(1, 64),
                            handheld: it.handheld,
                            glint: it.glint,
                            bedrock_id,
                            icon: icons[i].clone(),
                            block: None,
                        }
                    }
                    Src::Block(k) => {
                        item_of_block[*k] = i;
                        item_textures.push(None);
                        let b = &declared[*k].1;
                        Item {
                            id: id.to_string(),
                            display: b.display_name.trim().to_string(),
                            max_stack: 64,
                            handheld: false,
                            glint: false,
                            bedrock_id,
                            icon: String::new(),
                            block: Some(*k),
                        }
                    }
                }
            })
            .collect();
        let block_names = atlas_names(declared.iter().map(|(id, _)| id.as_str()));
        let blocks: Vec<Block> = declared
            .iter()
            .enumerate()
            .map(|(k, (id, b))| {
                let side = block_names[k].clone();
                Block {
                    id: id.clone(),
                    display: b.display_name.trim().to_string(),
                    material: b.material,
                    hardness: b.hardness,
                    blast_resistance: b.blast_resistance,
                    light: b.light,
                    needs: if material_facts(b.material).1.is_some() { b.needs } else { ToolLevel::Hand },
                    drops: match &b.drops {
                        BlockDrops::Itself => Drops::Itself,
                        BlockDrops::Nothing => Drops::Nothing,
                        BlockDrops::Items(d) => Drops::Items { item: d.item.clone(), min: d.min, max: d.max },
                    },
                    textures: [
                        side.clone(),
                        if b.top.is_some() { format!("{side}_top") } else { side.clone() },
                        if b.bottom.is_some() { format!("{side}_bottom") } else { side },
                    ],
                    item: item_of_block[k],
                }
            })
            .collect();
        let block_textures: Vec<[Option<&[u8]>; 3]> =
            declared.iter().map(|(_, b)| [Some(b.texture.as_slice()), b.top.as_deref(), b.bottom.as_deref()]).collect();
        let by_id = items.iter().enumerate().map(|(i, it)| (it.id.clone(), i)).collect();
        let block_by_id = blocks.iter().enumerate().map(|(i, b)| (b.id.clone(), i)).collect();
        let mut reg = Registry {
            java: java_pack(&items, &item_textures, &blocks, &block_textures),
            bedrock: bedrock_pack(&items, &item_textures, &blocks, &block_textures),
            carrier: items::item_id(CARRIER).unwrap_or(0),
            items,
            blocks,
            by_id,
            block_by_id,
            loot: HashMap::new(),
            first_bedrock_id,
        };
        reg.loot = reg.blocks.iter().filter_map(|b| Some((loot_name(&b.id), Arc::new(reg.loot_of(b)?)))).collect();
        Some(reg)
    }

    /// A plugin item by its id (`gems:ruby`).
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.by_id.get(id).map(|&i| &self.items[i])
    }

    /// A plugin block by its id (`gems:ruby_block`).
    pub fn block(&self, id: &str) -> Option<&Block> {
        self.block_by_id.get(id).map(|&i| &self.blocks[i])
    }

    pub fn by_bedrock_id(&self, id: i16) -> Option<&Item> {
        self.items.get(usize::try_from(id.checked_sub(self.first_bedrock_id)?).ok()?)
    }

    /// The plugin item a stack is, if it is one.
    pub fn of(&self, s: &ItemStack) -> Option<&Item> {
        if s.id != self.carrier {
            return None;
        }
        let Tag::Compound(data) = s.component("custom_data")? else { return None };
        self.item(data.str(MARK)?)
    }

    /// The plugin block a block state is, if it is one.
    pub fn block_at(&self, state: u16) -> Option<&Block> {
        let reg = blocks::registry();
        let b = self.blocks.get((state as usize).checked_sub(reg.vanilla_states)?)?;
        // The block registry is the one to say what a state is.
        (reg.block_of(state).name == b.id).then_some(b)
    }

    /// A plugin block's state in the block registry.
    pub fn state_of(&self, b: &Block) -> Option<u16> {
        blocks::registry().block(&b.id).map(|d| d.default)
    }

    /// The state of the plugin block a stack places, if it places one.
    pub fn placed_by(&self, s: &ItemStack) -> Option<u16> {
        self.state_of(&self.blocks[self.of(s)?.block?])
    }

    /// The item that places a plugin block, as a stack of one.
    pub fn block_item(&self, b: &Block) -> ItemStack {
        self.stack(&self.items[b.item], 1)
    }

    /// A stack of a plugin item.
    pub fn stack(&self, item: &Item, count: u8) -> ItemStack {
        let mut s = ItemStack::new(self.carrier, count);
        s.set_component("item_model", Tag::String(item.id.clone()));
        s.set_component("item_name", Tag::String(item.display.clone()));
        if item.max_stack != CARRIER_STACK {
            s.set_component("max_stack_size", Tag::Int(item.max_stack as i32));
        }
        if item.glint {
            s.set_component("enchantment_glint_override", Tag::Byte(1));
        }
        let mut data = Compound::new();
        data.insert(MARK, Tag::String(item.id.clone()));
        s.set_component("custom_data", Tag::Compound(data));
        s
    }

    /// Whether a component of a plugin item's stack is one `stack` put there (and so not
    /// something a plugin set itself).
    pub fn is_own_component(&self, item: &Item, key: &str, value: &Tag) -> bool {
        match key {
            "minecraft:item_model" => value.as_str() == Some(&item.id),
            "minecraft:item_name" => value.as_str() == Some(&item.display),
            "minecraft:max_stack_size" => value.as_i64() == Some(item.max_stack as i64),
            "minecraft:enchantment_glint_override" => item.glint && value.as_i64() == Some(1),
            _ => false,
        }
    }

    /// A loot table entry for an item by id: a vanilla item, or a plugin's own as its
    /// carrier with the components `stack` gives it.
    fn loot_entry(&self, id: &str) -> serde_json::Value {
        let Some(item) = self.item(id) else { return serde_json::json!({ "type": "minecraft:item", "name": id }) };
        let mut components = serde_json::Map::new();
        components.insert("minecraft:item_model".into(), item.id.clone().into());
        components.insert("minecraft:item_name".into(), item.display.clone().into());
        if item.max_stack != CARRIER_STACK {
            components.insert("minecraft:max_stack_size".into(), item.max_stack.into());
        }
        if item.glint {
            components.insert("minecraft:enchantment_glint_override".into(), true.into());
        }
        components.insert("minecraft:custom_data".into(), serde_json::json!({ MARK: item.id }));
        serde_json::json!({
            "type": "minecraft:item",
            "name": format!("minecraft:{CARRIER}"),
            "functions": [{ "function": "minecraft:set_components", "components": components }],
        })
    }

    /// A plugin block's loot table by the table's name (`gems:blocks/ruby_block`).
    pub fn loot_table(&self, name: &str) -> Option<Arc<serde_json::Value>> {
        self.loot.get(name).cloned()
    }

    /// A plugin block's loot table in the data pack's form: what vanilla would have in
    /// a file for it. None when it drops nothing.
    fn loot_of(&self, b: &Block) -> Option<serde_json::Value> {
        let pool = match &b.drops {
            Drops::Nothing => return None,
            // Like vanilla's blocks that drop themselves: all or nothing in an explosion.
            Drops::Itself => serde_json::json!({
                "rolls": 1.0,
                "bonus_rolls": 0.0,
                "entries": [self.loot_entry(&b.id)],
                "conditions": [{ "condition": "minecraft:survives_explosion" }],
            }),
            // Like vanilla's ores: each item may be lost in an explosion.
            Drops::Items { item, min, max } => {
                let mut entry = self.loot_entry(item);
                let mut functions = entry["functions"].as_array().cloned().unwrap_or_default();
                if (*min, *max) != (1, 1) {
                    let count = if min == max {
                        serde_json::json!(*min as f64)
                    } else {
                        serde_json::json!({ "type": "minecraft:uniform", "min": *min as f64, "max": *max as f64 })
                    };
                    functions.push(serde_json::json!({ "function": "minecraft:set_count", "count": count, "add": false }));
                }
                functions.push(serde_json::json!({ "function": "minecraft:explosion_decay" }));
                entry["functions"] = functions.into();
                serde_json::json!({ "rolls": 1.0, "bonus_rolls": 0.0, "entries": [entry] })
            }
        };
        Some(serde_json::json!({ "type": "minecraft:block", "pools": [pool] }))
    }

    /// Whether two registries hold the same content (a reload found nothing new).
    pub fn same_as(&self, other: &Registry) -> bool {
        self.java.sha1 == other.java.sha1 && self.bedrock.sha256 == other.bedrock.sha256 && self.facts() == other.facts()
    }

    /// What is not in the packs: how blocks behave.
    fn facts(&self) -> Vec<(&str, BlockMaterial, u32, u32, u8, ToolLevel, &Drops)> {
        self.blocks.iter().map(|b| (b.id.as_str(), b.material, b.hardness.to_bits(), b.blast_resistance.to_bits(), b.light, b.needs, &b.drops)).collect()
    }
}

/// A data-pack file only plugins have: the loot table of a plugin block (`kind` is the
/// data pack's folder, `loot_table`; `name` is `gems:blocks/ruby_block`). The loot code
/// asks here for names outside vanilla's namespace.
pub fn datapack_json(kind: &str, name: &str) -> Option<Arc<serde_json::Value>> {
    if kind != "loot_table" {
        return None;
    }
    get()?.loot_table(name)
}

/// `gems:ruby` as its two halves.
fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("", id))
}

fn json(v: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&v).unwrap_or_default()
}

/// A UUID from 16 bytes of a hash: the same content always gets the same id.
fn uuid_of(bytes: &[u8]) -> Uuid {
    let mut b = [0u8; 16];
    b.copy_from_slice(&bytes[..16]);
    uuid::Builder::from_random_bytes(b).into_uuid()
}

/// The Java resource pack. For each item: an item definition (`assets/<plugin>/items`),
/// a flat model and the texture. For each block: a cube model, its textures, an item
/// definition that shows the block, and its model on the note block state that carries
/// it (`assets/minecraft/blockstates/note_block.json`; every other note block state
/// keeps the note block's own model).
fn java_pack(items: &[Item], item_textures: &[Option<&[u8]>], blocks: &[Block], block_textures: &[[Option<&[u8]>; 3]]) -> JavaPack {
    let format = crate::java::RESOURCE_PACK_FORMAT;
    let mut zip = Zip::new();
    let about = if blocks.is_empty() { "Items this server's plugins add" } else { "Items and blocks this server's plugins add" };
    zip.file("pack.mcmeta", &json(serde_json::json!({ "pack": { "description": about, "min_format": format, "max_format": format } })));
    for (it, png) in items.iter().zip(item_textures) {
        let (ns, name) = split(&it.id);
        let Some(png) = png else {
            // A block's item looks like the block.
            zip.file(
                &format!("assets/{ns}/items/{name}.json"),
                &json(serde_json::json!({ "model": { "type": "minecraft:model", "model": format!("{ns}:block/{name}") } })),
            );
            continue;
        };
        let parent = if it.handheld { "minecraft:item/handheld" } else { "minecraft:item/generated" };
        zip.file(
            &format!("assets/{ns}/items/{name}.json"),
            &json(serde_json::json!({ "model": { "type": "minecraft:model", "model": format!("{ns}:item/{name}") } })),
        );
        zip.file(
            &format!("assets/{ns}/models/item/{name}.json"),
            &json(serde_json::json!({ "parent": parent, "textures": { "layer0": format!("{ns}:item/{name}") } })),
        );
        zip.file(&format!("assets/{ns}/textures/item/{name}.png"), png);
    }
    for (b, [side, top, bottom]) in blocks.iter().zip(block_textures) {
        let (ns, name) = split(&b.id);
        let at = |part: &str| format!("{ns}:block/{name}{part}");
        let model = if top.is_none() && bottom.is_none() {
            serde_json::json!({ "parent": "minecraft:block/cube_all", "textures": { "all": at("") } })
        } else {
            serde_json::json!({
                "parent": "minecraft:block/cube_bottom_top",
                "textures": { "side": at(""), "top": at(if top.is_some() { "_top" } else { "" }), "bottom": at(if bottom.is_some() { "_bottom" } else { "" }) },
            })
        };
        zip.file(&format!("assets/{ns}/models/block/{name}.json"), &json(model));
        for (part, png) in [("", side), ("_top", top), ("_bottom", bottom)] {
            if let Some(png) = png {
                zip.file(&format!("assets/{ns}/textures/block/{name}{part}.png"), png);
            }
        }
    }
    if !blocks.is_empty() {
        let mut variants = serde_json::Map::new();
        for (variant, carried) in java_blocks::carrier_variants(blocks.len()) {
            let model = match carried {
                Some(k) => {
                    let (ns, name) = split(&blocks[k].id);
                    format!("{ns}:block/{name}")
                }
                None => "minecraft:block/note_block".to_string(),
            };
            variants.insert(variant, serde_json::json!({ "model": model }));
        }
        zip.file(&format!("assets/minecraft/blockstates/{}.json", java_blocks::CARRIER), &json(serde_json::json!({ "variants": variants })));
    }
    let zip = zip.finish();
    let hash = Sha1::digest(&zip);
    JavaPack { sha1: hash.iter().map(|b| format!("{b:02x}")).collect(), id: uuid_of(&hash), zip }
}

/// How a material's blocks sound on Bedrock (a sound set of `blocks.json`).
fn bedrock_sound(m: BlockMaterial) -> &'static str {
    match m {
        BlockMaterial::Stone => "stone",
        BlockMaterial::Wood => "wood",
        BlockMaterial::Metal => "metal",
        BlockMaterial::Dirt => "gravel",
        BlockMaterial::Wool => "cloth",
    }
}

/// The Bedrock resource pack: each item's icon in the item atlas, each block's pictures
/// in the block atlas and its sounds, and the names of both.
fn bedrock_pack(items: &[Item], item_textures: &[Option<&[u8]>], blocks: &[Block], block_textures: &[[Option<&[u8]>; 3]]) -> BedrockPack {
    let mut lang = String::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut atlas = serde_json::Map::new();
    for (it, png) in items.iter().zip(item_textures) {
        let Some(png) = png else { continue };
        let (ns, name) = split(&it.id);
        atlas.insert(it.icon.clone(), serde_json::json!({ "textures": format!("textures/items/{ns}/{name}") }));
        lang.push_str(&format!("item.{}.name={}\n", it.id, it.display));
        files.push((format!("textures/items/{ns}/{name}.png"), png.to_vec()));
    }
    if !atlas.is_empty() {
        files.push((
            "textures/item_texture.json".into(),
            json(serde_json::json!({ "resource_pack_name": "vanilla", "texture_name": "atlas.items", "texture_data": atlas })),
        ));
    }
    if !blocks.is_empty() {
        let mut terrain = serde_json::Map::new();
        let mut sounds = serde_json::Map::new();
        sounds.insert("format_version".into(), serde_json::json!([1, 1, 0]));
        for (b, pngs) in blocks.iter().zip(block_textures) {
            let (ns, name) = split(&b.id);
            for ((part, key), png) in ["", "_top", "_bottom"].iter().zip(&b.textures).zip(pngs) {
                if let Some(png) = png {
                    terrain.insert(key.clone(), serde_json::json!({ "textures": format!("textures/blocks/{ns}/{name}{part}") }));
                    files.push((format!("textures/blocks/{ns}/{name}{part}.png"), png.to_vec()));
                }
            }
            sounds.insert(b.id.clone(), serde_json::json!({ "sound": bedrock_sound(b.material) }));
            lang.push_str(&format!("tile.{}.name={}\n", b.id, b.display));
        }
        files.push((
            "textures/terrain_texture.json".into(),
            json(serde_json::json!({ "resource_pack_name": "vanilla", "texture_name": "atlas.terrain", "padding": 8, "num_mip_levels": 4, "texture_data": terrain })),
        ));
        files.push(("blocks.json".into(), json(sounds.into())));
    }
    files.push(("texts/en_US.lang".into(), lang.into_bytes()));
    // The pack's ids come from its content: the client keeps packs by id and version, so
    // the same content is downloaded once and changed content is fetched again.
    let mut hash = Sha256::new();
    for (name, data) in &files {
        hash.update((name.len() as u32).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((data.len() as u32).to_le_bytes());
        hash.update(data);
    }
    let hash = hash.finalize();
    let (id, module) = (uuid_of(&hash[..16]), uuid_of(&hash[16..]));
    let version = [1, 0, 0];
    let about = "Items and blocks this server's plugins add";
    let manifest = serde_json::json!({
        "format_version": 2,
        "header": { "name": "Flint plugin content", "description": about, "uuid": id.to_string(), "version": version, "min_engine_version": [1, 21, 0] },
        "modules": [{ "type": "resources", "uuid": module.to_string(), "description": about, "version": version }],
    });
    let mut zip = Zip::new();
    zip.file("manifest.json", &json(manifest));
    for (name, data) in &files {
        zip.file(name, data);
    }
    let zip = zip.finish();
    BedrockPack { sha256: Sha256::digest(&zip).into(), id, version: "1.0.0", zip }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A one-colour square PNG (what a plugin would `include_bytes!`).
    pub fn png(side: u32, rgba: [u8; 4]) -> Vec<u8> {
        use std::io::Write;
        let mut raw = Vec::new();
        for _ in 0..side {
            raw.push(0);
            for _ in 0..side {
                raw.extend_from_slice(&rgba);
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(9));
        z.write_all(&raw).unwrap();
        let idat = z.finish().unwrap();
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&crc.sum().to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&side.to_be_bytes());
        ihdr.extend_from_slice(&side.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &idat);
        chunk(b"IEND", &[]);
        out
    }

    /// Content of items only.
    fn build(items: Vec<(String, CustomItem)>, first_bedrock_id: i16) -> Option<Registry> {
        Registry::build(check(Declared { items, blocks: Vec::new() }), first_bedrock_id)
    }

    fn block(name: &str, shown: &str) -> CustomBlock {
        CustomBlock {
            name: name.into(),
            display_name: shown.into(),
            texture: png(16, [150, 20, 40, 255]),
            top: None,
            bottom: None,
            material: BlockMaterial::Stone,
            hardness: 1.5,
            blast_resistance: 6.0,
            light: 0,
            needs: ToolLevel::Hand,
            drops: BlockDrops::Itself,
        }
    }

    fn drop_of(item: &str, min: u8, max: u8) -> BlockDrops {
        BlockDrops::Items(crate::plugin::BlockDrop { item: item.into(), min, max })
    }

    /// The content behind the two plugin blocks every test build has in its block tables
    /// (`data::blocks::TEST_STONE` and `TEST_PLANKS`): what a plugin `flint_test` would
    /// have declared for them, and an item of its own that the planks drop.
    pub fn test_content() -> &'static Registry {
        static R: OnceLock<Registry> = OnceLock::new();
        R.get_or_init(|| {
            let stone = CustomBlock {
                hardness: 3.0,
                blast_resistance: 9.0,
                light: 7,
                needs: ToolLevel::Iron,
                top: Some(png(16, [250, 250, 90, 255])),
                ..block("glow_stone", "Glow Stone")
            };
            let planks = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                drops: drop_of("flint_test:shard", 2, 2),
                ..block("planks", "Odd Planks")
            };
            let shard = CustomItem { max_stack: 16, ..item("shard", "Shard") };
            let declared = Declared { items: vec![("flint_test".into(), shard)], blocks: vec![("flint_test".into(), planks), ("flint_test".into(), stone)] };
            Registry::build(check(declared), 900).expect("test content")
        })
    }

    /// While this lives, the thread it was made on has `test_content` as the server's
    /// content: its sims place, drop and pick the test blocks as a server with that
    /// plugin would.
    pub struct InTest(());

    impl Drop for InTest {
        fn drop(&mut self) {
            IN_TEST.with(|t| t.set(None));
        }
    }

    pub fn with_test_blocks() -> InTest {
        IN_TEST.with(|t| t.set(Some(test_content())));
        InTest(())
    }

    fn item(name: &str, shown: &str) -> CustomItem {
        CustomItem { name: name.into(), display_name: shown.into(), texture: png(16, [200, 30, 60, 255]), max_stack: 64, handheld: false, glint: false }
    }

    fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
        &files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} is not in the pack")).1
    }

    fn parsed(files: &[(String, Vec<u8>)], name: &str) -> serde_json::Value {
        serde_json::from_slice(file(files, name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn items_become_packs_for_both_editions() {
        let wand = CustomItem { max_stack: 1, handheld: true, glint: true, ..item("wand", "Magic Wand") };
        let declared = vec![("gems".to_string(), wand), ("gems".to_string(), item("ruby", " Ruby ")), ("alpha".to_string(), item("coin", "Coin"))];
        let reg = build(declared, 900).expect("content");
        // sorted by id, Bedrock ids in that order
        let ids: Vec<(&str, i16)> = reg.items.iter().map(|i| (i.id.as_str(), i.bedrock_id)).collect();
        assert_eq!(ids, [("alpha:coin", 900), ("gems:ruby", 901), ("gems:wand", 902)]);
        assert_eq!(reg.item("gems:ruby").unwrap().display, "Ruby");
        assert_eq!(reg.by_bedrock_id(902).unwrap().id, "gems:wand");
        assert!(reg.by_bedrock_id(899).is_none() && reg.by_bedrock_id(903).is_none());

        // Java: the pack says which game it is for, and every item has a definition, a
        // model and its texture where the client looks for them.
        let java = super::super::zip::read(&reg.java.zip);
        let meta = parsed(&java, "pack.mcmeta");
        assert_eq!(meta["pack"]["min_format"], crate::java::RESOURCE_PACK_FORMAT);
        assert_eq!(meta["pack"]["max_format"], crate::java::RESOURCE_PACK_FORMAT);
        assert_eq!(parsed(&java, "assets/gems/items/ruby.json")["model"], serde_json::json!({ "type": "minecraft:model", "model": "gems:item/ruby" }));
        assert_eq!(
            parsed(&java, "assets/gems/models/item/ruby.json"),
            serde_json::json!({ "parent": "minecraft:item/generated", "textures": { "layer0": "gems:item/ruby" } })
        );
        assert_eq!(parsed(&java, "assets/gems/models/item/wand.json")["parent"], "minecraft:item/handheld");
        assert_eq!(file(&java, "assets/gems/textures/item/ruby.png"), png(16, [200, 30, 60, 255]));
        assert!(java.iter().any(|(n, _)| n == "assets/alpha/items/coin.json"));
        assert_eq!(reg.java.sha1.len(), 40);
        assert_eq!(reg.java.sha1, Sha1::digest(&reg.java.zip).iter().map(|b| format!("{b:02x}")).collect::<String>());

        // Bedrock: a manifest with the pack's ids, the icon atlas, the textures, the names.
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let manifest = parsed(&bedrock, "manifest.json");
        assert_eq!(manifest["format_version"], 2);
        assert_eq!(manifest["header"]["uuid"], reg.bedrock.id.to_string());
        assert_eq!(manifest["header"]["version"], serde_json::json!([1, 0, 0]));
        assert_eq!(manifest["modules"][0]["type"], "resources");
        assert_ne!(manifest["modules"][0]["uuid"], manifest["header"]["uuid"]);
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert_eq!(atlas["texture_name"], "atlas.items");
        assert_eq!(atlas["texture_data"]["flint_gems_ruby"]["textures"], "textures/items/gems/ruby");
        assert_eq!(file(&bedrock, "textures/items/gems/ruby.png"), png(16, [200, 30, 60, 255]));
        let lang = String::from_utf8(file(&bedrock, "texts/en_US.lang").to_vec()).unwrap();
        assert!(lang.contains("item.gems:ruby.name=Ruby\n") && lang.contains("item.gems:wand.name=Magic Wand\n"), "{lang}");
        assert_eq!(reg.bedrock.sha256, <[u8; 32]>::from(Sha256::digest(&reg.bedrock.zip)));

        // The same content gives the same packs (clients keep their copies); different
        // content gives new ones.
        let again = build(
            vec![
                ("alpha".to_string(), item("coin", "Coin")),
                ("gems".to_string(), item("ruby", "Ruby")),
                ("gems".to_string(), CustomItem { max_stack: 1, handheld: true, glint: true, ..item("wand", "Magic Wand") }),
            ],
            900,
        )
        .unwrap();
        assert!(reg.same_as(&again));
        assert_eq!(reg.bedrock.id, again.bedrock.id);
        let other = build(vec![("gems".to_string(), item("ruby", "Red Ruby"))], 900).unwrap();
        assert!(!reg.same_as(&other));
        assert_ne!(reg.bedrock.id, other.bedrock.id);
    }

    #[test]
    fn stacks_carry_the_item_and_bad_items_are_left_out() {
        let declared = vec![
            ("gems".to_string(), CustomItem { max_stack: 16, glint: true, ..item("ruby", "Ruby") }),
            ("gems".to_string(), item("ruby", "Second ruby")),
            ("gems".to_string(), item("Bad Name", "x")),
            ("gems".to_string(), item("blank", "  ")),
            ("gems".to_string(), CustomItem { texture: b"not a png".to_vec(), ..item("broken", "Broken") }),
            ("gems".to_string(), CustomItem { texture: png(600, [0; 4]), ..item("huge", "Huge") }),
        ];
        let reg = build(declared, 900).expect("content");
        assert_eq!(reg.items.len(), 1, "{:?}", reg.items);
        let ruby = reg.item("gems:ruby").unwrap();
        assert_eq!((ruby.display.as_str(), ruby.max_stack, ruby.glint), ("Ruby", 16, true));

        let stack = reg.stack(ruby, 5);
        assert_eq!(stack.info().name, CARRIER);
        assert_eq!(stack.count, 5);
        assert_eq!(stack.max_stack(), 16);
        assert_eq!(stack.component("item_model").and_then(Tag::as_str), Some("gems:ruby"));
        assert_eq!(reg.of(&stack).map(|i| i.id.as_str()), Some("gems:ruby"));
        // a plain recovery compass, or anything else, is not a plugin item
        assert!(reg.of(&ItemStack::new(stack.id, 1)).is_none());
        assert!(reg.of(&ItemStack::new(items::item_id("diamond").unwrap(), 1)).is_none());
        // it survives a save and the Java network form
        assert_eq!(reg.of(&ItemStack::from_nbt(&stack.to_nbt())).map(|i| i.id.as_str()), Some("gems:ruby"));
        let mut wire = Vec::new();
        stack.write_java(&mut wire);
        let back = ItemStack::read_java(&mut crate::net::buf::Reader::new(&wire)).unwrap();
        assert_eq!(back, stack);

        assert!(build(vec![("gems".to_string(), item("Bad Name", "x"))], 900).is_none());
        assert!(build(Vec::new(), 900).is_none());
    }
    #[test]
    fn blocks_become_packs_for_both_editions() {
        let ruby = CustomBlock { top: Some(png(16, [255, 0, 0, 255])), material: BlockMaterial::Metal, ..block("ruby_block", "Block of Ruby") };
        let ore = CustomBlock { bottom: Some(png(16, [9, 9, 9, 255])), ..block("ore", "Ruby Ore") };
        let declared = Declared {
            items: vec![("gems".into(), item("ruby", "Ruby"))],
            blocks: vec![("gems".into(), ruby), ("gems".into(), ore), ("alpha".into(), block("crate", "Crate"))],
        };
        let reg = Registry::build(check(declared), 900).expect("content");
        // blocks by id; every block has an item of the same id among the items
        let ids: Vec<&str> = reg.blocks.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["alpha:crate", "gems:ore", "gems:ruby_block"]);
        let items: Vec<(&str, i16, Option<usize>)> = reg.items.iter().map(|i| (i.id.as_str(), i.bedrock_id, i.block)).collect();
        assert_eq!(items, [("alpha:crate", 900, Some(0)), ("gems:ore", 901, Some(1)), ("gems:ruby", 902, None), ("gems:ruby_block", 903, Some(2))]);
        for (k, b) in reg.blocks.iter().enumerate() {
            assert_eq!(reg.items[b.item].block, Some(k));
            assert_eq!(reg.items[b.item].display, b.display);
        }
        assert_eq!(reg.block("gems:ore").unwrap().display, "Ruby Ore");

        // Java: a cube model with the block's pictures, an item that shows the block, and
        // the block's model on the note block state that carries it.
        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(
            parsed(&java, "assets/alpha/models/block/crate.json"),
            serde_json::json!({ "parent": "minecraft:block/cube_all", "textures": { "all": "alpha:block/crate" } })
        );
        assert_eq!(
            parsed(&java, "assets/gems/models/block/ruby_block.json"),
            serde_json::json!({ "parent": "minecraft:block/cube_bottom_top", "textures": { "side": "gems:block/ruby_block", "top": "gems:block/ruby_block_top", "bottom": "gems:block/ruby_block" } })
        );
        assert_eq!(parsed(&java, "assets/gems/models/block/ore.json")["textures"]["bottom"], "gems:block/ore_bottom");
        assert_eq!(file(&java, "assets/gems/textures/block/ruby_block_top.png"), png(16, [255, 0, 0, 255]));
        assert_eq!(file(&java, "assets/gems/textures/block/ore.png"), png(16, [150, 20, 40, 255]));
        assert!(!java.iter().any(|(n, _)| n == "assets/gems/textures/block/ruby_block_bottom.png"));
        assert_eq!(
            parsed(&java, "assets/gems/items/ruby_block.json")["model"],
            serde_json::json!({ "type": "minecraft:model", "model": "gems:block/ruby_block" })
        );
        assert!(!java.iter().any(|(n, _)| n == "assets/gems/models/item/ruby_block.json"));
        let states = parsed(&java, "assets/minecraft/blockstates/note_block.json");
        let variants = states["variants"].as_object().unwrap();
        assert_eq!(variants.len(), 1350, "every note block state has a model");
        let models = |m: &str| variants.values().filter(|v| v["model"] == m).count();
        assert_eq!(models("minecraft:block/note_block"), 1347);
        assert_eq!((models("alpha:block/crate"), models("gems:block/ore"), models("gems:block/ruby_block")), (1, 1, 1));
        // real note blocks are sent as the harp, unpowered: those states stay note blocks
        for note in 0..25 {
            assert_eq!(variants[&format!("instrument=harp,note={note},powered=false")]["model"], "minecraft:block/note_block");
        }
        for (k, b) in reg.blocks.iter().enumerate() {
            let (variant, _) = java_blocks::carrier_variants(3).into_iter().find(|(_, c)| *c == Some(k)).unwrap();
            let (ns, name) = split(&b.id);
            assert_eq!(variants[&variant]["model"], format!("{ns}:block/{name}"));
        }

        // Bedrock: the pictures in the block atlas, the sounds, the names.
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        assert_eq!(terrain["texture_name"], "atlas.terrain");
        let crate_block = reg.block("alpha:crate").unwrap();
        assert_eq!(crate_block.textures, ["flint_alpha_crate", "flint_alpha_crate", "flint_alpha_crate"]);
        assert_eq!(terrain["texture_data"]["flint_alpha_crate"]["textures"], "textures/blocks/alpha/crate");
        let ruby = reg.block("gems:ruby_block").unwrap();
        assert_eq!(ruby.textures, ["flint_gems_ruby_block", "flint_gems_ruby_block_top", "flint_gems_ruby_block"]);
        assert_eq!(terrain["texture_data"]["flint_gems_ruby_block_top"]["textures"], "textures/blocks/gems/ruby_block_top");
        assert_eq!(file(&bedrock, "textures/blocks/gems/ruby_block_top.png"), png(16, [255, 0, 0, 255]));
        let sounds = parsed(&bedrock, "blocks.json");
        assert_eq!(sounds["gems:ruby_block"]["sound"], "metal");
        assert_eq!(sounds["alpha:crate"]["sound"], "stone");
        let lang = String::from_utf8(file(&bedrock, "texts/en_US.lang").to_vec()).unwrap();
        assert!(lang.contains("tile.gems:ruby_block.name=Block of Ruby\n") && lang.contains("item.gems:ruby.name=Ruby\n"), "{lang}");
        // a block's item has no icon of its own
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert_eq!(atlas["texture_data"].as_object().unwrap().len(), 1);
        assert_eq!(reg.items[ruby.item].icon, "");
    }

    #[test]
    fn block_facts_reach_the_block_tables_and_bad_blocks_are_left_out() {
        let declared = Declared {
            items: vec![("gems".into(), item("ruby", "Ruby")), ("gems".into(), item("ore", "An item named like a block"))],
            blocks: vec![
                (
                    "gems".into(),
                    CustomBlock {
                        hardness: 3.0,
                        blast_resistance: 3.0,
                        light: 4,
                        needs: ToolLevel::Iron,
                        drops: drop_of("gems:ruby", 1, 3),
                        ..block("ore", "Ruby Ore")
                    },
                ),
                (
                    "gems".into(),
                    CustomBlock { material: BlockMaterial::Wool, needs: ToolLevel::Diamond, drops: BlockDrops::Nothing, ..block("fluff", "Fluff") },
                ),
                (
                    "gems".into(),
                    CustomBlock { material: BlockMaterial::Wood, needs: ToolLevel::Wood, drops: drop_of("minecraft:stick", 4, 4), ..block("log", "Log") },
                ),
                ("gems".into(), CustomBlock { drops: drop_of("gems:nothing_like_it", 1, 1), ..block("odd", "Odd") }),
                ("gems".into(), CustomBlock { drops: drop_of("stick", 1, 1), ..block("odder", "Odder") }),
                ("gems".into(), CustomBlock { drops: drop_of("minecraft:stick", 3, 2), ..block("oddest", "Oddest") }),
                ("gems".into(), block("ore", "Second ore")),
                ("gems".into(), CustomBlock { light: 16, ..block("bright", "Too bright") }),
                ("gems".into(), CustomBlock { hardness: f32::NAN, ..block("nan", "NaN") }),
                ("gems".into(), CustomBlock { top: Some(b"junk".to_vec()), ..block("junk", "Junk") }),
                ("gems".into(), block("Bad Name", "x")),
            ],
        };
        let checked = check(declared);
        let customs = checked.customs();
        let names: Vec<&str> = customs.iter().map(|c| c.name).collect();
        assert_eq!(names, ["gems:fluff", "gems:log", "gems:odd", "gems:odder", "gems:oddest", "gems:ore"]);
        let by = |n: &str| customs.iter().find(|c| c.name == n).unwrap();
        let ore = by("gems:ore");
        assert_eq!((ore.template, ore.tool, ore.tier, ore.requires_tool), ("stone", Some("pickaxe"), 2, true));
        assert_eq!((ore.hardness, ore.blast_resistance, ore.emission, ore.loot), (Some(3.0), Some(3.0), Some(4), "gems:blocks/ore"));
        // wool has no tool, so it cannot need one; it drops nothing: no loot table
        let fluff = by("gems:fluff");
        assert_eq!((fluff.template, fluff.tool, fluff.tier, fluff.requires_tool, fluff.loot), ("white_wool", None, 0, false, ""));
        let log = by("gems:log");
        assert_eq!((log.template, log.tool, log.tier, log.requires_tool), ("oak_planks", Some("axe"), 0, true));

        let reg = Registry::build(checked, 900).expect("content");
        // the item named like a block lost to the block's own item
        assert_eq!(reg.items.iter().filter(|i| i.id == "gems:ore").count(), 1);
        assert!(reg.item("gems:ore").unwrap().block.is_some());
        assert_eq!(reg.block("gems:fluff").unwrap().needs, ToolLevel::Hand);
        assert_eq!(reg.block("gems:ore").unwrap().drops, Drops::Items { item: "gems:ruby".into(), min: 1, max: 3 });
        // drops that make no sense became the block itself
        for id in ["gems:odd", "gems:odder", "gems:oddest"] {
            assert_eq!(reg.block(id).unwrap().drops, Drops::Itself, "{id}");
        }
        assert!(reg.loot_table("gems:blocks/fluff").is_none());
        assert!(reg.loot_table("gems:blocks/ore").is_some());
        assert!(reg.loot_table("blocks/ore").is_none());

        // how a block behaves is part of what a reload compares
        let again = |hardness| {
            Registry::build(check(Declared { items: Vec::new(), blocks: vec![("gems".into(), CustomBlock { hardness, ..block("ore", "Ruby Ore") })] }), 900)
                .unwrap()
        };
        assert!(again(1.5).same_as(&again(1.5)));
        assert!(!again(1.5).same_as(&again(2.5)));
    }

    #[test]
    fn a_block_drops_what_its_loot_table_says() {
        use crate::game::loot;
        let reg = test_content();
        let shard = reg.item("flint_test:shard").unwrap();
        // itself: the stack its item is, lost whole in some explosions
        let stone = reg.loot_table("flint_test:blocks/glow_stone").expect("a loot table");
        let got = loot::roll_json(&stone, &loot::Ctx::default());
        assert_eq!(got.len(), 1);
        let want = reg.block_item(reg.block("flint_test:glow_stone").unwrap());
        assert!(got[0].stacks_with(&want), "{:?} is not {:?}", got[0], want);
        assert_eq!(got[0].count, 1);
        assert_eq!(reg.of(&got[0]).map(|i| i.id.as_str()), Some("flint_test:glow_stone"));
        let blown = (0..200).filter(|_| loot::roll_json(&stone, &loot::Ctx { explosion_radius: Some(4.0), ..Default::default() }).is_empty()).count();
        assert!((100..200).contains(&blown), "a radius 4 explosion keeps one in four: {blown} of 200 lost");
        // a plugin item: the stack the item is (it stacks with one given by the server)
        let planks = reg.loot_table("flint_test:blocks/planks").expect("a loot table");
        let got = loot::roll_json(&planks, &loot::Ctx::default());
        assert_eq!(got.len(), 1);
        assert!(got[0].stacks_with(&reg.stack(shard, 1)), "{:?}", got[0]);
        assert_eq!((got[0].count, got[0].max_stack()), (2, 16));
    }
}
